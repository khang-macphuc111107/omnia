//! Fast/Deep Research (`Ljjv0c`, `QA9ei`, `e3bVqc`, `LBwxtb`), 90-second grace period,
//! `cited_only` inline citation-number + bibliography URL parser, and durable
//! `OpenOptions::create_new(true)` (`O_CREAT|O_EXCL`) SHA-256 at-most-once auto-import guard.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use chrono::Utc;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};

use crate::error::NotebookError;
use crate::remote::client::RemoteNotebookClient;
use crate::remote::constants::{
    resolve_notebooklm_home, RESEARCH_MODE_DEEP, RESEARCH_SOURCE_DRIVE, RESEARCH_SOURCE_WEB,
    RESULT_TYPES, RESULT_TYPE_DEEP_REPORT, RPC_IMPORT_RESEARCH, RPC_POLL_RESEARCH,
    RPC_START_DEEP_RESEARCH, RPC_START_FAST_RESEARCH, RESEARCH_IMPORT_TIMEOUT_SECS,
};
use crate::remote::crypto::{atomic_write_bytes, hex_encode, reject_symlink_or_reparse};
use crate::remote::upload::AddedRemoteSource;
use crate::remote::wire::TrustProvenance;

/// Grace period (seconds) while blocking on a newly started research task before concluding `no_research`.
pub const NO_RESEARCH_GRACE_SECONDS: u64 = 90;
/// Delay between grace-period retries (seconds).
pub const NO_RESEARCH_RETRY_INTERVAL_SECONDS: u64 = 5;

/// Research start receipt (`Ljjv0c` / `QA9ei`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResearchStartReceipt {
    pub task_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub report_id: Option<String>,
    pub notebook_id: String,
    pub query: String,
    pub source: String,
    pub mode: String,
}

/// One discovered source returned by `e3bVqc` (`poll_research`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResearchDiscoveredSource {
    pub index: usize,
    pub url: String,
    pub title: String,
    pub description: String,
    pub result_type: i32,
    pub result_type_name: String,
    #[serde(default)]
    pub cited: bool,
}

/// Polled research status (`e3bVqc`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResearchPollResult {
    pub status: String,
    pub notebook_id: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub task_id: Option<String>,
    pub query: String,
    pub source_type: String,
    pub mode: String,
    pub sources: Vec<ResearchDiscoveredSource>,
    pub source_count: usize,
    pub summary: String,
    pub report: String,
    #[serde(rename = "_provenance")]
    pub provenance: TrustProvenance,
}

/// Outcome of the durable `O_CREAT|O_EXCL` at-most-once auto-import guard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImportGuardState {
    /// Claim acquired now and import confirmed on provider.
    ConfirmedNow,
    /// Previously confirmed claim read cleanly (idempotent replay skip).
    AlreadyConfirmed,
    /// Unconfirmed prior claim exists (crash/timeout/error during send) — NEVER replayed!
    UnconfirmedBlocked,
    /// Guard storage unavailable or identity missing (e.g. env-only auth or symlink detected).
    GuardUnavailable,
}

/// Result returned by [`ResearchImportGuard::execute_once`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuardedImportOutcome<T> {
    pub state: ImportGuardState,
    pub claim_digest: Option<String>,
    pub value: Option<T>,
    pub error_code: Option<String>,
}

// =============================================================================
// Durable `O_CREAT|O_EXCL` SHA-256 At-Most-Once Auto-Import Guard
// =============================================================================

/// Fail-closed durable at-most-once claim guard preventing duplicate non-idempotent
/// `LBwxtb` research imports across retries and process restarts.
#[derive(Debug, Clone)]
pub struct ResearchImportGuard {
    guards_dir: PathBuf,
}

impl ResearchImportGuard {
    #[must_use]
    pub fn open(home_override: Option<&Path>) -> Self {
        let home = resolve_notebooklm_home(home_override);
        Self {
            guards_dir: home.join("import_guards"),
        }
    }

    #[must_use]
    pub fn from_dir(guards_dir: PathBuf) -> Self {
        Self { guards_dir }
    }

    /// Compute the deterministic SHA-256 claim digest for `(profile, notebook_id, task_id)`.
    pub fn claim_digest(
        profile: &str,
        notebook_id: &str,
        task_id: &str,
    ) -> Result<String, NotebookError> {
        let p = profile.trim();
        let n = notebook_id.trim();
        let t = task_id.trim();
        if p.is_empty() || n.is_empty() || t.is_empty() {
            return Err(NotebookError::InvalidInput(
                "profile, notebook_id, and task_id must be non-empty for import guard".to_string(),
            ));
        }
        let identity = serde_json::to_string(&json!([p, n, t]))?;
        let digest = Sha256::digest(identity.as_bytes());
        Ok(hex_encode(&digest))
    }

    fn claim_path(
        &self,
        profile: &str,
        notebook_id: &str,
        task_id: &str,
    ) -> Result<(PathBuf, String), NotebookError> {
        let digest = Self::claim_digest(profile, notebook_id, task_id)?;
        reject_symlink_or_reparse(&self.guards_dir)?;
        fs::create_dir_all(&self.guards_dir).map_err(|e| {
            NotebookError::Io(format!(
                "create_dir_all {}: {e}",
                self.guards_dir.display()
            ))
        })?;
        reject_symlink_or_reparse(&self.guards_dir)?;
        let path = self.guards_dir.join(format!("{digest}.json"));
        reject_symlink_or_reparse(&path)?;
        Ok((path, digest))
    }

    fn is_claim_confirmed(path: &Path) -> bool {
        if reject_symlink_or_reparse(path).is_err() {
            return false;
        }
        let Ok(meta) = fs::symlink_metadata(path) else {
            return false;
        };
        if !meta.is_file() {
            return false;
        }
        let Ok(raw) = fs::read_to_string(path) else {
            return false;
        };
        let Ok(val) = serde_json::from_str::<Value>(&raw) else {
            return false;
        };
        val.get("state").and_then(Value::as_str) == Some("confirmed")
    }

    /// Execute `import_fn` at most once for `(profile, notebook_id, task_id)`.
    ///
    /// - Rejects `is_env_auth == true` (unscoped env credentials cannot bind durable claims).
    /// - Creates claim atomically via `OpenOptions::new().write(true).create_new(true)` (`O_CREAT|O_EXCL`)
    ///   BEFORE invoking `import_fn`.
    /// - If the claim already exists and is `"confirmed"`, returns `AlreadyConfirmed` without re-running.
    /// - If the claim already exists and is `"pending"` / corrupt, returns `UnconfirmedBlocked` (NEVER replays!).
    /// - If `import_fn` fails, leaves `"pending"` on disk and returns `UnconfirmedBlocked`.
    pub async fn execute_once<F, Fut, T>(
        &self,
        profile: &str,
        is_env_auth: bool,
        notebook_id: &str,
        task_id: &str,
        import_fn: F,
    ) -> GuardedImportOutcome<T>
    where
        F: FnOnce() -> Fut,
        Fut: std::future::Future<Output = Result<T, NotebookError>>,
    {
        if is_env_auth {
            return GuardedImportOutcome {
                state: ImportGuardState::GuardUnavailable,
                claim_digest: None,
                value: None,
                error_code: Some("import_guard_unavailable_env_auth".to_string()),
            };
        }

        let (path, digest) = match self.claim_path(profile, notebook_id, task_id) {
            Ok(pair) => pair,
            Err(_) => {
                return GuardedImportOutcome {
                    state: ImportGuardState::GuardUnavailable,
                    claim_digest: None,
                    value: None,
                    error_code: Some("import_guard_unavailable".to_string()),
                };
            }
        };

        // Atomic O_CREAT | O_EXCL claim creation BEFORE mutation
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(f) => f,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                if Self::is_claim_confirmed(&path) {
                    return GuardedImportOutcome {
                        state: ImportGuardState::AlreadyConfirmed,
                        claim_digest: Some(digest),
                        value: None,
                        error_code: None,
                    };
                }
                return GuardedImportOutcome {
                    state: ImportGuardState::UnconfirmedBlocked,
                    claim_digest: Some(digest),
                    value: None,
                    error_code: Some("import_unconfirmed".to_string()),
                };
            }
            Err(_) => {
                return GuardedImportOutcome {
                    state: ImportGuardState::GuardUnavailable,
                    claim_digest: Some(digest),
                    value: None,
                    error_code: Some("import_guard_unavailable".to_string()),
                };
            }
        };

        let pending_body = json!({
            "state": "pending",
            "profile": profile,
            "notebook_id": notebook_id,
            "task_id": task_id,
            "timestamp": Utc::now().to_rfc3339(),
        })
        .to_string();
        if file.write_all(pending_body.as_bytes()).is_err() || file.sync_all().is_err() {
            return GuardedImportOutcome {
                state: ImportGuardState::UnconfirmedBlocked,
                claim_digest: Some(digest),
                value: None,
                error_code: Some("import_unconfirmed".to_string()),
            };
        }
        drop(file);

        let result = match import_fn().await {
            Ok(v) => v,
            Err(_) => {
                return GuardedImportOutcome {
                    state: ImportGuardState::UnconfirmedBlocked,
                    claim_digest: Some(digest),
                    value: None,
                    error_code: Some("import_unconfirmed".to_string()),
                };
            }
        };

        let confirmed_body = json!({
            "state": "confirmed",
            "profile": profile,
            "notebook_id": notebook_id,
            "task_id": task_id,
            "timestamp": Utc::now().to_rfc3339(),
        })
        .to_string();
        if atomic_write_bytes(&path, confirmed_body.as_bytes()).is_err() {
            return GuardedImportOutcome {
                state: ImportGuardState::UnconfirmedBlocked,
                claim_digest: Some(digest),
                value: Some(result),
                error_code: Some("import_confirm_persist_failed".to_string()),
            };
        }

        GuardedImportOutcome {
            state: ImportGuardState::ConfirmedNow,
            claim_digest: Some(digest),
            value: Some(result),
            error_code: None,
        }
    }
}

// =============================================================================
// `cited_only` Citation-Number + Bibliography URL Parser
// =============================================================================

fn normalize_match_url(raw: &str) -> String {
    let mut s = raw
        .trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .to_string();
    while s.ends_with(['.', ',', ';', ':', '!', '?', ')', ']', '}']) {
        s.pop();
    }
    s.trim_end_matches('/').to_string()
}

/// Extract normalized HTTP(S) URLs from text while preserving encounter order.
#[must_use]
pub fn extract_urls_ordered(text: &str) -> Vec<String> {
    let Ok(re) = Regex::new(r"https?://[^\s<>\])]+") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let mut seen = BTreeSet::new();
    for m in re.find_iter(text) {
        let norm = normalize_match_url(m.as_str());
        if !norm.is_empty() && seen.insert(norm.clone()) {
            out.push(norm);
        }
    }
    out
}

/// Expand inline citation brackets like `[1, 3-5]` or `[2; 7–9]` into integer citation IDs.
#[must_use]
pub fn parse_citation_numbers(report: &str) -> BTreeSet<usize> {
    let mut numbers = BTreeSet::new();
    let Ok(bracket_re) = Regex::new(r"\[([0-9][0-9\s,;\-\u{2013}\u{2014}]*)\]") else {
        return numbers;
    };
    let Ok(range_re) = Regex::new(r"^(\d+)\s*[-\u{2013}\u{2014}]\s*(\d+)$") else {
        return numbers;
    };

    for cap in bracket_re.captures_iter(report) {
        let Some(inner) = cap.get(1).map(|m| m.as_str()) else {
            continue;
        };
        for part in inner.split([',', ';']) {
            let p = part.trim();
            if p.is_empty() {
                continue;
            }
            if let Some(rc) = range_re.captures(p) {
                if let (Ok(start), Ok(end)) = (
                    rc[1].parse::<usize>(),
                    rc[2].parse::<usize>(),
                ) {
                    if start <= end && end - start <= 100 {
                        for n in start..=end {
                            numbers.insert(n);
                        }
                    }
                }
            } else if let Ok(n) = p.parse::<usize>() {
                numbers.insert(n);
            }
        }
    }
    numbers
}

/// Parse trailing numbered bibliography lines (`1. Some Title https://example.test/doc`)
/// into `citation_number -> normalized_url`.
#[must_use]
pub fn parse_bibliography_urls(report: &str) -> BTreeMap<usize, String> {
    let mut map = BTreeMap::new();
    let Ok(line_re) = Regex::new(r"(?m)^\s*(\d+)\.\s+(.+)$") else {
        return map;
    };
    for cap in line_re.captures_iter(report) {
        if let (Ok(num), Some(rest)) = (cap[1].parse::<usize>(), cap.get(2).map(|m| m.as_str())) {
            let urls = extract_urls_ordered(rest);
            if let Some(last_url) = urls.last() {
                map.insert(num, last_url.clone());
            }
        }
    }
    map
}

/// Resolve report inline citations, bibliography URLs, direct URLs, and whitespace-bounded titles
/// to 0-based positions inside `sources`.
#[must_use]
pub fn derive_cited_source_positions(
    report: &str,
    sources: &[ResearchDiscoveredSource],
) -> BTreeSet<usize> {
    if report.trim().is_empty() || sources.is_empty() {
        return BTreeSet::new();
    }

    let mut url_to_positions: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (pos, src) in sources.iter().enumerate() {
        let u = normalize_match_url(&src.url);
        if !u.is_empty() {
            url_to_positions.entry(u).or_default().push(pos);
        }
    }

    let mut strong_positions = BTreeSet::new();
    let bibliography = parse_bibliography_urls(report);

    for cite_num in parse_citation_numbers(report) {
        if let Some(url) = bibliography.get(&cite_num) {
            if let Some(positions) = url_to_positions.get(url) {
                strong_positions.extend(positions.iter().copied());
            }
        }
    }

    for url in extract_urls_ordered(report) {
        if let Some(positions) = url_to_positions.get(&url) {
            strong_positions.extend(positions.iter().copied());
        }
    }

    let mut cited_positions = strong_positions.clone();
    let report_lower = report.to_lowercase();
    let mut title_to_positions: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    for (pos, src) in sources.iter().enumerate() {
        let t = src.title.trim().to_lowercase();
        if t.chars().count() >= 8 {
            title_to_positions.entry(t).or_default().push(pos);
        }
    }
    for (title, positions) in title_to_positions {
        if positions.iter().any(|p| strong_positions.contains(p)) {
            continue;
        }
        let pattern = format!(r"(?:^|\s){}(?:\s|$)", regex::escape(&title));
        if let Ok(re) = Regex::new(&pattern) {
            if re.is_match(&report_lower) {
                cited_positions.extend(positions);
            }
        }
    }

    cited_positions
}

/// Annotate every discovered research source with its derived `cited: bool` flag.
#[must_use]
pub fn annotate_cited_sources(
    sources: Vec<ResearchDiscoveredSource>,
    report: &str,
) -> Vec<ResearchDiscoveredSource> {
    let cited = derive_cited_source_positions(report, &sources);
    sources
        .into_iter()
        .enumerate()
        .map(|(pos, mut src)| {
            src.cited = cited.contains(&pos);
            src
        })
        .collect()
}

/// Filter research sources according to `cited_only` or explicit `source_indices`.
#[must_use]
pub fn filter_sources_for_import(
    sources: &[ResearchDiscoveredSource],
    report: &str,
    cited_only: bool,
    source_indices: Option<&[usize]>,
) -> Vec<ResearchDiscoveredSource> {
    if cited_only {
        let cited = derive_cited_source_positions(report, sources);
        let picked: Vec<ResearchDiscoveredSource> = sources
            .iter()
            .enumerate()
            .filter(|(pos, _)| cited.contains(pos))
            .map(|(_, s)| s.clone())
            .collect();
        let has_importable = picked
            .iter()
            .any(|s| !s.url.trim().is_empty() && s.result_type != RESULT_TYPE_DEEP_REPORT);
        if has_importable {
            return picked;
        }
        return sources.to_vec();
    }
    if let Some(indices) = source_indices {
        return indices
            .iter()
            .filter_map(|&idx| sources.get(idx).cloned())
            .collect();
    }
    sources.to_vec()
}

// =============================================================================
// `RemoteNotebookClient` Research Methods
// =============================================================================

impl RemoteNotebookClient {
    /// Start Fast (`Ljjv0c`) or Deep (`QA9ei`) research for `notebook_id`.
    /// Deep research strictly requires `source == "web"`.
    pub async fn start_research(
        &self,
        notebook_id: &str,
        query: &str,
        source: &str,
        mode: &str,
    ) -> Result<ResearchStartReceipt, NotebookError> {
        let q = query.trim();
        if q.is_empty() {
            return Err(NotebookError::InvalidInput(
                "research query cannot be empty".to_string(),
            ));
        }
        let src_lower = source.trim().to_ascii_lowercase();
        let mode_lower = mode.trim().to_ascii_lowercase();
        if src_lower != "web" && src_lower != "drive" {
            return Err(NotebookError::InvalidInput(format!(
                "invalid research source '{source}'; use 'web' or 'drive'"
            )));
        }
        if mode_lower != "fast" && mode_lower != "deep" {
            return Err(NotebookError::InvalidInput(format!(
                "invalid research mode '{mode}'; use 'fast' or 'deep'"
            )));
        }
        if mode_lower == "deep" && src_lower == "drive" {
            return Err(NotebookError::InvalidInput(
                "deep research only supports 'web' sources; use mode='fast' for Drive".to_string(),
            ));
        }

        let source_code = if src_lower == "web" {
            RESEARCH_SOURCE_WEB
        } else {
            RESEARCH_SOURCE_DRIVE
        };
        let (rpc_key, rpc_id, params) = if mode_lower == "fast" {
            (
                "RPC_START_FAST_RESEARCH",
                RPC_START_FAST_RESEARCH,
                json!([[q, source_code], null, 1, notebook_id]),
            )
        } else {
            (
                "RPC_START_DEEP_RESEARCH",
                RPC_START_DEEP_RESEARCH,
                json!([null, [1], [q, source_code], RESEARCH_MODE_DEEP, notebook_id]),
            )
        };

        let raw = self
            .call_rpc(
                rpc_key,
                rpc_id,
                &params,
                &format!("/notebook/{notebook_id}"),
                None,
                false,
            )
            .await?
            .ok_or_else(|| {
                NotebookError::Http("start_research returned empty payload".to_string())
            })?;

        let arr = raw.as_array().ok_or_else(|| {
            NotebookError::Http("start_research returned unexpected non-array payload".to_string())
        })?;
        let task_id = arr
            .first()
            .and_then(Value::as_str)
            .ok_or_else(|| {
                NotebookError::Http("start_research response missing task_id".to_string())
            })?
            .to_string();
        let report_id = arr.get(1).and_then(Value::as_str).map(str::to_string);

        Ok(ResearchStartReceipt {
            task_id,
            report_id,
            notebook_id: notebook_id.to_string(),
            query: q.to_string(),
            source: src_lower,
            mode: mode_lower,
        })
    }

    /// Single non-blocking poll of research progress (`e3bVqc`).
    pub async fn poll_research(
        &self,
        notebook_id: &str,
        target_task_id: Option<&str>,
        target_query: Option<&str>,
    ) -> Result<ResearchPollResult, NotebookError> {
        let raw = self
            .call_rpc(
                "RPC_POLL_RESEARCH",
                RPC_POLL_RESEARCH,
                &json!([null, null, notebook_id]),
                &format!("/notebook/{notebook_id}"),
                None,
                true,
            )
            .await?;

        Ok(parse_research_poll_payload(
            notebook_id,
            raw.as_ref(),
            target_task_id,
            target_query,
        ))
    }

    /// Blocking poll with the 90-second `no_research` grace period for newly started tasks.
    pub async fn poll_research_until_complete(
        &self,
        notebook_id: &str,
        task_id: Option<&str>,
        query: Option<&str>,
        max_wait: Duration,
        poll_interval: Duration,
        no_research_grace: Duration,
    ) -> Result<ResearchPollResult, NotebookError> {
        let started = Instant::now();
        let deadline = started + max_wait;

        loop {
            let res = self.poll_research(notebook_id, task_id, query).await?;

            if !max_wait.is_zero()
                && task_id.is_some()
                && !no_research_grace.is_zero()
                && res.status == "no_research"
            {
                let now = Instant::now();
                let grace_deadline = started + no_research_grace;
                let cap = deadline.min(grace_deadline);
                if now < cap {
                    let wait = Duration::from_secs(NO_RESEARCH_RETRY_INTERVAL_SECONDS)
                        .min(poll_interval.max(Duration::from_secs(1)))
                        .min(cap.saturating_duration_since(now));
                    tokio::time::sleep(wait).await;
                    continue;
                }
            }

            if res.status != "in_progress" || max_wait.is_zero() {
                return Ok(res);
            }

            let now = Instant::now();
            if now >= deadline {
                return Ok(res);
            }
            let sleep_dur = poll_interval.min(deadline.saturating_duration_since(now));
            tokio::time::sleep(sleep_dur).await;
        }
    }

    /// Import discovered research sources via `LBwxtb`.
    ///
    /// Strictly non-idempotent: disables server-error replay (`allow_server_retry = false`)!
    pub async fn import_research_sources(
        &self,
        notebook_id: &str,
        task_id: &str,
        sources: &[ResearchDiscoveredSource],
    ) -> Result<Vec<AddedRemoteSource>, NotebookError> {
        if sources.is_empty() {
            return Ok(Vec::new());
        }

        let mut source_array = Vec::new();
        for src in sources {
            if src.result_type == RESULT_TYPE_DEEP_REPORT || src.url.trim().is_empty() {
                continue;
            }
            let title = if src.title.trim().is_empty() {
                "Untitled"
            } else {
                src.title.trim()
            };
            let entry = if src.result_type == 1 {
                json!([null, null, [src.url, title], null, null, null, null, null, null, null, 2])
            } else if let Some(doc_id) = extract_drive_id_from_url(&src.url) {
                let mime = match src.result_type {
                    3 => "application/vnd.google-apps.presentation",
                    8 => "application/vnd.google-apps.spreadsheet",
                    _ => "application/vnd.google-apps.document",
                };
                json!([[doc_id, mime, 1, title], null, null, null, null, null, null, null, null, null, 2])
            } else {
                json!([null, null, [src.url, title], null, null, null, null, null, null, null, 2])
            };
            source_array.push(entry);
        }

        if source_array.is_empty() {
            return Ok(Vec::new());
        }

        let params = json!([null, [1], task_id, notebook_id, source_array]);
        let raw = self
            .call_rpc(
                "RPC_IMPORT_RESEARCH",
                RPC_IMPORT_RESEARCH,
                &params,
                &format!("/notebook/{notebook_id}"),
                Some(Duration::from_secs(RESEARCH_IMPORT_TIMEOUT_SECS)),
                false,
            )
            .await?;

        Ok(parse_imported_research_sources(raw.as_ref()))
    }

    /// Import research sources protected by the durable `O_CREAT|O_EXCL` [`ResearchImportGuard`].
    pub async fn import_research_guarded(
        &self,
        notebook_id: &str,
        task_id: &str,
        cited_only: bool,
        source_indices: Option<&[usize]>,
    ) -> Result<GuardedImportOutcome<Vec<AddedRemoteSource>>, NotebookError> {
        let bundle = self.auth.load_or_resolve()?;
        let poll = self.poll_research(notebook_id, Some(task_id), None).await?;
        if poll.status == "no_research" {
            return Err(NotebookError::NotFound {
                entity: "research_task",
                id: task_id.to_string(),
            });
        }
        let filtered = filter_sources_for_import(&poll.sources, &poll.report, cited_only, source_indices);
        let guard = ResearchImportGuard::open(self.config.home_dir.as_deref());
        let effective_task = poll.task_id.as_deref().unwrap_or(task_id).to_string();

        let outcome = guard
            .execute_once(
                &bundle.profile,
                bundle.is_env_auth,
                notebook_id,
                task_id,
                || async move {
                    self.import_research_sources(notebook_id, &effective_task, &filtered)
                        .await
                },
            )
            .await;
        Ok(outcome)
    }
}

fn extract_drive_id_from_url(url: &str) -> Option<String> {
    let (_, after) = url.split_once("id=")?;
    let id = after.split('&').next()?.trim();
    (!id.is_empty()).then(|| id.to_string())
}

fn parse_research_poll_payload(
    notebook_id: &str,
    raw: Option<&Value>,
    target_task_id: Option<&str>,
    target_query: Option<&str>,
) -> ResearchPollResult {
    let empty = || ResearchPollResult {
        status: "no_research".to_string(),
        notebook_id: notebook_id.to_string(),
        task_id: None,
        query: String::new(),
        source_type: "web".to_string(),
        mode: "fast".to_string(),
        sources: Vec::new(),
        source_count: 0,
        summary: String::new(),
        report: String::new(),
        provenance: TrustProvenance::remote_notebooklm("batchexecute:e3bVqc"),
    };

    let Some(outer) = raw.and_then(Value::as_array) else {
        return empty();
    };
    if outer.is_empty() {
        return empty();
    }
    let task_rows = outer
        .first()
        .and_then(Value::as_array)
        .filter(|first| first.first().is_some_and(Value::is_array))
        .unwrap_or(outer);

    let mut tasks = Vec::new();
    for task_val in task_rows {
        let Some(row) = task_val.as_array() else {
            continue;
        };
        if row.len() < 2 {
            continue;
        }
        let Some(tid) = row.first().and_then(Value::as_str) else {
            continue;
        };
        let Some(info) = row.get(1).and_then(Value::as_array) else {
            continue;
        };

        let query_info = info.get(1).and_then(Value::as_array);
        let query_text = query_info
            .and_then(|qi| qi.first())
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let src_code = query_info
            .and_then(|qi| qi.get(1))
            .and_then(Value::as_i64)
            .unwrap_or(1);
        let research_mode = info.get(2).and_then(Value::as_i64).unwrap_or(1);
        let sources_and_summary = info.get(3).and_then(Value::as_array);
        let status_code = info.get(4).and_then(Value::as_i64);

        let raw_sources = sources_and_summary
            .and_then(|s| s.first())
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let summary = sources_and_summary
            .and_then(|s| s.get(1))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();

        let mut report = String::new();
        for s in raw_sources {
            if let Some(rep) = s
                .as_array()
                .and_then(|a| a.get(6))
                .and_then(Value::as_array)
                .and_then(|r| r.first())
                .and_then(Value::as_str)
            {
                report = rep.to_string();
                break;
            }
        }

        let parsed_sources = parse_discovered_sources(raw_sources);
        let annotated = annotate_cited_sources(parsed_sources, &report);
        let source_count = annotated.len();
        let status = if matches!(status_code, Some(2 | 6)) {
            "completed"
        } else {
            "in_progress"
        };

        tasks.push(ResearchPollResult {
            status: status.to_string(),
            notebook_id: notebook_id.to_string(),
            task_id: Some(tid.to_string()),
            query: query_text,
            source_type: if src_code == 1 { "web" } else { "drive" }.to_string(),
            mode: if research_mode == 5 { "deep" } else { "fast" }.to_string(),
            sources: annotated,
            source_count,
            summary,
            report,
            provenance: TrustProvenance::remote_notebooklm("batchexecute:e3bVqc"),
        });
    }

    if tasks.is_empty() {
        return empty();
    }

    if let Some(tid) = target_task_id {
        if let Some(found) = tasks.iter().find(|t| t.task_id.as_deref() == Some(tid)) {
            return found.clone();
        }
        if let Some(q) = target_query {
            if let Some(found) = tasks.iter().find(|t| t.query.eq_ignore_ascii_case(q)) {
                return found.clone();
            }
        }
        if tasks.len() == 1 {
            return tasks.remove(0);
        }
        if let Some(in_prog) = tasks.iter().find(|t| t.status == "in_progress") {
            return in_prog.clone();
        }
        return tasks.remove(0);
    }

    if let Some(q) = target_query {
        if let Some(found) = tasks.iter().find(|t| t.query.eq_ignore_ascii_case(q)) {
            return found.clone();
        }
    }

    tasks.remove(0)
}

fn parse_discovered_sources(raw_sources: &[Value]) -> Vec<ResearchDiscoveredSource> {
    let mut out = Vec::new();
    for (idx, val) in raw_sources.iter().enumerate() {
        let Some(arr) = val.as_array() else {
            continue;
        };
        if arr.len() < 2 {
            continue;
        }
        if arr[0].is_null() {
            if let Some(title) = arr.get(1).and_then(Value::as_str) {
                let rt = arr
                    .get(3)
                    .and_then(Value::as_i64)
                    .and_then(|n| i32::try_from(n).ok())
                    .unwrap_or(RESULT_TYPE_DEEP_REPORT);
                out.push(ResearchDiscoveredSource {
                    index: idx,
                    url: String::new(),
                    title: title.to_string(),
                    description: String::new(),
                    result_type: rt,
                    result_type_name: RESULT_TYPES.get_name(Some(rt)).to_string(),
                    cited: false,
                });
            }
        } else {
            let url = arr.first().and_then(Value::as_str).unwrap_or("").to_string();
            let title = arr.get(1).and_then(Value::as_str).unwrap_or("").to_string();
            let desc = arr.get(2).and_then(Value::as_str).unwrap_or("").to_string();
            let rt = arr
                .get(3)
                .and_then(Value::as_i64)
                .and_then(|n| i32::try_from(n).ok())
                .unwrap_or(1);
            out.push(ResearchDiscoveredSource {
                index: idx,
                url,
                title,
                description: desc,
                result_type: rt,
                result_type_name: RESULT_TYPES.get_name(Some(rt)).to_string(),
                cited: false,
            });
        }
    }
    out
}

fn parse_imported_research_sources(raw: Option<&Value>) -> Vec<AddedRemoteSource> {
    let Some(outer) = raw.and_then(Value::as_array) else {
        return Vec::new();
    };
    let rows = outer
        .first()
        .and_then(Value::as_array)
        .filter(|first| first.first().is_some_and(Value::is_array))
        .unwrap_or(outer);

    let mut out = Vec::new();
    for item in rows {
        let Some(row) = item.as_array() else {
            continue;
        };
        let Some(id) = row
            .first()
            .and_then(|v| {
                v.as_str()
                    .or_else(|| v.as_array().and_then(|a| a.first()).and_then(Value::as_str))
            })
        else {
            continue;
        };
        let title = row
            .get(1)
            .and_then(Value::as_str)
            .unwrap_or("Untitled")
            .to_string();
        out.push(AddedRemoteSource {
            id: id.to_string(),
            title,
            status: Some("imported".to_string()),
        });
    }
    out
}
