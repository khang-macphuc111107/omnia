//! Bidirectional Local Atelier (`NotebookEngine` SQLite FTS5) <-> Cloud (`RemoteNotebookClient`)
//! synchronization:
//! - [`push_local_notebook_to_remote`]: uploads local Atelier sources, packaged code repositories
//!   (`package_code_repository`), or Whisper media transcripts via a 6-tier `UploadHealer`-aligned
//!   recovery ladder and updates `<home>/registry.json` sync watermarks.
//! - [`pull_remote_notebook_to_local`]: fetches remote sources, fulltext, and completed Studio
//!   artifacts into local SQLite FTS5 using tombstone-safe [`NotebookEngine::reconcile_remote_sources`]
//!   so locally deleted sources are NEVER resurrected!

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use chrono::Utc;
use omnia_core::sha256_hex;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::error::NotebookError;
use crate::ingestion::{
    chunk_copied_text_fallback, chunk_text_semantically, normalize_utf8_and_lf,
    IngestSourceRequest, RepoPackageConfig,
};
use crate::policy::MAX_CHUNK_BYTES;
use crate::remote::client::RemoteNotebookClient;
use crate::remote::constants::is_supported_upload_extension;
use crate::remote::registry::CuratedRegistry;
use crate::remote::wire::TrustProvenance;
use crate::source_library::{
    CreateNotebookRequest, RemoteReconcileReport, RemoteSyncItem, SourceFilter,
};
use crate::whisper_bridge::WhisperTranscribeRequest;
use crate::NotebookEngine;

/// Request to push a local Atelier notebook (plus optional repo bundle / Whisper transcript)
/// to Google NotebookLM.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PushSyncRequest {
    pub local_notebook_id: String,
    #[serde(default)]
    pub remote_notebook_id: Option<String>,
    #[serde(default)]
    pub remote_title: Option<String>,
    #[serde(default)]
    pub package_repo_dir: Option<PathBuf>,
    #[serde(default)]
    pub whisper_media_path: Option<PathBuf>,
    #[serde(default)]
    pub whisper_model: Option<String>,
    #[serde(default)]
    pub home_override: Option<PathBuf>,
}

/// Per-source outcome of the 6-tier `UploadHealer` push ladder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushedSourceReceipt {
    pub local_source_id: String,
    pub remote_source_id: String,
    pub title: String,
    pub healer_tier: u8,
    pub strategy: String,
}

/// Report returned by [`push_local_notebook_to_remote`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PushSyncReport {
    pub local_notebook_id: String,
    pub remote_notebook_id: String,
    pub uploaded_sources: Vec<PushedSourceReceipt>,
    pub skipped_already_synced: Vec<String>,
    pub warnings: Vec<String>,
    pub sync_watermark: String,
}

/// Request to pull a remote Google NotebookLM notebook into local Atelier SQLite FTS5.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PullSyncRequest {
    pub remote_notebook_id: String,
    #[serde(default)]
    pub local_notebook_id: Option<String>,
    #[serde(default = "default_true")]
    pub include_fulltext: bool,
    #[serde(default)]
    pub include_artifacts: bool,
    #[serde(default)]
    pub home_override: Option<PathBuf>,
}

fn default_true() -> bool {
    true
}

/// Report returned by [`pull_remote_notebook_to_local`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PullSyncReport {
    pub remote_notebook_id: String,
    pub local_notebook_id: String,
    pub remote_title: String,
    pub ingested_count: usize,
    pub deduplicated_count: usize,
    pub suppressed_tombstoned_ids: Vec<String>,
    pub imported_artifact_ids: Vec<String>,
    pub reconcile_report: RemoteReconcileReport,
    pub sync_watermark: String,
}

/// Push local Atelier sources (plus optional packaged code repo and/or Whisper transcript)
/// to a remote Google NotebookLM notebook using a 6-tier `UploadHealer` fallback ladder:
/// - Tier 0: Direct resumable byte upload for natively supported 43-extension payloads.
/// - Tier 1: Sanitized Markdown filename + normalized UTF-8/LF resumable upload.
/// - Tier 2: Extracted Markdown body via `add_text_source`.
/// - Tier 3: Semantic chunked text upload (`<= 120 KiB` chunks).
/// - Tier 4: Copied-text 40 KiB fallback slices.
/// - Tier 5: Metadata receipt source fallback (guarantees non-empty push on binary-only sources).
pub async fn push_local_notebook_to_remote(
    engine: &NotebookEngine,
    remote: &RemoteNotebookClient,
    req: PushSyncRequest,
) -> Result<PushSyncReport, NotebookError> {
    let local_nb = engine.get_notebook(&req.local_notebook_id)?;
    let mut warnings = Vec::new();

    // Optional pre-push local enrichment: package a code repo into Atelier first
    if let Some(repo_dir) = req.package_repo_dir.as_deref() {
        let (_, packaged) = engine.ingest_code_repository(
            &local_nb.notebook_id,
            repo_dir,
            None,
            &RepoPackageConfig::default(),
        )?;
        warnings.push(format!(
            "packaged code repository '{}' ({} file(s)) before cloud push",
            packaged.root_name,
            packaged.included_files.len()
        ));
    }

    // Optional pre-push local enrichment: offline Whisper media transcription
    if let Some(media_path) = req.whisper_media_path.as_deref() {
        let transcribe_req = WhisperTranscribeRequest {
            notebook_id: local_nb.notebook_id.clone(),
            media_path: media_path.to_path_buf(),
            title: None,
            remote_id: None,
            language: "auto".to_string(),
            model_size: req
                .whisper_model
                .clone()
                .unwrap_or_else(|| "base".to_string()),
            workspace_root: None,
            output_dir: None,
        };
        let outcome = engine.transcribe_and_ingest_media(transcribe_req).await?;
        let runner = outcome
            .provenance
            .get("runner")
            .and_then(|v| v.as_str())
            .unwrap_or("whisper");
        warnings.push(format!(
            "transcribed media via '{}' into source '{}' before cloud push",
            runner, outcome.ingest.source.source_id
        ));
    }

    // Resolve or create remote notebook
    let remote_notebook_id = match req.remote_notebook_id {
        Some(rid) if !rid.trim().is_empty() => rid,
        _ => {
            let title = req
                .remote_title
                .as_deref()
                .filter(|t| !t.trim().is_empty())
                .unwrap_or(&local_nb.title);
            remote.create_notebook(title).await?.id
        }
    };

    // Inspect existing remote sources so already-synced sources are skipped idempotently
    let existing_remote_ids: BTreeSet<String> = remote
        .list_remote_sources(&remote_notebook_id)
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|s| s.id)
        .collect();

    let local_sources = engine.list_sources(&local_nb.notebook_id, &SourceFilter::default())?;
    let mut uploaded_sources = Vec::new();
    let mut skipped_already_synced = Vec::new();

    for src in local_sources {
        if let Some(existing_rid) = src.remote_id.as_deref() {
            if existing_remote_ids.contains(existing_rid) {
                skipped_already_synced.push(src.source_id);
                continue;
            }
        }

        let (_, body_text, _) = engine.get_source_content(&local_nb.notebook_id, &src.source_id)?;
        let normalized_text = normalize_utf8_and_lf(body_text.as_bytes());
        let receipt = push_single_source_with_6tier_healer(
            remote,
            &remote_notebook_id,
            &src.source_id,
            &src.title,
            &src.safe_filename,
            &normalized_text,
            &mut warnings,
        )
        .await?;
        uploaded_sources.push(receipt);
    }

    let watermark = Utc::now().to_rfc3339();
    let registry = CuratedRegistry::open(req.home_override.as_deref());
    let _ = registry.upsert_sync_binding(
        &remote_notebook_id,
        &local_nb.notebook_id,
        &local_nb.title,
        remote.auth().profile(),
        &watermark,
    );

    Ok(PushSyncReport {
        local_notebook_id: local_nb.notebook_id,
        remote_notebook_id,
        uploaded_sources,
        skipped_already_synced,
        warnings,
        sync_watermark: watermark,
    })
}

/// 6-tier `UploadHealer`-aligned remote push ladder (Tier 0 -> Tier 5).
async fn push_single_source_with_6tier_healer(
    remote: &RemoteNotebookClient,
    remote_notebook_id: &str,
    local_source_id: &str,
    title: &str,
    safe_filename: &str,
    normalized_text: &str,
    warnings: &mut Vec<String>,
) -> Result<PushedSourceReceipt, NotebookError> {
    let ext = Path::new(safe_filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{}", e.to_ascii_lowercase()))
        .unwrap_or_default();

    // Tier 0: Direct supported file upload via 3-step resumable upload
    if !normalized_text.is_empty() && is_supported_upload_extension(&ext) {
        if let Ok(added) = remote
            .upload_bytes(
                remote_notebook_id,
                safe_filename,
                normalized_text.as_bytes().to_vec(),
            )
            .await
        {
            return Ok(PushedSourceReceipt {
                local_source_id: local_source_id.to_string(),
                remote_source_id: added.id,
                title: added.title,
                healer_tier: 0,
                strategy: "tier0_direct_resumable_upload".to_string(),
            });
        }
        warnings.push(format!(
            "source '{local_source_id}' Tier 0 direct upload failed; escalating to Tier 1"
        ));
    }

    // Tier 1: Sanitized Markdown filename + normalized UTF-8/LF resumable upload
    if !normalized_text.is_empty() {
        let stem = Path::new(safe_filename)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("source");
        let md_name = format!("{stem}.md");
        if let Ok(added) = remote
            .upload_bytes(
                remote_notebook_id,
                &md_name,
                normalized_text.as_bytes().to_vec(),
            )
            .await
        {
            return Ok(PushedSourceReceipt {
                local_source_id: local_source_id.to_string(),
                remote_source_id: added.id,
                title: added.title,
                healer_tier: 1,
                strategy: "tier1_sanitized_markdown_upload".to_string(),
            });
        }
        warnings.push(format!(
            "source '{local_source_id}' Tier 1 markdown upload failed; escalating to Tier 2 text RPC"
        ));
    }

    // Tier 2: Extracted Markdown body via `add_text_source`
    if !normalized_text.is_empty() {
        if let Ok(added) = remote
            .add_text_source(remote_notebook_id, title, normalized_text)
            .await
        {
            return Ok(PushedSourceReceipt {
                local_source_id: local_source_id.to_string(),
                remote_source_id: added.id,
                title: added.title,
                healer_tier: 2,
                strategy: "tier2_extracted_text_rpc".to_string(),
            });
        }
        warnings.push(format!(
            "source '{local_source_id}' Tier 2 text RPC failed; escalating to Tier 3 semantic chunks"
        ));
    }

    // Tier 3: Semantic chunked text upload (<= 120 KiB)
    if !normalized_text.is_empty() {
        let chunks = chunk_text_semantically(normalized_text, MAX_CHUNK_BYTES);
        let mut first_id: Option<String> = None;
        let mut all_ok = !chunks.is_empty();
        for (idx, (heading, body)) in chunks.iter().enumerate() {
            let part_title = format!("{title} [Part {} - {heading}]", idx + 1);
            match remote
                .add_text_source(remote_notebook_id, &part_title, body)
                .await
            {
                Ok(added) => {
                    if first_id.is_none() {
                        first_id = Some(added.id);
                    }
                }
                Err(_) => {
                    all_ok = false;
                    break;
                }
            }
        }
        if all_ok {
            if let Some(rid) = first_id {
                return Ok(PushedSourceReceipt {
                    local_source_id: local_source_id.to_string(),
                    remote_source_id: rid,
                    title: title.to_string(),
                    healer_tier: 3,
                    strategy: "tier3_semantic_chunks".to_string(),
                });
            }
        }
        warnings.push(format!(
            "source '{local_source_id}' Tier 3 semantic chunks failed; escalating to Tier 4 40KiB slices"
        ));
    }

    // Tier 4: Copied-text 40 KiB slices
    if !normalized_text.is_empty() {
        let slices = chunk_copied_text_fallback(normalized_text);
        if let Some((_, first_slice)) = slices.first() {
            if let Ok(added) = remote
                .add_text_source(
                    remote_notebook_id,
                    &format!("{title} [Fallback Slice 1]"),
                    first_slice,
                )
                .await
            {
                return Ok(PushedSourceReceipt {
                    local_source_id: local_source_id.to_string(),
                    remote_source_id: added.id,
                    title: added.title,
                    healer_tier: 4,
                    strategy: "tier4_copied_text_40kib".to_string(),
                });
            }
        }
    }

    // Tier 5: Grounded metadata receipt fallback
    let receipt_body = format!(
        "# Source Metadata Receipt\n- Local Source ID: {local_source_id}\n- Title: {title}\n- Filename: {safe_filename}\n- Note: Original payload could not be uploaded directly; preserved metadata anchor."
    );
    let added = remote
        .add_text_source(remote_notebook_id, title, &receipt_body)
        .await?;
    Ok(PushedSourceReceipt {
        local_source_id: local_source_id.to_string(),
        remote_source_id: added.id,
        title: added.title,
        healer_tier: 5,
        strategy: "tier5_metadata_receipt".to_string(),
    })
}

/// Pull a remote NotebookLM notebook into local Atelier SQLite FTS5 using tombstone-safe
/// [`NotebookEngine::reconcile_remote_sources`] so locally deleted sources are NEVER resurrected!
pub async fn pull_remote_notebook_to_local(
    engine: &NotebookEngine,
    remote: &RemoteNotebookClient,
    req: PullSyncRequest,
) -> Result<PullSyncReport, NotebookError> {
    let remote_nb = remote.get_notebook(&req.remote_notebook_id).await?;

    // Resolve or create local Atelier notebook
    let local_nb = match req.local_notebook_id.as_deref().filter(|s| !s.trim().is_empty()) {
        Some(local_id) => engine.get_notebook(local_id)?,
        None => engine.create_notebook(CreateNotebookRequest {
            title: remote_nb.title.clone(),
            description: format!("Synced from remote NotebookLM ({})", remote_nb.id),
            max_sources: 300,
            allow_overflow_notebook: false,
            model_id: "gemini-3.5-flash-lite".to_string(),
            effort_level: "medium".to_string(),
        })?,
    };

    // Fetch fulltext payloads upfront (when enabled) so content SHA-256 is accurate for reconciliation
    let mut fetched_bodies: Vec<(String, String, String, Option<String>)> = Vec::new();
    let mut remote_sync_items = Vec::with_capacity(remote_nb.sources.len());

    for src in &remote_nb.sources {
        let body = if req.include_fulltext {
            match remote.get_source_fulltext(&src.id).await {
                Ok(ft) if !ft.content.trim().is_empty() => ft.content,
                _ => format!(
                    "# {}\nRemote NotebookLM source `{}` ({}).",
                    src.title,
                    src.id,
                    src.source_type_name.as_deref().unwrap_or("unknown")
                ),
            }
        } else {
            format!(
                "# {}\nRemote NotebookLM source `{}` ({}).",
                src.title,
                src.id,
                src.source_type_name.as_deref().unwrap_or("unknown")
            )
        };

        let digest = sha256_hex(body.as_bytes());
        remote_sync_items.push(RemoteSyncItem {
            remote_id: src.id.clone(),
            title: Some(src.title.clone()),
            content_sha256: Some(digest),
        });
        fetched_bodies.push((src.id.clone(), src.title.clone(), body, src.url.clone()));
    }

    // HARD INVARIANT: tombstone-safe reconciliation BEFORE ingesting so deleted sources never resurrect!
    let reconcile_report = engine.reconcile_remote_sources(
        &local_nb.notebook_id,
        &remote_sync_items,
        true,
    )?;

    let suppressed: BTreeSet<String> = reconcile_report
        .suppressed_tombstoned_ids
        .iter()
        .cloned()
        .collect();
    let already_local_remote_ids: BTreeSet<String> = reconcile_report
        .active_sources
        .iter()
        .filter_map(|s| s.remote_id.clone())
        .collect();

    let mut ingested_count = 0usize;
    let mut deduplicated_count = 0usize;

    for (rid, title, body, url) in fetched_bodies {
        if suppressed.contains(&rid) || already_local_remote_ids.contains(&rid) {
            continue;
        }
        let safe_stem: String = title
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .take(48)
            .collect();
        let filename = if safe_stem.trim_matches('_').is_empty() {
            format!("remote_{rid}.md")
        } else {
            format!("{}.md", safe_stem.trim_matches('_'))
        };
        let outcome = engine.ingest_source(IngestSourceRequest {
            notebook_id: local_nb.notebook_id.clone(),
            title: Some(title),
            filename,
            mime_type: Some("text/markdown".to_string()),
            remote_id: Some(rid.clone()),
            bytes: body.into_bytes(),
            copied_text_fallback: None,
            max_chunk_bytes: None,
            metadata: json!({
                "remote_notebook_id": remote_nb.id,
                "remote_source_id": rid,
                "remote_url": url,
                "_provenance": TrustProvenance::remote_notebooklm("sync:pull_remote_notebook_to_local"),
            }),
        })?;
        if outcome.deduplicated {
            deduplicated_count += 1;
        } else {
            ingested_count += 1;
        }
    }

    // Optional: mirror completed textual Studio artifacts (reports/interactive reports) into Atelier
    let mut imported_artifact_ids = Vec::new();
    if req.include_artifacts {
        if let Ok(artifacts) = remote.poll_studio_status(&remote_nb.id).await {
            for art in artifacts {
                if art.status != "completed" {
                    continue;
                }
                if let Some(md) = art.report_content.filter(|s| !s.trim().is_empty()) {
                    let art_rid = format!("studio_artifact:{}", art.artifact_id);
                    if suppressed.contains(&art_rid) || already_local_remote_ids.contains(&art_rid) {
                        continue;
                    }
                    let title = if art.title.trim().is_empty() {
                        format!("Remote {} ({})", art.artifact_type, art.artifact_id)
                    } else {
                        art.title.clone()
                    };
                    if engine
                        .ingest_source(IngestSourceRequest {
                            notebook_id: local_nb.notebook_id.clone(),
                            title: Some(title),
                            filename: format!("studio_{}.md", art.artifact_id),
                            mime_type: Some("text/markdown".to_string()),
                            remote_id: Some(art_rid),
                            bytes: md.into_bytes(),
                            copied_text_fallback: None,
                            max_chunk_bytes: None,
                            metadata: json!({
                                "remote_notebook_id": remote_nb.id,
                                "remote_artifact_id": art.artifact_id,
                                "remote_artifact_type": art.artifact_type,
                                "_provenance": TrustProvenance::remote_notebooklm("sync:studio_artifact"),
                            }),
                        })
                        .is_ok()
                    {
                        imported_artifact_ids.push(art.artifact_id);
                    }
                }
            }
        }
    }

    let watermark = Utc::now().to_rfc3339();
    let registry = CuratedRegistry::open(req.home_override.as_deref());
    let _ = registry.upsert_sync_binding(
        &remote_nb.id,
        &local_nb.notebook_id,
        &remote_nb.title,
        remote.auth().profile(),
        &watermark,
    );

    Ok(PullSyncReport {
        remote_notebook_id: remote_nb.id,
        local_notebook_id: local_nb.notebook_id,
        remote_title: remote_nb.title,
        ingested_count,
        deduplicated_count,
        suppressed_tombstoned_ids: reconcile_report.suppressed_tombstoned_ids.clone(),
        imported_artifact_ids,
        reconcile_report,
        sync_watermark: watermark,
    })
}
