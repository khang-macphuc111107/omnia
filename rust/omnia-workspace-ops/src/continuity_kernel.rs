//! Pure-Rust, zero-new-dependency, `0`-unsafe Long-Horizon Continuity Kernel:
//!
//! 1. **Layer 1 — LSM Hierarchical Context-Memory Kernel** (`.agents/continuity/lsm_blocks.json`
//!    + reversible SHA-256 verified raw store `.agents/continuity/raw/<id>.txt`):
//!    - Monotonic never-reused `mNNNNN` block IDs across `L0_RAW | L1_CAPTURE | L2_DISTILL | L3_CONDENSE`
//!    - Deterministic `crush_payload` (`json-fold`, `code-trim`, `log-select`, `auto`)
//!    - Deterministic `exact_anchors` extraction + hybrid exact-needle / anchor / BM25 search
//!      closing verbatim needle collapse under prose folding
//! 2. **Layer 2 — CAS-Leased Multi-Agent Task Graph, Bi-Temporal Decisions & Cold-Start Hydrator**
//!    (`.agents/continuity/task_graph.json`):
//!    - Strict Compare-And-Swap (`expected_version`) preventing silent last-writer-wins overwrites
//!    - Dependency-gated claiming, TTL leases, disjoint `owned_paths` collision rejection,
//!      receipt-gated completion, and bi-temporal `[valid_from_epoch, invalid_at_epoch]` decisions
//!    - Deterministic `<= 2,560 B` (`MAX_HYDRATION_BRIEF_BYTES`) Cold-Start Resume Brief compiler
//! 3. **Layer 3 — Evidence-Gated Memory-to-Skill Promotion Gate**:
//!    - Enforces slug hygiene, non-shadowing of built-in commands (`"learn"`), concrete proof
//!      receipts, positive utility (`helpful > 0 && harmful <= helpful`), valid YAML frontmatter,
//!      `<= 32 KiB` size ceiling, zero secrets/OAuth/personal paths, and zero slop placeholders.

use crate::path_guard::is_reparse_point_metadata;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Hard byte ceiling for the deterministically compiled Cold-Start Session Hydration Brief.
pub const MAX_HYDRATION_BRIEF_BYTES: usize = 2_560;
/// Relative directory inside a workspace holding canonical continuity SSOT files.
pub const CONTINUITY_DIR_REL: &str = ".agents/continuity";
/// Relative path to the LSM block index JSON inside a workspace.
pub const LSM_BLOCKS_FILE_REL: &str = ".agents/continuity/lsm_blocks.json";
/// Relative path to the CAS-leased task graph and bi-temporal decision ledger.
pub const TASK_GRAPH_FILE_REL: &str = ".agents/continuity/task_graph.json";
/// Hard cap on a single raw LSM context block payload (`4 MiB`).
pub const MAX_RAW_BLOCK_BYTES: usize = 4 * 1024 * 1024;
/// Hard ceiling on a candidate `SKILL.md` draft evaluated for promotion (`32 KiB`).
pub const MAX_SKILL_DRAFT_BYTES: usize = 32 * 1024;

static TMP_FILE_COUNTER: AtomicU64 = AtomicU64::new(1);

// =========================================================================
// Public Data Contracts (All camelCase JSON-ready)
// =========================================================================

/// Single hierarchical LSM context-memory block (`m00001..`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LsmBlock {
    pub id: String,
    #[serde(default)]
    pub label: String,
    pub tier: String,
    pub sha256: String,
    pub created_epoch: u64,
    pub token_estimate: usize,
    pub raw_bytes: usize,
    pub summary: String,
    pub raw_content: Option<String>,
    pub parent_ids: Vec<String>,
    pub tags: Vec<String>,
    pub exact_anchors: Vec<String>,
    pub crush_mode: Option<String>,
}

/// Result envelope returned by [`compress_context_block`] and [`fold_context_blocks`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LsmCompressResult {
    pub ok: bool,
    pub block: LsmBlock,
    pub raw_path: String,
    pub next_index: u64,
    pub total_blocks: usize,
    pub compressed_bytes: usize,
    pub compression_ratio: f64,
}

/// Result envelope returned by [`decompress_context_block`] with SHA-256 verification proof.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LsmDecompressResult {
    pub ok: bool,
    pub block_id: String,
    pub label: String,
    pub tier: String,
    pub sha256: String,
    pub sha256_verified: bool,
    pub raw_bytes: usize,
    pub raw_content: String,
    pub exact_anchors: Vec<String>,
}

/// Single ranked search hit returned by [`search_context_blocks`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LsmSearchHit {
    pub block_id: String,
    pub label: String,
    pub tier: String,
    pub match_kind: String,
    pub score: f64,
    pub summary: String,
    pub matched_anchors: Vec<String>,
    pub snippet: Option<String>,
}

/// Hybrid exact-needle + anchor + summary search result envelope.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LsmSearchResult {
    pub query: String,
    pub total_hits: usize,
    pub hits: Vec<LsmSearchHit>,
}

/// CAS-leased multi-agent task node stored in `.agents/continuity/task_graph.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContinuityTask {
    pub id: String,
    pub title: String,
    pub status: String,
    pub owner: Option<String>,
    pub lease_expires_epoch: Option<u64>,
    pub owned_paths: Vec<String>,
    pub depends_on: Vec<String>,
    pub evidence_receipts: Vec<String>,
    pub updated_epoch: u64,
}

/// Bi-temporal architectural or operational decision (`[valid_from_epoch, invalid_at_epoch]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BiTemporalDecision {
    pub id: String,
    pub summary: String,
    pub rationale: String,
    pub valid_from_epoch: u64,
    pub invalid_at_epoch: Option<u64>,
    pub superseded_by: Option<String>,
}

/// Receipt returned by CAS-guarded task graph and decision mutations.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskGraphMutationResult {
    pub ok: bool,
    pub action: String,
    pub head_version: u64,
    pub task: Option<ContinuityTask>,
    pub decision: Option<BiTemporalDecision>,
}

/// Per-tier LSM block breakdown.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TierCounts {
    #[serde(rename = "L0_RAW")]
    pub l0_raw: usize,
    #[serde(rename = "L1_CAPTURE")]
    pub l1_capture: usize,
    #[serde(rename = "L2_DISTILL")]
    pub l2_distill: usize,
    #[serde(rename = "L3_CONDENSE")]
    pub l3_condense: usize,
}

/// Per-status continuity task breakdown.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskCounts {
    pub pending: usize,
    #[serde(rename = "in_progress")]
    pub in_progress: usize,
    pub verified: usize,
    pub blocked: usize,
    pub cancelled: usize,
}

/// Deterministically compiled `<= 2,560 B` Cold-Start Session Resume Brief.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionHydrationBrief {
    pub brief_markdown: String,
    pub brief_bytes: usize,
    pub max_brief_bytes: usize,
    pub head_version: u64,
    pub ready_tasks: Vec<String>,
    pub active_claims: Vec<String>,
    pub active_decisions: Vec<String>,
    pub lsm_block_count: usize,
    pub total_raw_bytes: usize,
    pub total_compressed_bytes: usize,
    pub compression_ratio: f64,
    pub prefix0_invariant: bool,
}

/// Live aggregate continuity status across LSM context blocks and CAS task graph.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContinuityStatusReport {
    pub head_version: u64,
    pub lsm_block_count: usize,
    pub tier_counts: TierCounts,
    pub total_raw_bytes: usize,
    pub total_compressed_bytes: usize,
    pub compression_ratio: f64,
    pub task_counts: TaskCounts,
    pub active_decisions: usize,
    pub total_decisions: usize,
    pub prefix0_invariant: bool,
}

/// Verdict returned by [`evaluate_skill_promotion`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillPromotionVerdict {
    pub eligible: bool,
    pub score: u32,
    pub passed_gates: Vec<String>,
    pub failed_gates: Vec<String>,
    pub recommendation: String,
}

// =========================================================================
// Internal Persisted Stores
// =========================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LsmBlockStore {
    schema_version: u32,
    next_index: u64,
    blocks: Vec<LsmBlock>,
}

impl Default for LsmBlockStore {
    fn default() -> Self {
        Self {
            schema_version: 1,
            next_index: 1,
            blocks: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TaskGraphStore {
    schema_version: u32,
    head_version: u64,
    tasks: Vec<ContinuityTask>,
    decisions: Vec<BiTemporalDecision>,
}

impl Default for TaskGraphStore {
    fn default() -> Self {
        Self {
            schema_version: 1,
            head_version: 0,
            tasks: Vec::new(),
            decisions: Vec::new(),
        }
    }
}

// =========================================================================
// Layer 1: Deterministic Crush, Anchor Extraction & LSM Context-Memory Kernel
// =========================================================================

/// Deterministically compresses a text payload under `"json-fold"`, `"code-trim"`,
/// `"log-select"`, or `"auto"` mode (zero randomness, KV-cache stable).
#[must_use]
pub fn crush_payload(text: &str, mode: &str) -> String {
    let normalized = text.replace("\r\n", "\n");
    let effective = match mode.trim().to_ascii_lowercase().as_str() {
        "json-fold" | "json_fold" | "json" => "json-fold",
        "code-trim" | "code_trim" | "code" => "code-trim",
        "log-select" | "log_select" | "log" => "log-select",
        _ => detect_auto_crush_mode(&normalized),
    };
    match effective {
        "json-fold" => crush_json_fold(&normalized),
        "code-trim" => crush_code_trim(&normalized),
        "log-select" => crush_log_select(&normalized),
        _ => crush_prose_compact(&normalized),
    }
}

fn detect_auto_crush_mode(text: &str) -> &'static str {
    let trimmed = text.trim();
    if ((trimmed.starts_with('{') && trimmed.ends_with('}'))
        || (trimmed.starts_with('[') && trimmed.ends_with(']')))
        && serde_json::from_str::<Value>(trimmed).is_ok()
    {
        return "json-fold";
    }
    let lines: Vec<&str> = text.lines().collect();
    let log_hits = lines
        .iter()
        .filter(|l| {
            let up = l.to_ascii_uppercase();
            up.contains("ERROR")
                || up.contains("FAIL")
                || up.contains("WARN")
                || up.contains("TRACEBACK")
                || l.contains("test result:")
                || l.contains("exit_code")
        })
        .count();
    if log_hits >= 2 || (lines.len() >= 12 && log_hits >= 1) {
        return "log-select";
    }
    let code_hits = lines
        .iter()
        .filter(|l| {
            let t = l.trim_start();
            t.starts_with("fn ")
                || t.starts_with("pub fn ")
                || t.starts_with("struct ")
                || t.starts_with("pub struct ")
                || t.starts_with("function ")
                || t.starts_with("class ")
                || t.starts_with("def ")
                || t.starts_with("import ")
                || t.starts_with("use ")
        })
        .count();
    if code_hits >= 2 {
        return "code-trim";
    }
    "prose"
}

fn crush_json_fold(text: &str) -> String {
    let Ok(val) = serde_json::from_str::<Value>(text.trim()) else {
        return crush_prose_compact(text);
    };
    if let Value::Array(ref items) = val {
        if items.len() >= 3 && items.iter().all(Value::is_object) {
            let mut common = Map::new();
            if let Some(Value::Object(first)) = items.first() {
                for (k, v) in first {
                    let all_match = items[1..]
                        .iter()
                        .all(|row| row.as_object().and_then(|m| m.get(k)) == Some(v));
                    if all_match {
                        common.insert(k.clone(), v.clone());
                    }
                }
            }
            if !common.is_empty() {
                let mut rows = Vec::with_capacity(items.len());
                for item in items {
                    if let Value::Object(map) = item {
                        let mut delta = Map::new();
                        for (k, v) in map {
                            if !common.contains_key(k) {
                                delta.insert(k.clone(), v.clone());
                            }
                        }
                        rows.push(Value::Object(delta));
                    }
                }
                let folded = serde_json::json!({
                    "__omniaCrush": "json-fold",
                    "count": items.len(),
                    "common": Value::Object(common),
                    "rows": rows,
                });
                if let Ok(compact) = serde_json::to_string(&folded) {
                    if compact.len() < text.len() {
                        return compact;
                    }
                }
            }
        }
    }
    serde_json::to_string(&val).unwrap_or_else(|_| text.trim().to_string())
}

fn crush_code_trim(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let mut out = String::with_capacity(text.len());
    let mut i = 0usize;
    let mut in_str: Option<char> = None;

    while i < n {
        let c = chars[i];
        if let Some(q) = in_str {
            out.push(c);
            if c == '\\' && i + 1 < n {
                i += 1;
                out.push(chars[i]);
            } else if c == q {
                in_str = None;
            }
            i += 1;
            continue;
        }
        if c == '"' || c == '\'' || c == '`' {
            in_str = Some(c);
            out.push(c);
            i += 1;
            continue;
        }
        if c == '/' && i + 1 < n && chars[i + 1] == '/' {
            while i < n && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && i + 1 < n && chars[i + 1] == '*' {
            let start_pos = i;
            i += 2;
            let mut closed = false;
            while i + 1 < n {
                if chars[i] == '*' && chars[i + 1] == '/' {
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                // Fail open on unterminated block comment.
                for &rem in &chars[start_pos..] {
                    out.push(rem);
                }
                break;
            }
            continue;
        }
        out.push(c);
        i += 1;
    }

    // Fail open on unterminated string literal.
    if in_str.is_some() {
        return text.trim().to_string();
    }

    let mut lines = Vec::new();
    let mut prev_blank = false;
    for line in out.lines() {
        let trimmed_end = line.trim_end();
        if trimmed_end.trim().is_empty() {
            if !prev_blank && !lines.is_empty() {
                lines.push(String::new());
            }
            prev_blank = true;
        } else {
            lines.push(trimmed_end.to_string());
            prev_blank = false;
        }
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines.join("\n")
}

fn is_critical_log_line(line: &str) -> bool {
    let up = line.to_ascii_uppercase();
    up.contains("ERROR")
        || up.contains("FAIL")
        || up.contains("PANIC")
        || up.contains("FATAL")
        || up.contains("EXCEPTION")
        || up.contains("ASSERTION")
        || up.contains("TRACEBACK")
        || line.contains("error[")
        || line.contains("test result:")
        || line.contains("exit_code")
}

fn crush_log_select(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    if lines.len() <= 8 {
        return lines
            .into_iter()
            .map(str::trim_end)
            .collect::<Vec<_>>()
            .join("\n");
    }

    let mut out = Vec::new();
    let mut seen_errors = BTreeSet::new();
    let mut seen_warns = BTreeSet::new();
    let mut omitted = 0usize;
    let total = lines.len();

    let flush_omitted = |buf: &mut Vec<String>, count: &mut usize| {
        if *count > 0 {
            buf.push(format!("[{} lines omitted]", *count));
            *count = 0;
        }
    };

    for (idx, raw_line) in lines.iter().enumerate() {
        let line = raw_line.trim_end();
        let is_edge = idx < 2 || idx + 3 >= total;
        if is_critical_log_line(line) {
            // Invariant: EVERY distinct ERROR/FAIL line is preserved verbatim!
            if seen_errors.insert(line.to_string()) || is_edge {
                flush_omitted(&mut out, &mut omitted);
                out.push(line.to_string());
            } else {
                omitted += 1;
            }
        } else if line.to_ascii_uppercase().contains("WARN") {
            if seen_warns.insert(line.to_string()) {
                flush_omitted(&mut out, &mut omitted);
                out.push(line.to_string());
            } else {
                omitted += 1;
            }
        } else if is_edge && !line.trim().is_empty() {
            flush_omitted(&mut out, &mut omitted);
            out.push(line.to_string());
        } else {
            omitted += 1;
        }
    }
    flush_omitted(&mut out, &mut omitted);
    out.join("\n")
}

fn crush_prose_compact(text: &str) -> String {
    let mut out = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if !trimmed.is_empty() {
            out.push(trimmed);
        }
    }
    let joined = out.join("\n");
    if joined.len() <= 1_200 {
        return joined;
    }
    let head_end = floor_utf8_boundary(&joined, 700);
    let tail_start = ceil_utf8_boundary(&joined, joined.len().saturating_sub(420));
    if tail_start <= head_end {
        return joined;
    }
    format!(
        "{}\n[... {} bytes folded ...]\n{}",
        &joined[..head_end],
        tail_start - head_end,
        &joined[tail_start..]
    )
}

/// Deterministically extracts verbatim anchors (file paths, 7..40-hex SHAs, `DOD-`/`REQ-`/`STEER-`
/// IDs, error codes, and numbers with units) so exact needles survive semantic folding.
#[must_use]
pub fn extract_exact_anchors(text: &str) -> Vec<String> {
    let mut anchors = BTreeSet::new();
    let tokens: Vec<&str> = text.split_whitespace().collect();

    for (idx, raw_tok) in tokens.iter().enumerate() {
        let tok = raw_tok.trim_matches(|c: char| {
            matches!(
                c,
                ',' | ';' | '(' | ')' | '[' | ']' | '{' | '}' | '"' | '\'' | '`' | '<' | '>'
            )
        });
        let tok = tok.trim_end_matches(['.', ':']);
        if tok.is_empty() || tok.len() > 160 {
            continue;
        }

        // 1. Governance & tracking IDs (DOD-01, REQ-V5-22, STEER-32, AUD-29, INT-06, TRK-06)
        let up = tok.to_ascii_uppercase();
        if (up.starts_with("DOD-")
            || up.starts_with("REQ-")
            || up.starts_with("STEER-")
            || up.starts_with("AUD-")
            || up.starts_with("INT-")
            || up.starts_with("TRK-")
            || up.starts_with("ROOT-")
            || up.starts_with("PRODUCT-"))
            && tok.len() >= 5
            && tok.chars().any(|c| c.is_ascii_digit())
        {
            anchors.insert(tok.to_string());
        }

        // 2. Monotonic LSM refs (`m00001`)
        if is_valid_block_id(tok) {
            anchors.insert(tok.to_string());
        }

        // 3. Error / status codes (`E0308`, `0x...`, `ERR_*`, `HTTP_403`)
        if (tok.starts_with('E')
            && tok.len() == 5
            && tok[1..].chars().all(|c| c.is_ascii_digit()))
            || (tok.starts_with("0x")
                && tok.len() >= 4
                && tok.len() <= 18
                && tok[2..].chars().all(|c| c.is_ascii_hexdigit()))
        {
            anchors.insert(tok.to_string());
        }

        // 4. Git commit / digest hex SHAs (`7..=40` lowercase hex with at least 1 digit & 1 a-f)
        if (7..=40).contains(&tok.len())
            && tok
                .chars()
                .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
            && tok.chars().any(|c| c.is_ascii_digit())
            && tok.chars().any(|c| ('a'..='f').contains(&c))
        {
            anchors.insert(tok.to_string());
        }

        // 5. File paths (contains `/` or `\` with known source/doc/config extension)
        if (tok.contains('/') || tok.contains('\\'))
            && !tok.starts_with("http://")
            && !tok.starts_with("https://")
            && !contains_personal_path(tok)
        {
            let norm = tok.replace('\\', "/");
            if has_anchor_file_ext(&norm) {
                anchors.insert(norm);
            }
        } else if has_anchor_file_ext(tok) && tok.contains('.') && !tok.starts_with('.') {
            anchors.insert(tok.to_string());
        }

        // 6. Numbers with units (`13.61 MiB`, `2560 B`, `94.2%`, `15ms`, `50K`)
        if tok.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            if tok.ends_with('%')
                || tok.ends_with("ms")
                || tok.ends_with("MiB")
                || tok.ends_with("GiB")
                || tok.ends_with("KB")
                || tok.ends_with("KiB")
                || tok.ends_with("MB")
                || tok.ends_with("GB")
            {
                anchors.insert(tok.to_string());
            } else if let Some(next_raw) = tokens.get(idx + 1) {
                let unit = next_raw.trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '/' && c != '%');
                if matches!(
                    unit,
                    "B" | "KB"
                        | "KiB"
                        | "MB"
                        | "MiB"
                        | "GB"
                        | "GiB"
                        | "TB"
                        | "ms"
                        | "s"
                        | "MB/s"
                        | "Gbps"
                        | "Mbps"
                        | "tok"
                        | "tokens"
                ) {
                    anchors.insert(format!("{tok} {unit}"));
                }
            }
        }

        if anchors.len() >= 48 {
            break;
        }
    }

    anchors.into_iter().take(48).collect()
}

fn has_anchor_file_ext(path: &str) -> bool {
    let base = path.split([':', '#']).next().unwrap_or(path);
    let low = base.to_ascii_lowercase();
    [
        ".rs", ".ts", ".tsx", ".js", ".mjs", ".py", ".json", ".toml", ".md", ".css", ".html",
        ".ps1", ".sql", ".yaml", ".yml", ".exe", ".dll", ".wasm",
    ]
    .iter()
    .any(|ext| low.ends_with(ext))
}

/// Validates strict monotonic LSM block ID syntax (`^m[0-9]{5,}$`), preventing path traversal.
#[must_use]
pub fn is_valid_block_id(id: &str) -> bool {
    let bytes = id.as_bytes();
    bytes.len() >= 6 && bytes[0] == b'm' && bytes[1..].iter().all(u8::is_ascii_digit)
}

fn normalize_lsm_tier(raw: &str) -> Result<&'static str, String> {
    match raw.trim().to_ascii_uppercase().as_str() {
        "L0" | "L0_RAW" | "RAW" => Ok("L0_RAW"),
        "L1" | "L1_CAPTURE" | "CAPTURE" => Ok("L1_CAPTURE"),
        "L2" | "L2_DISTILL" | "DISTILL" => Ok("L2_DISTILL"),
        "L3" | "L3_CONDENSE" | "CONDENSE" => Ok("L3_CONDENSE"),
        other => Err(format!(
            "invalid LSM tier '{other}': expected L0_RAW, L1_CAPTURE, L2_DISTILL, or L3_CONDENSE"
        )),
    }
}

/// Compresses and persists a context block under `.agents/continuity/lsm_blocks.json`
/// with byte-exact SHA-256 verified raw backup at `.agents/continuity/raw/<id>.txt`.
pub fn compress_context_block(
    workspace: &Path,
    label: &str,
    raw_text: &str,
    tier: &str,
    tags: &[String],
    crush_mode: Option<&str>,
) -> Result<LsmCompressResult, String> {
    if raw_text.is_empty() {
        return Err("raw_text must not be empty".to_string());
    }
    if raw_text.len() > MAX_RAW_BLOCK_BYTES {
        return Err(format!(
            "raw_text exceeds safety cap ({} > {MAX_RAW_BLOCK_BYTES} bytes)",
            raw_text.len()
        ));
    }
    let canonical_tier = normalize_lsm_tier(tier)?;
    let (cont_dir, raw_dir) = ensure_continuity_dirs(workspace)?;
    let mut store = load_lsm_store(&cont_dir)?;

    let block_num = store.next_index.max(1);
    let block_id = format!("m{block_num:05}");
    store.next_index = block_num.saturating_add(1);

    let sha256 = sha256_hex(raw_text.as_bytes());
    let effective_mode = crush_mode.unwrap_or("auto").trim();
    let crushed = crush_payload(raw_text, effective_mode);
    let summary = bound_summary(&crushed, 1_600);
    let exact_anchors = extract_exact_anchors(raw_text);

    // Extract optional explicit `parent:mNNNNN` tags cleanly for L2/L3 folding lineage.
    let mut parent_ids = Vec::new();
    let mut clean_tags = Vec::new();
    for t in tags {
        let trimmed = t.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(pid) = trimmed.strip_prefix("parent:") {
            if is_valid_block_id(pid) && !parent_ids.iter().any(|x| x == pid) {
                parent_ids.push(pid.to_string());
                continue;
            }
        }
        if !clean_tags.iter().any(|x| x == trimmed) {
            clean_tags.push(trimmed.to_string());
        }
    }

    let raw_file = raw_dir.join(format!("{block_id}.txt"));
    write_bytes_atomic(&raw_file, raw_text.as_bytes())?;

    let block = LsmBlock {
        id: block_id.clone(),
        label: if label.trim().is_empty() {
            block_id.clone()
        } else {
            label.trim().to_string()
        },
        tier: canonical_tier.to_string(),
        sha256,
        created_epoch: now_epoch_secs(),
        token_estimate: raw_text.len().div_ceil(4),
        raw_bytes: raw_text.len(),
        summary: summary.clone(),
        raw_content: None,
        parent_ids,
        tags: clean_tags,
        exact_anchors,
        crush_mode: Some(effective_mode.to_string()),
    };

    store.blocks.push(block.clone());
    save_lsm_store(&cont_dir, &store)?;

    let compressed_bytes = summary.len();
    let compression_ratio = compute_compression_ratio(raw_text.len(), compressed_bytes);

    Ok(LsmCompressResult {
        ok: true,
        block,
        raw_path: format!("{CONTINUITY_DIR_REL}/raw/{block_id}.txt"),
        next_index: store.next_index,
        total_blocks: store.blocks.len(),
        compressed_bytes,
        compression_ratio,
    })
}

/// Folds multiple existing child block IDs into a higher-tier `L2_DISTILL` or `L3_CONDENSE` block,
/// inheriting their exact anchors and persisting a reversible SHA-256 verified payload.
pub fn fold_context_blocks(
    workspace: &Path,
    label: &str,
    parent_ids: &[String],
    target_tier: &str,
    summary_override: Option<&str>,
    tags: &[String],
) -> Result<LsmCompressResult, String> {
    if parent_ids.is_empty() {
        return Err("fold_context_blocks requires at least one parent block ID".to_string());
    }
    let canonical_tier = normalize_lsm_tier(target_tier)?;
    if canonical_tier != "L2_DISTILL" && canonical_tier != "L3_CONDENSE" {
        return Err(format!(
            "fold_context_blocks target_tier must be L2_DISTILL or L3_CONDENSE, got {canonical_tier}"
        ));
    }
    let (cont_dir, raw_dir) = ensure_continuity_dirs(workspace)?;
    let mut store = load_lsm_store(&cont_dir)?;

    let mut combined_raw = String::new();
    let mut merged_anchors = BTreeSet::new();
    let mut valid_parents = Vec::new();
    let mut total_child_raw_bytes = 0usize;

    for pid in parent_ids {
        if !is_valid_block_id(pid) {
            return Err(format!("invalid_block_id: '{pid}'"));
        }
        let child = store
            .blocks
            .iter()
            .find(|b| b.id == *pid)
            .ok_or_else(|| format!("block_not_found: '{pid}'"))?;
        valid_parents.push(child.id.clone());
        total_child_raw_bytes = total_child_raw_bytes.saturating_add(child.raw_bytes);
        for a in &child.exact_anchors {
            merged_anchors.insert(a.clone());
        }
        if !combined_raw.is_empty() {
            combined_raw.push('\n');
        }
        let _ = writeln!(combined_raw, "[{}|{}|{}] {}", child.id, child.tier, child.label, child.summary);
    }

    let block_num = store.next_index.max(1);
    let block_id = format!("m{block_num:05}");
    store.next_index = block_num.saturating_add(1);

    let summary = match summary_override.map(str::trim).filter(|s| !s.is_empty()) {
        Some(custom) => bound_summary(custom, 1_600),
        None => bound_summary(&crush_prose_compact(&combined_raw), 1_600),
    };
    let sha256 = sha256_hex(combined_raw.as_bytes());
    let raw_file = raw_dir.join(format!("{block_id}.txt"));
    write_bytes_atomic(&raw_file, combined_raw.as_bytes())?;

    let mut clean_tags: Vec<String> = tags
        .iter()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .collect();
    clean_tags.sort();
    clean_tags.dedup();

    let block = LsmBlock {
        id: block_id.clone(),
        label: if label.trim().is_empty() {
            format!("fold-{block_id}")
        } else {
            label.trim().to_string()
        },
        tier: canonical_tier.to_string(),
        sha256,
        created_epoch: now_epoch_secs(),
        token_estimate: combined_raw.len().div_ceil(4),
        raw_bytes: combined_raw.len(),
        summary: summary.clone(),
        raw_content: None,
        parent_ids: valid_parents,
        tags: clean_tags,
        exact_anchors: merged_anchors.into_iter().take(48).collect(),
        crush_mode: Some("fold".to_string()),
    };

    store.blocks.push(block.clone());
    save_lsm_store(&cont_dir, &store)?;

    let compressed_bytes = summary.len();
    let denom = total_child_raw_bytes.max(combined_raw.len());
    let compression_ratio = compute_compression_ratio(denom, compressed_bytes);

    Ok(LsmCompressResult {
        ok: true,
        block,
        raw_path: format!("{CONTINUITY_DIR_REL}/raw/{block_id}.txt"),
        next_index: store.next_index,
        total_blocks: store.blocks.len(),
        compressed_bytes,
        compression_ratio,
    })
}

/// Restores 100% byte-exact original content for a monotonic `mNNNNN` block ID and verifies SHA-256.
pub fn decompress_context_block(
    workspace: &Path,
    block_id: &str,
) -> Result<LsmDecompressResult, String> {
    if !is_valid_block_id(block_id) {
        return Err(format!(
            "invalid_block_id: '{block_id}' must match ^m[0-9]{{5,}}$"
        ));
    }
    let cont_dir = continuity_dir_path(workspace);
    let store = load_lsm_store(&cont_dir)?;
    let block = store
        .blocks
        .iter()
        .find(|b| b.id == block_id)
        .ok_or_else(|| format!("block_not_found: '{block_id}'"))?;

    let raw_bytes = if let Some(ref inline) = block.raw_content {
        inline.as_bytes().to_vec()
    } else {
        let raw_file = cont_dir.join("raw").join(format!("{block_id}.txt"));
        let meta = fs::symlink_metadata(&raw_file)
            .map_err(|e| format!("raw_payload_missing for '{block_id}': {e}"))?;
        if is_reparse_point_metadata(&meta) || !meta.is_file() {
            return Err(format!(
                "unsafe_raw_payload: '{block_id}' is not a regular file"
            ));
        }
        fs::read(&raw_file).map_err(|e| format!("failed reading raw payload '{block_id}': {e}"))?
    };

    let actual_sha = sha256_hex(&raw_bytes);
    if !actual_sha.eq_ignore_ascii_case(&block.sha256) {
        return Err(format!(
            "sha256_mismatch for '{block_id}': expected={} actual={actual_sha}",
            block.sha256
        ));
    }
    let raw_content = String::from_utf8(raw_bytes)
        .map_err(|e| format!("raw payload for '{block_id}' is not valid UTF-8: {e}"))?;

    Ok(LsmDecompressResult {
        ok: true,
        block_id: block.id.clone(),
        label: block.label.clone(),
        tier: block.tier.clone(),
        sha256: actual_sha,
        sha256_verified: true,
        raw_bytes: raw_content.len(),
        raw_content,
        exact_anchors: block.exact_anchors.clone(),
    })
}

/// Hybrid exact-needle + anchor + lexical BM25 search across LSM blocks and raw payloads.
#[must_use]
pub fn search_context_blocks(workspace: &Path, query: &str, limit: usize) -> LsmSearchResult {
    let q_trimmed = query.trim();
    if q_trimmed.is_empty() {
        return LsmSearchResult {
            query: query.to_string(),
            total_hits: 0,
            hits: Vec::new(),
        };
    }
    let max_hits = limit.clamp(1, 50);
    let cont_dir = continuity_dir_path(workspace);
    let Ok(store) = load_lsm_store(&cont_dir) else {
        return LsmSearchResult {
            query: query.to_string(),
            total_hits: 0,
            hits: Vec::new(),
        };
    };

    let q_low = q_trimmed.to_ascii_lowercase();
    let q_terms: Vec<String> = tokenize_search_terms(&q_low);
    let mut hits = Vec::new();

    for block in &store.blocks {
        let mut score = 0.0f64;
        let mut match_kind = "summary";
        let mut matched_anchors = Vec::new();
        let mut snippet: Option<String> = None;

        // 1. Exact anchor scan
        for anchor in &block.exact_anchors {
            let a_low = anchor.to_ascii_lowercase();
            if a_low == q_low {
                score += 90.0;
                matched_anchors.push(anchor.clone());
                match_kind = "anchor";
            } else if a_low.contains(&q_low) || q_terms.iter().any(|t| a_low.contains(t.as_str())) {
                score += 32.0;
                matched_anchors.push(anchor.clone());
                match_kind = "anchor";
            }
        }

        // 2. Summary, label, and tag lexical overlap (BM25-weighted)
        let summary_low = block.summary.to_ascii_lowercase();
        let label_low = block.label.to_ascii_lowercase();
        let tags_low = block.tags.join(" ").to_ascii_lowercase();
        if summary_low.contains(&q_low) {
            score += 45.0;
        }
        if label_low.contains(&q_low) {
            score += 35.0;
        }
        if tags_low.contains(&q_low) {
            score += 25.0;
        }
        if !q_terms.is_empty() {
            let mut matched_term_cnt = 0usize;
            for t in &q_terms {
                let mut tf = 0usize;
                tf += summary_low.matches(t.as_str()).count();
                tf += label_low.matches(t.as_str()).count() * 2;
                tf += tags_low.matches(t.as_str()).count() * 2;
                if tf > 0 {
                    matched_term_cnt += 1;
                    score += (tf as f64).ln_1p() * 12.0;
                }
            }
            if matched_term_cnt == q_terms.len() && q_terms.len() > 1 {
                score += 18.0;
            }
        }

        // 3. Verbatim exact-needle scan over raw block payload (guarantees 0 verbatim drop!)
        if let Some(raw_text) = read_raw_block_quiet(&cont_dir, block) {
            if let Some(pos) = raw_text.find(q_trimmed) {
                score += 120.0;
                match_kind = "exact_needle";
                snippet = Some(extract_needle_snippet(&raw_text, pos, q_trimmed.len()));
            } else if let Some(pos) = raw_text.to_ascii_lowercase().find(&q_low) {
                score += 105.0;
                match_kind = "exact_needle";
                snippet = Some(extract_needle_snippet(&raw_text, pos, q_low.len()));
            }
        }

        if score > 0.0 {
            matched_anchors.truncate(8);
            hits.push(LsmSearchHit {
                block_id: block.id.clone(),
                label: block.label.clone(),
                tier: block.tier.clone(),
                match_kind: match_kind.to_string(),
                score: (score * 100.0).round() / 100.0,
                summary: bound_summary(&block.summary, 320),
                matched_anchors,
                snippet,
            });
        }
    }

    hits.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| b.block_id.cmp(&a.block_id))
    });
    let total_hits = hits.len();
    hits.truncate(max_hits);

    LsmSearchResult {
        query: query.to_string(),
        total_hits,
        hits,
    }
}

// =========================================================================
// Layer 2: CAS-Leased Multi-Agent Task Graph, Bi-Temporal Decisions & Hydrator
// =========================================================================

/// Adds a new task node to `.agents/continuity/task_graph.json` under strict CAS versioning.
pub fn add_continuity_task(
    workspace: &Path,
    expected_version: Option<u64>,
    id: &str,
    title: &str,
    depends_on: &[String],
    owned_paths: &[String],
) -> Result<TaskGraphMutationResult, String> {
    validate_entity_id(id, "task")?;
    let clean_title = title.trim();
    if clean_title.is_empty() {
        return Err("task title must not be empty".to_string());
    }
    let clean_paths = normalize_owned_paths(owned_paths)?;
    let mut clean_deps = Vec::new();
    for dep in depends_on {
        let d = dep.trim();
        if d.is_empty() {
            continue;
        }
        validate_entity_id(d, "dependency")?;
        if d == id {
            return Err(format!("task '{id}' cannot depend on itself"));
        }
        if !clean_deps.iter().any(|x| x == d) {
            clean_deps.push(d.to_string());
        }
    }

    let (cont_dir, _) = ensure_continuity_dirs(workspace)?;
    let mut graph = load_task_graph(&cont_dir)?;
    check_cas_version(expected_version, graph.head_version)?;

    if graph.tasks.iter().any(|t| t.id == id) {
        return Err(format!("duplicate_task_id: task '{id}' already exists"));
    }

    let task = ContinuityTask {
        id: id.to_string(),
        title: clean_title.to_string(),
        status: "pending".to_string(),
        owner: None,
        lease_expires_epoch: None,
        owned_paths: clean_paths,
        depends_on: clean_deps,
        evidence_receipts: Vec::new(),
        updated_epoch: now_epoch_secs(),
    };

    graph.tasks.push(task.clone());
    graph.head_version = graph.head_version.saturating_add(1);
    save_task_graph(&cont_dir, &graph)?;

    Ok(TaskGraphMutationResult {
        ok: true,
        action: "add_task".to_string(),
        head_version: graph.head_version,
        task: Some(task),
        decision: None,
    })
}

/// Claims a task node with a TTL lease after verifying CAS version, `depends_on` verification,
/// lease availability, and disjoint `owned_paths` against all other active `in_progress` tasks.
pub fn claim_continuity_task(
    workspace: &Path,
    expected_version: Option<u64>,
    id: &str,
    owner: &str,
    lease_ttl_secs: u64,
    owned_paths: &[String],
) -> Result<TaskGraphMutationResult, String> {
    validate_entity_id(id, "task")?;
    let clean_owner = owner.trim();
    if clean_owner.is_empty() {
        return Err("owner must not be empty".to_string());
    }
    if lease_ttl_secs == 0 {
        return Err("lease_ttl_secs must be >= 1".to_string());
    }
    let clean_req_paths = normalize_owned_paths(owned_paths)?;

    let (cont_dir, _) = ensure_continuity_dirs(workspace)?;
    let mut graph = load_task_graph(&cont_dir)?;
    check_cas_version(expected_version, graph.head_version)?;

    let now = now_epoch_secs();
    let idx = graph
        .tasks
        .iter()
        .position(|t| t.id == id)
        .ok_or_else(|| format!("task_not_found: '{id}'"))?;

    let target = graph.tasks[idx].clone();
    if target.status == "verified" || target.status == "cancelled" {
        return Err(format!(
            "invalid_transition: task '{id}' is already '{}'",
            target.status
        ));
    }

    // 1. Enforce all `depends_on` tasks are verified.
    for dep_id in &target.depends_on {
        let dep_status = graph
            .tasks
            .iter()
            .find(|t| t.id == *dep_id)
            .map(|t| t.status.as_str());
        if dep_status != Some("verified") {
            return Err(format!(
                "dependency_blocked: task '{id}' requires verified dependency '{dep_id}' (current={})",
                dep_status.unwrap_or("missing")
            ));
        }
    }

    // 2. Enforce active lease exclusivity.
    if target.status == "in_progress"
        && target.owner.as_deref() != Some(clean_owner)
        && target.lease_expires_epoch.is_some_and(|exp| exp > now)
    {
        return Err(format!(
            "lease_conflict: task '{id}' is leased by '{}' until epoch {}",
            target.owner.as_deref().unwrap_or("unknown"),
            target.lease_expires_epoch.unwrap_or(0)
        ));
    }

    // 3. Enforce disjoint `owned_paths` against every other actively leased `in_progress` task.
    let effective_paths = if clean_req_paths.is_empty() {
        target.owned_paths.clone()
    } else {
        clean_req_paths
    };

    for other in &graph.tasks {
        if other.id == id || other.status != "in_progress" {
            continue;
        }
        let other_active = match other.lease_expires_epoch {
            Some(exp) => exp > now,
            None => true,
        };
        if !other_active {
            continue;
        }
        for mine in &effective_paths {
            for theirs in &other.owned_paths {
                if paths_overlap(mine, theirs) {
                    return Err(format!(
                        "ownership_collision: path '{mine}' overlaps active task '{}' ('{theirs}', owner='{}')",
                        other.id,
                        other.owner.as_deref().unwrap_or("unknown")
                    ));
                }
            }
        }
    }

    let ttl = lease_ttl_secs.clamp(1, 86_400);
    let updated = &mut graph.tasks[idx];
    updated.status = "in_progress".to_string();
    updated.owner = Some(clean_owner.to_string());
    updated.lease_expires_epoch = Some(now.saturating_add(ttl));
    updated.owned_paths = effective_paths;
    updated.updated_epoch = now;
    let out_task = updated.clone();

    graph.head_version = graph.head_version.saturating_add(1);
    save_task_graph(&cont_dir, &graph)?;

    Ok(TaskGraphMutationResult {
        ok: true,
        action: "claim_task".to_string(),
        head_version: graph.head_version,
        task: Some(out_task),
        decision: None,
    })
}

/// Marks a task `"verified"` under strict CAS versioning, requiring a non-empty proof receipt.
pub fn complete_continuity_task(
    workspace: &Path,
    expected_version: Option<u64>,
    id: &str,
    owner: &str,
    receipt: &str,
) -> Result<TaskGraphMutationResult, String> {
    validate_entity_id(id, "task")?;
    let clean_owner = owner.trim();
    if clean_owner.is_empty() {
        return Err("owner must not be empty".to_string());
    }
    let clean_receipt = receipt.trim();
    if clean_receipt.is_empty() {
        return Err("missing_receipt: non-empty verification receipt is required".to_string());
    }

    let (cont_dir, _) = ensure_continuity_dirs(workspace)?;
    let mut graph = load_task_graph(&cont_dir)?;
    check_cas_version(expected_version, graph.head_version)?;

    let now = now_epoch_secs();
    let idx = graph
        .tasks
        .iter()
        .position(|t| t.id == id)
        .ok_or_else(|| format!("task_not_found: '{id}'"))?;

    let cur = &graph.tasks[idx];
    if cur.status == "in_progress"
        && cur.owner.as_deref() != Some(clean_owner)
        && cur.lease_expires_epoch.is_some_and(|exp| exp > now)
    {
        return Err(format!(
            "lease_conflict: task '{id}' is actively owned by '{}'",
            cur.owner.as_deref().unwrap_or("unknown")
        ));
    }

    let updated = &mut graph.tasks[idx];
    updated.status = "verified".to_string();
    updated.owner = Some(clean_owner.to_string());
    updated.lease_expires_epoch = None;
    if !updated.evidence_receipts.iter().any(|r| r == clean_receipt) {
        updated.evidence_receipts.push(clean_receipt.to_string());
    }
    updated.updated_epoch = now;
    let out_task = updated.clone();

    graph.head_version = graph.head_version.saturating_add(1);
    save_task_graph(&cont_dir, &graph)?;

    Ok(TaskGraphMutationResult {
        ok: true,
        action: "complete_task".to_string(),
        head_version: graph.head_version,
        task: Some(out_task),
        decision: None,
    })
}

/// Records an immutable bi-temporal decision, automatically invalidating any superseded decision.
pub fn record_bitemporal_decision(
    workspace: &Path,
    expected_version: Option<u64>,
    id: &str,
    summary: &str,
    rationale: &str,
    supersedes: Option<&str>,
) -> Result<TaskGraphMutationResult, String> {
    validate_entity_id(id, "decision")?;
    let clean_summary = summary.trim();
    let clean_rationale = rationale.trim();
    if clean_summary.is_empty() || clean_rationale.is_empty() {
        return Err("decision summary and rationale must not be empty".to_string());
    }

    let (cont_dir, _) = ensure_continuity_dirs(workspace)?;
    let mut graph = load_task_graph(&cont_dir)?;
    check_cas_version(expected_version, graph.head_version)?;

    if graph.decisions.iter().any(|d| d.id == id) {
        return Err(format!("duplicate_decision_id: decision '{id}' already exists"));
    }

    let now = now_epoch_secs();
    if let Some(old_id) = supersedes.map(str::trim).filter(|s| !s.is_empty()) {
        let old = graph
            .decisions
            .iter_mut()
            .find(|d| d.id == old_id)
            .ok_or_else(|| format!("superseded_decision_not_found: '{old_id}'"))?;
        old.invalid_at_epoch = Some(now);
        old.superseded_by = Some(id.to_string());
    }

    let dec = BiTemporalDecision {
        id: id.to_string(),
        summary: clean_summary.to_string(),
        rationale: clean_rationale.to_string(),
        valid_from_epoch: now,
        invalid_at_epoch: None,
        superseded_by: None,
    };

    graph.decisions.push(dec.clone());
    graph.head_version = graph.head_version.saturating_add(1);
    save_task_graph(&cont_dir, &graph)?;

    Ok(TaskGraphMutationResult {
        ok: true,
        action: "record_decision".to_string(),
        head_version: graph.head_version,
        task: None,
        decision: Some(dec),
    })
}

/// Deterministically compiles a `<= 2,560 B` Cold-Start Resume Brief directly from live canonical state.
#[must_use]
pub fn hydrate_session(workspace: &Path) -> SessionHydrationBrief {
    let cont_dir = continuity_dir_path(workspace);
    let graph = load_task_graph(&cont_dir).unwrap_or_default();
    let lsm = load_lsm_store(&cont_dir).unwrap_or_default();
    let now = now_epoch_secs();

    let verified_ids: BTreeSet<&str> = graph
        .tasks
        .iter()
        .filter(|t| t.status == "verified")
        .map(|t| t.id.as_str())
        .collect();

    let mut ready_tasks = Vec::new();
    let mut active_claims = Vec::new();
    let mut blocked_tasks = Vec::new();

    for t in &graph.tasks {
        match t.status.as_str() {
            "in_progress" => {
                let lease_state = match t.lease_expires_epoch {
                    Some(exp) if exp <= now => "expired",
                    _ => "active",
                };
                let owner = t.owner.as_deref().unwrap_or("unassigned");
                let paths = if t.owned_paths.is_empty() {
                    String::new()
                } else {
                    format!(" [{}]", t.owned_paths.join(", "))
                };
                active_claims.push(format!("{} ({owner}, {lease_state}): {}{paths}", t.id, t.title));
            }
            "pending" => {
                let deps_met = t
                    .depends_on
                    .iter()
                    .all(|d| verified_ids.contains(d.as_str()));
                if deps_met {
                    ready_tasks.push(format!("{}: {}", t.id, t.title));
                } else {
                    blocked_tasks.push(format!(
                        "{}: {} (waiting: {})",
                        t.id,
                        t.title,
                        t.depends_on.join(",")
                    ));
                }
            }
            "blocked" => {
                blocked_tasks.push(format!("{}: {}", t.id, t.title));
            }
            _ => {}
        }
    }

    let active_decisions: Vec<String> = graph
        .decisions
        .iter()
        .filter(|d| d.invalid_at_epoch.is_none())
        .map(|d| format!("{}: {}", d.id, d.summary))
        .collect();

    let total_raw_bytes: usize = lsm.blocks.iter().map(|b| b.raw_bytes).sum();
    let total_compressed_bytes: usize = lsm.blocks.iter().map(|b| b.summary.len()).sum();
    let compression_ratio = compute_compression_ratio(total_raw_bytes, total_compressed_bytes);

    let mut md = String::with_capacity(1_200);
    let _ = writeln!(md, "# Omnia Cold-Start Session Brief");
    let _ = writeln!(
        md,
        "- CAS headVersion: `v{}` | Prefix-0 Invariant: `true` | LSM Blocks: `{}` (`{} B` raw -> `{} B` folded, `{:.2}x`)",
        graph.head_version,
        lsm.blocks.len(),
        total_raw_bytes,
        total_compressed_bytes,
        compression_ratio
    );

    if !active_claims.is_empty() {
        let _ = writeln!(md, "\n## Active Claims ({})", active_claims.len());
        for item in active_claims.iter().take(6) {
            let _ = writeln!(md, "- {}", truncate_inline(item, 140));
        }
    }
    if !ready_tasks.is_empty() {
        let _ = writeln!(md, "\n## Ready Tasks ({})", ready_tasks.len());
        for item in ready_tasks.iter().take(6) {
            let _ = writeln!(md, "- {}", truncate_inline(item, 140));
        }
    }
    if !blocked_tasks.is_empty() {
        let _ = writeln!(md, "\n## Blocked ({})", blocked_tasks.len());
        for item in blocked_tasks.iter().take(4) {
            let _ = writeln!(md, "- {}", truncate_inline(item, 130));
        }
    }
    if !active_decisions.is_empty() {
        let _ = writeln!(md, "\n## Active Decisions ({})", active_decisions.len());
        for item in active_decisions.iter().rev().take(5) {
            let _ = writeln!(md, "- {}", truncate_inline(item, 150));
        }
    }
    if !lsm.blocks.is_empty() {
        let _ = writeln!(md, "\n## Recent LSM Blocks");
        for b in lsm.blocks.iter().rev().take(4) {
            let anchors = if b.exact_anchors.is_empty() {
                String::new()
            } else {
                let sample: Vec<&str> = b.exact_anchors.iter().take(3).map(String::as_str).collect();
                format!(" | anchors: {}", sample.join(", "))
            };
            let _ = writeln!(
                md,
                "- `{}` [{}] {}: {}{}",
                b.id,
                b.tier,
                truncate_inline(&b.label, 48),
                truncate_inline(&b.summary.replace('\n', " "), 96),
                anchors
            );
        }
    }

    let next_hint = if let Some(first_ready) = ready_tasks.first() {
        format!("Claim next ready task ({})", truncate_inline(first_ready, 100))
    } else if let Some(first_claim) = active_claims.first() {
        format!("Continue active claim ({})", truncate_inline(first_claim, 100))
    } else {
        "No open tasks; verify state or enqueue next goal.".to_string()
    };
    let _ = writeln!(md, "\n## Next Step\n- {next_hint}");

    let brief_markdown = enforce_brief_byte_cap(&md, MAX_HYDRATION_BRIEF_BYTES);
    let brief_bytes = brief_markdown.len();

    SessionHydrationBrief {
        brief_markdown,
        brief_bytes,
        max_brief_bytes: MAX_HYDRATION_BRIEF_BYTES,
        head_version: graph.head_version,
        ready_tasks,
        active_claims,
        active_decisions,
        lsm_block_count: lsm.blocks.len(),
        total_raw_bytes,
        total_compressed_bytes,
        compression_ratio,
        prefix0_invariant: true,
    }
}

/// Returns live aggregate continuity counts across LSM context blocks and CAS task graph.
#[must_use]
pub fn continuity_status(workspace: &Path) -> ContinuityStatusReport {
    let cont_dir = continuity_dir_path(workspace);
    let graph = load_task_graph(&cont_dir).unwrap_or_default();
    let lsm = load_lsm_store(&cont_dir).unwrap_or_default();

    let mut tier_counts = TierCounts::default();
    let mut total_raw_bytes = 0usize;
    let mut total_compressed_bytes = 0usize;
    for b in &lsm.blocks {
        total_raw_bytes = total_raw_bytes.saturating_add(b.raw_bytes);
        total_compressed_bytes = total_compressed_bytes.saturating_add(b.summary.len());
        match b.tier.as_str() {
            "L0_RAW" => tier_counts.l0_raw += 1,
            "L1_CAPTURE" => tier_counts.l1_capture += 1,
            "L2_DISTILL" => tier_counts.l2_distill += 1,
            "L3_CONDENSE" => tier_counts.l3_condense += 1,
            _ => {}
        }
    }

    let mut task_counts = TaskCounts::default();
    let verified_ids: BTreeSet<&str> = graph
        .tasks
        .iter()
        .filter(|t| t.status == "verified")
        .map(|t| t.id.as_str())
        .collect();
    for t in &graph.tasks {
        match t.status.as_str() {
            "in_progress" => task_counts.in_progress += 1,
            "verified" => task_counts.verified += 1,
            "blocked" => task_counts.blocked += 1,
            "cancelled" => task_counts.cancelled += 1,
            "pending" => {
                let deps_met = t
                    .depends_on
                    .iter()
                    .all(|d| verified_ids.contains(d.as_str()));
                if deps_met {
                    task_counts.pending += 1;
                } else {
                    task_counts.blocked += 1;
                }
            }
            _ => {}
        }
    }

    let active_decisions = graph
        .decisions
        .iter()
        .filter(|d| d.invalid_at_epoch.is_none())
        .count();

    ContinuityStatusReport {
        head_version: graph.head_version,
        lsm_block_count: lsm.blocks.len(),
        tier_counts,
        total_raw_bytes,
        total_compressed_bytes,
        compression_ratio: compute_compression_ratio(total_raw_bytes, total_compressed_bytes),
        task_counts,
        active_decisions,
        total_decisions: graph.decisions.len(),
        prefix0_invariant: true,
    }
}

// =========================================================================
// Layer 3: Evidence-Gated Memory-to-Skill Promotion Gate
// =========================================================================

/// Evaluates whether a candidate distilled skill draft passes all deterministic safety,
/// utility, evidence, frontmatter, non-shadowing, and hygiene gates for 4-host promotion.
#[must_use]
pub fn evaluate_skill_promotion(
    workspace: &Path,
    slug: &str,
    draft_skill_md: &str,
    proof_receipts: &[String],
    helpful_count: u32,
    harmful_count: u32,
) -> SkillPromotionVerdict {
    let mut passed_gates = Vec::new();
    let mut failed_gates = Vec::new();
    let clean_slug = slug.trim();

    // Gate 1: Slug hygiene
    let slug_ok = (3..=64).contains(&clean_slug.len())
        && !clean_slug.starts_with('-')
        && !clean_slug.ends_with('-')
        && !clean_slug.contains("--")
        && clean_slug
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-');
    if slug_ok {
        passed_gates.push("slug_hygiene".to_string());
    } else {
        failed_gates.push("slug_hygiene: must match ^[a-z0-9][a-z0-9-]{1,62}[a-z0-9]$ without '--'".to_string());
    }

    // Gate 2: Non-shadowing of reserved built-in slash commands (especially `"learn"`)
    let reserved = [
        "learn",
        "goal",
        "plan",
        "compact",
        "schedule",
        "grill-me",
        "swarm",
        "boost",
        "teamwork",
        "auto-proceed",
    ];
    let shadow_ok = !reserved
        .iter()
        .any(|r| r.eq_ignore_ascii_case(clean_slug));
    if shadow_ok {
        passed_gates.push("no_builtin_shadow".to_string());
    } else {
        failed_gates.push(format!(
            "no_builtin_shadow: slug '{clean_slug}' shadows a built-in command"
        ));
    }

    // Gate 3: Non-empty concrete verification receipts
    let valid_receipts = proof_receipts
        .iter()
        .filter(|r| r.trim().len() >= 6)
        .count();
    if valid_receipts > 0 {
        passed_gates.push("proof_receipts_present".to_string());
    } else {
        failed_gates.push("proof_receipts_present: at least one concrete proof receipt is required".to_string());
    }

    // Gate 4: Positive net utility (`helpful > 0 && harmful <= helpful`)
    if helpful_count > 0 && harmful_count <= helpful_count {
        passed_gates.push("utility_signal_positive".to_string());
    } else {
        failed_gates.push(format!(
            "utility_signal_positive: helpful={helpful_count}, harmful={harmful_count} fails helpful>0 && harmful<=helpful"
        ));
    }

    // Gate 5: Valid YAML frontmatter containing `name:` and `description:`
    let fm_ok = has_valid_skill_frontmatter(draft_skill_md);
    if fm_ok {
        passed_gates.push("valid_yaml_frontmatter".to_string());
    } else {
        failed_gates.push("valid_yaml_frontmatter: draft must open with --- YAML frontmatter containing non-empty name: and description:".to_string());
    }

    // Gate 6: Size ceiling <= 32 KiB and pure LF
    let size_ok = !draft_skill_md.trim().is_empty()
        && draft_skill_md.len() <= MAX_SKILL_DRAFT_BYTES
        && !draft_skill_md.contains('\r');
    if size_ok {
        passed_gates.push("size_and_lf_hygiene".to_string());
    } else {
        failed_gates.push(format!(
            "size_and_lf_hygiene: draft must be non-empty, <= {MAX_SKILL_DRAFT_BYTES} B, and pure Unix LF"
        ));
    }

    // Gate 7: Zero secret / OAuth / personal path leaks
    let mut secret_reasons = scan_forbidden_skill_patterns(draft_skill_md);
    for r in proof_receipts {
        secret_reasons.extend(scan_forbidden_skill_patterns(r));
    }
    secret_reasons.sort();
    secret_reasons.dedup();
    if secret_reasons.is_empty() {
        passed_gates.push("zero_secrets_and_personal_paths".to_string());
    } else {
        failed_gates.push(format!(
            "zero_secrets_and_personal_paths: detected {}",
            secret_reasons.join(", ")
        ));
    }

    // Gate 8: Zero slop placeholders
    let slop = detect_slop_placeholders(draft_skill_md);
    if slop.is_empty() {
        passed_gates.push("zero_slop_placeholders".to_string());
    } else {
        failed_gates.push(format!("zero_slop_placeholders: detected {}", slop.join(", ")));
    }

    let total_gates = 8u32;
    let passed_n = passed_gates.len() as u32;
    let score = (passed_n * 100) / total_gates;
    let eligible = failed_gates.is_empty();

    let existing_skill_path = workspace
        .join(".agents")
        .join("skills")
        .join(clean_slug)
        .join("SKILL.md");
    let recommendation = if eligible {
        if existing_skill_path.is_file() {
            format!(
                "ELIGIBLE (update): merge validated improvements into '.agents/skills/{clean_slug}/SKILL.md' and sync 4-host mirrors via validate_skills.py."
            )
        } else {
            format!(
                "ELIGIBLE (promote): publish '.agents/skills/{clean_slug}/SKILL.md' + agents/openai.yaml and verify 4-host parity via validate_skills.py."
            )
        }
    } else {
        format!(
            "REJECTED ({}/{} gates failed): resolve failed gates before promoting '{clean_slug}'.",
            failed_gates.len(),
            total_gates
        )
    };

    SkillPromotionVerdict {
        eligible,
        score,
        passed_gates,
        failed_gates,
        recommendation,
    }
}

fn has_valid_skill_frontmatter(md: &str) -> bool {
    let clean = md.strip_prefix('\u{FEFF}').unwrap_or(md);
    let mut lines = clean.lines();
    if lines.next().map(str::trim) != Some("---") {
        return false;
    }
    let mut has_name = false;
    let mut has_desc = false;
    for line in lines {
        let t = line.trim();
        if t == "---" {
            return has_name && has_desc;
        }
        if let Some(rest) = t.strip_prefix("name:") {
            if !rest.trim().is_empty() {
                has_name = true;
            }
        }
        if let Some(rest) = t.strip_prefix("description:") {
            if !rest.trim().is_empty() {
                has_desc = true;
            }
        }
    }
    false
}

fn scan_forbidden_skill_patterns(text: &str) -> Vec<&'static str> {
    let mut hits = Vec::new();
    let low = text.to_ascii_lowercase();
    if text.contains("sk-proj-")
        || text.contains("sk-ant-")
        || text.contains("ghp_")
        || text.contains("github_pat_")
        || text.contains("AIza")
        || text.contains("AKIA")
        || text.contains("BEGIN PRIVATE KEY")
        || text.contains("BEGIN RSA PRIVATE KEY")
    {
        hits.push("secret_token_prefix");
    }
    if low.contains("authorization: bearer ")
        || low.contains("cookie: ")
        || low.contains("google_credentials")
        || low.contains("accounts.json")
        || low.contains("state.vscdb")
    {
        hits.push("oauth_or_cookie_material");
    }
    if contains_personal_path(text) {
        hits.push("personal_user_path");
    }
    hits
}

fn contains_personal_path(text: &str) -> bool {
    let low = text.to_ascii_lowercase();
    // Catch concrete Windows/POSIX personal home paths like `c:\users\alice\` or `users/alice/`
    // while allowing generic placeholders (`<user>`, `public`, `default`, `example`, `user`).
    for prefix in [
        "c:\\users\\",
        "d:\\users\\",
        "e:\\users\\",
        "users\\",
        "users/",
        "/home/",
    ] {
        let mut search_from = 0usize;
        while let Some(rel) = low[search_from..].find(prefix) {
            let start = search_from + rel + prefix.len();
            let seg = low[start..]
                .split(['\\', '/', ' ', '"', '\'', '\n', '\r', '`', ')', ']'])
                .next()
                .unwrap_or("");
            if !seg.is_empty()
                && !seg.starts_with('<')
                && !matches!(seg, "public" | "default" | "example" | "user" | "username")
            {
                return true;
            }
            search_from = start;
        }
    }
    false
}

fn detect_slop_placeholders(text: &str) -> Vec<&'static str> {
    let mut hits = Vec::new();
    let low = text.to_ascii_lowercase();
    for (needle, label) in [
        ("todo:", "TODO"),
        ("fixme:", "FIXME"),
        ("lorem ipsum", "lorem_ipsum"),
        ("[insert ", "insert_placeholder"),
        ("placeholder_body", "placeholder_body"),
    ] {
        if low.contains(needle) {
            hits.push(label);
        }
    }
    hits
}

// =========================================================================
// Internal Filesystem, CAS & Path-Overlap Helpers
// =========================================================================

fn continuity_dir_path(workspace: &Path) -> PathBuf {
    workspace.join(".agents").join("continuity")
}

fn ensure_continuity_dirs(workspace: &Path) -> Result<(PathBuf, PathBuf), String> {
    if workspace.as_os_str().is_empty() {
        return Err("workspace path must not be empty".to_string());
    }
    let agents_dir = workspace.join(".agents");
    let cont_dir = agents_dir.join("continuity");
    let raw_dir = cont_dir.join("raw");
    for d in [&agents_dir, &cont_dir, &raw_dir] {
        if let Ok(meta) = fs::symlink_metadata(d) {
            if is_reparse_point_metadata(&meta) {
                return Err(format!(
                    "reparse_point_refused: continuity directory '{}' is a symlink/junction",
                    d.display()
                ));
            }
        }
    }
    fs::create_dir_all(&raw_dir)
        .map_err(|e| format!("failed creating continuity directory '{}': {e}", raw_dir.display()))?;
    Ok((cont_dir, raw_dir))
}

fn write_bytes_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("target path '{}' has no parent", path.display()))?;
    fs::create_dir_all(parent)
        .map_err(|e| format!("failed creating parent '{}': {e}", parent.display()))?;
    if let Ok(meta) = fs::symlink_metadata(path) {
        if is_reparse_point_metadata(&meta) {
            return Err(format!(
                "reparse_point_refused: target '{}' is a symlink",
                path.display()
            ));
        }
    }
    let seq = TMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
    let fname = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("continuity.dat");
    let tmp = parent.join(format!(".{fname}.tmp.{}.{seq}", std::process::id()));
    fs::write(&tmp, bytes)
        .map_err(|e| format!("failed writing temp file '{}': {e}", tmp.display()))?;
    if let Err(err) = fs::rename(&tmp, path) {
        #[cfg(windows)]
        {
            if path.exists() {
                let _ = fs::remove_file(path);
            }
            if let Err(err2) = fs::rename(&tmp, path) {
                let _ = fs::remove_file(&tmp);
                return Err(format!(
                    "atomic rename '{}' -> '{}' failed: {err2} (initial: {err})",
                    tmp.display(),
                    path.display()
                ));
            }
            return Ok(());
        }
        #[cfg(not(windows))]
        {
            let _ = fs::remove_file(&tmp);
            return Err(format!(
                "atomic rename '{}' -> '{}' failed: {err}",
                tmp.display(),
                path.display()
            ));
        }
    }
    Ok(())
}

fn load_lsm_store(cont_dir: &Path) -> Result<LsmBlockStore, String> {
    let path = cont_dir.join("lsm_blocks.json");
    if !path.exists() {
        return Ok(LsmBlockStore::default());
    }
    let raw = fs::read_to_string(&path)
        .map_err(|e| format!("failed reading '{}': {e}", path.display()))?;
    let clean = raw.strip_prefix('\u{FEFF}').unwrap_or(&raw);
    serde_json::from_str(clean)
        .map_err(|e| format!("failed parsing '{}': {e}", path.display()))
}

fn save_lsm_store(cont_dir: &Path, store: &LsmBlockStore) -> Result<(), String> {
    let path = cont_dir.join("lsm_blocks.json");
    let mut json_str = serde_json::to_string_pretty(store)
        .map_err(|e| format!("failed serializing lsm_blocks.json: {e}"))?;
    json_str.push('\n');
    write_bytes_atomic(&path, json_str.as_bytes())
}

fn load_task_graph(cont_dir: &Path) -> Result<TaskGraphStore, String> {
    let path = cont_dir.join("task_graph.json");
    if !path.exists() {
        return Ok(TaskGraphStore::default());
    }
    let raw = fs::read_to_string(&path)
        .map_err(|e| format!("failed reading '{}': {e}", path.display()))?;
    let clean = raw.strip_prefix('\u{FEFF}').unwrap_or(&raw);
    serde_json::from_str(clean)
        .map_err(|e| format!("failed parsing '{}': {e}", path.display()))
}

fn save_task_graph(cont_dir: &Path, store: &TaskGraphStore) -> Result<(), String> {
    let path = cont_dir.join("task_graph.json");
    let mut json_str = serde_json::to_string_pretty(store)
        .map_err(|e| format!("failed serializing task_graph.json: {e}"))?;
    json_str.push('\n');
    write_bytes_atomic(&path, json_str.as_bytes())
}

fn check_cas_version(expected: Option<u64>, actual: u64) -> Result<(), String> {
    if let Some(exp) = expected {
        if exp != actual {
            return Err(format!("cas_conflict: expected={exp} actual={actual}"));
        }
    }
    Ok(())
}

fn validate_entity_id(id: &str, kind: &str) -> Result<(), String> {
    let t = id.trim();
    if t.is_empty() || t.len() > 64 {
        return Err(format!("invalid_{kind}_id: length must be 1..=64"));
    }
    if t != id
        || t.contains("..")
        || !t
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
    {
        return Err(format!(
            "invalid_{kind}_id: '{id}' contains forbidden characters"
        ));
    }
    Ok(())
}

fn normalize_owned_paths(paths: &[String]) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    for p in paths {
        let trimmed = p.trim();
        if trimmed.is_empty() {
            continue;
        }
        let norm = trimmed.replace('\\', "/");
        let clean = norm.trim_start_matches("./").trim_end_matches('/');
        if clean.is_empty()
            || clean.starts_with('/')
            || clean.contains(':')
            || clean.split('/').any(|seg| seg == "..")
        {
            return Err(format!(
                "invalid_owned_path: '{p}' must be a relative workspace path without '..'"
            ));
        }
        if !out.iter().any(|x: &String| x.eq_ignore_ascii_case(clean)) {
            out.push(clean.to_string());
        }
    }
    Ok(out)
}

fn strip_glob_suffix(p: &str) -> &str {
    let s = p.trim_end_matches('/');
    if let Some(base) = s.strip_suffix("/**") {
        base
    } else if let Some(base) = s.strip_suffix("/*") {
        base
    } else {
        s
    }
}

fn paths_overlap(a: &str, b: &str) -> bool {
    let na = strip_glob_suffix(a).to_ascii_lowercase();
    let nb = strip_glob_suffix(b).to_ascii_lowercase();
    if na == nb {
        return true;
    }
    let a_prefix = format!("{na}/");
    let b_prefix = format!("{nb}/");
    nb.starts_with(&a_prefix) || na.starts_with(&b_prefix)
}

fn read_raw_block_quiet(cont_dir: &Path, block: &LsmBlock) -> Option<String> {
    if let Some(ref inline) = block.raw_content {
        return Some(inline.clone());
    }
    if !is_valid_block_id(&block.id) {
        return None;
    }
    let raw_file = cont_dir.join("raw").join(format!("{}.txt", block.id));
    let meta = fs::symlink_metadata(&raw_file).ok()?;
    if is_reparse_point_metadata(&meta) || !meta.is_file() || meta.len() > MAX_RAW_BLOCK_BYTES as u64
    {
        return None;
    }
    fs::read_to_string(&raw_file).ok()
}

fn extract_needle_snippet(text: &str, match_byte: usize, match_len: usize) -> String {
    let start = floor_utf8_boundary(text, match_byte.saturating_sub(80));
    let end = ceil_utf8_boundary(text, (match_byte + match_len + 120).min(text.len()));
    let slice = text[start..end].replace('\n', " ");
    let mut out = String::new();
    if start > 0 {
        out.push_str("...");
    }
    out.push_str(slice.trim());
    if end < text.len() {
        out.push_str("...");
    }
    out
}

fn tokenize_search_terms(low: &str) -> Vec<String> {
    let mut terms = Vec::new();
    let mut cur = String::new();
    for ch in low.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-' | '.' | '/') {
            cur.push(ch);
        } else if !cur.is_empty() {
            if cur.len() >= 2 && !terms.contains(&cur) {
                terms.push(std::mem::take(&mut cur));
            } else {
                cur.clear();
            }
        }
    }
    if cur.len() >= 2 && !terms.contains(&cur) {
        terms.push(cur);
    }
    terms
}

fn compute_compression_ratio(raw_bytes: usize, compressed_bytes: usize) -> f64 {
    if raw_bytes == 0 {
        return 1.0;
    }
    let denom = compressed_bytes.max(1) as f64;
    ((raw_bytes as f64 / denom) * 100.0).round() / 100.0
}

fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for b in digest {
        let _ = write!(out, "{b:02x}");
    }
    out
}

fn now_epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn floor_utf8_boundary(s: &str, max_bytes: usize) -> usize {
    if max_bytes >= s.len() {
        return s.len();
    }
    let mut i = max_bytes;
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn ceil_utf8_boundary(s: &str, min_bytes: usize) -> usize {
    if min_bytes >= s.len() {
        return s.len();
    }
    let mut i = min_bytes;
    while i < s.len() && !s.is_char_boundary(i) {
        i += 1;
    }
    i
}

fn bound_summary(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_string();
    }
    let cut = floor_utf8_boundary(text, max_bytes.saturating_sub(18));
    format!("{}...[truncated]", &text[..cut])
}

fn truncate_inline(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_string();
    }
    let cut = floor_utf8_boundary(text, max_bytes.saturating_sub(3));
    format!("{}...", &text[..cut])
}

fn enforce_brief_byte_cap(md: &str, max_bytes: usize) -> String {
    if md.len() <= max_bytes {
        return md.to_string();
    }
    let footer = "\n...[capped <=2560 B]\n";
    let avail = max_bytes.saturating_sub(footer.len());
    let cut = floor_utf8_boundary(md, avail);
    let mut out = md[..cut].trim_end().to_string();
    out.push_str(footer);
    if out.len() > max_bytes {
        let strict_cut = floor_utf8_boundary(&out, max_bytes);
        out.truncate(strict_cut);
    }
    out
}

// =========================================================================
// Unit Tests (>= 16 hermetic tests covering Layers 1-3 & adversarial cases)
// =========================================================================

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_ws(tag: &str) -> PathBuf {
        let seq = TMP_FILE_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "omnia-continuity-{tag}-{}-{seq}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn crush_payload_handles_json_fold_code_trim_and_log_select() {
        let json_arr = r#"[
            {"env":"prod","region":"us-east","id":1,"status":"ok"},
            {"env":"prod","region":"us-east","id":2,"status":"ok"},
            {"env":"prod","region":"us-east","id":3,"status":"fail"}
        ]"#;
        let folded = crush_payload(json_arr, "json-fold");
        assert!(folded.contains("__omniaCrush"), "{folded}");
        assert!(folded.contains("prod"), "{folded}");

        let code = "pub fn add(a: i32, b: i32) -> i32 {\n    // strip me\n    /* block */\n    let url = \"https://example.com//keep\";\n    let _ = url;\n    a + b\n}\n";
        let trimmed = crush_payload(code, "code-trim");
        assert!(!trimmed.contains("strip me"), "{trimmed}");
        assert!(!trimmed.contains("block"), "{trimmed}");
        assert!(trimmed.contains("https://example.com//keep"), "{trimmed}");

        let mut logs = String::from("starting test run\nline 2\n");
        for idx in 0..20 {
            let _ = writeln!(logs, "info noise line {idx}");
        }
        logs.push_str("ERROR: assertion failed at rust/omnia-core/src/calc_engine.rs:42\n");
        logs.push_str("FAIL: test_alpha failed\n");
        logs.push_str("test result: FAILED. 1 passed; 1 failed\n");
        let selected = crush_payload(&logs, "log-select");
        assert!(selected.contains("ERROR: assertion failed"), "{selected}");
        assert!(selected.contains("FAIL: test_alpha failed"), "{selected}");
        assert!(selected.contains("lines omitted"), "{selected}");
    }

    #[test]
    fn lsm_compress_and_decompress_preserve_exact_bytes_and_sha256() {
        let ws = temp_ws("lsm-roundtrip");
        let raw = "Verified commit f3a24e31a35e on rust/omnia-cli/src/main.rs with DOD-06 binary 13.61 MiB and unique_needle_987654321.\nLine 2 UTF-8: Tiếng Việt chính xác.";
        let res = compress_context_block(
            &ws,
            "wave3-receipt",
            raw,
            "L1_CAPTURE",
            &["release".to_string()],
            Some("auto"),
        )
        .expect("compress should succeed");
        assert!(res.ok);
        assert_eq!(res.block.id, "m00001");
        assert_eq!(res.block.tier, "L1_CAPTURE");
        assert!(res.block.exact_anchors.iter().any(|a| a.contains("f3a24e31a35e")));
        assert!(res.block.exact_anchors.iter().any(|a| a.contains("DOD-06")));

        let dec = decompress_context_block(&ws, "m00001").expect("decompress should succeed");
        assert!(dec.ok);
        assert!(dec.sha256_verified);
        assert_eq!(dec.raw_content, raw);
        assert_eq!(dec.raw_bytes, raw.len());

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn lsm_monotonic_ids_never_reuse_and_fold_l1_to_l2_to_l3() {
        let ws = temp_ws("lsm-fold");
        let b1 = compress_context_block(&ws, "t1-a", "Found E0308 in rust/omnia-core/src/lib.rs", "L1_CAPTURE", &[], None).unwrap();
        let b2 = compress_context_block(&ws, "t1-b", "Fixed REQ-V5-22 at commit 87592c7f3638", "L1_CAPTURE", &[], None).unwrap();
        assert_eq!(b1.block.id, "m00001");
        assert_eq!(b2.block.id, "m00002");

        let b3 = fold_context_blocks(
            &ws,
            "distill-wave",
            &["m00001".to_string(), "m00002".to_string()],
            "L2_DISTILL",
            None,
            &["distill".to_string()],
        )
        .expect("L2 fold should succeed");
        assert_eq!(b3.block.id, "m00003");
        assert_eq!(b3.block.tier, "L2_DISTILL");
        assert_eq!(b3.block.parent_ids, vec!["m00001", "m00002"]);
        assert!(b3.block.exact_anchors.iter().any(|a| a == "E0308"));

        let b4 = fold_context_blocks(
            &ws,
            "condense-epoch",
            &["m00003".to_string()],
            "L3_CONDENSE",
            Some("Epoch milestone condensed preserving E0308 and REQ-V5-22"),
            &[],
        )
        .expect("L3 condense should succeed");
        assert_eq!(b4.block.id, "m00004");
        assert_eq!(b4.block.tier, "L3_CONDENSE");

        let st = continuity_status(&ws);
        assert_eq!(st.lsm_block_count, 4);
        assert_eq!(st.tier_counts.l1_capture, 2);
        assert_eq!(st.tier_counts.l2_distill, 1);
        assert_eq!(st.tier_counts.l3_condense, 1);

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn hybrid_search_finds_exact_needle_even_when_folded_out_of_summary() {
        let ws = temp_ws("lsm-needle");
        let mut big = String::from("Header log start\n");
        for idx in 0..80 {
            let _ = writeln!(big, "routine info telemetry step {idx} nominal");
        }
        big.push_str("hidden verbatim token: NEEDLE_XZ_491028_EXACT\n");
        for idx in 80..160 {
            let _ = writeln!(big, "routine info telemetry step {idx} nominal");
        }
        let comp = compress_context_block(&ws, "big-log", &big, "L1_CAPTURE", &["logs".to_string()], Some("prose")).unwrap();
        assert!(!comp.block.summary.contains("NEEDLE_XZ_491028_EXACT"));

        let found = search_context_blocks(&ws, "NEEDLE_XZ_491028_EXACT", 5);
        assert_eq!(found.total_hits, 1);
        assert_eq!(found.hits[0].block_id, "m00001");
        assert_eq!(found.hits[0].match_kind, "exact_needle");
        assert!(found.hits[0].snippet.as_deref().unwrap_or("").contains("NEEDLE_XZ_491028_EXACT"));

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn decompress_rejects_path_traversal_ids_and_detects_sha256_tamper() {
        let ws = temp_ws("lsm-sec");
        compress_context_block(&ws, "safe", "original immutable bytes", "L0_RAW", &[], None).unwrap();

        for bad in ["../lsm_blocks", "m00001/../../etc", "m123", "M00001", "m00001.txt", "..\\secret"] {
            let err = decompress_context_block(&ws, bad).unwrap_err();
            assert!(err.contains("invalid_block_id"), "expected invalid_block_id for {bad}, got {err}");
        }

        // Tamper with raw payload on disk -> SHA-256 verification must fail closed!
        let raw_file = ws.join(".agents/continuity/raw/m00001.txt");
        fs::write(&raw_file, "tampered bytes").unwrap();
        let tamper_err = decompress_context_block(&ws, "m00001").unwrap_err();
        assert!(tamper_err.contains("sha256_mismatch"), "{tamper_err}");

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn cas_version_conflict_rejects_stale_writer() {
        let ws = temp_ws("cas-conflict");
        let r1 = add_continuity_task(&ws, Some(0), "T-01", "Build kernel", &[], &["rust/omnia-workspace-ops/src/continuity_kernel.rs".to_string()]).unwrap();
        assert_eq!(r1.head_version, 1);

        let stale = add_continuity_task(&ws, Some(0), "T-02", "Stale write", &[], &[]);
        assert!(stale.is_err());
        assert!(stale.unwrap_err().contains("cas_conflict"));

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn claim_blocks_unverified_dependencies_until_verified() {
        let ws = temp_ws("dep-block");
        add_continuity_task(&ws, Some(0), "T-A", "Core module", &[], &["rust/a.rs".to_string()]).unwrap();
        add_continuity_task(&ws, Some(1), "T-B", "CLI wrapper", &["T-A".to_string()], &["rust/b.rs".to_string()]).unwrap();

        let blocked = claim_continuity_task(&ws, Some(2), "T-B", "worker-2", 600, &[]);
        assert!(blocked.is_err());
        assert!(blocked.unwrap_err().contains("dependency_blocked"));

        claim_continuity_task(&ws, Some(2), "T-A", "worker-1", 600, &[]).unwrap();
        complete_continuity_task(&ws, Some(3), "T-A", "worker-1", "cargo test -> 16/16 pass").unwrap();

        let ok = claim_continuity_task(&ws, Some(4), "T-B", "worker-2", 600, &[]).unwrap();
        assert_eq!(ok.head_version, 5);
        assert_eq!(ok.task.as_ref().unwrap().status, "in_progress");

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn claim_enforces_disjoint_owned_paths_and_lease_exclusivity() {
        let ws = temp_ws("disjoint-paths");
        add_continuity_task(&ws, None, "T-1", "Edit crate", &[], &["rust/omnia-core/src".to_string()]).unwrap();
        add_continuity_task(&ws, None, "T-2", "Edit file inside same dir", &[], &["rust/omnia-core/src/lib.rs".to_string()]).unwrap();
        add_continuity_task(&ws, None, "T-3", "Edit disjoint crate", &[], &["rust/omnia-cli/src/main.rs".to_string()]).unwrap();

        claim_continuity_task(&ws, None, "T-1", "agent-a", 600, &[]).unwrap();

        // Another agent cannot steal active lease on T-1
        let lease_err = claim_continuity_task(&ws, None, "T-1", "agent-b", 600, &[]).unwrap_err();
        assert!(lease_err.contains("lease_conflict"), "{lease_err}");

        // Overlapping path (`rust/omnia-core/src/lib.rs` under `rust/omnia-core/src`) MUST reject!
        let col_err = claim_continuity_task(&ws, None, "T-2", "agent-b", 600, &[]).unwrap_err();
        assert!(col_err.contains("ownership_collision"), "{col_err}");

        // Strictly disjoint path succeeds!
        let ok = claim_continuity_task(&ws, None, "T-3", "agent-b", 600, &[]).unwrap();
        assert_eq!(ok.task.unwrap().owner.as_deref(), Some("agent-b"));

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn complete_requires_non_empty_verification_receipt() {
        let ws = temp_ws("receipt-req");
        add_continuity_task(&ws, None, "T-1", "Verify gate", &[], &[]).unwrap();
        claim_continuity_task(&ws, None, "T-1", "agent-a", 600, &[]).unwrap();

        let err = complete_continuity_task(&ws, None, "T-1", "agent-a", "   ").unwrap_err();
        assert!(err.contains("missing_receipt"), "{err}");

        let ok = complete_continuity_task(&ws, None, "T-1", "agent-a", "rustfmt=0 audit=0").unwrap();
        let task = ok.task.unwrap();
        assert_eq!(task.status, "verified");
        assert_eq!(task.evidence_receipts, vec!["rustfmt=0 audit=0"]);

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn bitemporal_decision_supersession_invalidates_prior_decision() {
        let ws = temp_ws("bitemporal");
        let d1 = record_bitemporal_decision(
            &ws,
            Some(0),
            "DEC-01",
            "Use 12 hand-edited Markdown files",
            "Initial baseline",
            None,
        )
        .unwrap();
        assert_eq!(d1.head_version, 1);

        let d2 = record_bitemporal_decision(
            &ws,
            Some(1),
            "DEC-02",
            "Use CAS SSOT task_graph.json + <=2.5KB Hydrator",
            "Eliminates multi-file split-brain drift",
            Some("DEC-01"),
        )
        .unwrap();
        assert_eq!(d2.head_version, 2);

        let st = continuity_status(&ws);
        assert_eq!(st.total_decisions, 2);
        assert_eq!(st.active_decisions, 1);

        let graph = load_task_graph(&ws.join(".agents/continuity")).unwrap();
        let old = graph.decisions.iter().find(|d| d.id == "DEC-01").unwrap();
        assert!(old.invalid_at_epoch.is_some());
        assert_eq!(old.superseded_by.as_deref(), Some("DEC-02"));

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn hydrate_session_always_enforces_2560_byte_cap_even_under_heavy_load() {
        let ws = temp_ws("hydrate-cap");
        for i in 0..30 {
            let tid = format!("TASK-{i:02}");
            let title = format!("Long task description number {i} covering multi-crate integration verification and regression checks across surfaces");
            add_continuity_task(&ws, None, &tid, &title, &[], &[format!("rust/mod_{i}/src/lib.rs")]).unwrap();
            if i < 6 {
                claim_continuity_task(&ws, None, &tid, "worker-x", 600, &[]).unwrap();
            }
        }
        for i in 0..15 {
            record_bitemporal_decision(
                &ws,
                None,
                &format!("DEC-{i:02}"),
                &format!("Architecture invariant {i}: keep Prefix-0 BLAKE3 invariant and zero secrets across all crates"),
                "Empirical verification",
                None,
            )
            .unwrap();
        }
        for i in 0..10 {
            compress_context_block(
                &ws,
                &format!("block-{i}"),
                &format!("Verified rust/omnia-core/src/lib.rs commit a1b2c3d4e5f6 metric {i}00 MiB details {}", "x".repeat(400)),
                "L1_CAPTURE",
                &["wave".to_string()],
                None,
            )
            .unwrap();
        }

        let brief = hydrate_session(&ws);
        assert!(
            brief.brief_bytes <= MAX_HYDRATION_BRIEF_BYTES,
            "brief_bytes={} exceeded {}",
            brief.brief_bytes,
            MAX_HYDRATION_BRIEF_BYTES
        );
        assert_eq!(brief.brief_bytes, brief.brief_markdown.len());
        assert_eq!(brief.max_brief_bytes, MAX_HYDRATION_BRIEF_BYTES);
        assert!(brief.prefix0_invariant);
        assert_eq!(brief.lsm_block_count, 10);
        assert!(brief.brief_markdown.contains("Omnia Cold-Start Session Brief"));

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn hydrate_session_handles_empty_fresh_workspace_cleanly() {
        let ws = temp_ws("hydrate-empty");
        let brief = hydrate_session(&ws);
        assert_eq!(brief.head_version, 0);
        assert_eq!(brief.lsm_block_count, 0);
        assert!(brief.brief_bytes <= MAX_HYDRATION_BRIEF_BYTES);
        assert!(brief.prefix0_invariant);
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn skill_promotion_passes_clean_evidence_backed_draft() {
        let ws = temp_ws("skill-pass");
        let draft = "---\nname: lsm-continuity-verifier\ndescription: Use when verifying LSM continuity blocks and CAS task graphs.\n---\n# Purpose\nRun deterministic continuity checks.\n";
        let verdict = evaluate_skill_promotion(
            &ws,
            "lsm-continuity-verifier",
            draft,
            &["cargo test -p omnia-workspace-ops -> 16 passed, 0 failed".to_string()],
            4,
            1,
        );
        assert!(verdict.eligible, "failed: {:?}", verdict.failed_gates);
        assert_eq!(verdict.score, 100);
        assert!(verdict.failed_gates.is_empty());
        assert!(verdict.recommendation.contains("ELIGIBLE"));

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn skill_promotion_rejects_shadowing_learn_secrets_and_personal_paths() {
        let ws = temp_ws("skill-reject");
        let valid_md = "---\nname: learn\ndescription: Shadow built-in learn.\n---\n# Body\nClean text.\n";
        let v_shadow = evaluate_skill_promotion(&ws, "learn", valid_md, &["proof ok".to_string()], 3, 0);
        assert!(!v_shadow.eligible);
        assert!(v_shadow.failed_gates.iter().any(|g| g.contains("no_builtin_shadow")));

        let synthetic_tok = ["sk-proj-", "dummy_fixture_0000"].concat();
        let secret_md = format!(
            "---\nname: leaky-skill\ndescription: Leaky draft.\n---\nUse {synthetic_tok} and C:\\Users\\alice_fixture\\secret.txt\n"
        );
        let v_secret = evaluate_skill_promotion(&ws, "leaky-skill", &secret_md, &["proof ok".to_string()], 3, 0);
        assert!(!v_secret.eligible);
        assert!(v_secret.failed_gates.iter().any(|g| g.contains("zero_secrets_and_personal_paths")));

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn skill_promotion_rejects_negative_utility_missing_proofs_slop_and_bad_frontmatter() {
        let ws = temp_ws("skill-gates");
        let bad_md = "No frontmatter\r\nTODO: fill this in later\n";
        let v = evaluate_skill_promotion(&ws, "Bad_Slug!", bad_md, &[], 1, 3);
        assert!(!v.eligible);
        assert!(v.failed_gates.iter().any(|g| g.contains("slug_hygiene")));
        assert!(v.failed_gates.iter().any(|g| g.contains("proof_receipts_present")));
        assert!(v.failed_gates.iter().any(|g| g.contains("utility_signal_positive")));
        assert!(v.failed_gates.iter().any(|g| g.contains("valid_yaml_frontmatter")));
        assert!(v.failed_gates.iter().any(|g| g.contains("size_and_lf_hygiene")));
        assert!(v.failed_gates.iter().any(|g| g.contains("zero_slop_placeholders")));

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn owned_paths_reject_traversal_and_absolute_paths() {
        let ws = temp_ws("bad-paths");
        let err1 = add_continuity_task(&ws, None, "T-1", "Escape", &[], &["../outside.rs".to_string()]).unwrap_err();
        assert!(err1.contains("invalid_owned_path"), "{err1}");

        let err2 = add_continuity_task(&ws, None, "T-2", "Abs", &[], &["/etc/passwd".to_string()]).unwrap_err();
        assert!(err2.contains("invalid_owned_path"), "{err2}");

        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn invalid_tier_and_empty_compress_fail_cleanly() {
        let ws = temp_ws("bad-tier");
        assert!(compress_context_block(&ws, "x", "", "L1_CAPTURE", &[], None).is_err());
        assert!(compress_context_block(&ws, "x", "ok", "L9_UNKNOWN", &[], None).is_err());
        let _ = fs::remove_dir_all(&ws);
    }

    #[test]
    fn anchor_extractor_finds_shas_paths_ids_and_units_deterministically() {
        let sample = "Checked rust/omnia-workspace-ops/src/continuity_kernel.rs at deadbeef1234 for STEER-32 and DOD-06: 13.61 MiB in 14ms with E0599.";
        let anchors = extract_exact_anchors(sample);
        assert!(anchors.iter().any(|a| a == "rust/omnia-workspace-ops/src/continuity_kernel.rs"), "{anchors:?}");
        assert!(anchors.iter().any(|a| a == "deadbeef1234"), "{anchors:?}");
        assert!(anchors.iter().any(|a| a == "STEER-32"), "{anchors:?}");
        assert!(anchors.iter().any(|a| a == "DOD-06"), "{anchors:?}");
        assert!(anchors.iter().any(|a| a == "13.61 MiB"), "{anchors:?}");
        assert!(anchors.iter().any(|a| a == "E0599"), "{anchors:?}");
    }
}
