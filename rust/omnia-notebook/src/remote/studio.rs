//! All 11 Studio artifact create/status/delete/rename operations, `KmcKPe` slide revise,
//! `Rytqqe`/`rc3d8d` Interactive Lesson Reports, `Krh3pd` Google Docs/Sheets exports,
//! Notes (`CYK0Xb`/`cFji9`/`cYAfTb`/`AH0mwd`), Mind Maps (`yyryJe`), Labels & Collections
//! (`agX4Bc`/`le8sX`/`GyzE7e` — zero hidden temp-collection mutation on read unless
//! `allow_temp_probe == true`), Sharing (`QDyure`/`JFMDGd`), Usage Quota (`EylDcb` + `ozz5Z`),
//! and Native Source Search (`ASU5Oe`).

use std::collections::{BTreeMap, BTreeSet};

use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::error::NotebookError;
use crate::remote::client::{ConfirmAction, ConfirmGate, RemoteNotebookClient};
use crate::remote::constants::{
    client_context_json, AUDIO_FORMATS, AUDIO_LENGTHS, DEFAULT_INTERACTIVE_REPORT_TEMPLATE,
    ENTITLEMENT_PRODUCT_ID, EXPORT_TYPES, FLASHCARD_COUNT_DEFAULT, FLASHCARD_DIFFICULTIES,
    INFOGRAPHIC_DETAILS, INFOGRAPHIC_ORIENTATIONS, INFOGRAPHIC_STYLES,
    INTERACTIVE_REPORT_ELEMENT_TYPES, INTERACTIVE_REPORT_GET_TYPES, INTERACTIVE_REPORT_TEMPLATES,
    REPORT_FORMAT_BLOG_POST, REPORT_FORMAT_BRIEFING_DOC, REPORT_FORMAT_CUSTOM,
    REPORT_FORMAT_STUDY_GUIDE, RPC_CREATE_NOTE, RPC_CREATE_STUDIO, RPC_DELETE_NOTE,
    RPC_DELETE_STUDIO, RPC_EXPORT_ARTIFACT, RPC_GENERATE_MIND_MAP, RPC_GET_ARTIFACT,
    RPC_GET_ENTITLEMENT, RPC_GET_NOTES, RPC_GET_SHARE_STATUS, RPC_GET_USAGE, RPC_LABEL_DELETE,
    RPC_LABEL_MANAGE, RPC_LABEL_MUTATE, RPC_POLL_STUDIO, RPC_RENAME_ARTIFACT,
    RPC_REVISE_SLIDE_DECK, RPC_SEARCH_RELEVANT_CHUNKS, RPC_SHARE_NOTEBOOK, RPC_START_ARTIFACT,
    RPC_UPDATE_NOTE, SHARE_ACCESS_PUBLIC, SHARE_ACCESS_RESTRICTED, SHARE_ROLES, SHARE_ROLE_OWNER,
    SLIDE_DECK_FORMATS, SLIDE_DECK_LENGTHS, STUDIO_TYPE_AUDIO, STUDIO_TYPE_DATA_TABLE,
    STUDIO_TYPE_DATA_TABLE_XLSX, STUDIO_TYPE_FLASHCARDS, STUDIO_TYPE_INFOGRAPHIC,
    STUDIO_TYPE_INTERACTIVE_REPORT, STUDIO_TYPE_REPORT, STUDIO_TYPE_SLIDE_DECK, STUDIO_TYPE_VIDEO,
    USAGE_WINDOW_ROLLING, USAGE_WINDOW_WEEKLY, VIDEO_FORMATS, VIDEO_FORMAT_CINEMATIC,
    VIDEO_FORMAT_SHORT, VIDEO_STYLES,
};
use crate::remote::wire::{
    normalize_studio_status, studio_artifact_id, studio_download_url, studio_slide_deck_urls,
    studio_type_name, TrustProvenance,
};

// =============================================================================
// Studio, Interactive Report, Notes, Labels, Sharing, Usage & Search DTOs
// =============================================================================

/// Embedded element placeholder inside an Interactive Report (type 11).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InteractiveReportElementRef {
    pub element_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flag: Option<i64>,
    pub block_index: usize,
}

/// Normalized Studio artifact record parsed from `gArtLc` or `v9rmvd`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteStudioArtifact {
    pub artifact_id: String,
    pub title: String,
    pub artifact_type: String,
    pub status: String,
    pub source_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub download_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub slide_deck_pptx_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_content: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub download_filename: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mime_type: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub report_elements: Vec<InteractiveReportElementRef>,
}

/// Remote Note stored in NotebookLM (`CYK0Xb` / `cFji9` / `cYAfTb`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteNote {
    pub id: String,
    pub title: String,
    pub content: String,
}

/// Remote Mind Map stored in NotebookLM (`yyryJe` + `CYK0Xb`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteMindMap {
    pub mind_map_id: String,
    pub title: String,
    pub mind_map_json: String,
}

/// Source Label (`agX4Bc` / `le8sX` / `GyzE7e`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteLabel {
    pub id: String,
    pub name: String,
    pub emoji: String,
    pub source_ids: Vec<String>,
}

/// Notebook Collection (`agX4Bc` / `le8sX` / `GyzE7e`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteCollection {
    pub id: String,
    pub name: String,
    pub emoji: String,
    pub notebook_ids: Vec<String>,
}

/// Notebook Collaborator entry (`JFMDGd` / `QDyure`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteCollaborator {
    pub email: String,
    pub role: String,
    pub is_pending: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
}

/// Notebook share status (`JFMDGd`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteShareStatus {
    pub is_public: bool,
    pub access_level: String,
    pub collaborators: Vec<RemoteCollaborator>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub public_link: Option<String>,
}

/// Export receipt (`Krh3pd`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteExportReceipt {
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub message: String,
}

/// Single compute-usage window returned by `EylDcb`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageQuotaWindow {
    pub window_code: i32,
    pub window_name: String,
    pub percent_used: Option<f64>,
    pub percent_remaining: Option<f64>,
    pub resets_at_epoch: Option<i64>,
}

/// Consolidated `EylDcb` + `ozz5Z` quota & subscription tier snapshot.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UsageQuotaSnapshot {
    pub windows: Vec<UsageQuotaWindow>,
    pub five_hour_remaining: Option<f64>,
    pub five_hour_reset_at: Option<i64>,
    pub weekly_remaining: Option<f64>,
    pub weekly_reset_at: Option<i64>,
    pub tier: Option<String>,
}

/// Native passage search hit returned by `ASU5Oe`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativePassageHit {
    pub source_id: String,
    pub source_title: String,
    pub passage_ordinal_within_source: usize,
    pub excerpt: String,
    pub excerpt_truncated: bool,
}

/// Native passage retrieval result (`ASU5Oe`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativeSourceSearchResult {
    pub notebook_id: String,
    pub read_only: bool,
    pub source_filter_applied: bool,
    pub returned_passages: usize,
    pub available_passages: usize,
    pub returned_sources: usize,
    pub selection_policy: String,
    pub truncated: bool,
    pub results: Vec<NativePassageHit>,
    #[serde(rename = "_provenance")]
    pub provenance: TrustProvenance,
}

// =============================================================================
// Pure Interactive Report & Mind-Map Decoders
// =============================================================================

/// Returns `true` when note content holds Mind Map JSON (`{"children": ...}` or `{"nodes": ...}`).
#[must_use]
pub fn is_mind_map_json(content: &str) -> bool {
    let Ok(val) = serde_json::from_str::<Value>(content) else {
        return false;
    };
    val.as_object()
        .is_some_and(|obj| obj.contains_key("children") || obj.contains_key("nodes"))
}

fn interactive_report_blocks(row: &[Value]) -> Option<&[Value]> {
    let blocks = row
        .get(34)?
        .as_array()?
        .first()?
        .as_array()?
        .first()?
        .as_array()?
        .first()?
        .as_array()?;
    (!blocks.is_empty()).then_some(blocks.as_slice())
}

fn is_embed_block(block: &Value) -> bool {
    let Some(arr) = block.as_array() else {
        return false;
    };
    arr.len() >= 13
        && arr[..12].iter().all(Value::is_null)
        && arr[12]
            .as_array()
            .and_then(|e| e.first())
            .and_then(Value::as_str)
            .is_some()
}

/// Extract embedded element references from a type-11 Interactive Report row.
#[must_use]
pub fn extract_interactive_report_elements(row: &[Value]) -> Vec<InteractiveReportElementRef> {
    let Some(blocks) = interactive_report_blocks(row) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for (idx, block) in blocks.iter().enumerate() {
        if is_embed_block(block) {
            if let Some(embed) = block.as_array().and_then(|a| a.get(12)).and_then(Value::as_array) {
                if let Some(eid) = embed.first().and_then(Value::as_str) {
                    out.push(InteractiveReportElementRef {
                        element_id: eid.to_string(),
                        flag: embed.get(1).and_then(Value::as_i64),
                        block_index: idx,
                    });
                }
            }
        }
    }
    out
}

/// Render a type-11 Interactive Report structured document (slot 34) into clean Markdown.
#[must_use]
pub fn render_interactive_report_markdown(row: &[Value]) -> Option<String> {
    let blocks = interactive_report_blocks(row)?;
    let mut lines = Vec::new();
    for block in blocks {
        let Some(arr) = block.as_array() else {
            continue;
        };
        if arr.is_empty() {
            continue;
        }
        if is_embed_block(block) {
            if let Some(eid) = arr[12]
                .as_array()
                .and_then(|e| e.first())
                .and_then(Value::as_str)
            {
                lines.push(String::new());
                lines.push(format!("[Embedded element: {eid}]"));
                lines.push(String::new());
            }
            continue;
        }
        // Heading block: `[null, null, ...]`
        if arr[0].is_null() && arr.get(1).is_none_or(Value::is_null) {
            if let Some(title) = arr.get(2).and_then(find_first_string) {
                lines.push(String::new());
                lines.push(format!("## {title}"));
                lines.push(String::new());
            }
            continue;
        }
        if arr[0].is_i64() {
            let text = render_report_block_text(arr);
            if text.is_empty() {
                continue;
            }
            let is_bullet = arr
                .get(2)
                .and_then(Value::as_array)
                .and_then(|b2| b2.get(3))
                .and_then(Value::as_array)
                .and_then(|c| c.get(3))
                .and_then(Value::as_object)
                .is_some_and(|obj| obj.contains_key("101"));
            if is_bullet {
                lines.push(format!("- {text}"));
            } else {
                lines.push(text);
                lines.push(String::new());
            }
        }
    }
    let rendered = lines.join("\n").trim().to_string();
    if rendered.is_empty() {
        Some(String::new())
    } else {
        Some(format!("{rendered}\n"))
    }
}

fn find_first_string(node: &Value) -> Option<&str> {
    match node {
        Value::String(s) if !s.trim().is_empty() => Some(s.as_str()),
        Value::Array(arr) => arr.iter().find_map(find_first_string),
        _ => None,
    }
}

fn render_report_block_text(block: &[Value]) -> String {
    let Some(groups) = block.get(2).and_then(Value::as_array) else {
        return String::new();
    };
    let mut out = String::new();
    for group in groups {
        let spans: Vec<&Value> = match group.as_array() {
            Some(a) => a.iter().collect(),
            None => vec![group],
        };
        for span in spans {
            let Some(parts) = span
                .as_array()
                .and_then(|s| s.get(2))
                .and_then(Value::as_array)
            else {
                continue;
            };
            let Some(txt) = parts.first().and_then(Value::as_str) else {
                continue;
            };
            let is_bold = parts
                .get(1)
                .and_then(Value::as_array)
                .is_some_and(|a| a.len() == 1 && a[0] == Value::Bool(true));
            if is_bold {
                out.push_str("**");
                out.push_str(txt);
                out.push_str("**");
            } else {
                out.push_str(txt);
            }
        }
    }
    out
}

/// Build the `(sparse_update, field_mask)` pair for generating a suggested Interactive Report
/// element via `rc3d8d` + `Rytqqe`.
#[must_use]
pub fn build_artifact_generation_payloads(
    artifact: &[Value],
    source_ids: &[String],
    steering_prompt: &str,
    language: &str,
    settings: &BTreeMap<String, i32>,
) -> (Value, Value) {
    let sources_nested: Vec<Value> = source_ids.iter().map(|s| json!([[s]])).collect();
    let artifact_id = artifact.first().and_then(Value::as_str).unwrap_or("");
    let type_code = artifact
        .get(2)
        .and_then(Value::as_i64)
        .and_then(|n| i32::try_from(n).ok());
    let subtype = artifact
        .get(9)
        .and_then(Value::as_array)
        .and_then(|o| o.get(1))
        .and_then(Value::as_array)
        .and_then(|i| i.first())
        .and_then(Value::as_i64);
    let prompt_val = if steering_prompt.trim().is_empty() {
        Value::Null
    } else {
        Value::String(steering_prompt.to_string())
    };

    match type_code {
        Some(STUDIO_TYPE_AUDIO) => {
            let fmt = settings.get("audio_format").copied().unwrap_or(2);
            let update = json!([
                artifact_id, null, null, sources_nested, null, null,
                [null, [prompt_val, 2, null, null, language, null, fmt]]
            ]);
            let mask = json!([[
                "audio_overview.generation_options.episode_focus",
                "audio_overview.generation_options.episode_length",
                "audio_overview.generation_options.language_code",
                "audio_overview.generation_options.show_format",
                "sources"
            ]]);
            (update, mask)
        }
        Some(STUDIO_TYPE_VIDEO) => {
            let vfmt = settings.get("video_format").copied().unwrap_or(3);
            if vfmt == VIDEO_FORMAT_SHORT {
                let update = json!([
                    artifact_id, null, null, sources_nested, null, null, null, null,
                    [null, null, [null, language, prompt_val, null, vfmt]]
                ]);
                let mask = json!([[
                    "explainer_video.generation_options.language_code",
                    "explainer_video.generation_options.video_focus",
                    "explainer_video.generation_options.template_format",
                    "sources"
                ]]);
                (update, mask)
            } else {
                let update = json!([
                    artifact_id, null, null, sources_nested, null, null, null, null,
                    [null, null, [null, language, prompt_val, null, vfmt, 1]]
                ]);
                let mask = json!([[
                    "explainer_video.generation_options.language_code",
                    "explainer_video.generation_options.video_focus",
                    "explainer_video.generation_options.template_format",
                    "explainer_video.generation_options.video_overview_style",
                    "sources"
                ]]);
                (update, mask)
            }
        }
        Some(STUDIO_TYPE_INFOGRAPHIC) => {
            let ori = settings.get("orientation").copied().unwrap_or(1);
            let det = settings.get("detail_level").copied().unwrap_or(2);
            let sty = settings.get("infographic_style").copied().unwrap_or(1);
            let mut update = vec![
                json!(artifact_id),
                Value::Null,
                Value::Null,
                json!(sources_nested),
            ];
            update.resize(14, Value::Null);
            update.push(json!([[prompt_val, language, null, ori, det, sty]]));
            let mask = json!([[
                "infographic.generation_options.user_steering_prompt",
                "infographic.generation_options.language_code",
                "infographic.generation_options.aspect_ratio",
                "infographic.generation_options.information_density",
                "infographic.generation_options.style",
                "sources"
            ]]);
            (Value::Array(update), mask)
        }
        Some(STUDIO_TYPE_SLIDE_DECK) => {
            let fmt = settings.get("slide_format").copied().unwrap_or(1);
            let len = settings.get("slide_length").copied().unwrap_or(3);
            let mut update = vec![
                json!(artifact_id),
                Value::Null,
                Value::Null,
                json!(sources_nested),
            ];
            update.resize(16, Value::Null);
            update.push(json!([[prompt_val, language, fmt, len]]));
            let mask = json!([[
                "slides.generation_options.user_steering_prompt",
                "slides.generation_options.language_code",
                "slides.generation_options.deck_type",
                "slides.generation_options.length",
                "sources"
            ]]);
            (Value::Array(update), mask)
        }
        _ if subtype == Some(2) => {
            let amt = settings.get("amount").copied().unwrap_or(2);
            let diff = settings.get("difficulty").copied().unwrap_or(2);
            let update = json!([
                artifact_id, null, null, sources_nested, null, null, null, null, null,
                [null, [2, null, prompt_val, language, null, null, null, [amt, diff]]]
            ]);
            let mask = json!([[
                "app.generation_options.free_text_steering_prompt",
                "app.generation_options.language_code",
                "app.generation_options.quiz_generation_options.question_quantity",
                "app.generation_options.quiz_generation_options.quiz_difficulty",
                "sources"
            ]]);
            (update, mask)
        }
        _ if subtype == Some(1) => {
            let amt = settings.get("amount").copied().unwrap_or(1);
            let diff = settings.get("difficulty").copied().unwrap_or(2);
            let update = json!([
                artifact_id, null, null, sources_nested, null, null, null, null, null,
                [null, [1, null, prompt_val, language, null, null, [amt, diff]]]
            ]);
            let mask = json!([[
                "app.generation_options.free_text_steering_prompt",
                "app.generation_options.language_code",
                "app.generation_options.flashcards_generation_options.card_quantity",
                "app.generation_options.flashcards_generation_options.flashcards_difficulty",
                "sources"
            ]]);
            (update, mask)
        }
        _ => {
            let st = subtype.unwrap_or(4);
            let update = json!([
                artifact_id, null, null, sources_nested, null, null, null, null, null,
                [null, [st, null, prompt_val, language]]
            ]);
            let mask = json!([[
                "app.generation_options.free_text_steering_prompt",
                "app.generation_options.language_code",
                "sources"
            ]]);
            (update, mask)
        }
    }
}

/// Parse a raw `gArtLc` / `v9rmvd` artifact row into a [`RemoteStudioArtifact`].
#[must_use]
pub fn parse_studio_artifact_row(row: &[Value]) -> Option<RemoteStudioArtifact> {
    if row.len() < 5 {
        return None;
    }
    let artifact_id = row.first()?.as_str()?.to_string();
    let title = row
        .get(1)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let artifact_type = studio_type_name(row).to_string();
    let status = normalize_studio_status(row).to_string();
    let source_ids = extract_artifact_source_ids(row);
    let download_url = studio_download_url(row);
    let (_, slide_deck_pptx_url) = if row.get(2).and_then(Value::as_i64)
        == Some(i64::from(STUDIO_TYPE_SLIDE_DECK))
    {
        studio_slide_deck_urls(row)
    } else {
        (None, None)
    };

    let type_code = row
        .get(2)
        .and_then(Value::as_i64)
        .and_then(|n| i32::try_from(n).ok());

    let report_content = if type_code == Some(STUDIO_TYPE_INTERACTIVE_REPORT) {
        render_interactive_report_markdown(row)
    } else if type_code == Some(STUDIO_TYPE_REPORT) {
        row.get(7).and_then(|v| {
            v.as_str().map(str::to_string).or_else(|| {
                v.as_array().and_then(|a| {
                    a.get(1)
                        .and_then(Value::as_array)
                        .and_then(|c| c.first())
                        .and_then(Value::as_str)
                        .or_else(|| a.first().and_then(Value::as_str))
                        .map(str::to_string)
                })
            })
        })
    } else {
        None
    };

    let report_elements = if type_code == Some(STUDIO_TYPE_INTERACTIVE_REPORT) {
        extract_interactive_report_elements(row)
    } else {
        Vec::new()
    };

    let (download_filename, mime_type) = if type_code == Some(STUDIO_TYPE_DATA_TABLE_XLSX) {
        let meta = row.get(24).and_then(Value::as_array);
        (
            meta.and_then(|m| m.first()).and_then(Value::as_str).map(str::to_string),
            meta.and_then(|m| m.get(1)).and_then(Value::as_str).map(str::to_string),
        )
    } else {
        (None, None)
    };

    Some(RemoteStudioArtifact {
        artifact_id,
        title,
        artifact_type,
        status,
        source_ids,
        download_url,
        slide_deck_pptx_url,
        report_content,
        download_filename,
        mime_type,
        report_elements,
    })
}

fn extract_artifact_source_ids(row: &[Value]) -> Vec<String> {
    let mut ids = Vec::new();
    if let Some(raw) = row.get(3).and_then(Value::as_array) {
        for entry in raw {
            let mut cur = entry;
            while let Some(arr) = cur.as_array() {
                if let Some(first) = arr.first() {
                    cur = first;
                } else {
                    break;
                }
            }
            if let Some(s) = cur.as_str() {
                ids.push(s.to_string());
            }
        }
    }
    ids
}

// =============================================================================
// `RemoteNotebookClient` Studio, Notes, Labels, Sharing, Quota & Search Methods
// =============================================================================

impl RemoteNotebookClient {
    async fn resolve_studio_sources(
        &self,
        notebook_id: &str,
        source_ids: Option<Vec<String>>,
    ) -> Result<Vec<String>, NotebookError> {
        let ids = match source_ids {
            Some(list) => list,
            None => self
                .list_remote_sources(notebook_id)
                .await?
                .into_iter()
                .map(|s| s.id)
                .collect(),
        };
        if ids.is_empty() {
            return Err(NotebookError::InvalidInput(format!(
                "no sources found in notebook '{notebook_id}'; add sources before creating Studio content"
            )));
        }
        Ok(ids)
    }

    /// Poll all non-suggested Studio artifacts in a notebook (`gArtLc`).
    pub async fn poll_studio_status(
        &self,
        notebook_id: &str,
    ) -> Result<Vec<RemoteStudioArtifact>, NotebookError> {
        let raw_rows = self.list_studio_raw(notebook_id).await?;
        Ok(raw_rows
            .iter()
            .filter_map(|v| v.as_array().and_then(|r| parse_studio_artifact_row(r)))
            .collect())
    }

    /// Fetch raw `gArtLc` studio artifact rows.
    pub async fn list_studio_raw(&self, notebook_id: &str) -> Result<Vec<Value>, NotebookError> {
        let params = json!([[2], notebook_id, "NOT artifact.status = \"ARTIFACT_STATUS_SUGGESTED\""]);
        let res = self
            .call_rpc(
                "RPC_POLL_STUDIO",
                RPC_POLL_STUDIO,
                &params,
                &format!("/notebook/{notebook_id}"),
                None,
                true,
            )
            .await?;
        let Some(outer) = res.and_then(|v| v.as_array().cloned()) else {
            return Ok(Vec::new());
        };
        if let Some(inner) = outer.first().and_then(Value::as_array) {
            if inner.first().is_some_and(Value::is_array) {
                return Ok(inner.clone());
            }
        }
        Ok(outer)
    }

    /// Fetch a single Studio artifact by ID (`v9rmvd`).
    pub async fn get_artifact_raw(
        &self,
        notebook_id: &str,
        artifact_id: &str,
    ) -> Result<Option<Vec<Value>>, NotebookError> {
        let config = json!([
            2,
            null,
            null,
            [1, null, null, null, null, null, null, null, null, null, [1]],
            [INTERACTIVE_REPORT_GET_TYPES]
        ]);
        let res = self
            .call_rpc(
                "RPC_GET_ARTIFACT",
                RPC_GET_ARTIFACT,
                &json!([artifact_id, config]),
                &format!("/notebook/{notebook_id}"),
                None,
                true,
            )
            .await?;
        Ok(res
            .and_then(|v| v.as_array().and_then(|a| a.first()).and_then(Value::as_array).cloned()))
    }

    /// Fetch and normalize one Studio artifact (`v9rmvd`).
    pub async fn describe_artifact(
        &self,
        notebook_id: &str,
        artifact_id: &str,
    ) -> Result<Option<RemoteStudioArtifact>, NotebookError> {
        let Some(raw) = self.get_artifact_raw(notebook_id, artifact_id).await? else {
            return Ok(None);
        };
        Ok(parse_studio_artifact_row(&raw))
    }

    // ---- Studio Create Methods (All 11 Studio Types, Confirm-Gated!) ----

    /// 1. Create Audio Overview (`R7cb6c`, type 1). Requires `gate.confirm == true`.
    #[allow(clippy::too_many_arguments)]
    pub async fn create_audio_overview(
        &self,
        notebook_id: &str,
        source_ids: Option<Vec<String>>,
        format: &str,
        length: &str,
        language: &str,
        focus_prompt: &str,
        gate: ConfirmGate,
    ) -> Result<RemoteStudioArtifact, NotebookError> {
        gate.require(ConfirmAction::StudioCreate, "audio_overview")?;
        let fmt_code = AUDIO_FORMATS.get_code(format)?;
        let len_code = AUDIO_LENGTHS.get_code(length)?;
        let sids = self.resolve_studio_sources(notebook_id, source_ids).await?;
        let nested: Vec<Value> = sids.iter().map(|s| json!([[s]])).collect();
        let simple: Vec<Value> = sids.iter().map(|s| json!([s])).collect();
        let params = json!([
            [2],
            notebook_id,
            [
                null,
                null,
                STUDIO_TYPE_AUDIO,
                nested,
                null,
                null,
                [null, [focus_prompt, len_code, null, simple, language, null, fmt_code]]
            ]
        ]);
        self.dispatch_studio_create(notebook_id, &params, "audio").await
    }

    /// 2. Create Report (`R7cb6c`, type 2). Requires `gate.confirm == true`.
    pub async fn create_report(
        &self,
        notebook_id: &str,
        source_ids: Option<Vec<String>>,
        report_format: &str,
        custom_prompt: &str,
        language: &str,
        gate: ConfirmGate,
    ) -> Result<RemoteStudioArtifact, NotebookError> {
        gate.require(ConfirmAction::StudioCreate, "report")?;
        let (title, desc, prompt) = match report_format {
            REPORT_FORMAT_BRIEFING_DOC => (
                "Briefing Doc",
                "Key insights and important quotes",
                "Create a comprehensive briefing document with an Executive Summary, detailed analysis of key themes, quotes, and actionable insights.",
            ),
            REPORT_FORMAT_STUDY_GUIDE => (
                "Study Guide",
                "Short-answer quiz, essay questions, glossary",
                "Create a comprehensive study guide including key concepts, short-answer questions, essay prompts, and a glossary.",
            ),
            REPORT_FORMAT_BLOG_POST => (
                "Blog Post",
                "Insightful takeaways in readable article format",
                "Write an engaging blog post presenting the key insights in an accessible, well-organized format.",
            ),
            REPORT_FORMAT_CUSTOM => (
                "Custom Report",
                "Custom format",
                if custom_prompt.trim().is_empty() {
                    "Create a report based on the provided sources."
                } else {
                    custom_prompt
                },
            ),
            other => {
                return Err(NotebookError::InvalidInput(format!(
                    "invalid report_format '{other}'; expected Briefing Doc, Study Guide, Blog Post, or Create Your Own"
                )));
            }
        };
        let sids = self.resolve_studio_sources(notebook_id, source_ids).await?;
        let nested: Vec<Value> = sids.iter().map(|s| json!([[s]])).collect();
        let simple: Vec<Value> = sids.iter().map(|s| json!([s])).collect();
        let params = json!([
            [2],
            notebook_id,
            [
                null,
                null,
                STUDIO_TYPE_REPORT,
                nested,
                null,
                null,
                null,
                [null, [title, desc, null, simple, language, prompt, null, true]]
            ]
        ]);
        self.dispatch_studio_create(notebook_id, &params, "report").await
    }

    /// 3. Create Video Overview (`R7cb6c`, type 3). Requires `gate.confirm == true`.
    #[allow(clippy::too_many_arguments)]
    pub async fn create_video_overview(
        &self,
        notebook_id: &str,
        source_ids: Option<Vec<String>>,
        format: &str,
        visual_style: Option<&str>,
        visual_style_prompt: &str,
        language: &str,
        focus_prompt: &str,
        gate: ConfirmGate,
    ) -> Result<RemoteStudioArtifact, NotebookError> {
        gate.require(ConfirmAction::StudioCreate, "video_overview")?;
        let fmt_code = VIDEO_FORMATS.get_code(format)?;
        let style_code = match visual_style {
            Some(s) => Some(VIDEO_STYLES.get_code(s)?),
            None => Some(1),
        };
        let sids = self.resolve_studio_sources(notebook_id, source_ids).await?;
        let nested: Vec<Value> = sids.iter().map(|s| json!([[s]])).collect();
        let simple: Vec<Value> = sids.iter().map(|s| json!([s])).collect();

        let mut inner = vec![
            json!(simple),
            if fmt_code == VIDEO_FORMAT_SHORT {
                Value::Null
            } else {
                json!(language)
            },
            json!(focus_prompt),
            Value::Null,
            json!(fmt_code),
        ];
        if fmt_code == VIDEO_FORMAT_SHORT {
            inner.push(Value::Null);
            inner.push(Value::Null);
            inner.push(json!(1));
        } else if fmt_code != VIDEO_FORMAT_CINEMATIC {
            inner.push(json!(style_code));
            if !visual_style_prompt.trim().is_empty() {
                inner.push(json!(visual_style_prompt));
            }
        }
        let params = json!([
            [2],
            notebook_id,
            [
                null,
                null,
                STUDIO_TYPE_VIDEO,
                nested,
                null,
                null,
                null,
                null,
                [null, null, inner]
            ]
        ]);
        self.dispatch_studio_create(notebook_id, &params, "video").await
    }

    /// 4. Create Flashcards (`R7cb6c`, type 4 subtype 1). Requires `gate.confirm == true`.
    pub async fn create_flashcards(
        &self,
        notebook_id: &str,
        source_ids: Option<Vec<String>>,
        difficulty: &str,
        focus_prompt: &str,
        gate: ConfirmGate,
    ) -> Result<RemoteStudioArtifact, NotebookError> {
        gate.require(ConfirmAction::StudioCreate, "flashcards")?;
        let diff_code = FLASHCARD_DIFFICULTIES.get_code(difficulty)?;
        let sids = self.resolve_studio_sources(notebook_id, source_ids).await?;
        let nested: Vec<Value> = sids.iter().map(|s| json!([[s]])).collect();
        let prompt_val = if focus_prompt.trim().is_empty() {
            Value::Null
        } else {
            json!(focus_prompt)
        };
        let params = json!([
            [2],
            notebook_id,
            [
                null,
                null,
                STUDIO_TYPE_FLASHCARDS,
                nested,
                null,
                null,
                null,
                null,
                null,
                [null, [1, null, prompt_val, null, null, null, [diff_code, FLASHCARD_COUNT_DEFAULT]]]
            ]
        ]);
        self.dispatch_studio_create(notebook_id, &params, "flashcards")
            .await
    }

    /// 5. Create Quiz (`R7cb6c`, type 4 subtype 2). Requires `gate.confirm == true`.
    pub async fn create_quiz(
        &self,
        notebook_id: &str,
        source_ids: Option<Vec<String>>,
        question_count: i32,
        difficulty: &str,
        focus_prompt: &str,
        gate: ConfirmGate,
    ) -> Result<RemoteStudioArtifact, NotebookError> {
        gate.require(ConfirmAction::StudioCreate, "quiz")?;
        let diff_code = FLASHCARD_DIFFICULTIES.get_code(difficulty)?;
        let sids = self.resolve_studio_sources(notebook_id, source_ids).await?;
        let nested: Vec<Value> = sids.iter().map(|s| json!([[s]])).collect();
        let prompt_val = if focus_prompt.trim().is_empty() {
            Value::Null
        } else {
            json!(focus_prompt)
        };
        let params = json!([
            [2],
            notebook_id,
            [
                null,
                null,
                STUDIO_TYPE_FLASHCARDS,
                nested,
                null,
                null,
                null,
                null,
                null,
                [null, [2, null, prompt_val, null, null, null, null, [question_count, diff_code]]]
            ]
        ]);
        self.dispatch_studio_create(notebook_id, &params, "quiz").await
    }

    /// 6. Create Infographic (`R7cb6c`, type 7). Requires `gate.confirm == true`.
    #[allow(clippy::too_many_arguments)]
    pub async fn create_infographic(
        &self,
        notebook_id: &str,
        source_ids: Option<Vec<String>>,
        orientation: &str,
        detail_level: &str,
        visual_style: &str,
        language: &str,
        focus_prompt: &str,
        gate: ConfirmGate,
    ) -> Result<RemoteStudioArtifact, NotebookError> {
        gate.require(ConfirmAction::StudioCreate, "infographic")?;
        let ori = INFOGRAPHIC_ORIENTATIONS.get_code(orientation)?;
        let det = INFOGRAPHIC_DETAILS.get_code(detail_level)?;
        let sty = INFOGRAPHIC_STYLES.get_code(visual_style)?;
        let sids = self.resolve_studio_sources(notebook_id, source_ids).await?;
        let nested: Vec<Value> = sids.iter().map(|s| json!([[s]])).collect();
        let prompt_val = if focus_prompt.trim().is_empty() {
            Value::Null
        } else {
            json!(focus_prompt)
        };
        let mut content = vec![Value::Null, Value::Null, json!(STUDIO_TYPE_INFOGRAPHIC), json!(nested)];
        content.resize(14, Value::Null);
        content.push(json!([[prompt_val, language, null, ori, det, sty]]));
        let params = json!([[2], notebook_id, content]);
        self.dispatch_studio_create(notebook_id, &params, "infographic")
            .await
    }

    /// 7. Create Slide Deck (`R7cb6c`, type 8). Requires `gate.confirm == true`.
    #[allow(clippy::too_many_arguments)]
    pub async fn create_slide_deck(
        &self,
        notebook_id: &str,
        source_ids: Option<Vec<String>>,
        format: &str,
        length: &str,
        language: &str,
        focus_prompt: &str,
        gate: ConfirmGate,
    ) -> Result<RemoteStudioArtifact, NotebookError> {
        gate.require(ConfirmAction::StudioCreate, "slide_deck")?;
        let fmt_code = SLIDE_DECK_FORMATS.get_code(format)?;
        let len_code = SLIDE_DECK_LENGTHS.get_code(length)?;
        let sids = self.resolve_studio_sources(notebook_id, source_ids).await?;
        let nested: Vec<Value> = sids.iter().map(|s| json!([[s]])).collect();
        let prompt_val = if focus_prompt.trim().is_empty() {
            Value::Null
        } else {
            json!(focus_prompt)
        };
        let mut content = vec![Value::Null, Value::Null, json!(STUDIO_TYPE_SLIDE_DECK), json!(nested)];
        content.resize(16, Value::Null);
        content.push(json!([[prompt_val, language, fmt_code, len_code]]));
        let params = json!([[2], notebook_id, content]);
        self.dispatch_studio_create(notebook_id, &params, "slide_deck")
            .await
    }

    /// 8. Create Data Table (`R7cb6c`, type 9). Requires `gate.confirm == true`.
    pub async fn create_data_table(
        &self,
        notebook_id: &str,
        source_ids: Option<Vec<String>>,
        description: &str,
        language: &str,
        gate: ConfirmGate,
    ) -> Result<RemoteStudioArtifact, NotebookError> {
        gate.require(ConfirmAction::StudioCreate, "data_table")?;
        let sids = self.resolve_studio_sources(notebook_id, source_ids).await?;
        let nested: Vec<Value> = sids.iter().map(|s| json!([[s]])).collect();
        let mut content = vec![Value::Null, Value::Null, json!(STUDIO_TYPE_DATA_TABLE), json!(nested)];
        content.resize(18, Value::Null);
        content.push(json!([null, [description, language]]));
        let params = json!([[2], notebook_id, content]);
        self.dispatch_studio_create(notebook_id, &params, "data_table")
            .await
    }

    /// 9. Create Interactive Lesson Report (`R7cb6c`, type 11, slot 34). Requires `gate.confirm == true`.
    pub async fn create_interactive_report(
        &self,
        notebook_id: &str,
        source_ids: Option<Vec<String>>,
        template: Option<&str>,
        custom_prompt: &str,
        language: &str,
        gate: ConfirmGate,
    ) -> Result<RemoteStudioArtifact, NotebookError> {
        gate.require(ConfirmAction::StudioCreate, "interactive_report")?;
        let tpl = template.unwrap_or(DEFAULT_INTERACTIVE_REPORT_TEMPLATE);
        let tpl_code = INTERACTIVE_REPORT_TEMPLATES.get_code(tpl)?;
        let sids = self.resolve_studio_sources(notebook_id, source_ids).await?;
        let nested: Vec<Value> = sids.iter().map(|s| json!([[s]])).collect();

        let mut tpl_block = vec![json!(1)];
        tpl_block.resize(10, Value::Null);
        tpl_block.push(json!([tpl_code]));
        let config = json!([2, null, null, tpl_block, [INTERACTIVE_REPORT_ELEMENT_TYPES]]);

        let mut content = vec![
            Value::Null,
            Value::Null,
            json!(STUDIO_TYPE_INTERACTIVE_REPORT),
            json!(nested),
        ];
        content.resize(34, Value::Null);
        content.push(json!([null, [custom_prompt, language]]));
        let params = json!([config, notebook_id, content]);
        self.dispatch_studio_create(notebook_id, &params, "interactive_report")
            .await
    }

    async fn dispatch_studio_create(
        &self,
        notebook_id: &str,
        params: &Value,
        fallback_type: &str,
    ) -> Result<RemoteStudioArtifact, NotebookError> {
        let raw = self
            .call_rpc(
                "RPC_CREATE_STUDIO",
                RPC_CREATE_STUDIO,
                params,
                &format!("/notebook/{notebook_id}"),
                None,
                false,
            )
            .await?
            .ok_or_else(|| {
                NotebookError::Http(format!("create_studio ({fallback_type}) returned empty payload"))
            })?;
        let artifact_id = studio_artifact_id(&raw)?;
        if let Some(row) = raw.as_array().and_then(|a| a.first()).and_then(Value::as_array) {
            if let Some(parsed) = parse_studio_artifact_row(row) {
                return Ok(parsed);
            }
        }
        Ok(RemoteStudioArtifact {
            artifact_id,
            title: String::new(),
            artifact_type: fallback_type.to_string(),
            status: "in_progress".to_string(),
            source_ids: Vec::new(),
            download_url: None,
            slide_deck_pptx_url: None,
            report_content: None,
            download_filename: None,
            mime_type: None,
            report_elements: Vec::new(),
        })
    }

    /// Revise an existing slide deck with per-slide `(0-based_index, instruction)` directives (`KmcKPe`).
    /// Strictly requires `gate.confirm == true`!
    pub async fn revise_slide_deck(
        &self,
        artifact_id: &str,
        slide_instructions: &[(usize, String)],
        gate: ConfirmGate,
    ) -> Result<RemoteStudioArtifact, NotebookError> {
        gate.require(ConfirmAction::StudioRevise, artifact_id)?;
        if slide_instructions.is_empty() {
            return Err(NotebookError::InvalidInput(
                "slide_instructions cannot be empty".to_string(),
            ));
        }
        let pairs: Vec<Value> = slide_instructions
            .iter()
            .map(|(idx, text)| json!([idx, text]))
            .collect();
        let params = json!([[2], artifact_id, [pairs]]);
        let raw = self
            .call_rpc("RPC_REVISE_SLIDE_DECK", RPC_REVISE_SLIDE_DECK, &params, "/", None, false)
            .await?
            .ok_or_else(|| {
                NotebookError::Http("revise_slide_deck returned empty payload".to_string())
            })?;
        let new_id = studio_artifact_id(&raw)?;
        if let Some(row) = raw.as_array().and_then(|a| a.first()).and_then(Value::as_array) {
            if let Some(parsed) = parse_studio_artifact_row(row) {
                return Ok(parsed);
            }
        }
        Ok(RemoteStudioArtifact {
            artifact_id: new_id,
            title: String::new(),
            artifact_type: "slide_deck".to_string(),
            status: "in_progress".to_string(),
            source_ids: Vec::new(),
            download_url: None,
            slide_deck_pptx_url: None,
            report_content: None,
            download_filename: None,
            mime_type: None,
            report_elements: Vec::new(),
        })
    }

    /// 2-step Interactive Lesson Report element kickoff (`rc3d8d` field mask + `Rytqqe` start).
    /// Strictly requires `gate.confirm == true`!
    #[allow(clippy::too_many_arguments)]
    pub async fn start_artifact_generation(
        &self,
        notebook_id: &str,
        artifact_id: &str,
        steering_prompt: &str,
        language: &str,
        source_ids: Option<Vec<String>>,
        settings: &BTreeMap<String, i32>,
        gate: ConfirmGate,
    ) -> Result<RemoteStudioArtifact, NotebookError> {
        gate.require(ConfirmAction::StudioCreate, artifact_id)?;
        let artifact = self
            .get_artifact_raw(notebook_id, artifact_id)
            .await?
            .ok_or_else(|| NotebookError::NotFound {
                entity: "studio_artifact",
                id: artifact_id.to_string(),
            })?;
        let sids = match source_ids {
            Some(list) if !list.is_empty() => list,
            _ => {
                let extracted = extract_artifact_source_ids(&artifact);
                if extracted.is_empty() {
                    return Err(NotebookError::InvalidInput(format!(
                        "artifact '{artifact_id}' has no bound sources; pass source_ids explicitly"
                    )));
                }
                extracted
            }
        };

        let (update, field_mask) =
            build_artifact_generation_payloads(&artifact, &sids, steering_prompt, language, settings);
        let get_config = json!([
            2,
            null,
            null,
            [1, null, null, null, null, null, null, null, null, null, [1]],
            [INTERACTIVE_REPORT_GET_TYPES]
        ]);
        let path = format!("/notebook/{notebook_id}");
        let _ = self
            .call_rpc(
                "RPC_RENAME_ARTIFACT",
                RPC_RENAME_ARTIFACT,
                &json!([update, field_mask, null, get_config]),
                &path,
                None,
                false,
            )
            .await?;

        let kickoff_config = json!([
            2,
            null,
            null,
            [1, null, null, null, null, null, null, null, null, null, [1]],
            [INTERACTIVE_REPORT_ELEMENT_TYPES]
        ]);
        let kickoff = self
            .call_rpc(
                "RPC_START_ARTIFACT",
                RPC_START_ARTIFACT,
                &json!([kickoff_config, artifact_id]),
                &path,
                None,
                false,
            )
            .await?
            .ok_or_else(|| {
                NotebookError::Http(format!("Rytqqe kickoff for '{artifact_id}' returned empty"))
            })?;
        let row = kickoff
            .as_array()
            .and_then(|a| a.first())
            .and_then(Value::as_array)
            .ok_or_else(|| {
                NotebookError::Http(format!(
                    "Rytqqe kickoff for '{artifact_id}' returned malformed payload"
                ))
            })?;
        parse_studio_artifact_row(row).ok_or_else(|| {
            NotebookError::Http(format!(
                "Rytqqe kickoff for '{artifact_id}' missing artifact fields"
            ))
        })
    }

    /// Rename any Studio artifact (`rc3d8d`).
    pub async fn rename_studio_artifact(
        &self,
        artifact_id: &str,
        new_title: &str,
    ) -> Result<bool, NotebookError> {
        let res = self
            .call_rpc(
                "RPC_RENAME_ARTIFACT",
                RPC_RENAME_ARTIFACT,
                &json!([[artifact_id, new_title], [["title"]]]),
                "/",
                None,
                false,
            )
            .await?;
        Ok(res.is_some())
    }

    /// Delete a Studio artifact (`V5N4be`, with 2-step `AH0mwd`+`cFji9` Mind Map fallback).
    /// Strictly requires `gate.confirm == true`!
    pub async fn delete_studio_artifact(
        &self,
        artifact_id: &str,
        notebook_id: Option<&str>,
        gate: ConfirmGate,
    ) -> Result<bool, NotebookError> {
        gate.require(ConfirmAction::StudioDelete, artifact_id)?;
        if let Ok(Some(_)) = self
            .call_rpc(
                "RPC_DELETE_STUDIO",
                RPC_DELETE_STUDIO,
                &json!([[2], artifact_id]),
                "/",
                None,
                false,
            )
            .await
        {
            return Ok(true);
        }
        if let Some(nb_id) = notebook_id {
            return self.delete_mind_map(nb_id, artifact_id, gate).await;
        }
        Ok(false)
    }

    // ---- Export (`Krh3pd`) ----

    /// Export a Report to Google Docs or a Data Table to Google Sheets (`Krh3pd`).
    pub async fn export_artifact(
        &self,
        notebook_id: &str,
        artifact_id: &str,
        title: &str,
        export_type: &str,
        content: Option<&str>,
    ) -> Result<RemoteExportReceipt, NotebookError> {
        let code = EXPORT_TYPES.get_code(export_type)?;
        let params = json!([null, artifact_id, content, title, code]);
        let raw = self
            .call_rpc(
                "RPC_EXPORT_ARTIFACT",
                RPC_EXPORT_ARTIFACT,
                &params,
                &format!("/notebook/{notebook_id}"),
                None,
                false,
            )
            .await?;
        let url = raw.as_ref().and_then(find_first_string).map(str::to_string);
        Ok(match url {
            Some(u) => RemoteExportReceipt {
                status: "success".to_string(),
                message: format!("Exported to: {u}"),
                url: Some(u),
            },
            None => RemoteExportReceipt {
                status: "failed".to_string(),
                url: None,
                message: "Export failed - no document URL returned".to_string(),
            },
        })
    }

    // ---- Mind Maps (`yyryJe`, `CYK0Xb`, `cFji9`, `AH0mwd`) ----

    /// Step 1 of Mind Map creation (`yyryJe`). Requires `gate.confirm == true`.
    pub async fn generate_mind_map(
        &self,
        notebook_id: &str,
        source_ids: Option<Vec<String>>,
        gate: ConfirmGate,
    ) -> Result<(String, Vec<String>), NotebookError> {
        gate.require(ConfirmAction::StudioCreate, "mind_map")?;
        let sids = self.resolve_studio_sources(notebook_id, source_ids).await?;
        let nested: Vec<Value> = sids.iter().map(|s| json!([[s]])).collect();
        let params = json!([
            nested,
            null,
            null,
            null,
            null,
            ["interactive_mindmap", [["[CONTEXT]", ""]], ""],
            null,
            [2, null, [1]]
        ]);
        let raw = self
            .call_rpc("RPC_GENERATE_MIND_MAP", RPC_GENERATE_MIND_MAP, &params, "/", None, false)
            .await?
            .ok_or_else(|| {
                NotebookError::Http("generate_mind_map returned empty payload".to_string())
            })?;
        let inner = raw
            .as_array()
            .and_then(|a| a.first().and_then(Value::as_array).or(Some(a)));
        let mm_json = inner
            .and_then(|a| a.first())
            .and_then(Value::as_str)
            .ok_or_else(|| {
                NotebookError::Http("generate_mind_map did not return JSON string".to_string())
            })?;
        Ok((mm_json.to_string(), sids))
    }

    /// Step 2 of Mind Map creation (`CYK0Xb`).
    pub async fn save_mind_map(
        &self,
        notebook_id: &str,
        mind_map_json: &str,
        source_ids: &[String],
        title: &str,
    ) -> Result<RemoteMindMap, NotebookError> {
        let simple: Vec<Value> = source_ids.iter().map(|s| json!([s])).collect();
        let params = json!([notebook_id, mind_map_json, [2, null, null, 5, simple], null, title]);
        let raw = self
            .call_rpc(
                "RPC_CREATE_NOTE",
                RPC_CREATE_NOTE,
                &params,
                &format!("/notebook/{notebook_id}"),
                None,
                false,
            )
            .await?
            .ok_or_else(|| NotebookError::Http("save_mind_map returned empty".to_string()))?;
        let inner = raw
            .as_array()
            .and_then(|a| a.first().and_then(Value::as_array).or(Some(a)));
        let id = inner
            .and_then(|a| a.first())
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        Ok(RemoteMindMap {
            mind_map_id: id,
            title: title.to_string(),
            mind_map_json: mind_map_json.to_string(),
        })
    }

    /// List saved Mind Maps (`cFji9`, filtered by `is_mind_map_json`).
    pub async fn list_mind_maps(
        &self,
        notebook_id: &str,
    ) -> Result<Vec<RemoteMindMap>, NotebookError> {
        let raw = self
            .call_rpc(
                "RPC_GET_NOTES",
                RPC_GET_NOTES,
                &json!([notebook_id]),
                &format!("/notebook/{notebook_id}"),
                None,
                false,
            )
            .await?;
        let Some(items) = raw
            .as_ref()
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(Value::as_array)
        else {
            return Ok(Vec::new());
        };
        let mut out = Vec::new();
        for item in items {
            let Some(arr) = item.as_array() else { continue };
            if arr.get(1).is_none_or(Value::is_null) {
                continue;
            }
            let Some(id) = arr.first().and_then(Value::as_str) else { continue };
            let Some(details) = arr.get(1).and_then(Value::as_array) else { continue };
            let content = details.get(1).and_then(Value::as_str).unwrap_or("");
            if !is_mind_map_json(content) {
                continue;
            }
            let title = details
                .get(4)
                .and_then(Value::as_str)
                .unwrap_or("Mind Map")
                .to_string();
            out.push(RemoteMindMap {
                mind_map_id: id.to_string(),
                title,
                mind_map_json: content.to_string(),
            });
        }
        Ok(out)
    }

    /// 2-step Mind Map delete (`AH0mwd` + `cFji9` timestamp sync). Requires `gate.confirm == true`.
    pub async fn delete_mind_map(
        &self,
        notebook_id: &str,
        mind_map_id: &str,
        gate: ConfirmGate,
    ) -> Result<bool, NotebookError> {
        gate.require(ConfirmAction::StudioDelete, mind_map_id)?;
        let path = format!("/notebook/{notebook_id}");
        let list_raw = self
            .call_rpc("RPC_GET_NOTES", RPC_GET_NOTES, &json!([notebook_id]), &path, None, false)
            .await?;
        let ts = list_raw
            .as_ref()
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(Value::as_array)
            .and_then(|items| {
                items.iter().find_map(|entry| {
                    let e = entry.as_array()?;
                    if e.first().and_then(Value::as_str) != Some(mind_map_id) {
                        return None;
                    }
                    e.get(1)?
                        .as_array()?
                        .get(2)?
                        .as_array()?
                        .get(2)
                        .cloned()
                })
            });
        let _ = self
            .call_rpc(
                "RPC_DELETE_NOTE",
                RPC_DELETE_NOTE,
                &json!([notebook_id, null, [mind_map_id], [2]]),
                &path,
                None,
                false,
            )
            .await?;
        if let Some(timestamp) = ts {
            let _ = self
                .call_rpc(
                    "RPC_GET_NOTES",
                    RPC_GET_NOTES,
                    &json!([notebook_id, null, timestamp, [2]]),
                    &path,
                    None,
                    false,
                )
                .await?;
        }
        Ok(true)
    }

    // ---- Notes (`CYK0Xb`, `cFji9`, `cYAfTb`, `AH0mwd`) ----

    pub async fn create_note(
        &self,
        notebook_id: &str,
        title: &str,
        content: &str,
    ) -> Result<RemoteNote, NotebookError> {
        let clean_title = if title.trim().is_empty() {
            "New Note"
        } else {
            title
        };
        let path = format!("/notebook/{notebook_id}");
        let raw = self
            .call_rpc(
                "RPC_CREATE_NOTE",
                RPC_CREATE_NOTE,
                &json!([notebook_id, "", [1], null, clean_title]),
                &path,
                None,
                false,
            )
            .await?
            .ok_or_else(|| NotebookError::Http("create_note returned empty".to_string()))?;
        let note_id = find_first_string(&raw)
            .ok_or_else(|| NotebookError::Http("create_note missing note_id".to_string()))?
            .to_string();
        if !content.is_empty() {
            let _ = self
                .update_note(notebook_id, &note_id, Some(clean_title), Some(content))
                .await?;
        }
        Ok(RemoteNote {
            id: note_id,
            title: clean_title.to_string(),
            content: content.to_string(),
        })
    }

    pub async fn list_notes(&self, notebook_id: &str) -> Result<Vec<RemoteNote>, NotebookError> {
        let raw = self
            .call_rpc(
                "RPC_GET_NOTES",
                RPC_GET_NOTES,
                &json!([notebook_id]),
                &format!("/notebook/{notebook_id}"),
                None,
                false,
            )
            .await?;
        let Some(items) = raw
            .as_ref()
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(Value::as_array)
        else {
            return Ok(Vec::new());
        };
        let mut notes = Vec::new();
        for item in items {
            let Some(arr) = item.as_array() else { continue };
            if arr.get(2).and_then(Value::as_i64) == Some(2) || arr.get(1).is_none_or(Value::is_null) {
                continue;
            }
            let Some(id) = arr.first().and_then(Value::as_str) else { continue };
            let Some(details) = arr.get(1).and_then(Value::as_array) else { continue };
            let content = details.get(1).and_then(Value::as_str).unwrap_or("");
            if is_mind_map_json(content) {
                continue;
            }
            let title = details
                .get(4)
                .and_then(Value::as_str)
                .unwrap_or("Untitled")
                .to_string();
            notes.push(RemoteNote {
                id: id.to_string(),
                title,
                content: content.to_string(),
            });
        }
        Ok(notes)
    }

    pub async fn update_note(
        &self,
        notebook_id: &str,
        note_id: &str,
        title: Option<&str>,
        content: Option<&str>,
    ) -> Result<RemoteNote, NotebookError> {
        if title.is_none() && content.is_none() {
            return Err(NotebookError::InvalidInput(
                "update_note requires title or content".to_string(),
            ));
        }
        let (final_title, final_content) = match (title, content) {
            (Some(t), Some(c)) => (t.to_string(), c.to_string()),
            _ => {
                let existing = self
                    .list_notes(notebook_id)
                    .await?
                    .into_iter()
                    .find(|n| n.id == note_id)
                    .ok_or_else(|| NotebookError::NotFound {
                        entity: "remote_note",
                        id: note_id.to_string(),
                    })?;
                (
                    title.map_or(existing.title, str::to_string),
                    content.map_or(existing.content, str::to_string),
                )
            }
        };
        let _ = self
            .call_rpc(
                "RPC_UPDATE_NOTE",
                RPC_UPDATE_NOTE,
                &json!([notebook_id, note_id, [[[final_content, final_title, [], 0]]]]),
                &format!("/notebook/{notebook_id}"),
                None,
                false,
            )
            .await?;
        Ok(RemoteNote {
            id: note_id.to_string(),
            title: final_title,
            content: final_content,
        })
    }

    pub async fn delete_note(
        &self,
        notebook_id: &str,
        note_id: &str,
        gate: ConfirmGate,
    ) -> Result<bool, NotebookError> {
        gate.require(ConfirmAction::StudioDelete, note_id)?;
        let _ = self
            .call_rpc(
                "RPC_DELETE_NOTE",
                RPC_DELETE_NOTE,
                &json!([notebook_id, null, [note_id]]),
                &format!("/notebook/{notebook_id}"),
                None,
                false,
            )
            .await?;
        Ok(true)
    }

    // ---- Labels & Collections (`agX4Bc`, `le8sX`, `GyzE7e`) ----

    pub async fn auto_label(&self, notebook_id: &str) -> Result<Vec<RemoteLabel>, NotebookError> {
        let raw = self
            .call_rpc(
                "RPC_LABEL_MANAGE",
                RPC_LABEL_MANAGE,
                &json!([[2], notebook_id, null, null, []]),
                &format!("/notebook/{notebook_id}"),
                None,
                false,
            )
            .await?;
        Ok(parse_labels(raw.as_ref()))
    }

    pub async fn reorganize_labels(
        &self,
        notebook_id: &str,
        unlabeled_only: bool,
    ) -> Result<Vec<RemoteLabel>, NotebookError> {
        let mode = if unlabeled_only { json!([0]) } else { json!([1]) };
        let raw = self
            .call_rpc(
                "RPC_LABEL_MANAGE",
                RPC_LABEL_MANAGE,
                &json!([[2], notebook_id, null, null, mode]),
                &format!("/notebook/{notebook_id}"),
                None,
                false,
            )
            .await?;
        Ok(parse_labels(raw.as_ref()))
    }

    pub async fn create_label(
        &self,
        notebook_id: &str,
        name: &str,
        emoji: &str,
    ) -> Result<Vec<RemoteLabel>, NotebookError> {
        let raw = self
            .call_rpc(
                "RPC_LABEL_MANAGE",
                RPC_LABEL_MANAGE,
                &json!([[2], notebook_id, null, null, null, [[name, emoji]]]),
                &format!("/notebook/{notebook_id}"),
                None,
                false,
            )
            .await?;
        Ok(parse_labels(raw.as_ref()))
    }

    pub async fn rename_label(
        &self,
        notebook_id: &str,
        label_id: &str,
        new_name: &str,
    ) -> Result<bool, NotebookError> {
        let res = self
            .call_rpc(
                "RPC_LABEL_MUTATE",
                RPC_LABEL_MUTATE,
                &json!([[2], notebook_id, label_id, [[[new_name]]]]),
                &format!("/notebook/{notebook_id}"),
                None,
                false,
            )
            .await?;
        Ok(res.is_some())
    }

    pub async fn set_label_emoji(
        &self,
        notebook_id: &str,
        label_id: &str,
        emoji: &str,
    ) -> Result<bool, NotebookError> {
        let res = self
            .call_rpc(
                "RPC_LABEL_MUTATE",
                RPC_LABEL_MUTATE,
                &json!([[2], notebook_id, label_id, [[[null, emoji]]]]),
                &format!("/notebook/{notebook_id}"),
                None,
                false,
            )
            .await?;
        Ok(res.is_some())
    }

    pub async fn move_source_to_label(
        &self,
        notebook_id: &str,
        label_id: &str,
        source_id: &str,
    ) -> Result<bool, NotebookError> {
        let res = self
            .call_rpc(
                "RPC_LABEL_MUTATE",
                RPC_LABEL_MUTATE,
                &json!([[2], notebook_id, label_id, [[null, [[source_id]]]]]),
                &format!("/notebook/{notebook_id}"),
                None,
                false,
            )
            .await?;
        Ok(res.is_some())
    }

    /// Fail-closed legacy entry point: label deletion REQUIRES explicit confirmation, so this
    /// always returns `CONFIRMATION_REQUIRED`. Use [`Self::delete_labels_confirmed`].
    pub async fn delete_labels(
        &self,
        notebook_id: &str,
        label_ids: &[String],
    ) -> Result<bool, NotebookError> {
        self.delete_labels_confirmed(notebook_id, label_ids, ConfirmGate::unconfirmed())
            .await
    }

    /// Delete source labels (`GyzE7e`). Strictly requires `gate.confirm == true`
    /// (`ConfirmAction::LabelDelete`).
    pub async fn delete_labels_confirmed(
        &self,
        notebook_id: &str,
        label_ids: &[String],
        gate: ConfirmGate,
    ) -> Result<bool, NotebookError> {
        gate.require(
            ConfirmAction::LabelDelete,
            &format!("{} label(s) in {notebook_id}", label_ids.len()),
        )?;
        let res = self
            .call_rpc(
                "RPC_LABEL_DELETE",
                RPC_LABEL_DELETE,
                &json!([[2], notebook_id, label_ids]),
                &format!("/notebook/{notebook_id}"),
                None,
                false,
            )
            .await?;
        Ok(res.is_some())
    }

    /// List native collections.
    ///
    /// Security & hygiene guard: Google exposes no read-only RPC for collections, so listing
    /// requires creating + immediately deleting a temporary probe collection via `agX4Bc`/`GyzE7e`.
    /// This method REFUSES any hidden mutation on read unless the caller explicitly sets
    /// `allow_temp_probe == true`!
    pub async fn list_collections(
        &self,
        allow_temp_probe: bool,
    ) -> Result<Vec<RemoteCollection>, NotebookError> {
        if !allow_temp_probe {
            return Err(NotebookError::PolicyBlocked {
                code: "HIDDEN_MUTATION_BLOCKED",
                reason: "Listing native collections requires creating and deleting a temporary collection on Google's backend; pass allow_temp_probe=true explicitly to authorize this mutation.".to_string(),
            });
        }
        let temp_name = format!("_omnia_temp_probe_{}", Uuid::new_v4().simple());
        let header = client_context_json();
        let params = json!([header, null, null, null, null, [[temp_name], null, []], 3]);
        let res = self
            .call_rpc("RPC_LABEL_MANAGE", RPC_LABEL_MANAGE, &params, "/", None, false)
            .await?;

        let mut collections = Vec::new();
        let mut temp_id: Option<String> = None;
        if let Some(cols) = res
            .as_ref()
            .and_then(Value::as_array)
            .and_then(|a| a.get(2))
            .and_then(Value::as_array)
        {
            for c in cols {
                let Some(row) = c.as_array() else { continue };
                if row.len() < 3 {
                    continue;
                }
                let name = row.first().and_then(Value::as_str).unwrap_or("").to_string();
                let nb_ids = row
                    .get(1)
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(|v| v.as_str().map(str::to_string))
                            .collect()
                    })
                    .unwrap_or_default();
                let id = row.get(2).and_then(Value::as_str).unwrap_or("").to_string();
                let emoji = row.get(3).and_then(Value::as_str).unwrap_or("").to_string();
                if name == temp_name {
                    temp_id = Some(id);
                    continue;
                }
                collections.push(RemoteCollection {
                    id,
                    name,
                    emoji,
                    notebook_ids: nb_ids,
                });
            }
        }

        if let Some(tid) = temp_id {
            let _ = self
                .call_rpc(
                    "RPC_LABEL_DELETE",
                    RPC_LABEL_DELETE,
                    &json!([client_context_json(), null, [tid], 3]),
                    "/",
                    None,
                    false,
                )
                .await?;
        }
        Ok(collections)
    }

    // ---- Sharing (`QDyure`, `JFMDGd`) ----

    pub async fn get_share_status(
        &self,
        notebook_id: &str,
    ) -> Result<RemoteShareStatus, NotebookError> {
        let raw = self
            .call_rpc(
                "RPC_GET_SHARE_STATUS",
                RPC_GET_SHARE_STATUS,
                &json!([notebook_id, [2]]),
                "/",
                None,
                true,
            )
            .await?;
        let mut collaborators = Vec::new();
        let mut is_public = false;
        if let Some(outer) = raw.as_ref().and_then(Value::as_array) {
            for item in outer {
                if let Some(arr) = item.as_array() {
                    if arr.first().and_then(Value::as_i64) == Some(1) {
                        is_public = true;
                    }
                    for entry in arr {
                        let Some(e) = entry.as_array() else { continue };
                        let Some(email) = e.first().and_then(Value::as_str) else { continue };
                        if !email.contains('@') {
                            continue;
                        }
                        let role_code = e
                            .get(1)
                            .and_then(Value::as_i64)
                            .and_then(|n| i32::try_from(n).ok())
                            .unwrap_or(3);
                        let display_name = e
                            .get(3)
                            .and_then(Value::as_array)
                            .and_then(|n| n.first())
                            .and_then(Value::as_str)
                            .map(str::to_string);
                        let is_pending = e.get(4).and_then(Value::as_bool).unwrap_or(false);
                        collaborators.push(RemoteCollaborator {
                            email: email.to_string(),
                            role: SHARE_ROLES.get_name(Some(role_code)).to_string(),
                            is_pending,
                            display_name,
                        });
                    }
                }
            }
        }
        let public_link = is_public.then(|| format!("{}/notebook/{notebook_id}", self.effective_base_url()));
        Ok(RemoteShareStatus {
            is_public,
            access_level: if is_public { "public" } else { "restricted" }.to_string(),
            collaborators,
            public_link,
        })
    }

    /// Fail-closed legacy entry point: enabling public access REQUIRES an explicit confirmation,
    /// so `is_public == true` is rejected here. Use [`Self::set_public_access_confirmed`].
    /// Restricting access (`is_public == false`) is always safe and remains permitted.
    pub async fn set_public_access(
        &self,
        notebook_id: &str,
        is_public: bool,
    ) -> Result<Option<String>, NotebookError> {
        self.set_public_access_confirmed(notebook_id, is_public, ConfirmGate::unconfirmed())
            .await
    }

    /// Set notebook public/restricted access (`QDyure`). Enabling public access strictly
    /// requires `gate.confirm == true` (`ConfirmAction::SharePublic`).
    pub async fn set_public_access_confirmed(
        &self,
        notebook_id: &str,
        is_public: bool,
        gate: ConfirmGate,
    ) -> Result<Option<String>, NotebookError> {
        if is_public {
            gate.require(ConfirmAction::SharePublic, notebook_id)?;
        }
        let code = if is_public {
            SHARE_ACCESS_PUBLIC
        } else {
            SHARE_ACCESS_RESTRICTED
        };
        let _ = self
            .call_rpc(
                "RPC_SHARE_NOTEBOOK",
                RPC_SHARE_NOTEBOOK,
                &json!([[[notebook_id, null, [code], [0, ""]]], 1, null, [2]]),
                "/",
                None,
                false,
            )
            .await?;
        Ok(is_public.then(|| format!("{}/notebook/{notebook_id}", self.effective_base_url())))
    }

    pub async fn add_collaborator(
        &self,
        notebook_id: &str,
        email: &str,
        role: &str,
        notify: bool,
        message: &str,
    ) -> Result<bool, NotebookError> {
        let role_code = SHARE_ROLES.get_code(role)?;
        if role_code == SHARE_ROLE_OWNER {
            return Err(NotebookError::InvalidInput(
                "cannot add collaborator with role 'owner'".to_string(),
            ));
        }
        let notify_flag = if notify { 0 } else { 1 };
        let res = self
            .call_rpc(
                "RPC_SHARE_NOTEBOOK",
                RPC_SHARE_NOTEBOOK,
                &json!([[[notebook_id, [[email, null, role_code]], null, [notify_flag, message]]], 1, null, [2]]),
                "/",
                None,
                false,
            )
            .await?;
        Ok(res.is_some())
    }

    /// Bulk-invite collaborators (`QDyure`). Strictly requires `gate.confirm == true`!
    pub async fn add_collaborators_bulk(
        &self,
        notebook_id: &str,
        recipients: &[(String, String)],
        notify: bool,
        message: &str,
        gate: ConfirmGate,
    ) -> Result<bool, NotebookError> {
        gate.require(
            ConfirmAction::ShareBatch,
            &format!("{} recipient(s) on {notebook_id}", recipients.len()),
        )?;
        if recipients.is_empty() {
            return Err(NotebookError::InvalidInput(
                "recipients list cannot be empty".to_string(),
            ));
        }
        let mut items = Vec::with_capacity(recipients.len());
        for (email, role) in recipients {
            let role_code = SHARE_ROLES.get_code(role)?;
            if role_code == SHARE_ROLE_OWNER {
                return Err(NotebookError::InvalidInput(format!(
                    "cannot add '{email}' as owner"
                )));
            }
            items.push(json!([email, null, role_code]));
        }
        let notify_flag = if notify { 0 } else { 1 };
        let res = self
            .call_rpc(
                "RPC_SHARE_NOTEBOOK",
                RPC_SHARE_NOTEBOOK,
                &json!([[[notebook_id, items, null, [notify_flag, message]]], 1, null, [2]]),
                "/",
                None,
                false,
            )
            .await?;
        Ok(res.is_some())
    }

    // ---- Usage Quota (`EylDcb` + `ozz5Z` Entitlement) ----

    /// Fetch compute allowance windows (`EylDcb`) and optional entitlement tier (`ozz5Z`).
    pub async fn get_usage_quota(
        &self,
        include_tier: bool,
    ) -> Result<UsageQuotaSnapshot, NotebookError> {
        let raw = self
            .call_rpc(
                "RPC_GET_USAGE",
                RPC_GET_USAGE,
                &json!([client_context_json()]),
                "/",
                None,
                true,
            )
            .await?;

        let mut windows = Vec::new();
        let mut five_hour_remaining = None;
        let mut five_hour_reset_at = None;
        let mut weekly_remaining = None;
        let mut weekly_reset_at = None;

        if let Some(entries) = raw
            .as_ref()
            .and_then(Value::as_array)
            .and_then(|a| a.get(1))
            .and_then(Value::as_array)
        {
            for entry in entries {
                let Some(arr) = entry.as_array() else { continue };
                if arr.len() < 8 {
                    continue;
                }
                let code = arr
                    .get(4)
                    .and_then(Value::as_i64)
                    .and_then(|n| i32::try_from(n).ok())
                    .unwrap_or(0);
                let resets_at = arr
                    .get(5)
                    .and_then(Value::as_array)
                    .and_then(|r| r.first())
                    .and_then(Value::as_i64);
                let used = arr.get(6).and_then(Value::as_f64);
                let rem = arr.get(7).and_then(Value::as_f64);
                let name = match code {
                    USAGE_WINDOW_ROLLING => {
                        five_hour_remaining = rem;
                        five_hour_reset_at = resets_at;
                        "rolling_5h"
                    }
                    USAGE_WINDOW_WEEKLY => {
                        weekly_remaining = rem;
                        weekly_reset_at = resets_at;
                        "weekly"
                    }
                    _ => "unknown",
                };
                windows.push(UsageQuotaWindow {
                    window_code: code,
                    window_name: name.to_string(),
                    percent_used: used,
                    percent_remaining: rem,
                    resets_at_epoch: resets_at,
                });
            }
        }

        let tier = if include_tier {
            let ent_params = json!([[[
                [null, "1", ENTITLEMENT_PRODUCT_ID],
                [null, null, null, null, null, null, null, null, null, [null, null, 2]],
                1
            ]]]);
            self.call_rpc("RPC_GET_ENTITLEMENT", RPC_GET_ENTITLEMENT, &ent_params, "/", None, false)
                .await
                .ok()
                .flatten()
                .and_then(|v| find_entitlement_tier(&v, 0))
        } else {
            None
        };

        Ok(UsageQuotaSnapshot {
            windows,
            five_hour_remaining,
            five_hour_reset_at,
            weekly_remaining,
            weekly_reset_at,
            tier,
        })
    }

    // ---- Native Source Passage Search (`ASU5Oe`, Non-Replayable!) ----

    /// Search indexed passages inside a remote notebook using `ASU5Oe` with strict UUID validation,
    /// inventory filtering, round-robin source fairness, and bounded total character budget.
    pub async fn search_native_sources(
        &self,
        notebook_id: &str,
        query: &str,
        source_ids: Option<&[String]>,
        max_results: usize,
        snippet_chars: usize,
    ) -> Result<NativeSourceSearchResult, NotebookError> {
        let nb_norm = validate_uuid_strict(notebook_id, "notebook_id")?;
        let q = query.trim();
        if q.is_empty() || q.chars().count() > 1000 {
            return Err(NotebookError::InvalidInput(
                "query must contain 1..=1000 characters".to_string(),
            ));
        }
        if !(1..=20).contains(&max_results) {
            return Err(NotebookError::InvalidInput(
                "max_results must be between 1 and 20".to_string(),
            ));
        }
        if !(1..=1800).contains(&snippet_chars) {
            return Err(NotebookError::InvalidInput(
                "snippet_chars must be between 1 and 1800".to_string(),
            ));
        }

        let mut filter_ids = Vec::new();
        if let Some(sids) = source_ids {
            if sids.is_empty() || sids.len() > 10 {
                return Err(NotebookError::InvalidInput(
                    "source_ids filter must contain 1..=10 UUIDs".to_string(),
                ));
            }
            let mut seen = BTreeSet::new();
            for s in sids {
                let norm = validate_uuid_strict(s, "source_id")?;
                if !seen.insert(norm.clone()) {
                    return Err(NotebookError::InvalidInput(
                        "source_ids cannot contain duplicates".to_string(),
                    ));
                }
                filter_ids.push(norm);
            }
        }

        let sources = self.list_remote_sources(&nb_norm).await?;
        let native_sources: BTreeMap<String, String> = sources
            .into_iter()
            .map(|s| (s.id.to_ascii_lowercase(), s.title))
            .collect();
        for sid in &filter_ids {
            if !native_sources.contains_key(sid) {
                return Err(NotebookError::InvalidInput(format!(
                    "source_id '{sid}' does not belong to notebook '{nb_norm}'"
                )));
            }
        }

        let mut params = vec![json!(nb_norm), json!(q), Value::Null, json!([1])];
        if !filter_ids.is_empty() {
            params.push(json!([[filter_ids]]));
        }

        // ASU5Oe is strictly excluded from replay!
        let raw = self
            .call_rpc(
                "RPC_SEARCH_RELEVANT_CHUNKS",
                RPC_SEARCH_RELEVANT_CHUNKS,
                &Value::Array(params),
                &format!("/notebook/{nb_norm}"),
                None,
                false,
            )
            .await?
            .ok_or_else(|| {
                NotebookError::Http("ASU5Oe returned empty retrieval payload".to_string())
            })?;

        let filter_set: Option<BTreeSet<String>> = (!filter_ids.is_empty())
            .then(|| filter_ids.into_iter().collect());
        let (hits, available, truncated) = decode_asu5oe_passages(
            &raw,
            &native_sources,
            filter_set.as_ref(),
            max_results,
            snippet_chars,
        )?;
        let returned_sources = hits
            .iter()
            .map(|h| h.source_id.as_str())
            .collect::<BTreeSet<_>>()
            .len();

        Ok(NativeSourceSearchResult {
            notebook_id: nb_norm,
            read_only: true,
            source_filter_applied: filter_set.is_some(),
            returned_passages: hits.len(),
            available_passages: available,
            returned_sources,
            selection_policy: "round_robin_by_source".to_string(),
            truncated,
            results: hits,
            provenance: TrustProvenance::remote_notebooklm("batchexecute:ASU5Oe"),
        })
    }
}

fn validate_uuid_strict(raw: &str, field: &str) -> Result<String, NotebookError> {
    let re = Regex::new(
        r"(?i)^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$",
    )
    .map_err(|e| NotebookError::InvalidInput(e.to_string()))?;
    let trimmed = raw.trim();
    if !re.is_match(trimmed) {
        return Err(NotebookError::InvalidInput(format!(
            "{field} must be a valid UUID"
        )));
    }
    Ok(trimmed.to_ascii_lowercase())
}

fn decode_asu5oe_passages(
    result: &Value,
    native_sources: &BTreeMap<String, String>,
    source_filter: Option<&BTreeSet<String>>,
    max_results: usize,
    snippet_chars: usize,
) -> Result<(Vec<NativePassageHit>, usize, bool), NotebookError> {
    const MAX_TOTAL_CHARS: usize = 12_000;
    let source_groups = result
        .as_array()
        .filter(|a| a.len() == 1)
        .and_then(|a| a.first())
        .and_then(Value::as_array)
        .ok_or_else(|| {
            NotebookError::Http("ASU5Oe returned unrecognized retrieval structure".to_string())
        })?;

    let mut by_source: BTreeMap<String, Vec<(usize, String)>> = BTreeMap::new();
    let mut total_available = 0usize;

    for group in source_groups {
        let Some(g) = group.as_array() else { continue };
        if g.len() != 2 {
            continue;
        }
        let Some(sid_raw) = g[0].as_str() else { continue };
        let sid = sid_raw.to_ascii_lowercase();
        if !native_sources.contains_key(&sid)
            || source_filter.is_some_and(|f| !f.contains(&sid))
        {
            continue;
        }
        let Some(items) = g[1].as_array() else { continue };
        let list = by_source.entry(sid).or_default();
        for (idx, item) in items.iter().enumerate() {
            let text = item
                .as_array()
                .and_then(|a| a.first())
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .and_then(Value::as_str);
            if let Some(p) = text.filter(|s| !s.trim().is_empty()) {
                list.push((idx, p.to_string()));
                total_available += 1;
            }
        }
    }

    let mut hits = Vec::new();
    let mut emitted_chars = 0usize;
    let mut truncated_by_budget = false;
    let mut depth = 0usize;

    while hits.len() < max_results && by_source.values().any(|v| v.len() > depth) {
        for (sid, passages) in &by_source {
            if hits.len() >= max_results {
                break;
            }
            let Some((ordinal, passage)) = passages.get(depth) else {
                continue;
            };
            let remaining = MAX_TOTAL_CHARS.saturating_sub(emitted_chars);
            if remaining == 0 {
                truncated_by_budget = true;
                break;
            }
            let limit = snippet_chars.min(remaining);
            let excerpt: String = passage.chars().take(limit).collect();
            let exc_len = excerpt.chars().count();
            let full_len = passage.chars().count();
            emitted_chars += exc_len;
            if full_len > exc_len {
                truncated_by_budget = true;
            }
            hits.push(NativePassageHit {
                source_id: sid.clone(),
                source_title: native_sources.get(sid).cloned().unwrap_or_default(),
                passage_ordinal_within_source: *ordinal,
                excerpt,
                excerpt_truncated: full_len > exc_len,
            });
        }
        if emitted_chars >= MAX_TOTAL_CHARS {
            truncated_by_budget = true;
            break;
        }
        depth += 1;
    }

    let truncated = total_available > hits.len() || truncated_by_budget;
    Ok((hits, total_available, truncated))
}

fn parse_labels(raw: Option<&Value>) -> Vec<RemoteLabel> {
    let Some(list) = raw
        .and_then(Value::as_array)
        .and_then(|a| a.get(1))
        .and_then(Value::as_array)
    else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for item in list {
        let Some(row) = item.as_array() else { continue };
        if row.len() < 3 {
            continue;
        }
        let name = row.first().and_then(Value::as_str).unwrap_or("").to_string();
        let source_ids = row
            .get(1)
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|s| {
                        s.as_array()
                            .and_then(|inner| inner.first())
                            .and_then(Value::as_str)
                            .map(str::to_string)
                    })
                    .collect()
            })
            .unwrap_or_default();
        let id = row.get(2).and_then(Value::as_str).unwrap_or("").to_string();
        let emoji = row.get(3).and_then(Value::as_str).unwrap_or("").to_string();
        out.push(RemoteLabel {
            id,
            name,
            emoji,
            source_ids,
        });
    }
    out
}

fn find_entitlement_tier(node: &Value, depth: usize) -> Option<String> {
    if depth > 12 {
        return None;
    }
    match node {
        Value::String(s) if s.starts_with("NOTEBOOKLM_TIER_") => Some(s.clone()),
        Value::Array(arr) => arr.iter().find_map(|item| find_entitlement_tier(item, depth + 1)),
        _ => None,
    }
}
