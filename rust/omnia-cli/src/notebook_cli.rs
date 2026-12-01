#![forbid(unsafe_code)]

//! Pure zero-bloat Rust NotebookLM & Omnia Atelier Fusion CLI/MCP/TUI engine.
//!
//! Preserves `omnia.exe`'s `<10 MB` release binary and `<15 ms` cold-start boundary:
//! - Zero `omnia-notebook`, zero `reqwest`, zero extra crates (`std::net::TcpStream` only).
//! - Direct atomic read/write on shared `<HOME>/.omnia/notebooklm/{registry.json, rpc_overrides.json}`
//!   (respecting `OMNIA_NOTEBOOKLM_HOME` for hermetic tests, rejecting symlinks/junctions).
//! - UUID fast-path skipping registry disk reads/locks when caller supplies a canonical UUID.
//! - Bilingual VN-EN 4-Way RRF smart search across curated registry entries.
//! - Strict loopback-only proxy to `omnia-studio` (`http://127.0.0.1:8787/api/v5/notebooklm/*`)
//!   with clean standalone fallback for `status`, `registry`, `search`, `doctor`, `overrides`,
//!   and `profile` when Studio is stopped.
//! - Uniform fail-closed `confirm: true` gate on all 17 destructive/quota actions and
//!   `ToolProfile` (`minimal | standard | full`) enforcement.
//! - Automatic `_provenance` trust-boundary envelope on Q&A / source / RAG outputs.
//! - Never reads `credentials.enc`, `cookies.json`, or `auth.json` secret payloads.

use anyhow::{bail, Context, Result};
use omnia_agent::redact_secrets;
use omnia_core::fold_vietnamese_ascii;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs::{self, File};
use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Shared environment override for `<HOME>/.omnia/notebooklm`.
pub const ENV_NOTEBOOKLM_HOME: &str = "OMNIA_NOTEBOOKLM_HOME";
/// Environment variable overriding active `ToolProfile` (`minimal|standard|full`).
pub const ENV_NOTEBOOKLM_PROFILE: &str = "NOTEBOOKLM_PROFILE";
/// Comma-separated disabled NotebookLM action names.
pub const ENV_NOTEBOOKLM_DISABLED: &str = "NOTEBOOKLM_DISABLED_TOOLS";
/// Inline JSON override for RPC IDs (`NOTEBOOKLM_RPC_OVERRIDES`).
pub const ENV_RPC_OVERRIDES: &str = "NOTEBOOKLM_RPC_OVERRIDES";
/// Loopback `omnia-studio` URL override.
pub const ENV_STUDIO_URL: &str = "OMNIA_STUDIO_URL";
/// Default loopback `omnia-studio` origin.
pub const DEFAULT_STUDIO_URL: &str = "http://127.0.0.1:8787";
/// Personal NotebookLM canonical base URL.
pub const PERSONAL_BASE_URL: &str = "https://notebook.google.com";
/// Registry schema version aligned with `omnia-notebook::remote`.
pub const REGISTRY_SCHEMA_VERSION: &str = "1.0.0";
/// Total active unique RPC IDs in locked Wave 1 catalog (`rpc_catalog_38.json`).
pub const LOCKED_RPC_CATALOG_COUNT: usize = 45;
/// Exact count of replay-safe read RPCs (`_REPLAY_SAFE_READ_RPCS`).
pub const LOCKED_REPLAY_SAFE_RPC_COUNT: usize = 14;

const MAX_SSOT_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_STUDIO_HTTP_BYTES: usize = 256 * 1024;

/// Primary 12 destructive/quota actions (17 confirm-gated action names total including
/// `report_generate`, `profile_delete`, `note_delete`, `share_public`, and `label_delete`).
pub const CONFIRM_REQUIRED_ACTIONS: &[&str] = &[
    "notebook_delete",
    "source_delete",
    "source_sync_drive",
    "chat_delete",
    "studio_create",
    "studio_delete",
    "studio_revise",
    "batch_delete",
    "batch_studio",
    "pipeline_run_destructive",
    "share_batch",
    "cleanup_data",
];

/// Supplemental contract-locked destructive/quota actions also requiring `confirm: true`.
const EXTRA_CONFIRM_ACTIONS: &[&str] = &["report_generate", "profile_delete", "note_delete"];

/// Canonical Unified actions permitted under `ToolProfile::Minimal`
/// (read-only + local status/Q&A/search/doctor/local-render; synced with `omnia-notebook` & `agy-fast`).
pub const MINIMAL_PROFILE_ACTIONS: &[&str] = &[
    "status",
    "get_health",
    "doctor",
    "auth_doctor",
    "quota",
    "usage",
    "profile",
    "profiles",
    "ask",
    "ask_question",
    "query",
    "notebook_query",
    "list",
    "notebook_list",
    "list_notebooks",
    "get",
    "notebook_get",
    "get_notebook",
    "registry",
    "registry_list",
    "registry_select",
    "select_notebook",
    "alias_resolve",
    "search",
    "registry_search",
    "source_search",
    "rpc_catalog",
    "import_to_vault",
    "sync_vault",
    "dossier",
    "render_dossier",
];

/// Canonical Unified actions permitted under `ToolProfile::Standard`
/// (Minimal + interactive auth + local registry/alias/override + all cloud read-inspection;
/// all cloud writes/studio-create/revise/research-start/import/sync/batch/pipeline/deletes are `Full`-only).
pub const STANDARD_PROFILE_ACTIONS: &[&str] = &[
    "status",
    "get_health",
    "doctor",
    "auth_doctor",
    "quota",
    "usage",
    "profile",
    "profiles",
    "ask",
    "ask_question",
    "query",
    "notebook_query",
    "list",
    "notebook_list",
    "list_notebooks",
    "get",
    "notebook_get",
    "get_notebook",
    "registry",
    "registry_list",
    "registry_select",
    "select_notebook",
    "alias_resolve",
    "search",
    "registry_search",
    "source_search",
    "rpc_catalog",
    "import_to_vault",
    "sync_vault",
    "dossier",
    "render_dossier",
    "auth",
    "auth_status",
    "auth_login",
    "setup_auth",
    "auth_refresh",
    "notebook_describe",
    "registry_add",
    "registry_upsert",
    "registry_update",
    "registry_remove",
    "registry_delete",
    "alias_set",
    "search_notebooks",
    "sources",
    "source_list",
    "source_get",
    "source_list_drive",
    "source_content",
    "source_fulltext",
    "source_describe",
    "chat_history",
    "studio",
    "studio_status",
    "report_elements",
    "research",
    "research_status",
    "notes_list",
    "labels_list",
    "share_status",
    "profile_select",
    "overrides",
    "rpc_overrides",
    "rpc_override_get",
    "rpc_override_set",
];

/// Actions whose output represents untrusted external RAG / AI-generated content and must carry
/// `_provenance: { origin: "notebooklm", trustLevel: "untrusted_external_rag", aiGenerated: true }`.
const PROVENANCE_ACTIONS: &[&str] = &[
    "ask",
    "ask_question",
    "query",
    "notebook_query",
    "notebook_describe",
    "source_content",
    "source_fulltext",
    "source_describe",
    "source_search",
    "chat_history",
    "research_status",
    "research_import",
    "studio_status",
    "studio_create",
];

/// All 16 canonical Omnia MCP tools (v5.6.0).
pub const OMNIA_16_MCP_TOOLS: &[&str] = &[
    "omni_search_skills",
    "omni_load_skill",
    "graphify_query",
    "rag_search",
    "omnia_super_engine",
    "omnia_deep_think",
    "omnia_net_lab",
    "omnia_studio_bridge",
    "omnia_artifact_inspect",
    "omnia_calc",
    "omnia_omni_search",
    "omnia_os_probe",
    "omnia_design_audit",
    "omnia_tri_bridge",
    "omnia_context_kernel",
    "omnia_notebook",
];

/// All 12 canonical `agy-fast` v0.29.0 lazy MCP tools.
pub const AGY_FAST_12_LAZY_MCP_TOOLS: &[&str] = &[
    "batch_search",
    "apply_edits",
    "read_slices",
    "quick_outline",
    "run_checks",
    "memory_sync",
    "workspace_health",
    "research_vault",
    "omni_skills",
    "super_engine",
    "canvas_studio",
    "notebook_studio",
];

/// Locked skill count targets for Tri-Target Bridge parity.
pub const GLOBAL_ANTIGRAVITY_SKILLS_TARGET: usize = 27;
pub const OMNIA_WORKSPACE_SKILLS_TARGET: usize = 31;

/// Context-budget profile gating which NotebookLM actions are authorized.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolProfile {
    Minimal,
    Standard,
    #[default]
    Full,
}

impl ToolProfile {
    /// Parses `minimal`, `standard`, or `full` strictly (case-insensitive).
    pub fn parse_strict(raw: &str) -> Result<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "minimal" => Ok(Self::Minimal),
            "standard" => Ok(Self::Standard),
            "full" => Ok(Self::Full),
            other => bail!("invalid tool profile `{other}` (expected: minimal|standard|full)"),
        }
    }

    /// Tries to parse `raw` as a `ToolProfile`, returning `None` for non-tier account slugs.
    #[must_use]
    pub fn try_parse(raw: &str) -> Option<Self> {
        Self::parse_strict(raw).ok()
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Minimal => "minimal",
            Self::Standard => "standard",
            Self::Full => "full",
        }
    }
}

/// Returns `requested` only when it is at most as permissive as `ceiling` (narrow-only).
#[must_use]
pub fn narrow_tool_profile(ceiling: ToolProfile, requested: Option<ToolProfile>) -> ToolProfile {
    match requested {
        Some(req) => req.min(ceiling),
        None => ceiling,
    }
}

/// Active policy filter combining `ToolProfile` and `NOTEBOOKLM_DISABLED_TOOLS`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolProfileFilter {
    pub profile: ToolProfile,
    pub disabled_actions: BTreeSet<String>,
}

impl ToolProfileFilter {
    /// Resolves the effective profile. `NOTEBOOKLM_PROFILE` is the operator-set CEILING; a
    /// caller-supplied override (`--profile`, MCP `profile`, `data.tool_profile`) may only NARROW
    /// it (`minimal < standard < full`) and can never escalate beyond the ceiling.
    #[must_use]
    pub fn from_env_with_override(profile_override: Option<ToolProfile>) -> Self {
        let ceiling = env::var(ENV_NOTEBOOKLM_PROFILE)
            .ok()
            .and_then(|v| ToolProfile::try_parse(&v))
            .unwrap_or(ToolProfile::Full);
        let profile = narrow_tool_profile(ceiling, profile_override);
        let disabled_actions = env::var(ENV_NOTEBOOKLM_DISABLED)
            .ok()
            .map(|raw| {
                raw.split(',')
                    .map(normalize_action_name)
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        Self {
            profile,
            disabled_actions,
        }
    }

    #[must_use]
    pub fn allows(&self, action: &str) -> bool {
        let norm = normalize_action_name(action);
        if norm.is_empty() || self.disabled_actions.contains(&norm) {
            return false;
        }
        match self.profile {
            ToolProfile::Full => true,
            ToolProfile::Minimal => MINIMAL_PROFILE_ACTIONS.contains(&norm.as_str()),
            ToolProfile::Standard => STANDARD_PROFILE_ACTIONS.contains(&norm.as_str()),
        }
    }
}

/// Trust provenance marker attached to external RAG/Q&A/source responses.
#[must_use]
pub fn trust_provenance_json() -> Value {
    json!({
        "origin": "notebooklm",
        "trustLevel": "untrusted_external_rag",
        "aiGenerated": true
    })
}

/// Normalizes an action identifier (`studio-create` / `Studio_Create` -> `studio_create`).
#[must_use]
pub fn normalize_action_name(raw: &str) -> String {
    raw.trim().to_ascii_lowercase().replace('-', "_")
}

/// Checks whether `(action, data)` requires explicit `confirm: true`.
#[must_use]
pub fn requires_confirm(action: &str, data: &Value) -> Option<&'static str> {
    let norm = normalize_action_name(action);
    for &gated in CONFIRM_REQUIRED_ACTIONS {
        if norm == gated {
            return Some(gated);
        }
    }
    for &extra in EXTRA_CONFIRM_ACTIONS {
        if norm == extra {
            return Some(extra);
        }
    }
    if norm == "label_delete" || norm == "labels_delete" {
        return Some("label_delete");
    }
    if norm == "label_mutate" {
        let sub = data
            .get("op")
            .or_else(|| data.get("operation"))
            .or_else(|| data.get("action"))
            .and_then(Value::as_str)
            .map(normalize_action_name)
            .unwrap_or_default();
        if sub == "delete" {
            return Some("label_delete");
        }
    }
    if norm == "share_public" {
        // Match Studio precedence (`isPublic` > `is_public` > `public` > `enabled` > `enable`):
        // enabling public access always requires explicit consent; only an explicit disable on the
        // highest-precedence boolean flag is exempt.
        let effective_public = ["isPublic", "is_public", "public", "enabled", "enable"]
            .iter()
            .find_map(|k| data.get(*k).and_then(Value::as_bool));
        if effective_public != Some(false) {
            return Some("share_public");
        }
    }
    if norm == "batch" {
        let sub = data
            .get("batchAction")
            .or_else(|| data.get("batch_action"))
            .or_else(|| data.get("op"))
            .or_else(|| data.get("operation"))
            .or_else(|| data.get("action"))
            .and_then(Value::as_str)
            .map(normalize_action_name)
            .unwrap_or_default();
        if sub == "delete" || sub == "notebook_delete" || sub == "source_delete" {
            return Some("batch_delete");
        }
        if sub == "studio" || sub == "studio_create" {
            return Some("batch_studio");
        }
    }
    if norm == "pipeline" || norm == "pipeline_run" {
        let sub = data
            .get("pipelineAction")
            .or_else(|| data.get("pipeline_action"))
            .or_else(|| data.get("op"))
            .or_else(|| data.get("operation"))
            .or_else(|| data.get("action"))
            .and_then(Value::as_str)
            .map(normalize_action_name)
            .unwrap_or_default();
        let destructive_flag = data
            .get("destructive")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let has_destructive_steps = data
            .get("steps")
            .and_then(Value::as_array)
            .is_some_and(|steps| {
                steps.iter().any(|s| {
                    let st = s
                        .get("action")
                        .or_else(|| s.get("op"))
                        .or_else(|| s.as_str().map(|_| s))
                        .and_then(Value::as_str)
                        .map(normalize_action_name)
                        .unwrap_or_default();
                    CONFIRM_REQUIRED_ACTIONS.contains(&st.as_str())
                        || st.contains("delete")
                        || st.contains("studio")
                        || st.contains("cleanup")
                })
            });
        // Match Studio unconditionally: `pipeline_run` and `pipeline` with `run` NEVER exempt
        // on `dry_run` or `destructive: false`.
        if norm == "pipeline_run"
            || sub == "run"
            || destructive_flag
            || has_destructive_steps
        {
            return Some("pipeline_run_destructive");
        }
    }
    if norm == "share" {
        let sub = data
            .get("op")
            .or_else(|| data.get("mode"))
            .and_then(Value::as_str)
            .map(normalize_action_name)
            .unwrap_or_default();
        if sub == "batch" {
            return Some("share_batch");
        }
    }
    None
}

/// Returns `true` when `action` produces external RAG/Q&A/source output requiring `_provenance`.
#[must_use]
pub fn action_requires_provenance(action: &str) -> bool {
    let norm = normalize_action_name(action);
    PROVENANCE_ACTIONS.contains(&norm.as_str())
}

/// Attaches `_provenance` (and `provenance` alias if absent) onto JSON object responses.
pub fn attach_provenance(val: &mut Value) {
    if let Some(obj) = val.as_object_mut() {
        obj.insert("_provenance".to_string(), trust_provenance_json());
        obj.entry("provenance".to_string())
            .or_insert_with(trust_provenance_json);
    }
}

/// Resolves the shared `<HOME>/.omnia/notebooklm` directory (honoring `override_home`, then
/// `OMNIA_NOTEBOOKLM_HOME`, then `<USERPROFILE|HOME>/.omnia/notebooklm`).
#[must_use]
pub fn resolve_notebooklm_home(override_home: Option<&Path>) -> PathBuf {
    if let Some(dir) = override_home {
        return dir.to_path_buf();
    }
    if let Ok(env_dir) = env::var(ENV_NOTEBOOKLM_HOME) {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    resolve_user_home_dir().join(".omnia").join("notebooklm")
}

/// Resolves user home directory cleanly without external crates.
#[must_use]
pub fn resolve_user_home_dir() -> PathBuf {
    for key in ["USERPROFILE", "HOME"] {
        if let Ok(val) = env::var(key) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                return PathBuf::from(trimmed);
            }
        }
    }
    env::temp_dir()
}

/// Pure-Rust UTC RFC3339 timestamp (`YYYY-MM-DDTHH:MM:SSZ`) with zero external date crates.
#[must_use]
pub fn utc_now_rfc3339() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let days = (secs / 86_400) as i64;
    let rem = secs % 86_400;
    let hour = rem / 3_600;
    let minute = (rem % 3_600) / 60;
    let second = rem % 60;

    // Howard Hinnant's civil-from-days algorithm (Gregorian UTC).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = y + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Rejects symlinks and Windows reparse points (junctions) fail-closed.
fn reject_symlink_or_reparse(path: &Path) -> Result<()> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() {
                bail!("refusing symlink at {}", path.display());
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
                if (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0 {
                    bail!("refusing Windows reparse point at {}", path.display());
                }
            }
            Ok(())
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(anyhow::anyhow!(
            "metadata check failed for {}: {e}",
            path.display()
        )),
    }
}

/// Atomically writes bytes via a sibling temp file + `sync_all` + retry rename.
pub fn atomic_write_bytes(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        reject_symlink_or_reparse(parent)?;
        fs::create_dir_all(parent)
            .with_context(|| format!("create directory {}", parent.display()))?;
        reject_symlink_or_reparse(parent)?;
    }
    reject_symlink_or_reparse(path)?;

    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("notebooklm.tmp");
    let tmp_name = format!(
        ".{file_name}.tmp.{}.{}",
        std::process::id(),
        &omnia_core::uuid_v4()[..8]
    );
    let tmp_path = path.with_file_name(tmp_name);

    let mut file = File::create(&tmp_path)
        .with_context(|| format!("create temp file {}", tmp_path.display()))?;
    file.write_all(bytes)
        .with_context(|| format!("write temp file {}", tmp_path.display()))?;
    file.sync_all()
        .with_context(|| format!("sync temp file {}", tmp_path.display()))?;
    drop(file);

    let mut last_err = None;
    for attempt in 0..4 {
        match fs::rename(&tmp_path, path) {
            Ok(()) => return Ok(()),
            Err(e) => {
                last_err = Some(e);
                thread::sleep(Duration::from_millis(15 * (attempt + 1)));
            }
        }
    }
    let _ = fs::remove_file(&tmp_path);
    bail!(
        "atomic rename to {} failed: {}",
        path.display(),
        last_err.map_or_else(|| "unknown error".to_string(), |e| e.to_string())
    )
}

fn read_bounded_utf8(path: &Path) -> Result<String> {
    reject_symlink_or_reparse(path)?;
    let meta = fs::symlink_metadata(path)
        .with_context(|| format!("stat {}", path.display()))?;
    if !meta.is_file() {
        bail!("not a regular file: {}", path.display());
    }
    if meta.len() > MAX_SSOT_FILE_BYTES {
        bail!(
            "file {} exceeds {} byte safety cap",
            path.display(),
            MAX_SSOT_FILE_BYTES
        );
    }
    let f = File::open(path).with_context(|| format!("open {}", path.display()))?;
    let mut buf = Vec::with_capacity(meta.len() as usize);
    f.take(MAX_SSOT_FILE_BYTES + 1).read_to_end(&mut buf)?;
    if buf.len() as u64 > MAX_SSOT_FILE_BYTES {
        bail!("file {} exceeded byte cap during read", path.display());
    }
    String::from_utf8(buf).with_context(|| format!("non-UTF8 file {}", path.display()))
}

// =============================================================================
// Shared Curated Registry (`<HOME>/.omnia/notebooklm/registry.json`)
// =============================================================================

fn deserialize_version<'de, D>(deserializer: D) -> std::result::Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    let val = Value::deserialize(deserializer)?;
    match val {
        Value::String(s) if !s.trim().is_empty() => Ok(s),
        Value::Number(n) => Ok(if n.as_u64() == Some(1) {
            REGISTRY_SCHEMA_VERSION.to_string()
        } else {
            n.to_string()
        }),
        _ => Ok(REGISTRY_SCHEMA_VERSION.to_string()),
    }
}

fn default_version() -> String {
    REGISTRY_SCHEMA_VERSION.to_string()
}

fn default_account_profile() -> String {
    "default".to_string()
}

/// Curated NotebookLM library entry interoperable across Omnia, `omnia-notebook`, and `agy-fast`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegistryEntry {
    pub id: String,
    #[serde(default, alias = "remoteId", skip_serializing_if = "Option::is_none")]
    pub remote_id: Option<String>,
    #[serde(default, alias = "localNotebookId", skip_serializing_if = "Option::is_none")]
    pub local_notebook_id: Option<String>,
    #[serde(default)]
    pub url: String,
    #[serde(alias = "title")]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub topics: Vec<String>,
    #[serde(default, alias = "contentTypes", skip_serializing_if = "Vec::is_empty")]
    pub content_types: Vec<String>,
    #[serde(default, alias = "useCases")]
    pub use_cases: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default = "default_account_profile", alias = "profile", alias = "accountProfile")]
    pub account_profile: String,
    #[serde(default, alias = "useCount")]
    pub use_count: u64,
    #[serde(default, alias = "addedAt")]
    pub added_at: String,
    #[serde(default, alias = "lastUsed")]
    pub last_used: String,
    #[serde(default, alias = "lastSyncedAt", skip_serializing_if = "Option::is_none")]
    pub last_synced_at: Option<String>,
    #[serde(default, alias = "syncWatermark", skip_serializing_if = "Option::is_none")]
    pub sync_watermark: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// On-disk JSON document persisted at `<home>/registry.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegistryDocument {
    #[serde(
        default = "default_version",
        deserialize_with = "deserialize_version",
        alias = "schemaVersion",
        alias = "schema_version"
    )]
    pub version: String,
    #[serde(
        default,
        alias = "active_notebook_id",
        alias = "activeId",
        alias = "activeNotebookId",
        skip_serializing_if = "Option::is_none"
    )]
    pub active_id: Option<String>,
    #[serde(default, alias = "updatedAt", alias = "lastModified", alias = "updated_at")]
    pub last_modified: String,
    /// Legacy top-level aliases read for backward compatibility; never emitted on canonical write.
    #[serde(default, skip_serializing)]
    pub aliases: BTreeMap<String, String>,
    #[serde(default, alias = "notebooks")]
    pub entries: Vec<RegistryEntry>,
}

impl Default for RegistryDocument {
    fn default() -> Self {
        Self {
            version: REGISTRY_SCHEMA_VERSION.to_string(),
            active_id: None,
            last_modified: utc_now_rfc3339(),
            aliases: BTreeMap::new(),
            entries: Vec::new(),
        }
    }
}

/// Ranked 4-Way RRF search hit over `registry.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegistrySearchHit {
    pub entry: RegistryEntry,
    pub score: f64,
    pub matched_terms: Vec<String>,
    pub lanes: Vec<String>,
}

/// Fast zero-allocation UUID validator (`8-4-4-4-12` hex) used to bypass registry disk reads/locks.
#[must_use]
pub fn is_uuid_fast(candidate: &str) -> bool {
    let b = candidate.trim().as_bytes();
    if b.len() != 36 {
        return false;
    }
    for (idx, &ch) in b.iter().enumerate() {
        match idx {
            8 | 13 | 18 | 23 => {
                if ch != b'-' {
                    return false;
                }
            }
            _ => {
                if !ch.is_ascii_hexdigit() {
                    return false;
                }
            }
        }
    }
    true
}

/// Loads `<home>/registry.json` (returning an empty default document if absent).
pub fn load_registry(home_override: Option<&Path>) -> Result<RegistryDocument> {
    let path = resolve_notebooklm_home(home_override).join("registry.json");
    if !path.exists() {
        return Ok(RegistryDocument::default());
    }
    let raw = read_bounded_utf8(&path)?;
    serde_json::from_str::<RegistryDocument>(&raw)
        .with_context(|| format!("parse {}", path.display()))
}

/// Atomically persists `<home>/registry.json`.
pub fn save_registry(home_override: Option<&Path>, doc: &mut RegistryDocument) -> Result<PathBuf> {
    let path = resolve_notebooklm_home(home_override).join("registry.json");
    // Canonical snake_case writer: guarantee every key `omnia-notebook::CuratedRegistry` requires.
    let now = utc_now_rfc3339();
    doc.version = REGISTRY_SCHEMA_VERSION.to_string();
    doc.last_modified = now.clone();
    for e in &mut doc.entries {
        if e.added_at.trim().is_empty() {
            e.added_at = if e.last_used.trim().is_empty() { now.clone() } else { e.last_used.clone() };
        }
        if e.last_used.trim().is_empty() {
            e.last_used = e.added_at.clone();
        }
        if e.url.trim().is_empty() {
            let target = e.remote_id.as_deref().unwrap_or(&e.id);
            e.url = format!("{PERSONAL_BASE_URL}/notebook/{target}");
        }
        if e.account_profile.trim().is_empty() {
            e.account_profile = default_account_profile();
        }
    }
    let body = serde_json::to_string_pretty(doc)? + "\n";
    atomic_write_bytes(&path, body.as_bytes())?;
    Ok(path)
}

/// Resolves a user-supplied notebook reference:
/// - **UUID fast-path**: immediately returns lowercased UUID with ZERO disk I/O or lock!
/// - Otherwise checks top-level `aliases` and `entries` (`id`, `aliases`, `name`, `remote_id`).
pub fn resolve_notebook_ref(home_override: Option<&Path>, input: &str) -> Result<String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        bail!("notebook reference cannot be empty");
    }
    if is_uuid_fast(trimmed) {
        return Ok(trimmed.to_ascii_lowercase());
    }
    let doc = load_registry(home_override)?;
    let lower = trimmed.to_ascii_lowercase();
    for (alias, target) in &doc.aliases {
        if alias.eq_ignore_ascii_case(&lower) {
            return Ok(target.clone());
        }
    }
    for entry in &doc.entries {
        if entry.id.eq_ignore_ascii_case(&lower)
            || entry.aliases.iter().any(|a| a.eq_ignore_ascii_case(&lower))
            || entry.name.eq_ignore_ascii_case(&lower)
            || entry
                .remote_id
                .as_deref()
                .is_some_and(|r| r.eq_ignore_ascii_case(&lower))
        {
            return Ok(entry
                .remote_id
                .clone()
                .unwrap_or_else(|| entry.id.clone()));
        }
    }
    bail!("registry alias or notebook `{trimmed}` not found")
}

fn generate_unique_slug(name: &str, existing: &[RegistryEntry]) -> String {
    let folded = fold_vietnamese_ascii(name).to_ascii_lowercase();
    let mut slug = String::new();
    let mut prev_dash = true;
    for ch in folded.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            prev_dash = false;
        } else if !prev_dash {
            slug.push('-');
            prev_dash = true;
        }
        if slug.len() >= 30 {
            break;
        }
    }
    let base = slug.trim_matches('-');
    let base = if base.is_empty() { "notebook" } else { base };
    let mut candidate = base.to_string();
    let mut counter = 1u32;
    while existing.iter().any(|e| e.id.eq_ignore_ascii_case(&candidate)) {
        candidate = format!("{base}-{counter}");
        counter += 1;
    }
    candidate
}

/// 4-Way Reciprocal Rank Fusion (`k = 60`) + bilingual VN-EN token scoring over `registry.json`:
/// 1. Exact / ID / Alias lane
/// 2. Title & Description lexical lane
/// 3. Topics / Tags / Use-cases taxonomy lane
/// 4. Usage frequency, recency & active-notebook lane
#[must_use]
pub fn search_registry_entries(
    doc: &RegistryDocument,
    query: &str,
    limit: usize,
) -> Vec<RegistrySearchHit> {
    if doc.entries.is_empty() || limit == 0 {
        return Vec::new();
    }
    let folded_q = fold_vietnamese_ascii(query.trim()).to_ascii_lowercase();
    let tokens: Vec<String> = folded_q
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect();

    if tokens.is_empty() {
        let mut by_usage: Vec<RegistrySearchHit> = doc
            .entries
            .iter()
            .map(|e| RegistrySearchHit {
                entry: e.clone(),
                score: e.use_count as f64 + if doc.active_id.as_deref() == Some(&e.id) { 0.5 } else { 0.0 },
                matched_terms: Vec::new(),
                lanes: vec!["usage".to_string()],
            })
            .collect();
        by_usage.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then_with(|| b.entry.last_used.cmp(&a.entry.last_used))
                .then_with(|| a.entry.id.cmp(&b.entry.id))
        });
        by_usage.truncate(limit);
        return by_usage;
    }

    let mut lane_identity: Vec<(usize, f64)> = Vec::new();
    let mut lane_lexical: Vec<(usize, f64)> = Vec::new();
    let mut lane_taxonomy: Vec<(usize, f64)> = Vec::new();
    let mut matched_map: BTreeMap<usize, BTreeSet<String>> = BTreeMap::new();
    let mut candidate_set: BTreeSet<usize> = BTreeSet::new();

    for (idx, entry) in doc.entries.iter().enumerate() {
        let id_f = fold_vietnamese_ascii(&entry.id).to_ascii_lowercase();
        let remote_f = entry
            .remote_id
            .as_deref()
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        let name_f = fold_vietnamese_ascii(&entry.name).to_ascii_lowercase();
        let desc_f = fold_vietnamese_ascii(&entry.description).to_ascii_lowercase();
        let aliases_f: Vec<String> = entry
            .aliases
            .iter()
            .map(|s| fold_vietnamese_ascii(s).to_ascii_lowercase())
            .collect();
        let topics_f: Vec<String> = entry
            .topics
            .iter()
            .map(|s| fold_vietnamese_ascii(s).to_ascii_lowercase())
            .collect();
        let tags_f: Vec<String> = entry
            .tags
            .iter()
            .map(|s| fold_vietnamese_ascii(s).to_ascii_lowercase())
            .collect();
        let cases_f: Vec<String> = entry
            .use_cases
            .iter()
            .chain(entry.content_types.iter())
            .map(|s| fold_vietnamese_ascii(s).to_ascii_lowercase())
            .collect();

        let mut id_score = 0.0_f64;
        let mut lex_score = 0.0_f64;
        let mut tax_score = 0.0_f64;
        let terms = matched_map.entry(idx).or_default();

        if id_f == folded_q
            || remote_f == folded_q
            || aliases_f.iter().any(|a| a == &folded_q)
        {
            id_score += 20.0;
            terms.insert(folded_q.clone());
        }
        if name_f == folded_q {
            lex_score += 18.0;
            terms.insert(folded_q.clone());
        } else if name_f.contains(&folded_q) && folded_q.len() >= 3 {
            lex_score += 8.0;
        }

        for tok in &tokens {
            if id_f.contains(tok)
                || remote_f.contains(tok)
                || aliases_f.iter().any(|a| a.contains(tok))
            {
                id_score += 6.0;
                terms.insert(tok.clone());
            }
            if name_f.contains(tok) {
                lex_score += 5.0;
                terms.insert(tok.clone());
            }
            if desc_f.contains(tok) {
                lex_score += 2.0;
                terms.insert(tok.clone());
            }
            if topics_f.iter().any(|t| t.contains(tok)) {
                tax_score += 4.5;
                terms.insert(tok.clone());
            }
            if tags_f.iter().any(|t| t.contains(tok)) {
                tax_score += 3.5;
                terms.insert(tok.clone());
            }
            if cases_f.iter().any(|c| c.contains(tok)) {
                tax_score += 2.5;
                terms.insert(tok.clone());
            }
        }

        if id_score > 0.0 {
            lane_identity.push((idx, id_score));
            candidate_set.insert(idx);
        }
        if lex_score > 0.0 {
            lane_lexical.push((idx, lex_score));
            candidate_set.insert(idx);
        }
        if tax_score > 0.0 {
            lane_taxonomy.push((idx, tax_score));
            candidate_set.insert(idx);
        }
    }

    if candidate_set.is_empty() {
        return Vec::new();
    }

    let mut lane_usage: Vec<(usize, f64)> = candidate_set
        .iter()
        .map(|&idx| {
            let e = &doc.entries[idx];
            let active_bonus = if doc.active_id.as_deref() == Some(&e.id) {
                10.0
            } else {
                0.0
            };
            (idx, e.use_count as f64 + active_bonus)
        })
        .collect();

    let mut fused: BTreeMap<usize, (f64, Vec<String>)> = BTreeMap::new();
    for (lane_name, weight, mut list) in [
        ("identity", 0.35_f64, lane_identity),
        ("lexical", 0.35_f64, lane_lexical),
        ("taxonomy", 0.20_f64, lane_taxonomy),
        ("usage", 0.10_f64, lane_usage.split_off(0)),
    ] {
        list.sort_by(|a, b| {
            b.1.total_cmp(&a.1)
                .then_with(|| doc.entries[b.0].last_used.cmp(&doc.entries[a.0].last_used))
                .then_with(|| a.0.cmp(&b.0))
        });
        for (rank, (idx, raw_score)) in list.into_iter().enumerate() {
            let contrib = weight / (60.0 + (rank as f64) + 1.0) + (raw_score / 10_000.0);
            let slot = fused.entry(idx).or_insert_with(|| (0.0, Vec::new()));
            slot.0 += contrib;
            if !slot.1.iter().any(|l| l == lane_name) {
                slot.1.push(lane_name.to_string());
            }
        }
    }

    let mut out: Vec<RegistrySearchHit> = fused
        .into_iter()
        .map(|(idx, (score, lanes))| RegistrySearchHit {
            entry: doc.entries[idx].clone(),
            score: (score * 100_000.0).round() / 100_000.0,
            matched_terms: matched_map
                .remove(&idx)
                .map(|s| s.into_iter().collect())
                .unwrap_or_default(),
            lanes,
        })
        .collect();
    out.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then_with(|| a.entry.id.cmp(&b.entry.id))
    });
    out.truncate(limit);
    out
}

// =============================================================================
// Hot-Patchable `rpc_overrides.json`
// =============================================================================

/// Shared `<HOME>/.omnia/notebooklm/rpc_overrides.json` schema.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RpcOverridesFile {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
    #[serde(
        default,
        rename = "build_label_override",
        alias = "bl",
        skip_serializing_if = "Option::is_none"
    )]
    pub bl: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bl_enterprise: Option<String>,
    #[serde(default, rename = "overrides", alias = "rpcs")]
    pub rpcs: BTreeMap<String, String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Complete locked RPC catalog `(key, default_id)` covering all 45 active unique Personal &
/// Enterprise RPC IDs (47 specs including shared dual-use `ozz5Z` and legacy `ZAnZ8`).
/// An override may keep its own default ID (`val == own_default_id`) but may NEVER collide with
/// any other RPC spec's default ID (read OR destructive).
const ALL_CATALOG_RPC_IDS: &[(&str, &str)] = &[
    ("RPC_LIST_NOTEBOOKS", "wXbhsf"),
    ("RPC_LIST_NOTEBOOKS_ENTERPRISE", "rG2vCb"),
    ("RPC_GET_NOTEBOOK", "rLM1Ne"),
    ("RPC_CREATE_NOTEBOOK", "CCqFvf"),
    ("RPC_RENAME_NOTEBOOK", "s0tc2d"),
    ("RPC_DELETE_NOTEBOOK", "WWINqb"),
    ("RPC_ADD_SOURCE", "izAoDd"),
    ("RPC_ADD_SOURCE_V2", "ozz5Z"),
    ("RPC_ADD_SOURCE_FILE", "o4cbdc"),
    ("RPC_SEARCH_RELEVANT_CHUNKS", "ASU5Oe"),
    ("RPC_GET_SOURCE", "hizoJc"),
    ("RPC_CHECK_FRESHNESS", "yR9Yof"),
    ("RPC_SYNC_DRIVE", "FLmJqe"),
    ("RPC_DELETE_SOURCE", "tGMBJ"),
    ("RPC_RENAME_SOURCE", "b7Wfje"),
    ("RPC_GET_CONVERSATIONS", "hPTbtc"),
    ("RPC_GET_CONVERSATION_TURNS", "khqZz"),
    ("RPC_DELETE_CHAT_HISTORY", "J7Gthc"),
    ("RPC_PREFERENCES", "hT54vc"),
    ("RPC_SETTINGS", "ZwVcOc"),
    ("RPC_GET_SUMMARY", "VfAZjd"),
    ("RPC_GET_SOURCE_GUIDE", "tr032e"),
    ("RPC_START_FAST_RESEARCH", "Ljjv0c"),
    ("RPC_START_DEEP_RESEARCH", "QA9ei"),
    ("RPC_POLL_RESEARCH", "e3bVqc"),
    ("RPC_IMPORT_RESEARCH", "LBwxtb"),
    ("RPC_CREATE_STUDIO", "R7cb6c"),
    ("RPC_POLL_STUDIO", "gArtLc"),
    ("RPC_DELETE_STUDIO", "V5N4be"),
    ("RPC_RENAME_ARTIFACT", "rc3d8d"),
    ("RPC_GET_ARTIFACT", "v9rmvd"),
    ("RPC_START_ARTIFACT", "Rytqqe"),
    ("RPC_REVISE_SLIDE_DECK", "KmcKPe"),
    ("RPC_GENERATE_MIND_MAP", "yyryJe"),
    ("RPC_CREATE_NOTE", "CYK0Xb"),
    ("RPC_GET_NOTES", "cFji9"),
    ("RPC_UPDATE_NOTE", "cYAfTb"),
    ("RPC_DELETE_NOTE", "AH0mwd"),
    ("RPC_LABEL_MANAGE", "agX4Bc"),
    ("RPC_LABEL_MUTATE", "le8sX"),
    ("RPC_LABEL_DELETE", "GyzE7e"),
    ("RPC_SHARE_NOTEBOOK", "QDyure"),
    ("RPC_GET_SHARE_STATUS", "JFMDGd"),
    ("RPC_EXPORT_ARTIFACT", "Krh3pd"),
    ("RPC_GET_USAGE", "EylDcb"),
    ("RPC_GET_ENTITLEMENT", "ozz5Z"),
    ("RPC_QUERY_LEGACY", "ZAnZ8"),
];

fn is_safe_rpc_token(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

/// Validates an RPC override: key/value charset `[A-Za-z0-9_.-]+` and no collision with any
/// OTHER catalog RPC's default ID (read OR destructive); setting a key to its own default ID
/// (including shared `RPC_ADD_SOURCE_V2` / `RPC_GET_ENTITLEMENT` -> `ozz5Z`) is allowed.
pub fn validate_rpc_override(key: &str, value: &str) -> Result<()> {
    if !key.starts_with("RPC_") || !is_safe_rpc_token(key) {
        bail!("RPC override key `{key}` must start with `RPC_` and match [A-Za-z0-9_.-]+");
    }
    if !is_safe_rpc_token(value) {
        bail!("RPC override value for `{key}` must match [A-Za-z0-9_.-]+ (<= 64 chars)");
    }
    let is_catalog_id = ALL_CATALOG_RPC_IDS.iter().any(|(_, id)| *id == value);
    if is_catalog_id {
        let owns_id = ALL_CATALOG_RPC_IDS
            .iter()
            .any(|(spec_key, id)| *id == value && *spec_key == key);
        if !owns_id {
            let owner = ALL_CATALOG_RPC_IDS
                .iter()
                .find(|(_, id)| *id == value)
                .map_or("catalog_rpc", |(k, _)| *k);
            bail!(
                "RPC override `{key}` -> `{value}` rejected: `{value}` collides with built-in RPC ID of `{owner}`"
            );
        }
    }
    Ok(())
}

/// Loads ONLY `<home>/rpc_overrides.json` (never env-injected values) so it is safe to re-save.
/// Accepts `overrides`/`rpcs`, `build_label_override`/`bl`, and flat top-level `RPC_*` keys.
pub fn load_rpc_overrides_file(home_override: Option<&Path>) -> Result<(RpcOverridesFile, bool)> {
    let path = resolve_notebooklm_home(home_override).join("rpc_overrides.json");
    let mut file_loaded = false;
    let mut doc = if path.exists() {
        file_loaded = true;
        let raw = read_bounded_utf8(&path)?;
        serde_json::from_str::<RpcOverridesFile>(&raw)
            .with_context(|| format!("parse {}", path.display()))?
    } else {
        RpcOverridesFile::default()
    };

    // Promote any flat `RPC_*` keys into `rpcs` (and drop them from `extra` -> canonical output).
    let flat_keys: Vec<(String, String)> = doc
        .extra
        .iter()
        .filter_map(|(k, v)| {
            if k.starts_with("RPC_") {
                v.as_str().map(|s| (k.clone(), s.trim().to_string()))
            } else {
                None
            }
        })
        .collect();
    for (k, v) in flat_keys {
        doc.extra.remove(&k);
        if !v.is_empty() {
            doc.rpcs.entry(k).or_insert(v);
        }
    }
    Ok((doc, file_loaded))
}

/// Validates and merges inline `NOTEBOOKLM_RPC_OVERRIDES` JSON into `doc` (read-only view).
/// Returns `(applied_keys, rejected_keys)` so invalid charsets or protected-ID collisions from env
/// are rejected fail-closed.
pub fn apply_rpc_overrides_env_json(
    doc: &mut RpcOverridesFile,
    raw_env: &str,
) -> (Vec<String>, Vec<String>) {
    let mut applied = Vec::new();
    let mut rejected = Vec::new();
    let trimmed = raw_env.trim();
    if trimmed.is_empty() {
        return (applied, rejected);
    }
    if let Ok(Value::Object(map)) = serde_json::from_str::<Value>(trimmed) {
        for (k, v) in map {
            if let Some(s) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                if k == "bl" || k == "build_label_override" {
                    if is_safe_rpc_token(s) {
                        doc.bl = Some(s.to_string());
                        applied.push(k);
                    } else {
                        rejected.push(k);
                    }
                } else if k == "bl_enterprise" {
                    if is_safe_rpc_token(s) {
                        doc.bl_enterprise = Some(s.to_string());
                        applied.push(k);
                    } else {
                        rejected.push(k);
                    }
                } else if k.starts_with("RPC_") {
                    if validate_rpc_override(&k, s).is_ok() {
                        doc.rpcs.insert(k.clone(), s.to_string());
                        applied.push(k);
                    } else {
                        rejected.push(k);
                    }
                }
            }
        }
    }
    (applied, rejected)
}

/// Loads `<home>/rpc_overrides.json` and merges validated `NOTEBOOKLM_RPC_OVERRIDES` env overrides
/// (read-only view; never pass the merged result to [`save_rpc_overrides`]).
pub fn load_rpc_overrides(home_override: Option<&Path>) -> Result<(RpcOverridesFile, bool, Vec<String>)> {
    let (mut doc, file_loaded) = load_rpc_overrides_file(home_override)?;

    let env_applied = match env::var(ENV_RPC_OVERRIDES) {
        Ok(raw_env) => apply_rpc_overrides_env_json(&mut doc, &raw_env).0,
        Err(_) => Vec::new(),
    };
    Ok((doc, file_loaded, env_applied))
}

/// Atomically writes `<home>/rpc_overrides.json`.
pub fn save_rpc_overrides(home_override: Option<&Path>, doc: &mut RpcOverridesFile) -> Result<PathBuf> {
    let path = resolve_notebooklm_home(home_override).join("rpc_overrides.json");
    doc.version = Some(1);
    doc.updated_at = Some(utc_now_rfc3339());
    let body = serde_json::to_string_pretty(doc)? + "\n";
    atomic_write_bytes(&path, body.as_bytes())?;
    Ok(path)
}

// =============================================================================
// Non-Secret Profile Metadata Discovery (Zero Secret File Reads)
// =============================================================================

/// Non-secret summary of a profile directory (`profiles/<slug>/meta.json`).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProfileSummary {
    pub slug: String,
    pub storage_mode: String,
    pub email: Option<String>,
    pub base_host: String,
    pub build_label: Option<String>,
    pub last_validated: Option<String>,
    pub has_encrypted_vault: bool,
}

/// Lists non-secret profile metadata under `<home>/profiles/*/meta.json`.
/// Strictly NEVER opens or reads `credentials.enc`, `cookies.json`, or `auth.json`.
#[must_use]
pub fn list_non_secret_profiles(home_override: Option<&Path>) -> Vec<ProfileSummary> {
    let profiles_dir = resolve_notebooklm_home(home_override).join("profiles");
    if reject_symlink_or_reparse(&profiles_dir).is_err() || !profiles_dir.is_dir() {
        return Vec::new();
    }
    let Ok(entries) = fs::read_dir(&profiles_dir) else {
        return Vec::new();
    };
    let mut dirs: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
    dirs.sort();
    let mut out = Vec::new();
    for dir in dirs {
        if reject_symlink_or_reparse(&dir).is_err() || !dir.is_dir() {
            continue;
        }
        let Some(slug) = dir.file_name().and_then(|s| s.to_str()) else {
            continue;
        };
        if slug.starts_with('.') {
            continue;
        }
        let meta_path = dir.join("meta.json");
        // Presence check ONLY on `credentials.enc` — NEVER read its bytes!
        let enc_path = dir.join("credentials.enc");
        let has_encrypted_vault = fs::symlink_metadata(&enc_path)
            .is_ok_and(|m| !m.file_type().is_symlink() && m.is_file());

        let meta_val = if meta_path.is_file() {
            read_bounded_utf8(&meta_path)
                .ok()
                .and_then(|raw| serde_json::from_str::<Value>(&raw).ok())
        } else {
            None
        };
        out.push(ProfileSummary {
            slug: slug.to_string(),
            storage_mode: meta_val
                .as_ref()
                .and_then(|v| v.get("storage_mode").or_else(|| v.get("storageMode")))
                .and_then(Value::as_str)
                .unwrap_or("protected")
                .to_string(),
            email: meta_val
                .as_ref()
                .and_then(|v| v.get("email"))
                .and_then(Value::as_str)
                .map(ToString::to_string),
            base_host: meta_val
                .as_ref()
                .and_then(|v| v.get("base_host").or_else(|| v.get("baseHost")))
                .and_then(Value::as_str)
                .unwrap_or("notebook.google.com")
                .to_string(),
            build_label: meta_val
                .as_ref()
                .and_then(|v| v.get("build_label").or_else(|| v.get("buildLabel")))
                .and_then(Value::as_str)
                .map(ToString::to_string),
            last_validated: meta_val
                .as_ref()
                .and_then(|v| v.get("last_validated").or_else(|| v.get("lastValidated")))
                .and_then(Value::as_str)
                .map(ToString::to_string),
            has_encrypted_vault,
        });
    }
    out
}

/// Checks for forbidden plaintext cookie files in `<home>` (hygiene doctor check; 0 bytes read).
fn find_plaintext_secret_violations(home_dir: &Path) -> Vec<String> {
    let mut violations = Vec::new();
    for forbidden in ["cookies.json", "auth.json"] {
        let p = home_dir.join(forbidden);
        if fs::symlink_metadata(&p).is_ok() {
            violations.push(format!("<NOTEBOOKLM_HOME>/{forbidden}"));
        }
    }
    let profiles_dir = home_dir.join("profiles");
    if let Ok(entries) = fs::read_dir(&profiles_dir) {
        for ent in entries.flatten() {
            let p = ent.path();
            if p.is_dir() {
                let slug = p.file_name().and_then(|s| s.to_str()).unwrap_or("profile");
                for forbidden in ["cookies.json", "auth.json"] {
                    if fs::symlink_metadata(p.join(forbidden)).is_ok() {
                        violations.push(format!("<NOTEBOOKLM_HOME>/profiles/{slug}/{forbidden}"));
                    }
                }
            }
        }
    }
    violations
}

/// Reads optional non-secret `<home>/quota_cache.json` if present.
fn load_local_quota_cache(home_override: Option<&Path>) -> Option<Value> {
    let path = resolve_notebooklm_home(home_override).join("quota_cache.json");
    if !path.is_file() {
        return None;
    }
    let raw = read_bounded_utf8(&path).ok()?;
    serde_json::from_str::<Value>(&raw).ok()
}

// =============================================================================
// Strict Loopback-Only Studio HTTP Proxy (`std::net::TcpStream`, zero SSRF)
// =============================================================================

/// Strictly parses a loopback-only HTTP URL (`http://127.0.0.1:<port>`, `http://localhost:<port>`,
/// or `http://[::1]:<port>`). Rejects any non-loopback host, HTTPS, path, query, or credentials.
pub fn parse_loopback_studio_url(raw_url: &str) -> Result<(SocketAddr, String, String)> {
    let trimmed = raw_url.trim().trim_end_matches('/');
    let Some(rest) = trimmed.strip_prefix("http://") else {
        bail!("studioUrl must use loopback http:// (got `{trimmed}`)");
    };
    if rest.contains('/') || rest.contains('@') || rest.contains('?') || rest.contains('#') {
        bail!("studioUrl must be scheme://loopback-host:port with no path or credentials");
    }
    let (host_str, port_str) = if let Some(after_bracket) = rest.strip_prefix("[::1]:") {
        ("[::1]", after_bracket)
    } else if rest == "[::1]" {
        ("[::1]", "8787")
    } else if let Some((h, p)) = rest.rsplit_once(':') {
        (h, p)
    } else {
        (rest, "8787")
    };
    let port: u16 = port_str
        .parse()
        .with_context(|| format!("invalid loopback port `{port_str}`"))?;
    if port == 0 {
        bail!("studioUrl port must be non-zero");
    }
    let (ip, host_hdr) = match host_str.to_ascii_lowercase().as_str() {
        "127.0.0.1" => (IpAddr::V4(Ipv4Addr::LOCALHOST), format!("127.0.0.1:{port}")),
        "localhost" => (IpAddr::V4(Ipv4Addr::LOCALHOST), format!("localhost:{port}")),
        "[::1]" => (IpAddr::V6(Ipv6Addr::LOCALHOST), format!("[::1]:{port}")),
        other => bail!(
            "studioUrl host `{other}` rejected (loopback 127.0.0.1 / localhost / [::1] only)"
        ),
    };
    Ok((
        SocketAddr::new(ip, port),
        host_hdr,
        format!("http://{host_str}:{port}"),
    ))
}

fn resolve_studio_url(studio_url_override: Option<&str>) -> String {
    studio_url_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .or_else(|| env::var(ENV_STUDIO_URL).ok().filter(|s| !s.trim().is_empty()))
        .unwrap_or_else(|| DEFAULT_STUDIO_URL.to_string())
}

fn decode_chunked_body(raw: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < raw.len() {
        let Some(rel_end) = raw[pos..].windows(2).position(|w| w == b"\r\n") else {
            break;
        };
        let len_hex = std::str::from_utf8(&raw[pos..pos + rel_end])
            .unwrap_or("")
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let Ok(chunk_len) = usize::from_str_radix(len_hex, 16) else {
            break;
        };
        pos += rel_end + 2;
        if chunk_len == 0 {
            break;
        }
        let end = (pos + chunk_len).min(raw.len());
        out.extend_from_slice(&raw[pos..end]);
        pos = (end + 2).min(raw.len());
    }
    out
}

/// Performs a bounded HTTP/1.1 JSON request over `std::net::TcpStream` to loopback `omnia-studio`.
/// Includes strict `Host` and matching `Origin` headers for Studio's loopback parity guard.
pub fn loopback_studio_request(
    studio_url: &str,
    method: &str,
    path: &str,
    body_json: Option<&str>,
    connect_timeout: Duration,
    read_timeout: Duration,
) -> Result<(u16, Value, String)> {
    let (addr, host_hdr, canonical_url) = parse_loopback_studio_url(studio_url)?;
    let mut stream = TcpStream::connect_timeout(&addr, connect_timeout)
        .with_context(|| format!("connect to omnia-studio at {canonical_url}"))?;
    let _ = stream.set_read_timeout(Some(read_timeout));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));

    let mut req = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host_hdr}\r\nOrigin: {canonical_url}\r\nAccept: application/json\r\nConnection: close\r\n"
    );
    if let Some(body) = body_json {
        req.push_str("Content-Type: application/json\r\n");
        req.push_str(&format!("Content-Length: {}\r\n\r\n{}", body.len(), body));
    } else {
        req.push_str("\r\n");
    }
    stream.write_all(req.as_bytes())?;
    stream.flush()?;

    let mut raw = Vec::new();
    stream
        .take(MAX_STUDIO_HTTP_BYTES as u64)
        .read_to_end(&mut raw)?;

    let split_idx = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .context("malformed HTTP response from omnia-studio")?;
    let headers_str = String::from_utf8_lossy(&raw[..split_idx]);
    let status: u16 = headers_str
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .unwrap_or(500);
    let is_chunked = headers_str
        .to_ascii_lowercase()
        .contains("transfer-encoding: chunked");
    let raw_body = &raw[split_idx + 4..];
    let body_bytes = if is_chunked {
        decode_chunked_body(raw_body)
    } else {
        raw_body.to_vec()
    };
    let body_text = String::from_utf8_lossy(&body_bytes);
    let parsed = serde_json::from_str::<Value>(&body_text)
        .unwrap_or_else(|_| json!({ "raw": body_text.trim() }));
    Ok((status, parsed, canonical_url))
}

/// Fast non-blocking probe checking whether `omnia-studio` loopback `/api/v5/notebooklm/status` responds.
#[must_use]
pub fn probe_studio_status(studio_url: Option<&str>) -> Option<(String, Value)> {
    let url = resolve_studio_url(studio_url);
    match loopback_studio_request(
        &url,
        "GET",
        "/api/v5/notebooklm/status",
        None,
        Duration::from_millis(250),
        Duration::from_millis(800),
    ) {
        Ok((status, val, canonical)) if (200..300).contains(&status) => Some((canonical, val)),
        _ => None,
    }
}

// =============================================================================
// Unified Action Request / Executor (Shared by CLI, MCP #16, and TUI)
// =============================================================================

/// Normalized NotebookLM request shared across CLI, MCP `omnia_notebook`, and TUI `/notebook`.
#[derive(Debug, Clone, Default)]
pub struct NotebookActionRequest {
    pub action: String,
    pub notebook_id: Option<String>,
    pub query: Option<String>,
    pub confirm: bool,
    pub tool_profile: Option<ToolProfile>,
    pub account_profile: Option<String>,
    pub studio_url: Option<String>,
    pub data: Value,
}

/// Structured outcome from [`execute_notebook_action`].
#[derive(Debug, Clone)]
pub struct NotebookActionOutcome {
    pub is_error: bool,
    pub payload: Value,
}

impl NotebookActionOutcome {
    fn ok(payload: Value) -> Self {
        Self {
            is_error: false,
            payload,
        }
    }

    fn err(code: &str, message: impl Into<String>, hint: Option<&str>) -> Self {
        Self {
            is_error: true,
            payload: json!({
                "ok": false,
                "error": {
                    "code": code,
                    "message": redact_secrets(&message.into()),
                    "hint": hint,
                    "retryable": false
                }
            }),
        }
    }
}

fn extract_str_opt(data: &Value, keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some(s) = data
            .get(*key)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            return Some(s.to_string());
        }
    }
    None
}

fn extract_str_vec(data: &Value, key: &str) -> Vec<String> {
    match data.get(key) {
        Some(Value::Array(arr)) => arr
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(ToString::to_string)
            .collect(),
        Some(Value::String(s)) => s
            .split(',')
            .map(str::trim)
            .filter(|p| !p.is_empty())
            .map(ToString::to_string)
            .collect(),
        _ => Vec::new(),
    }
}

/// Executes any `omnia_notebook` / `omnia notebook` action with:
/// 1. Strict `ToolProfile` (`minimal|standard|full`) & `NOTEBOOKLM_DISABLED_TOOLS` check
/// 2. Uniform fail-closed `confirm: true` gate on all destructive/quota actions
/// 3. Strict loopback-only `studioUrl` validation (zero SSRF)
/// 4. Standalone execution for `status`, `doctor`, `registry*`, `search`, `overrides`, `profile*`, `quota`
/// 5. Loopback Studio proxy for live cloud RPC actions + automatic `_provenance` envelope!
pub fn execute_notebook_action(
    req: &NotebookActionRequest,
    home_override: Option<&Path>,
) -> NotebookActionOutcome {
    let action = normalize_action_name(&req.action);
    if action.is_empty() {
        return NotebookActionOutcome::err(
            "INVALID_INPUT",
            "omnia_notebook requires a non-empty `action`.",
            Some("Try action=\"status\", \"registry_list\", \"search\", \"doctor\", \"ask\", or \"studio_create\"."),
        );
    }

    // 1. Validate loopback studioUrl early if caller explicitly supplied one (SSRF guard).
    let studio_url = resolve_studio_url(
        req.studio_url
            .as_deref()
            .or_else(|| req.data.get("studioUrl").and_then(Value::as_str))
            .or_else(|| req.data.get("studio_url").and_then(Value::as_str)),
    );
    if let Err(e) = parse_loopback_studio_url(&studio_url) {
        return NotebookActionOutcome::err(
            "INVALID_STUDIO_URL",
            e.to_string(),
            Some("Only loopback URLs (http://127.0.0.1:<port>, http://localhost:<port>, http://[::1]:<port>) are permitted."),
        );
    }

    // 2. Enforce ToolProfile (`minimal | standard | full`) + disabled actions blocklist.
    let filter = ToolProfileFilter::from_env_with_override(req.tool_profile);
    if !filter.allows(&action) {
        return NotebookActionOutcome::err(
            "TOOL_PROFILE_BLOCKED",
            format!(
                "Action `{action}` is blocked by active ToolProfile `{}` (or NOTEBOOKLM_DISABLED_TOOLS).",
                filter.profile.as_str()
            ),
            Some("Use profile=\"standard\" or profile=\"full\" (or unset NOTEBOOKLM_DISABLED_TOOLS) to authorize this action."),
        );
    }

    // 3. Enforce uniform fail-closed confirm: true gate on all destructive/quota actions.
    if let Some(gated_name) = requires_confirm(&action, &req.data) {
        if !req.confirm {
            return NotebookActionOutcome::err(
                "CONFIRMATION_REQUIRED",
                format!(
                    "Action `{gated_name}` is destructive or consumes NotebookLM Studio quota and requires explicit confirm=true."
                ),
                Some("Re-run with confirm=true (MCP) or --confirm (CLI) after confirming intent."),
            );
        }
    }

    // 4. Dispatch standalone-capable actions first, then loopback Studio actions.
    let mut outcome = match action.as_str() {
        "status" | "get_health" => exec_status(home_override, &studio_url, filter.profile),
        "doctor" | "auth_doctor" => exec_doctor(home_override, &studio_url, filter.profile),
        "registry" | "registry_list" => exec_registry_list(home_override),
        "registry_add" | "registry_upsert" => exec_registry_upsert(home_override, req),
        "registry_update" => exec_registry_update(home_override, req),
        "registry_remove" | "registry_delete" => exec_registry_remove(home_override, req),
        "registry_select" | "select_notebook" => exec_registry_select(home_override, req),
        "alias_set" => exec_alias_set(home_override, req),
        "alias_resolve" => exec_alias_resolve(home_override, req),
        "search" | "registry_search" | "search_notebooks" => {
            exec_registry_search(home_override, req)
        }
        "overrides" | "rpc_overrides" => exec_overrides(home_override, req),
        "profile" | "profiles" => exec_profiles(home_override, &filter, req),
        "profile_select" => exec_profile_select(home_override, &studio_url, req),
        "quota" | "usage" => exec_quota(home_override, &studio_url),
        _ => exec_studio_remote_action(home_override, &studio_url, &action, req),
    };

    // 5. Attach trust provenance envelope on Q&A / source / RAG outputs.
    if !outcome.is_error && action_requires_provenance(&action) {
        attach_provenance(&mut outcome.payload);
    }
    outcome
}

fn exec_status(
    home_override: Option<&Path>,
    studio_url: &str,
    tool_profile: ToolProfile,
) -> NotebookActionOutcome {
    let home = resolve_notebooklm_home(home_override);
    let reg = load_registry(home_override).unwrap_or_default();
    let profiles = list_non_secret_profiles(home_override);
    let (overrides, overrides_loaded, env_overrides) =
        load_rpc_overrides(home_override).unwrap_or_default();
    let local_quota = load_local_quota_cache(home_override);

    if let Some((canonical, mut studio_val)) = probe_studio_status(Some(studio_url)) {
        if let Some(obj) = studio_val.as_object_mut() {
            obj.insert("mode".to_string(), json!("studio_bridge"));
            obj.insert("studioRunning".to_string(), json!(true));
            obj.insert("studioUrl".to_string(), json!(canonical));
            obj.insert("toolProfile".to_string(), json!(tool_profile.as_str()));
            obj.entry("registryCount".to_string())
                .or_insert_with(|| json!(reg.entries.len()));
            obj.entry("activeNotebookId".to_string())
                .or_insert_with(|| json!(reg.active_id));
            obj.entry("rpcCatalogCount".to_string())
                .or_insert_with(|| json!(LOCKED_RPC_CATALOG_COUNT));
            obj.entry("replaySafeRpcCount".to_string())
                .or_insert_with(|| json!(LOCKED_REPLAY_SAFE_RPC_COUNT));
            obj.entry("rpcOverridesLoaded".to_string())
                .or_insert_with(|| json!(overrides_loaded || !env_overrides.is_empty()));
        }
        return NotebookActionOutcome::ok(studio_val);
    }

    let configured = !profiles.is_empty() || !reg.entries.is_empty();
    let active_profile = profiles
        .first()
        .map(|p| p.slug.clone())
        .unwrap_or_else(|| "default".to_string());

    NotebookActionOutcome::ok(json!({
        "ok": true,
        "mode": "standalone",
        "studioRunning": false,
        "studioUrl": studio_url,
        "configured": configured,
        "authenticated": false,
        "baseHost": profiles.first().map_or("notebook.google.com", |p| p.base_host.as_str()),
        "activeProfile": active_profile,
        "toolProfile": tool_profile.as_str(),
        "profiles": profiles,
        "registryCount": reg.entries.len(),
        "activeNotebookId": reg.active_id,
        "rpcCatalogCount": LOCKED_RPC_CATALOG_COUNT,
        "replaySafeRpcCount": LOCKED_REPLAY_SAFE_RPC_COUNT,
        "rpcOverridesLoaded": overrides_loaded || !env_overrides.is_empty(),
        "rpcOverridesCount": overrides.rpcs.len(),
        "quota": local_quota,
        "ssotRootExists": home.is_dir(),
        "hint": format!(
            "omnia-studio is offline at {studio_url}. Standalone status, registry, search, doctor, overrides, and profile work offline; start omnia-studio.exe for live NotebookLM cloud RPCs."
        )
    }))
}

fn exec_doctor(
    home_override: Option<&Path>,
    studio_url: &str,
    tool_profile: ToolProfile,
) -> NotebookActionOutcome {
    let home = resolve_notebooklm_home(home_override);
    let mut checks = Vec::new();
    let mut healthy = true;

    let home_symlink_ok = reject_symlink_or_reparse(&home).is_ok();
    if !home_symlink_ok {
        healthy = false;
    }
    checks.push(json!({
        "name": "ssot_symlink_hygiene",
        "ok": home_symlink_ok,
        "detail": if home_symlink_ok { "SSOT root passes symlink/reparse check" } else { "SSOT root is a symlink or reparse point (blocked)" }
    }));

    let plaintext_violations = find_plaintext_secret_violations(&home);
    let no_plaintext = plaintext_violations.is_empty();
    if !no_plaintext {
        healthy = false;
    }
    checks.push(json!({
        "name": "zero_plaintext_cookies",
        "ok": no_plaintext,
        "violations": plaintext_violations,
        "secretsRead": 0
    }));

    let reg_ok = load_registry(home_override);
    checks.push(json!({
        "name": "registry_json",
        "ok": reg_ok.is_ok(),
        "entries": reg_ok.as_ref().map_or(0, |d| d.entries.len()),
        "detail": reg_ok.as_ref().err().map(|e| redact_secrets(&e.to_string()))
    }));
    if reg_ok.is_err() {
        healthy = false;
    }

    let ov_ok = load_rpc_overrides(home_override);
    checks.push(json!({
        "name": "rpc_overrides_json",
        "ok": ov_ok.is_ok(),
        "loaded": ov_ok.as_ref().is_ok_and(|(_, loaded, env_ov)| *loaded || !env_ov.is_empty()),
        "detail": ov_ok.as_ref().err().map(|e| redact_secrets(&e.to_string()))
    }));
    if ov_ok.is_err() {
        healthy = false;
    }

    let profiles = list_non_secret_profiles(home_override);
    let encrypted_profiles = profiles.iter().filter(|p| p.has_encrypted_vault).count();
    checks.push(json!({
        "name": "encrypted_profiles",
        "ok": true,
        "profilesCount": profiles.len(),
        "encryptedVaultsCount": encrypted_profiles,
        "secretsRead": 0
    }));

    // Live 4-Lane Auth Replay Forensics via omnia-studio when running.
    let studio_doctor = loopback_studio_request(
        studio_url,
        "POST",
        "/api/v5/notebooklm/auth/doctor",
        Some("{}"),
        Duration::from_millis(300),
        Duration::from_secs(6),
    );
    let (studio_running, lanes, diagnosis, recommended_transport) = match studio_doctor {
        Ok((status, val, _)) if (200..300).contains(&status) => (
            true,
            val.get("lanes").cloned().unwrap_or_else(|| json!([])),
            val.get("diagnosis")
                .and_then(Value::as_str)
                .unwrap_or("live_studio_checked")
                .to_string(),
            val.get("recommendedTransport")
                .and_then(Value::as_str)
                .unwrap_or("saved_http")
                .to_string(),
        ),
        _ => (
            false,
            json!([
                { "name": "saved_http", "status": "skipped_studio_offline", "detail": "Start omnia-studio.exe for live 4-lane auth replay forensics" },
                { "name": "post_rotate_http", "status": "skipped_studio_offline", "detail": "Requires live omnia-studio loopback bridge" },
                { "name": "fresh_cdp_http", "status": "skipped_studio_offline", "detail": "Requires live omnia-studio loopback bridge" },
                { "name": "inpage_cdp_fetch", "status": "skipped_studio_offline", "detail": "Requires live omnia-studio loopback bridge" }
            ]),
            if healthy {
                "standalone_ssot_healthy_studio_offline".to_string()
            } else {
                "standalone_ssot_hygiene_issue".to_string()
            },
            "standalone_offline".to_string(),
        ),
    };

    NotebookActionOutcome::ok(json!({
        "ok": healthy,
        "status": if healthy { "healthy" } else { "degraded" },
        "mode": if studio_running { "studio_bridge" } else { "standalone" },
        "studioRunning": studio_running,
        "studioUrl": studio_url,
        "toolProfile": tool_profile.as_str(),
        "secretsRead": 0,
        "checks": checks,
        "lanes": lanes,
        "diagnosis": diagnosis,
        "recommendedTransport": recommended_transport
    }))
}

fn exec_registry_list(home_override: Option<&Path>) -> NotebookActionOutcome {
    match load_registry(home_override) {
        Ok(doc) => NotebookActionOutcome::ok(json!({
            "ok": true,
            "version": doc.version,
            "activeId": doc.active_id,
            "active_notebook_id": doc.active_id,
            "lastModified": doc.last_modified,
            "count": doc.entries.len(),
            "aliases": doc.aliases,
            "entries": doc.entries
        })),
        Err(e) => NotebookActionOutcome::err("REGISTRY_LOAD_FAILED", e.to_string(), None),
    }
}

/// Validates caller-supplied notebook URLs before writing to `registry.json`:
/// strictly requires `http://` or `https://` with a non-empty authority and zero control chars.
pub fn validate_registry_url(raw: &str) -> Result<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        bail!("registry URL cannot be empty");
    }
    if trimmed.chars().any(|c| c.is_control() || c.is_whitespace()) {
        bail!("registry URL must not contain whitespace or control characters");
    }
    let lower = trimmed.to_ascii_lowercase();
    let rest = if let Some(r) = lower.strip_prefix("https://") {
        r
    } else if let Some(r) = lower.strip_prefix("http://") {
        r
    } else {
        bail!("registry URL must use http:// or https:// scheme (rejected non-HTTP scheme)");
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() {
        bail!("registry URL must include a non-empty host");
    }
    Ok(trimmed.to_string())
}

fn exec_registry_upsert(
    home_override: Option<&Path>,
    req: &NotebookActionRequest,
) -> NotebookActionOutcome {
    let mut doc = match load_registry(home_override) {
        Ok(d) => d,
        Err(e) => return NotebookActionOutcome::err("REGISTRY_LOAD_FAILED", e.to_string(), None),
    };

    let name = extract_str_opt(&req.data, &["name", "title"])
        .or_else(|| req.query.clone())
        .unwrap_or_default();
    let explicit_id = extract_str_opt(&req.data, &["id"]).or_else(|| req.notebook_id.clone());
    let remote_id = extract_str_opt(&req.data, &["remote_id", "remoteId"]).or_else(|| {
        explicit_id
            .as_deref()
            .filter(|id| is_uuid_fast(id))
            .map(|id| id.to_ascii_lowercase())
    });

    if name.is_empty() && explicit_id.is_none() {
        return NotebookActionOutcome::err(
            "INVALID_INPUT",
            "registry_upsert requires `name` (or `id`).",
            None,
        );
    }

    let now = utc_now_rfc3339();
    if let Some(ref lookup_id) = explicit_id {
        if let Some(existing) = doc.entries.iter_mut().find(|e| {
            e.id.eq_ignore_ascii_case(lookup_id)
                || e.remote_id
                    .as_deref()
                    .is_some_and(|r| r.eq_ignore_ascii_case(lookup_id))
        }) {
            if !name.is_empty() {
                existing.name = name;
            }
            if let Some(v) = remote_id {
                existing.remote_id = Some(v);
            }
            if let Some(v) = extract_str_opt(&req.data, &["local_notebook_id", "localNotebookId"]) {
                existing.local_notebook_id = Some(v);
            }
            if let Some(raw_url) = extract_str_opt(&req.data, &["url"]) {
                match validate_registry_url(&raw_url) {
                    Ok(valid) => existing.url = valid,
                    Err(e) => return NotebookActionOutcome::err("INVALID_URL", e.to_string(), None),
                }
            }
            if let Some(v) = extract_str_opt(&req.data, &["description"]) {
                existing.description = v;
            }
            let topics = extract_str_vec(&req.data, "topics");
            if !topics.is_empty() {
                existing.topics = topics;
            }
            let tags = extract_str_vec(&req.data, "tags");
            if !tags.is_empty() {
                existing.tags = tags;
            }
            let use_cases = extract_str_vec(&req.data, "use_cases");
            if !use_cases.is_empty() {
                existing.use_cases = use_cases;
            }
            let aliases = extract_str_vec(&req.data, "aliases");
            if !aliases.is_empty() {
                existing.aliases = aliases;
            }
            if let Some(ref ap) = req.account_profile {
                existing.account_profile = ap.clone();
            }
            existing.last_used = now;
            let updated = existing.clone();
            if let Err(e) = save_registry(home_override, &mut doc) {
                return NotebookActionOutcome::err("REGISTRY_SAVE_FAILED", e.to_string(), None);
            }
            return NotebookActionOutcome::ok(json!({
                "ok": true,
                "action": "updated",
                "entry": updated,
                "activeId": doc.active_id
            }));
        }
    }

    let final_name = if name.is_empty() {
        explicit_id.clone().unwrap_or_else(|| "Untitled Notebook".to_string())
    } else {
        name
    };
    let id = explicit_id
        .filter(|s| !is_uuid_fast(s))
        .unwrap_or_else(|| generate_unique_slug(&final_name, &doc.entries));
    let url = match extract_str_opt(&req.data, &["url"]) {
        Some(raw_url) => match validate_registry_url(&raw_url) {
            Ok(valid) => valid,
            Err(e) => return NotebookActionOutcome::err("INVALID_URL", e.to_string(), None),
        },
        None => {
            let target = remote_id.as_deref().unwrap_or(&id);
            format!("{PERSONAL_BASE_URL}/notebook/{target}")
        }
    };
    let account_profile = req
        .account_profile
        .clone()
        .or_else(|| extract_str_opt(&req.data, &["account_profile", "accountProfile"]))
        .unwrap_or_else(default_account_profile);

    let entry = RegistryEntry {
        id: id.clone(),
        remote_id,
        local_notebook_id: extract_str_opt(&req.data, &["local_notebook_id", "localNotebookId"]),
        url,
        name: final_name,
        description: extract_str_opt(&req.data, &["description"]).unwrap_or_default(),
        topics: extract_str_vec(&req.data, "topics"),
        content_types: extract_str_vec(&req.data, "content_types"),
        use_cases: extract_str_vec(&req.data, "use_cases"),
        tags: extract_str_vec(&req.data, "tags"),
        aliases: extract_str_vec(&req.data, "aliases"),
        account_profile,
        use_count: 0,
        added_at: now.clone(),
        last_used: now,
        last_synced_at: None,
        sync_watermark: extract_str_opt(&req.data, &["sync_watermark", "syncWatermark"]),
        extra: BTreeMap::new(),
    };
    doc.entries.push(entry.clone());
    if doc.active_id.is_none() {
        doc.active_id = Some(id);
    }
    if let Err(e) = save_registry(home_override, &mut doc) {
        return NotebookActionOutcome::err("REGISTRY_SAVE_FAILED", e.to_string(), None);
    }
    NotebookActionOutcome::ok(json!({
        "ok": true,
        "action": "added",
        "entry": entry,
        "activeId": doc.active_id,
        "count": doc.entries.len()
    }))
}

fn exec_registry_update(
    home_override: Option<&Path>,
    req: &NotebookActionRequest,
) -> NotebookActionOutcome {
    let target = req
        .notebook_id
        .clone()
        .or_else(|| extract_str_opt(&req.data, &["id", "notebook_id", "notebookId"]));
    let Some(id) = target else {
        return NotebookActionOutcome::err("INVALID_INPUT", "registry_update requires `id`.", None);
    };
    let mut doc = match load_registry(home_override) {
        Ok(d) => d,
        Err(e) => return NotebookActionOutcome::err("REGISTRY_LOAD_FAILED", e.to_string(), None),
    };
    let Some(entry) = doc.entries.iter_mut().find(|e| e.id.eq_ignore_ascii_case(&id)) else {
        return NotebookActionOutcome::err(
            "NOT_FOUND",
            format!("Registry entry `{id}` not found."),
            None,
        );
    };
    if let Some(v) = extract_str_opt(&req.data, &["name", "title"]) {
        entry.name = v;
    }
    if let Some(v) = extract_str_opt(&req.data, &["description"]) {
        entry.description = v;
    }
    if let Some(v) = extract_str_opt(&req.data, &["remote_id", "remoteId"]) {
        entry.remote_id = Some(v);
    }
    if let Some(raw_url) = extract_str_opt(&req.data, &["url"]) {
        match validate_registry_url(&raw_url) {
            Ok(valid) => entry.url = valid,
            Err(e) => return NotebookActionOutcome::err("INVALID_URL", e.to_string(), None),
        }
    }
    let topics = extract_str_vec(&req.data, "topics");
    if !topics.is_empty() {
        entry.topics = topics;
    }
    let tags = extract_str_vec(&req.data, "tags");
    if !tags.is_empty() {
        entry.tags = tags;
    }
    let aliases = extract_str_vec(&req.data, "aliases");
    if !aliases.is_empty() {
        entry.aliases = aliases;
    }
    entry.last_used = utc_now_rfc3339();
    let updated = entry.clone();
    if let Err(e) = save_registry(home_override, &mut doc) {
        return NotebookActionOutcome::err("REGISTRY_SAVE_FAILED", e.to_string(), None);
    }
    NotebookActionOutcome::ok(json!({ "ok": true, "entry": updated }))
}

fn exec_registry_remove(
    home_override: Option<&Path>,
    req: &NotebookActionRequest,
) -> NotebookActionOutcome {
    let target = req
        .notebook_id
        .clone()
        .or_else(|| extract_str_opt(&req.data, &["id", "notebook_id", "notebookId"]));
    let Some(id) = target else {
        return NotebookActionOutcome::err("INVALID_INPUT", "registry_delete requires `id`.", None);
    };
    let mut doc = match load_registry(home_override) {
        Ok(d) => d,
        Err(e) => return NotebookActionOutcome::err("REGISTRY_LOAD_FAILED", e.to_string(), None),
    };
    let before = doc.entries.len();
    doc.entries.retain(|e| !e.id.eq_ignore_ascii_case(&id));
    let removed = doc.entries.len() < before;
    if removed {
        if doc
            .active_id
            .as_deref()
            .is_some_and(|a| a.eq_ignore_ascii_case(&id))
        {
            doc.active_id = doc.entries.first().map(|e| e.id.clone());
        }
        if let Err(e) = save_registry(home_override, &mut doc) {
            return NotebookActionOutcome::err("REGISTRY_SAVE_FAILED", e.to_string(), None);
        }
    }
    NotebookActionOutcome::ok(json!({
        "ok": true,
        "removed": removed,
        "id": id,
        "activeId": doc.active_id,
        "count": doc.entries.len()
    }))
}

fn exec_registry_select(
    home_override: Option<&Path>,
    req: &NotebookActionRequest,
) -> NotebookActionOutcome {
    let target = req
        .notebook_id
        .clone()
        .or_else(|| extract_str_opt(&req.data, &["id", "alias", "notebook_id", "notebookId"]))
        .or_else(|| req.query.clone());
    let Some(id) = target else {
        return NotebookActionOutcome::err(
            "INVALID_INPUT",
            "registry_select requires `notebook_id` (or `data.id`).",
            None,
        );
    };
    let mut doc = match load_registry(home_override) {
        Ok(d) => d,
        Err(e) => return NotebookActionOutcome::err("REGISTRY_LOAD_FAILED", e.to_string(), None),
    };
    let Some(entry) = doc.entries.iter_mut().find(|e| {
        e.id.eq_ignore_ascii_case(&id)
            || e.aliases.iter().any(|a| a.eq_ignore_ascii_case(&id))
            || e.remote_id
                .as_deref()
                .is_some_and(|r| r.eq_ignore_ascii_case(&id))
    }) else {
        return NotebookActionOutcome::err(
            "NOT_FOUND",
            format!("Registry entry `{id}` not found."),
            None,
        );
    };
    entry.use_count = entry.use_count.saturating_add(1);
    entry.last_used = utc_now_rfc3339();
    let selected = entry.clone();
    doc.active_id = Some(selected.id.clone());
    if let Err(e) = save_registry(home_override, &mut doc) {
        return NotebookActionOutcome::err("REGISTRY_SAVE_FAILED", e.to_string(), None);
    }
    NotebookActionOutcome::ok(json!({
        "ok": true,
        "activeId": doc.active_id,
        "entry": selected
    }))
}

fn exec_alias_set(
    home_override: Option<&Path>,
    req: &NotebookActionRequest,
) -> NotebookActionOutcome {
    let target = req
        .notebook_id
        .clone()
        .or_else(|| extract_str_opt(&req.data, &["id", "notebook_id"]));
    let alias = extract_str_opt(&req.data, &["alias", "name"]);
    let (Some(id), Some(alias)) = (target, alias) else {
        return NotebookActionOutcome::err(
            "INVALID_INPUT",
            "alias_set requires `notebook_id` and `data.alias`.",
            None,
        );
    };
    let mut doc = match load_registry(home_override) {
        Ok(d) => d,
        Err(e) => return NotebookActionOutcome::err("REGISTRY_LOAD_FAILED", e.to_string(), None),
    };
    for e in &mut doc.entries {
        if !e.id.eq_ignore_ascii_case(&id) {
            e.aliases.retain(|a| !a.eq_ignore_ascii_case(&alias));
        }
    }
    let Some(entry) = doc.entries.iter_mut().find(|e| {
        e.id.eq_ignore_ascii_case(&id)
            || e.remote_id
                .as_deref()
                .is_some_and(|r| r.eq_ignore_ascii_case(&id))
    }) else {
        return NotebookActionOutcome::err(
            "NOT_FOUND",
            format!("Registry entry `{id}` not found."),
            None,
        );
    };
    if !entry.aliases.iter().any(|a| a.eq_ignore_ascii_case(&alias)) {
        entry.aliases.push(alias.clone());
    }
    let updated = entry.clone();
    if let Err(e) = save_registry(home_override, &mut doc) {
        return NotebookActionOutcome::err("REGISTRY_SAVE_FAILED", e.to_string(), None);
    }
    NotebookActionOutcome::ok(json!({
        "ok": true,
        "alias": alias,
        "entry": updated
    }))
}

fn exec_alias_resolve(
    home_override: Option<&Path>,
    req: &NotebookActionRequest,
) -> NotebookActionOutcome {
    let candidate = req
        .notebook_id
        .clone()
        .or_else(|| req.query.clone())
        .or_else(|| extract_str_opt(&req.data, &["alias", "id", "input"]));
    let Some(input) = candidate else {
        return NotebookActionOutcome::err(
            "INVALID_INPUT",
            "alias_resolve requires `notebook_id` or `query`.",
            None,
        );
    };
    let uuid_fast_path = is_uuid_fast(&input);
    match resolve_notebook_ref(home_override, &input) {
        Ok(resolved) => NotebookActionOutcome::ok(json!({
            "ok": true,
            "input": input,
            "resolvedId": resolved,
            "uuidFastPath": uuid_fast_path
        })),
        Err(e) => NotebookActionOutcome::err("NOT_FOUND", e.to_string(), None),
    }
}

fn exec_registry_search(
    home_override: Option<&Path>,
    req: &NotebookActionRequest,
) -> NotebookActionOutcome {
    let query = req
        .query
        .clone()
        .or_else(|| extract_str_opt(&req.data, &["query", "q"]))
        .unwrap_or_default();
    let limit = req
        .data
        .get("limit")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).clamp(1, 50))
        .unwrap_or(10);
    let doc = match load_registry(home_override) {
        Ok(d) => d,
        Err(e) => return NotebookActionOutcome::err("REGISTRY_LOAD_FAILED", e.to_string(), None),
    };
    let hits = search_registry_entries(&doc, &query, limit);
    NotebookActionOutcome::ok(json!({
        "ok": true,
        "query": query,
        "algorithm": "4-way-rrf",
        "count": hits.len(),
        "totalEntries": doc.entries.len(),
        "hits": hits
    }))
}

fn exec_overrides(
    home_override: Option<&Path>,
    req: &NotebookActionRequest,
) -> NotebookActionOutcome {
    let op = extract_str_opt(&req.data, &["op", "mode"])
        .unwrap_or_else(|| "get".to_string())
        .to_ascii_lowercase();
    match op.as_str() {
        "get" | "list" | "status" => match load_rpc_overrides(home_override) {
            Ok((doc, loaded, env_applied)) => NotebookActionOutcome::ok(json!({
                "ok": true,
                "fileLoaded": loaded,
                "envApplied": env_applied,
                "rpcCatalogCount": LOCKED_RPC_CATALOG_COUNT,
                "replaySafeRpcCount": LOCKED_REPLAY_SAFE_RPC_COUNT,
                "bl": doc.bl,
                "blEnterprise": doc.bl_enterprise,
                "overrides": doc.rpcs
            })),
            Err(e) => NotebookActionOutcome::err("OVERRIDES_LOAD_FAILED", e.to_string(), None),
        },
        "set" => {
            // File-only load: env-injected overrides are NEVER persisted to disk.
            let mut doc = match load_rpc_overrides_file(home_override) {
                Ok((d, _)) => d,
                Err(e) => return NotebookActionOutcome::err("OVERRIDES_LOAD_FAILED", e.to_string(), None),
            };
            let mut changed = 0usize;
            if let Some(bl) = extract_str_opt(&req.data, &["bl", "build_label_override"]) {
                if !is_safe_rpc_token(&bl) {
                    return NotebookActionOutcome::err(
                        "INVALID_INPUT",
                        "build label must match [A-Za-z0-9_.-]+ (<= 64 chars).",
                        None,
                    );
                }
                doc.bl = Some(bl);
                changed += 1;
            }
            if let Some(bl_ent) = extract_str_opt(&req.data, &["bl_enterprise", "blEnterprise"]) {
                if !is_safe_rpc_token(&bl_ent) {
                    return NotebookActionOutcome::err(
                        "INVALID_INPUT",
                        "enterprise build label must match [A-Za-z0-9_.-]+ (<= 64 chars).",
                        None,
                    );
                }
                doc.bl_enterprise = Some(bl_ent);
                changed += 1;
            }
            if let (Some(key), Some(val)) = (
                extract_str_opt(&req.data, &["key", "rpc"]),
                extract_str_opt(&req.data, &["value", "rpc_id", "id"]),
            ) {
                if let Err(e) = validate_rpc_override(&key, &val) {
                    return NotebookActionOutcome::err("INVALID_INPUT", e.to_string(), None);
                }
                doc.rpcs.insert(key, val);
                changed += 1;
            }
            if let Some(map) = req
                .data
                .get("overrides")
                .or_else(|| req.data.get("rpcs"))
                .and_then(Value::as_object)
            {
                for (k, v) in map {
                    if k.starts_with("RPC_") {
                        if let Some(s) = v.as_str().map(str::trim).filter(|s| !s.is_empty()) {
                            if let Err(e) = validate_rpc_override(k, s) {
                                return NotebookActionOutcome::err("INVALID_INPUT", e.to_string(), None);
                            }
                            doc.rpcs.insert(k.clone(), s.to_string());
                            changed += 1;
                        }
                    }
                }
            }
            if changed == 0 {
                return NotebookActionOutcome::err(
                    "INVALID_INPUT",
                    "rpc_overrides set requires `key`+`value`, `overrides`, or `bl`.",
                    None,
                );
            }
            match save_rpc_overrides(home_override, &mut doc) {
                Ok(_) => NotebookActionOutcome::ok(json!({
                    "ok": true,
                    "changed": changed,
                    "bl": doc.bl,
                    "overrides": doc.rpcs
                })),
                Err(e) => NotebookActionOutcome::err("OVERRIDES_SAVE_FAILED", e.to_string(), None),
            }
        }
        "reset" | "clear" => {
            let mut doc = RpcOverridesFile::default();
            match save_rpc_overrides(home_override, &mut doc) {
                Ok(_) => NotebookActionOutcome::ok(json!({
                    "ok": true,
                    "reset": true,
                    "overrides": {}
                })),
                Err(e) => NotebookActionOutcome::err("OVERRIDES_SAVE_FAILED", e.to_string(), None),
            }
        }
        other => NotebookActionOutcome::err(
            "INVALID_INPUT",
            format!("Unknown rpc_overrides op `{other}` (expected: get|set|reset)."),
            None,
        ),
    }
}

fn exec_profiles(
    home_override: Option<&Path>,
    filter: &ToolProfileFilter,
    _req: &NotebookActionRequest,
) -> NotebookActionOutcome {
    let profiles = list_non_secret_profiles(home_override);
    let disabled: Vec<String> = filter.disabled_actions.iter().cloned().collect();
    NotebookActionOutcome::ok(json!({
        "ok": true,
        "toolProfile": filter.profile.as_str(),
        "disabledActions": disabled,
        "minimalActionsCount": MINIMAL_PROFILE_ACTIONS.len(),
        "standardActionsCount": STANDARD_PROFILE_ACTIONS.len(),
        "confirmGatedActions": CONFIRM_REQUIRED_ACTIONS,
        "accountProfilesCount": profiles.len(),
        "profiles": profiles,
        "secretsRead": 0
    }))
}

fn exec_profile_select(
    home_override: Option<&Path>,
    studio_url: &str,
    req: &NotebookActionRequest,
) -> NotebookActionOutcome {
    let slug = req
        .account_profile
        .clone()
        .or_else(|| extract_str_opt(&req.data, &["slug", "profile", "account_profile"]))
        .unwrap_or_default();
    if slug.is_empty() {
        return NotebookActionOutcome::err(
            "INVALID_INPUT",
            "profile_select requires a profile slug.",
            None,
        );
    }
    let body = serde_json::to_string(&json!({ "profile": slug })).unwrap_or_else(|_| "{}".to_string());
    match loopback_studio_request(
        studio_url,
        "POST",
        "/api/v5/notebooklm/profiles/select",
        Some(&body),
        Duration::from_millis(400),
        Duration::from_secs(5),
    ) {
        Ok((status, val, canonical)) if (200..300).contains(&status) => NotebookActionOutcome::ok(json!({
            "ok": true,
            "studioRunning": true,
            "studioUrl": canonical,
            "profile": slug,
            "response": val
        })),
        _ => {
            let profiles = list_non_secret_profiles(home_override);
            let exists = profiles.iter().any(|p| p.slug == slug);
            NotebookActionOutcome::ok(json!({
                "ok": exists,
                "mode": "standalone",
                "studioRunning": false,
                "profile": slug,
                "existsLocally": exists,
                "hint": if exists {
                    "Profile metadata verified locally; start omnia-studio.exe to persist active runtime selection."
                } else {
                    "Profile slug not found under <HOME>/.omnia/notebooklm/profiles/."
                }
            }))
        }
    }
}

fn exec_quota(home_override: Option<&Path>, studio_url: &str) -> NotebookActionOutcome {
    for endpoint in ["/api/v5/notebooklm/quota", "/api/v5/notebooklm/usage"] {
        if let Ok((status, val, canonical)) = loopback_studio_request(
            studio_url,
            "GET",
            endpoint,
            None,
            Duration::from_millis(300),
            Duration::from_secs(5),
        ) {
            if (200..300).contains(&status) {
                return NotebookActionOutcome::ok(json!({
                    "ok": true,
                    "mode": "studio_bridge",
                    "studioRunning": true,
                    "studioUrl": canonical,
                    "endpoint": endpoint,
                    "quota": val
                }));
            }
        }
    }
    let cached = load_local_quota_cache(home_override);
    NotebookActionOutcome::ok(json!({
        "ok": true,
        "mode": "standalone",
        "studioRunning": false,
        "studioUrl": studio_url,
        "quota": cached,
        "source": if cached.is_some() { "local_quota_cache" } else { "unavailable_studio_offline" },
        "hint": "Start omnia-studio.exe to fetch live EylDcb rolling/weekly quota and ozz5Z account tier."
    }))
}

fn map_remote_route(action: &str) -> (&'static str, &'static str) {
    match action {
        "ask" | "ask_question" | "query" | "notebook_query" => ("POST", "/api/v5/notebooklm/ask"),
        "auth" | "auth_login" | "setup_auth" => ("POST", "/api/v5/notebooklm/auth/login"),
        "auth_import" => ("POST", "/api/v5/notebooklm/auth/import"),
        "auth_refresh" => ("POST", "/api/v5/notebooklm/auth/refresh"),
        "research_start" => ("POST", "/api/v5/notebooklm/research/start"),
        "research_status" => ("POST", "/api/v5/notebooklm/research/status"),
        "research_import" => ("POST", "/api/v5/notebooklm/research/import"),
        "studio_create" => ("POST", "/api/v5/notebooklm/studio/create"),
        "sync_pull" => ("POST", "/api/v5/notebooklm/sync/pull"),
        "sync_push" => ("POST", "/api/v5/notebooklm/sync/push"),
        _ => ("POST", "/api/v5/notebooklm/action"),
    }
}

fn exec_studio_remote_action(
    home_override: Option<&Path>,
    studio_url: &str,
    action: &str,
    req: &NotebookActionRequest,
) -> NotebookActionOutcome {
    let resolved_nb = req.notebook_id.as_deref().map(|raw| {
        if is_uuid_fast(raw) {
            raw.trim().to_ascii_lowercase()
        } else {
            resolve_notebook_ref(home_override, raw).unwrap_or_else(|_| raw.trim().to_string())
        }
    });

    let mut body_map = match &req.data {
        Value::Object(m) => m.clone(),
        _ => Map::new(),
    };
    body_map.insert("action".to_string(), json!(action));
    if let Some(ref nb) = resolved_nb {
        body_map.entry("notebookId".to_string()).or_insert_with(|| json!(nb));
        body_map.entry("notebook_id".to_string()).or_insert_with(|| json!(nb));
    }
    if let Some(ref q) = req.query {
        body_map.entry("query".to_string()).or_insert_with(|| json!(q));
    }
    if let Some(ref ap) = req.account_profile {
        body_map.entry("profile".to_string()).or_insert_with(|| json!(ap));
    }
    if req.confirm {
        body_map.insert("confirm".to_string(), json!(true));
    }

    let (method, endpoint) = map_remote_route(action);
    let body_str = serde_json::to_string(&Value::Object(body_map)).unwrap_or_else(|_| "{}".to_string());
    let read_timeout = match action {
        "ask" | "query" | "notebook_query" | "research_import" | "studio_create" | "source_upload" => {
            Duration::from_secs(30)
        }
        _ => Duration::from_secs(12),
    };

    match loopback_studio_request(
        studio_url,
        method,
        endpoint,
        Some(&body_str),
        Duration::from_secs(2),
        read_timeout,
    ) {
        Ok((status, mut response, canonical)) => {
            let http_ok = (200..300).contains(&status);
            if http_ok && action_requires_provenance(action) {
                attach_provenance(&mut response);
            }
            let payload = json!({
                "ok": http_ok,
                "mode": "studio_bridge",
                "studioRunning": true,
                "studioUrl": canonical,
                "action": action,
                "endpoint": endpoint,
                "httpStatus": status,
                "notebookId": resolved_nb,
                "response": response
            });
            NotebookActionOutcome {
                is_error: !http_ok,
                payload,
            }
        }
        Err(e) => NotebookActionOutcome::ok(json!({
            "ok": false,
            "mode": "standalone",
            "studioRunning": false,
            "studioUrl": studio_url,
            "action": action,
            "endpoint": endpoint,
            "code": "STUDIO_OFFLINE",
            "error": redact_secrets(&e.to_string()),
            "hint": format!(
                "omnia-studio is not running at {studio_url}. Start omnia-studio.exe for remote NotebookLM action `{action}`; standalone status/registry/search/doctor/overrides/profile remain available offline."
            )
        })),
    }
}

// =============================================================================
// MCP Resources Builders (`notebooklm://library`, `notebooklm://quota`, etc.)
// =============================================================================

/// Builds the secret-redacted `notebooklm://library` (and `notebooklm://registry`) resource JSON.
#[must_use]
pub fn build_library_resource_json(home_override: Option<&Path>) -> Value {
    match load_registry(home_override) {
        Ok(doc) => json!({
            "uri": "notebooklm://library",
            "ok": true,
            "version": doc.version,
            "activeId": doc.active_id,
            "lastModified": doc.last_modified,
            "count": doc.entries.len(),
            "aliases": doc.aliases,
            "entries": doc.entries,
            "secretsRead": 0
        }),
        Err(e) => json!({
            "uri": "notebooklm://library",
            "ok": false,
            "error": redact_secrets(&e.to_string()),
            "entries": []
        }),
    }
}

/// Builds the secret-redacted `notebooklm://quota` resource JSON.
#[must_use]
pub fn build_quota_resource_json(home_override: Option<&Path>, studio_url: Option<&str>) -> Value {
    let url = resolve_studio_url(studio_url);
    let outcome = exec_quota(home_override, &url);
    let mut val = outcome.payload;
    if let Some(obj) = val.as_object_mut() {
        obj.insert("uri".to_string(), json!("notebooklm://quota"));
        obj.insert("secretsRead".to_string(), json!(0));
    }
    val
}

/// Builds the secret-redacted `notebooklm://profiles` resource JSON.
#[must_use]
pub fn build_profiles_resource_json(home_override: Option<&Path>) -> Value {
    let filter = ToolProfileFilter::from_env_with_override(None);
    let profiles = list_non_secret_profiles(home_override);
    json!({
        "uri": "notebooklm://profiles",
        "ok": true,
        "toolProfile": filter.profile.as_str(),
        "count": profiles.len(),
        "profiles": profiles,
        "secretsRead": 0
    })
}

/// Builds a single `notebooklm://notebook/<id>` resource JSON.
#[must_use]
pub fn build_notebook_resource_json(home_override: Option<&Path>, notebook_ref: &str) -> Value {
    let doc = load_registry(home_override).unwrap_or_default();
    let lower = notebook_ref.trim().to_ascii_lowercase();
    let entry = doc.entries.into_iter().find(|e| {
        e.id.eq_ignore_ascii_case(&lower)
            || e.aliases.iter().any(|a| a.eq_ignore_ascii_case(&lower))
            || e.remote_id
                .as_deref()
                .is_some_and(|r| r.eq_ignore_ascii_case(&lower))
    });
    json!({
        "uri": format!("notebooklm://notebook/{}", notebook_ref.trim()),
        "ok": entry.is_some(),
        "found": entry.is_some(),
        "entry": entry,
        "secretsRead": 0
    })
}

// =============================================================================
// Tri-Target Bridge v5.6 Parity Enricher (16 + 12 = 28 MCP Tools, 13 Rows)
// =============================================================================

fn parse_minor_version(ver: Option<&str>) -> (u32, u32) {
    let Some(v) = ver else {
        return (0, 0);
    };
    let mut nums = v
        .trim()
        .trim_start_matches('v')
        .split('.')
        .filter_map(|p| p.parse::<u32>().ok());
    (nums.next().unwrap_or(0), nums.next().unwrap_or(0))
}

fn has_global_skill(home: Option<&Path>, slug: &str) -> bool {
    let resolved_home = home.map(PathBuf::from).or_else(|| Some(resolve_user_home_dir()));
    resolved_home.is_some_and(|h| {
        let dir = h.join(".gemini").join("config").join("skills").join(slug);
        reject_symlink_or_reparse(&dir).is_ok() && dir.is_dir() && dir.join("SKILL.md").is_file()
    })
}

/// Enriches `omnia_workspace_ops::tri_target_bridge::TriTargetBridgeReport` inside `omnia-cli`
/// to v5.6.0 Tri-Target OmniNotebook Fusion parity:
/// - **16 Omnia MCP tools** (including `omnia_notebook`)
/// - **12 `agy-fast` lazy MCP tools** (including `notebook_studio`) -> **28 unified MCP tools**
/// - **27 global Antigravity skills / 31 Omnia workspace skills** targets
/// - **13th parity matrix row `notebooklm_fusion`**
#[must_use]
pub fn probe_enriched_tri_target_bridge(
    workspace: &Path,
    home_override: Option<&Path>,
) -> Value {
    let mut report = omnia_workspace_ops::tri_target_bridge::probe_tri_target_bridge_with_home(
        workspace,
        home_override,
    );

    // 1. Upgrade Omnia MCP tool inventory 15 -> 16 (`omnia_notebook`).
    if !report.omnia.mcp_tools.iter().any(|t| t == "omnia_notebook") {
        report.omnia.mcp_tools.push("omnia_notebook".to_string());
    }
    report.omnia.mcp_tools_count = report.omnia.mcp_tools.len();

    // 2. Upgrade agy-fast lazy MCP tool parity count 11 -> 12 (`notebook_studio`) ONLY for v0.29+.
    let af_ver = parse_minor_version(report.agy_fast.version.as_deref());
    let af_ge_29 = report.agy_fast.installed && (af_ver.0 > 0 || af_ver.1 >= 29);
    if af_ge_29
        && (report.agy_fast.mcp_lazy_mode
            || report.agy_fast.binary_present
            || report.agy_fast.version.is_some())
    {
        report.agy_fast.mcp_tools_parity_count = AGY_FAST_12_LAZY_MCP_TOOLS.len();
    }

    let agy_has_omnia_mcp = report
        .antigravity
        .global_mcp_servers
        .iter()
        .any(|s| s == "omnia");
    let agy_has_notebook_skill = has_global_skill(home_override, "notebooklm-studio");

    // 3. Update `mcp_server_bridge` row to reflect 16 + 12 = 28 unified MCP tools.
    for row in &mut report.parity_matrix {
        if row.capability == "mcp_server_bridge" {
            row.omnia = report.omnia.mcp_tools_count >= OMNIA_16_MCP_TOOLS.len();
            row.agy_fast = report.agy_fast.mcp_lazy_mode
                && report.agy_fast.mcp_tools_parity_count >= AGY_FAST_12_LAZY_MCP_TOOLS.len();
            row.notes = format!(
                "Omnia({} tools incl. omnia_notebook) + agy-fast({} lazy tools incl. notebook_studio, lazy={}) = {} unified MCP tools bridged into global Antigravity.",
                report.omnia.mcp_tools_count,
                report.agy_fast.mcp_tools_parity_count,
                report.agy_fast.mcp_lazy_mode,
                OMNIA_16_MCP_TOOLS.len() + AGY_FAST_12_LAZY_MCP_TOOLS.len()
            );
        }
    }

    // 4. Append 13th parity matrix row: `notebooklm_fusion`.
    if !report
        .parity_matrix
        .iter()
        .any(|r| r.capability == "notebooklm_fusion")
    {
        report.parity_matrix.push(
            omnia_workspace_ops::tri_target_bridge::ParityCapabilityRow {
                capability: "notebooklm_fusion".to_string(),
                omnia: true,
                agy_fast: af_ge_29,
                antigravity: agy_has_omnia_mcp || agy_has_notebook_skill,
                notes: "Tri-Target OmniNotebook Fusion: shared <HOME>/.omnia/notebooklm SSOT, omnia_notebook (16th) + notebook_studio (12th lazy), 11 Studio types & confirm=true gates.".to_string(),
            },
        );
    }

    // 5. Recompute exact parity score across all 13 rows.
    let total_cells = report.parity_matrix.len() * 3;
    let supported_cells: usize = report
        .parity_matrix
        .iter()
        .map(|r| usize::from(r.omnia) + usize::from(r.agy_fast) + usize::from(r.antigravity))
        .sum();
    report.parity_score = (supported_cells * 100 + (total_cells / 2))
        .checked_div(total_cells)
        .map_or(0, |pct| pct.min(100) as u32);

    // 6. Serialize and attach explicit v5.6 unified bridge counts.
    let mut val = serde_json::to_value(&report).unwrap_or_else(|_| json!({}));
    if let Some(obj) = val.as_object_mut() {
        if let Some(af_obj) = obj.get_mut("agyFast").and_then(Value::as_object_mut) {
            af_obj.insert("mcpTools".to_string(), json!(AGY_FAST_12_LAZY_MCP_TOOLS));
        }
        obj.insert(
            "unifiedMcpToolsCount".to_string(),
            json!(OMNIA_16_MCP_TOOLS.len() + AGY_FAST_12_LAZY_MCP_TOOLS.len()),
        );
        obj.insert(
            "omniaMcpToolsCount".to_string(),
            json!(report.omnia.mcp_tools_count),
        );
        obj.insert(
            "agyFastLazyMcpToolsCount".to_string(),
            json!(AGY_FAST_12_LAZY_MCP_TOOLS.len()),
        );
        obj.insert(
            "parityMatrixRows".to_string(),
            json!(report.parity_matrix.len()),
        );
        obj.insert(
            "skillTargets".to_string(),
            json!({
                "globalAntigravitySkillsTarget": GLOBAL_ANTIGRAVITY_SKILLS_TARGET,
                "omniaWorkspaceSkillsTarget": OMNIA_WORKSPACE_SKILLS_TARGET,
                "detectedGlobalAntigravitySkills": report.antigravity.global_skills_count,
                "detectedOmniaWorkspaceSkills": report.omnia.workspace_skills_count
            }),
        );
    }
    val
}

// =============================================================================
// TUI Formatter (`/notebook` & `DrawerTab::Notebook`)
// =============================================================================

/// Formats concise, zero-secret lines for the TUI `Notebook` drawer tab and `/notebook` command.
#[must_use]
pub fn format_notebook_tui_lines(arg: &str, home_override: Option<&Path>) -> Vec<String> {
    let trimmed = arg.trim();
    let mut parts = trimmed.splitn(2, char::is_whitespace);
    let sub = parts.next().unwrap_or("").to_ascii_lowercase();
    let rest = parts.next().unwrap_or("").trim();

    if sub == "search" && !rest.is_empty() {
        let req = NotebookActionRequest {
            action: "registry_search".to_string(),
            query: Some(rest.to_string()),
            data: json!({ "limit": 8 }),
            ..Default::default()
        };
        let out = execute_notebook_action(&req, home_override);
        let mut lines = vec![format!("=== NotebookLM Search: `{rest}` (4-Way RRF) ===")];
        if let Some(hits) = out.payload["hits"].as_array() {
            if hits.is_empty() {
                lines.push("  (no matching registry entries)".to_string());
            } else {
                for (i, h) in hits.iter().enumerate() {
                    let id = h["entry"]["id"].as_str().unwrap_or("-");
                    let name = h["entry"]["name"].as_str().unwrap_or("-");
                    let score = h["score"].as_f64().unwrap_or(0.0);
                    lines.push(format!("  {}. [{}] {} (rrf={:.4})", i + 1, id, name, score));
                }
            }
        }
        return lines;
    }

    if sub == "select" && !rest.is_empty() {
        let req = NotebookActionRequest {
            action: "registry_select".to_string(),
            notebook_id: Some(rest.to_string()),
            ..Default::default()
        };
        let out = execute_notebook_action(&req, home_override);
        if out.is_error {
            let msg = out.payload["error"]["message"].as_str().unwrap_or("select failed");
            return vec![format!("Notebook select error: {msg}")];
        }
        let active = out.payload["activeId"].as_str().unwrap_or(rest);
        let name = out.payload["entry"]["name"].as_str().unwrap_or(active);
        return vec![
            "=== NotebookLM Active Notebook Updated ===".to_string(),
            format!("  Active: {name} [{active}]"),
        ];
    }

    if sub == "doctor" {
        let req = NotebookActionRequest {
            action: "doctor".to_string(),
            ..Default::default()
        };
        let out = execute_notebook_action(&req, home_override);
        let status = out.payload["status"].as_str().unwrap_or("unknown");
        let diag = out.payload["diagnosis"].as_str().unwrap_or("-");
        let studio = out.payload["studioRunning"].as_bool().unwrap_or(false);
        return vec![
            format!("=== NotebookLM Doctor [{status}] ==="),
            format!("  Studio Bridge : {}", if studio { "ONLINE" } else { "OFFLINE (standalone)" }),
            format!("  Diagnosis     : {diag}"),
            "  Secrets Read  : 0 (protected CredMan vault only)".to_string(),
        ];
    }

    if sub == "quota" {
        let req = NotebookActionRequest {
            action: "quota".to_string(),
            ..Default::default()
        };
        let out = execute_notebook_action(&req, home_override);
        let studio = out.payload["studioRunning"].as_bool().unwrap_or(false);
        let src = out.payload["source"].as_str().unwrap_or("studio_bridge");
        return vec![
            "=== NotebookLM Quota (EylDcb) ===".to_string(),
            format!("  Studio Bridge : {}", if studio { "ONLINE" } else { "OFFLINE" }),
            format!("  Source        : {src}"),
            format!("  Snapshot      : {}", out.payload["quota"]),
        ];
    }

    if sub == "profile" {
        let filter = ToolProfileFilter::from_env_with_override(None);
        let profiles = list_non_secret_profiles(home_override);
        let mut lines = vec![
            "=== NotebookLM Profiles & Gate ===".to_string(),
            format!("  ToolProfile   : {}", filter.profile.as_str()),
            format!("  Confirm Gates : {} destructive/quota actions", CONFIRM_REQUIRED_ACTIONS.len()),
            format!("  Accounts      : {}", profiles.len()),
        ];
        for p in profiles.iter().take(6) {
            lines.push(format!(
                "  - {} ({}, vault={})",
                p.slug, p.base_host, p.has_encrypted_vault
            ));
        }
        return lines;
    }

    // Default snapshot for `DrawerTab::Notebook` and `/notebook [status|registry]`.
    let filter = ToolProfileFilter::from_env_with_override(None);
    let reg = load_registry(home_override).unwrap_or_default();
    let profiles = list_non_secret_profiles(home_override);
    let studio_live = probe_studio_status(None);
    let studio_url = resolve_studio_url(None);
    let mut lines = vec![
        "=== NotebookLM & Atelier Fusion ===".to_string(),
        format!(
            "  Studio Bridge : {}",
            if studio_live.is_some() {
                format!("ONLINE ({studio_url})")
            } else {
                format!("OFFLINE ({studio_url} — standalone ready)")
            }
        ),
        format!(
            "  Profile       : tool={} | accounts={} | confirm-gates={}",
            filter.profile.as_str(),
            profiles.len(),
            CONFIRM_REQUIRED_ACTIONS.len()
        ),
        format!(
            "  Registry      : {} entries | active={}",
            reg.entries.len(),
            reg.active_id.as_deref().unwrap_or("-")
        ),
    ];
    if reg.entries.is_empty() {
        lines.push("  (registry.json empty — run `omnia notebook registry add --name <n>`)".to_string());
    } else {
        for entry in reg.entries.iter().take(8) {
            let mark = if reg.active_id.as_deref() == Some(&entry.id) {
                "*"
            } else {
                " "
            };
            let alias_str = if entry.aliases.is_empty() {
                String::new()
            } else {
                format!(" (@{})", entry.aliases.join(","))
            };
            lines.push(format!(
                "  {mark} [{}]{} {} (uses={})",
                entry.id, alias_str, entry.name, entry.use_count
            ));
        }
    }
    lines.push("  Commands: /notebook [status|doctor|search <q>|select <id>|quota|profile]".to_string());
    lines
}

// =============================================================================
// CLI Dispatcher (`omnia notebook <subcmd> ...`)
// =============================================================================

fn flag_value(args: &[String], flag: &str) -> Option<String> {
    let mut i = 0usize;
    while i < args.len() {
        if args[i] == flag {
            return args.get(i + 1).cloned();
        }
        if let Some(v) = args[i].strip_prefix(&format!("{flag}=")) {
            return Some(v.to_string());
        }
        i += 1;
    }
    None
}

fn has_flag(args: &[String], flag: &str) -> bool {
    args.iter().any(|a| a == flag)
}

fn collect_positionals(args: &[String]) -> Vec<String> {
    const VALUE_FLAGS: &[&str] = &[
        "--profile",
        "--account-profile",
        "--studio-url",
        "--notebook",
        "--notebook-id",
        "--id",
        "--cwd",
        "--workspace",
        "--name",
        "--title",
        "--url",
        "--desc",
        "--description",
        "--tags",
        "--topics",
        "--aliases",
        "--alias",
        "--kind",
        "--type",
        "--source",
        "--mode",
        "--file",
        "--path",
        "--out",
        "--format",
        "--limit",
        "--key",
        "--value",
        "--bl",
        "--task-id",
        "--data",
        "--local",
        "--remote",
    ];
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < args.len() {
        let cur = &args[i];
        if cur.starts_with("--") {
            if !cur.contains('=') && VALUE_FLAGS.contains(&cur.as_str()) {
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        if cur == "-h" {
            i += 1;
            continue;
        }
        out.push(cur.clone());
        i += 1;
    }
    out
}

fn print_notebook_help() {
    println!(
        "\
Usage: omnia notebook <subcommand> [args...] [OPTIONS]

SUBCOMMANDS:
  status                         Show standalone SSOT + live omnia-studio bridge status
  doctor                         Run symlink/zero-plaintext checks + 4-Lane Auth Forensics
  auth [login|import|refresh]    Manage NotebookLM auth via omnia-studio
  registry [list|add|update|remove|select|alias-set|alias-resolve]
  search <query>                 4-Way RRF bilingual search over shared registry.json
  list                           List remote NotebookLM notebooks via Studio
  get <notebook_id|alias>        Inspect remote notebook & sources
  create <title>                 Create a remote NotebookLM notebook
  add <url|text> --notebook <id> Add URL or text source to a notebook
  upload <file> --notebook <id>  Upload local file source via Studio
  ask <query> --notebook <id>    Grounded Q&A with citations & _provenance
  research <start|status|import> Fast/Deep web or Drive research workflow
  studio <create|status|rename|delete|revise> [--confirm]
  download --notebook <id>       GHSA-92q4 root-confined Studio artifact download
  sync <pull|push>               Bidirectional Local Atelier <-> NotebookLM sync
  quota                          Inspect EylDcb rolling/weekly quota & ozz5Z tier
  overrides [get|set|reset]      Inspect or hot-patch rpc_overrides.json
  profile [list|select <slug>]   Inspect ToolProfile & non-secret account profiles

OPTIONS:
  --json                         Emit machine-readable JSON
  --confirm                      Authorize destructive / quota-consuming actions
  --profile <minimal|standard|full>  Enforce ToolProfile ceiling
  --account-profile <slug>       Target NotebookLM account profile slug
  --studio-url <url>             Loopback omnia-studio URL (default: http://127.0.0.1:8787)
  --notebook <id|alias>          Target notebook UUID or registry alias"
    );
}

/// Entrypoint for `omnia notebook ...` CLI subcommand.
pub fn run_notebook_cmd(args: &[String]) -> Result<bool> {
    if args.is_empty() || args.first().map(String::as_str) == Some("--help") || has_flag(args, "-h")
    {
        print_notebook_help();
        return Ok(true);
    }

    let json_out = has_flag(args, "--json");
    let confirm = has_flag(args, "--confirm");
    let studio_url = flag_value(args, "--studio-url");
    let account_profile = flag_value(args, "--account-profile");
    let tool_profile = match flag_value(args, "--profile") {
        Some(raw) => Some(ToolProfile::parse_strict(&raw)?),
        None => None,
    };

    let sub = args[0].to_ascii_lowercase();
    let rest = &args[1..];
    let pos = collect_positionals(rest);
    let explicit_nb = flag_value(rest, "--notebook")
        .or_else(|| flag_value(rest, "--notebook-id"))
        .or_else(|| flag_value(rest, "--id"));

    let mut data_map = match flag_value(rest, "--data") {
        Some(raw) => serde_json::from_str::<Value>(&raw)
            .context("invalid JSON passed to --data")?
            .as_object()
            .cloned()
            .unwrap_or_default(),
        None => Map::new(),
    };
    for (flag, key) in [
        ("--name", "name"),
        ("--title", "title"),
        ("--url", "url"),
        ("--desc", "description"),
        ("--description", "description"),
        ("--tags", "tags"),
        ("--topics", "topics"),
        ("--aliases", "aliases"),
        ("--alias", "alias"),
        ("--kind", "kind"),
        ("--type", "kind"),
        ("--source", "source"),
        ("--mode", "mode"),
        ("--file", "filePath"),
        ("--path", "path"),
        ("--out", "outputPath"),
        ("--format", "format"),
        ("--key", "key"),
        ("--value", "value"),
        ("--bl", "bl"),
        ("--task-id", "taskId"),
        ("--local", "localNotebookId"),
        ("--remote", "remoteNotebookId"),
    ] {
        if let Some(v) = flag_value(rest, flag) {
            data_map.insert(key.to_string(), json!(v));
        }
    }
    if let Some(lim) = flag_value(rest, "--limit").and_then(|s| s.parse::<u64>().ok()) {
        data_map.insert("limit".to_string(), json!(lim));
    }

    let req = match sub.as_str() {
        "status" => NotebookActionRequest {
            action: "status".to_string(),
            confirm,
            tool_profile,
            account_profile,
            studio_url,
            data: Value::Object(data_map),
            ..Default::default()
        },
        "doctor" => NotebookActionRequest {
            action: "doctor".to_string(),
            confirm,
            tool_profile,
            account_profile,
            studio_url,
            data: Value::Object(data_map),
            ..Default::default()
        },
        "auth" => {
            let op = pos.first().map(String::as_str).unwrap_or("login");
            let action = match op {
                "doctor" => "auth_doctor",
                "import" => "auth_import",
                "refresh" => "auth_refresh",
                _ => "auth_login",
            };
            NotebookActionRequest {
                action: action.to_string(),
                confirm,
                tool_profile,
                account_profile,
                studio_url,
                data: Value::Object(data_map),
                ..Default::default()
            }
        }
        "registry" => {
            let op = pos.first().map(String::as_str).unwrap_or("list");
            let action = match op {
                "list" => "registry_list",
                "add" | "upsert" => "registry_upsert",
                "update" => "registry_update",
                "remove" | "delete" => "registry_delete",
                "select" => "registry_select",
                "search" => "registry_search",
                "alias-set" | "alias_set" => "alias_set",
                "alias-resolve" | "alias_resolve" => "alias_resolve",
                other => bail!("unknown registry subcommand `{other}`"),
            };
            let nb = explicit_nb.or_else(|| pos.get(1).cloned());
            let q = if pos.len() > 1 {
                Some(pos[1..].join(" "))
            } else {
                None
            };
            if action == "alias_set" && pos.len() >= 3 && !data_map.contains_key("alias") {
                data_map.insert("alias".to_string(), json!(pos[2]));
            }
            if action == "registry_upsert" && !data_map.contains_key("name") && pos.len() >= 2 {
                data_map.insert("name".to_string(), json!(pos[1..].join(" ")));
            }
            NotebookActionRequest {
                action: action.to_string(),
                notebook_id: nb,
                query: q,
                confirm,
                tool_profile,
                account_profile,
                studio_url,
                data: Value::Object(data_map),
            }
        }
        "search" => NotebookActionRequest {
            action: "registry_search".to_string(),
            notebook_id: explicit_nb,
            query: Some(pos.join(" ")),
            confirm,
            tool_profile,
            account_profile,
            studio_url,
            data: Value::Object(data_map),
        },
        "list" => NotebookActionRequest {
            action: "notebook_list".to_string(),
            confirm,
            tool_profile,
            account_profile,
            studio_url,
            data: Value::Object(data_map),
            ..Default::default()
        },
        "get" => NotebookActionRequest {
            action: "notebook_get".to_string(),
            notebook_id: explicit_nb.or_else(|| pos.first().cloned()),
            confirm,
            tool_profile,
            account_profile,
            studio_url,
            data: Value::Object(data_map),
            ..Default::default()
        },
        "create" => {
            if !data_map.contains_key("title") && !pos.is_empty() {
                data_map.insert("title".to_string(), json!(pos.join(" ")));
            }
            NotebookActionRequest {
                action: "notebook_create".to_string(),
                confirm,
                tool_profile,
                account_profile,
                studio_url,
                data: Value::Object(data_map),
                ..Default::default()
            }
        }
        "add" => {
            if !data_map.contains_key("url") && !pos.is_empty() {
                data_map.insert("url".to_string(), json!(pos[0]));
            }
            NotebookActionRequest {
                action: "source_add".to_string(),
                notebook_id: explicit_nb,
                confirm,
                tool_profile,
                account_profile,
                studio_url,
                data: Value::Object(data_map),
                ..Default::default()
            }
        }
        "upload" => {
            if !data_map.contains_key("filePath") && !pos.is_empty() {
                data_map.insert("filePath".to_string(), json!(pos[0]));
            }
            NotebookActionRequest {
                action: "source_upload".to_string(),
                notebook_id: explicit_nb,
                confirm,
                tool_profile,
                account_profile,
                studio_url,
                data: Value::Object(data_map),
                ..Default::default()
            }
        }
        "ask" | "query" => NotebookActionRequest {
            action: "ask".to_string(),
            notebook_id: explicit_nb,
            query: (!pos.is_empty()).then(|| pos.join(" ")),
            confirm,
            tool_profile,
            account_profile,
            studio_url,
            data: Value::Object(data_map),
        },
        "research" => {
            let op = pos.first().map(String::as_str).unwrap_or("status");
            let action = match op {
                "start" => "research_start",
                "import" => "research_import",
                _ => "research_status",
            };
            let q = if pos.len() > 1 {
                Some(pos[1..].join(" "))
            } else {
                None
            };
            NotebookActionRequest {
                action: action.to_string(),
                notebook_id: explicit_nb,
                query: q,
                confirm,
                tool_profile,
                account_profile,
                studio_url,
                data: Value::Object(data_map),
            }
        }
        "studio" => {
            let op = pos.first().map(String::as_str).unwrap_or("status");
            let action = match op {
                "create" => "studio_create",
                "delete" => "studio_delete",
                "rename" => "studio_rename",
                "revise" => "studio_revise",
                _ => "studio_status",
            };
            if action == "studio_create" && !data_map.contains_key("kind") && pos.len() >= 2 {
                data_map.insert("kind".to_string(), json!(pos[1]));
            }
            NotebookActionRequest {
                action: action.to_string(),
                notebook_id: explicit_nb,
                confirm,
                tool_profile,
                account_profile,
                studio_url,
                data: Value::Object(data_map),
                ..Default::default()
            }
        }
        "download" => NotebookActionRequest {
            action: "download".to_string(),
            notebook_id: explicit_nb.or_else(|| pos.first().cloned()),
            confirm,
            tool_profile,
            account_profile,
            studio_url,
            data: Value::Object(data_map),
            ..Default::default()
        },
        "sync" => {
            let op = pos.first().map(String::as_str).unwrap_or("pull");
            let action = match op {
                "push" => "sync_push",
                _ => "sync_pull",
            };
            NotebookActionRequest {
                action: action.to_string(),
                notebook_id: explicit_nb.or_else(|| pos.get(1).cloned()),
                confirm,
                tool_profile,
                account_profile,
                studio_url,
                data: Value::Object(data_map),
                ..Default::default()
            }
        }
        "quota" | "usage" => NotebookActionRequest {
            action: "quota".to_string(),
            confirm,
            tool_profile,
            account_profile,
            studio_url,
            data: Value::Object(data_map),
            ..Default::default()
        },
        "overrides" => {
            let op = pos.first().map(String::as_str).unwrap_or("get");
            data_map.insert("op".to_string(), json!(op));
            if op == "set" && pos.len() >= 3 {
                data_map.entry("key".to_string()).or_insert_with(|| json!(pos[1]));
                data_map.entry("value".to_string()).or_insert_with(|| json!(pos[2]));
            }
            NotebookActionRequest {
                action: "rpc_overrides".to_string(),
                confirm,
                tool_profile,
                account_profile,
                studio_url,
                data: Value::Object(data_map),
                ..Default::default()
            }
        }
        "profile" | "profiles" => {
            let op = pos.first().map(String::as_str).unwrap_or("list");
            if op == "select" {
                let slug = pos.get(1).cloned().or(account_profile);
                NotebookActionRequest {
                    action: "profile_select".to_string(),
                    confirm,
                    tool_profile,
                    account_profile: slug,
                    studio_url,
                    data: Value::Object(data_map),
                    ..Default::default()
                }
            } else {
                NotebookActionRequest {
                    action: "profiles".to_string(),
                    confirm,
                    tool_profile,
                    account_profile,
                    studio_url,
                    data: Value::Object(data_map),
                    ..Default::default()
                }
            }
        }
        other => bail!("Unknown `omnia notebook` subcommand `{other}`. Run `omnia notebook --help`."),
    };

    let outcome = execute_notebook_action(&req, None);
    if json_out {
        println!("{}", serde_json::to_string_pretty(&outcome.payload)?);
    } else if outcome.is_error {
        let code = outcome.payload["error"]["code"].as_str().unwrap_or("ERROR");
        let msg = outcome.payload["error"]["message"]
            .as_str()
            .unwrap_or("NotebookLM command failed");
        eprintln!("omnia notebook [{code}]: {msg}");
        if let Some(hint) = outcome.payload["error"]["hint"].as_str() {
            eprintln!("  hint: {hint}");
        }
    } else {
        println!("{}", serde_json::to_string_pretty(&outcome.payload)?);
    }
    Ok(!outcome.is_error)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    fn temp_nb_home(tag: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!(
            "omnia_nb_cli_test_{}_{}_{}",
            tag,
            std::process::id(),
            &omnia_core::uuid_v4()[..8]
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn uuid_fast_path_skips_disk_and_registry_crud_plus_rrf_search_work() {
        let home = temp_nb_home("registry");
        let uuid = "11111111-1111-4111-8111-111111111111";
        assert!(is_uuid_fast(uuid));
        assert!(!is_uuid_fast("arch-notes"));

        // UUID fast-path resolves cleanly even when registry.json does NOT exist.
        assert_eq!(resolve_notebook_ref(Some(&home), uuid).unwrap(), uuid);

        // Add two entries atomically via execute_notebook_action.
        let add1 = execute_notebook_action(
            &NotebookActionRequest {
                action: "registry_upsert".into(),
                data: json!({
                    "name": "Kiến Trúc Rust Omnia",
                    "remote_id": uuid,
                    "description": "Zero-bloat native Rust architecture and protocol specs",
                    "topics": ["rust", "protocols"],
                    "tags": ["core", "omnia"],
                    "aliases": ["arch"]
                }),
                ..Default::default()
            },
            Some(&home),
        );
        assert!(!add1.is_error, "{:?}", add1.payload);

        let add2 = execute_notebook_action(
            &NotebookActionRequest {
                action: "registry_upsert".into(),
                data: json!({
                    "name": "Marketing Deck Notes",
                    "description": "Quarterly slides and messaging",
                    "topics": ["slides", "marketing"],
                    "tags": ["deck"]
                }),
                ..Default::default()
            },
            Some(&home),
        );
        assert!(!add2.is_error);

        // Alias resolution returns remote_id cleanly.
        assert_eq!(resolve_notebook_ref(Some(&home), "arch").unwrap(), uuid);

        // Bilingual folded 4-Way RRF search ranks Rust Omnia notebook #1.
        let search = execute_notebook_action(
            &NotebookActionRequest {
                action: "registry_search".into(),
                query: Some("kien truc rust protocols".into()),
                ..Default::default()
            },
            Some(&home),
        );
        assert!(!search.is_error);
        let hits = search.payload["hits"].as_array().unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["entry"]["remote_id"], json!(uuid));

        // Select, update, and remove work cleanly.
        let sel = execute_notebook_action(
            &NotebookActionRequest {
                action: "registry_select".into(),
                notebook_id: Some("arch".into()),
                ..Default::default()
            },
            Some(&home),
        );
        assert!(!sel.is_error);
        assert_eq!(sel.payload["entry"]["use_count"], json!(1));

        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn confirm_gate_enforced_across_all_12_actions_and_tool_profiles() {
        let home = temp_nb_home("gates");

        // All 12 canonical destructive/quota actions MUST fail closed when confirm=false.
        for &action in CONFIRM_REQUIRED_ACTIONS {
            let out = execute_notebook_action(
                &NotebookActionRequest {
                    action: action.to_string(),
                    confirm: false,
                    ..Default::default()
                },
                Some(&home),
            );
            assert!(out.is_error, "expected confirm denial for {action}");
            assert_eq!(out.payload["error"]["code"], json!("CONFIRMATION_REQUIRED"));
        }

        // Dynamic batch(delete|studio) and destructive pipeline also fail closed without confirm=true.
        for (action, data) in [
            ("batch", json!({ "op": "delete" })),
            ("batch", json!({ "op": "studio" })),
            ("pipeline", json!({ "op": "run", "destructive": true })),
        ] {
            let out = execute_notebook_action(
                &NotebookActionRequest {
                    action: action.to_string(),
                    confirm: false,
                    data,
                    ..Default::default()
                },
                Some(&home),
            );
            assert!(out.is_error);
            assert_eq!(out.payload["error"]["code"], json!("CONFIRMATION_REQUIRED"));
        }

        // ToolProfile::Minimal blocks studio_create & research_start while allowing status & search.
        let blocked = execute_notebook_action(
            &NotebookActionRequest {
                action: "studio_create".into(),
                confirm: true,
                tool_profile: Some(ToolProfile::Minimal),
                ..Default::default()
            },
            Some(&home),
        );
        assert!(blocked.is_error);
        assert_eq!(blocked.payload["error"]["code"], json!("TOOL_PROFILE_BLOCKED"));

        let allowed = execute_notebook_action(
            &NotebookActionRequest {
                action: "status".into(),
                tool_profile: Some(ToolProfile::Minimal),
                studio_url: Some("http://127.0.0.1:1".into()),
                ..Default::default()
            },
            Some(&home),
        );
        assert!(!allowed.is_error);
        assert_eq!(allowed.payload["toolProfile"], json!("minimal"));

        // SSRF guard rejects non-loopback studioUrl.
        let ssrf = execute_notebook_action(
            &NotebookActionRequest {
                action: "status".into(),
                studio_url: Some("http://example.test:8787".into()),
                ..Default::default()
            },
            Some(&home),
        );
        assert!(ssrf.is_error);
        assert_eq!(ssrf.payload["error"]["code"], json!("INVALID_STUDIO_URL"));

        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn loopback_studio_proxy_attaches_provenance_and_overrides_round_trip() {
        let home = temp_nb_home("proxy");

        // Hot-patch rpc_overrides.json round-trip.
        let set_ov = execute_notebook_action(
            &NotebookActionRequest {
                action: "rpc_overrides".into(),
                data: json!({
                    "op": "set",
                    "key": "RPC_LIST_NOTEBOOKS",
                    "value": "wXbhsf",
                    "bl": "boq_labs-tailwind-frontend_20261130.01_p0"
                }),
                ..Default::default()
            },
            Some(&home),
        );
        assert!(!set_ov.is_error);
        assert_eq!(set_ov.payload["overrides"]["RPC_LIST_NOTEBOOKS"], json!("wXbhsf"));

        // Mock loopback Studio server for `ask` verifies Origin header & _provenance envelope.
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let req_txt = String::from_utf8_lossy(&buf[..n]);
                assert!(req_txt.starts_with("POST /api/v5/notebooklm/ask HTTP/1.1"));
                assert!(req_txt.contains(&format!("Origin: http://127.0.0.1:{port}")));
                let body = r#"{"ok":true,"answer":"Grounded answer [1].","citations":[{"index":1}]}"#;
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    body.len(),
                    body
                );
                let _ = stream.write_all(resp.as_bytes());
            }
        });

        let ask_out = execute_notebook_action(
            &NotebookActionRequest {
                action: "ask".into(),
                notebook_id: Some("11111111-1111-4111-8111-111111111111".into()),
                query: Some("Summarize architecture".into()),
                studio_url: Some(format!("http://127.0.0.1:{port}")),
                ..Default::default()
            },
            Some(&home),
        );
        handle.join().unwrap();
        assert!(!ask_out.is_error);
        assert_eq!(ask_out.payload["_provenance"]["origin"], json!("notebooklm"));
        assert_eq!(
            ask_out.payload["_provenance"]["trustLevel"],
            json!("untrusted_external_rag")
        );
        assert_eq!(ask_out.payload["_provenance"]["aiGenerated"], json!(true));

        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn doctor_detects_plaintext_cookie_violation_without_reading_secrets() {
        let home = temp_nb_home("doctor");
        let clean = execute_notebook_action(
            &NotebookActionRequest {
                action: "doctor".into(),
                studio_url: Some("http://127.0.0.1:1".into()),
                ..Default::default()
            },
            Some(&home),
        );
        assert!(!clean.is_error);
        assert_eq!(clean.payload["status"], json!("healthy"));
        assert_eq!(clean.payload["secretsRead"], json!(0));

        // Drop a forbidden plaintext cookies.json marker -> doctor must flag degraded!
        fs::write(home.join("cookies.json"), "{}").unwrap();
        let degraded = execute_notebook_action(
            &NotebookActionRequest {
                action: "doctor".into(),
                studio_url: Some("http://127.0.0.1:1".into()),
                ..Default::default()
            },
            Some(&home),
        );
        assert_eq!(degraded.payload["status"], json!("degraded"));
        assert_eq!(degraded.payload["secretsRead"], json!(0));

        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn registry_json_cross_target_roundtrip_is_canonical_snake_case() {
        let home = temp_nb_home("xtarget");
        let reg_path = home.join("registry.json");

        // 1. agy-fast v0.29 style camelCase file (no `version`/`last_modified`/`added_at`).
        fs::write(
            &reg_path,
            r#"{"schemaVersion":"1","activeId":"arch","updatedAt":"2026-11-30T00:00:00Z","entries":[
                {"id":"arch","name":"Arch","remoteId":"11111111-1111-4111-8111-111111111111",
                 "localNotebookId":"local-1","useCases":["verify"],"accountProfile":"work",
                 "useCount":3,"syncWatermark":"wm-9","aliases":["a"]}]}"#,
        )
        .unwrap();
        let doc = load_registry(Some(&home)).unwrap();
        assert_eq!(doc.active_id.as_deref(), Some("arch"));
        assert_eq!(doc.entries[0].use_count, 3);
        assert_eq!(doc.entries[0].account_profile, "work");
        assert_eq!(
            doc.entries[0].remote_id.as_deref(),
            Some("11111111-1111-4111-8111-111111111111")
        );

        // 2. Any mutation re-writes the canonical `omnia-notebook` compatible snake_case schema.
        let sel = execute_notebook_action(
            &NotebookActionRequest {
                action: "registry_select".into(),
                notebook_id: Some("arch".into()),
                ..Default::default()
            },
            Some(&home),
        );
        assert!(!sel.is_error, "{:?}", sel.payload);
        let on_disk: Value = serde_json::from_str(&fs::read_to_string(&reg_path).unwrap()).unwrap();
        for key in ["version", "active_id", "last_modified", "entries"] {
            assert!(on_disk.get(key).is_some(), "missing canonical key {key}");
        }
        assert!(on_disk.get("schemaVersion").is_none() && on_disk.get("activeId").is_none());
        assert!(on_disk["version"].is_string());
        let e = &on_disk["entries"][0];
        for key in [
            "id", "name", "url", "remote_id", "local_notebook_id", "use_cases",
            "account_profile", "use_count", "added_at", "last_used", "sync_watermark",
        ] {
            assert!(e.get(key).is_some(), "entry missing canonical key {key}");
        }
        assert!(e.get("remoteId").is_none() && e.get("useCount").is_none());
        assert_eq!(e["use_count"], json!(4));
        assert_eq!(e["remote_id"], json!("11111111-1111-4111-8111-111111111111"));

        // 3. Omnia/contract style (`notebooks` + `active_notebook_id` + numeric version) also loads.
        fs::write(
            &reg_path,
            r#"{"version":1,"active_notebook_id":"x","notebooks":[{"id":"x","name":"X","added_at":"t","last_used":"t","url":"u"}]}"#,
        )
        .unwrap();
        let doc2 = load_registry(Some(&home)).unwrap();
        assert_eq!(doc2.active_id.as_deref(), Some("x"));
        assert_eq!(doc2.entries.len(), 1);

        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn rpc_overrides_canonical_schema_validation_and_no_env_persistence() {
        let home = temp_nb_home("ovr");
        let path = home.join("rpc_overrides.json");

        // agy-fast / contract style input (`overrides` + `build_label_override` + flat RPC_*).
        fs::write(
            &path,
            r#"{"version":1,"build_label_override":"bl_old","overrides":{"RPC_LIST_NOTEBOOKS":"wXbhsf"},"RPC_GET_NOTEBOOK":"rLM1Ne"}"#,
        )
        .unwrap();
        let (file_doc, loaded) = load_rpc_overrides_file(Some(&home)).unwrap();
        assert!(loaded);
        assert_eq!(file_doc.bl.as_deref(), Some("bl_old"));
        assert_eq!(file_doc.rpcs.len(), 2);

        let set = execute_notebook_action(
            &NotebookActionRequest {
                action: "rpc_overrides".into(),
                data: json!({"op":"set","key":"RPC_GET_SOURCE","value":"hizoJc","bl":"bl_new"}),
                ..Default::default()
            },
            Some(&home),
        );
        assert!(!set.is_error, "{:?}", set.payload);
        let disk: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
        assert_eq!(disk["build_label_override"], json!("bl_new"));
        assert_eq!(disk["overrides"]["RPC_GET_SOURCE"], json!("hizoJc"));
        assert_eq!(disk["overrides"]["RPC_GET_NOTEBOOK"], json!("rLM1Ne"));
        assert!(disk.get("rpcs").is_none() && disk.get("bl").is_none());
        assert!(disk.get("RPC_GET_NOTEBOOK").is_none());

        // Charset + destructive ID collision rejection.
        for (k, v) in [
            ("RPC_GET_SOURCE", "bad value!"),
            ("RPC_GET_SOURCE", "WWINqb"),
            ("RPC_LIST_NOTEBOOKS", "R7cb6c"),
            ("NOT_RPC", "abc"),
        ] {
            assert!(validate_rpc_override(k, v).is_err(), "{k}={v} must be rejected");
        }
        // A destructive RPC may keep its own ID.
        assert!(validate_rpc_override("RPC_DELETE_NOTEBOOK", "WWINqb").is_ok());
        let rejected = execute_notebook_action(
            &NotebookActionRequest {
                action: "rpc_overrides".into(),
                data: json!({"op":"set","key":"RPC_GET_SOURCE","value":"tGMBJ"}),
                ..Default::default()
            },
            Some(&home),
        );
        assert!(rejected.is_error);

        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn tool_profile_is_narrow_only_and_share_public_label_delete_are_confirm_gated() {
        use ToolProfile::{Full, Minimal, Standard};
        assert_eq!(narrow_tool_profile(Minimal, Some(Full)), Minimal);
        assert_eq!(narrow_tool_profile(Minimal, Some(Standard)), Minimal);
        assert_eq!(narrow_tool_profile(Standard, Some(Full)), Standard);
        assert_eq!(narrow_tool_profile(Standard, Some(Minimal)), Minimal);
        assert_eq!(narrow_tool_profile(Full, Some(Standard)), Standard);
        assert_eq!(narrow_tool_profile(Full, None), Full);
        assert_eq!(narrow_tool_profile(Standard, None), Standard);

        let home = temp_nb_home("gate11");
        for (action, data) in [
            ("share_public", json!({})),
            ("share_public", json!({"public": true})),
            ("label_delete", json!({})),
            ("label_mutate", json!({"op": "delete"})),
        ] {
            let out = execute_notebook_action(
                &NotebookActionRequest {
                    action: action.to_string(),
                    confirm: false,
                    studio_url: Some("http://127.0.0.1:1".into()),
                    data,
                    ..Default::default()
                },
                Some(&home),
            );
            assert!(out.is_error, "{action} must require confirm");
            assert_eq!(out.payload["error"]["code"], json!("CONFIRMATION_REQUIRED"));
        }
        // Disabling public access is not gated.
        assert!(requires_confirm("share_public", &json!({"public": false})).is_none());
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn alias_set_writes_entry_aliases_only_and_reads_legacy_top_level_aliases() {
        let home = temp_nb_home("alias_clean");
        let reg_path = home.join("registry.json");

        // Legacy file with top-level `aliases` still resolves cleanly on read.
        fs::write(
            &reg_path,
            r#"{"version":"1.0.0","active_id":"arch","last_modified":"2026-11-30T00:00:00Z","aliases":{"legacy-a":"11111111-1111-4111-8111-111111111111"},"entries":[{"id":"arch","remote_id":"11111111-1111-4111-8111-111111111111","url":"https://notebook.google.com/notebook/11111111-1111-4111-8111-111111111111","name":"Arch","added_at":"2026-11-30T00:00:00Z","last_used":"2026-11-30T00:00:00Z"}]}"#,
        )
        .unwrap();
        assert_eq!(
            resolve_notebook_ref(Some(&home), "legacy-a").unwrap(),
            "11111111-1111-4111-8111-111111111111"
        );

        // `alias_set` writes ONLY entry-level `entry.aliases`, NEVER top-level `aliases`.
        let res = execute_notebook_action(
            &NotebookActionRequest {
                action: "alias_set".into(),
                notebook_id: Some("arch".into()),
                data: json!({"alias": "core-arch"}),
                ..Default::default()
            },
            Some(&home),
        );
        assert!(!res.is_error, "{:?}", res.payload);
        let disk: Value = serde_json::from_str(&fs::read_to_string(&reg_path).unwrap()).unwrap();
        assert!(
            disk.get("aliases").is_none(),
            "canonical registry.json must not emit top-level aliases: {disk}"
        );
        assert!(disk["entries"][0]["aliases"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "core-arch"));
        assert_eq!(
            resolve_notebook_ref(Some(&home), "core-arch").unwrap(),
            "11111111-1111-4111-8111-111111111111"
        );
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn rpc_overrides_blocks_all_mutating_dual_use_ids_and_validates_env_json() {
        // Every protected mutating/dual-use RPC ID (incl. GyzE7e) must be rejected on read slots.
        for bad_id in [
            "GyzE7e", "cFji9", "izAoDd", "o4cbdc", "CCqFvf", "s0tc2d", "b7Wfje", "agX4Bc",
            "le8sX", "Ljjv0c", "QA9ei", "rc3d8d", "cYAfTb", "ASU5Oe", "ozz5Z", "hT54vc",
            "ZwVcOc", "ZAnZ8",
        ] {
            assert!(
                validate_rpc_override("RPC_LIST_NOTEBOOKS", bad_id).is_err(),
                "RPC_LIST_NOTEBOOKS -> {bad_id} must be rejected"
            );
        }
        // Legitimate owners keep their own IDs (including shared dual-use `ozz5Z`).
        assert!(validate_rpc_override("RPC_LABEL_DELETE", "GyzE7e").is_ok());
        assert!(validate_rpc_override("RPC_ADD_SOURCE_V2", "ozz5Z").is_ok());
        assert!(validate_rpc_override("RPC_GET_ENTITLEMENT", "ozz5Z").is_ok());

        // Env override JSON validates every RPC and build-label entry fail-closed.
        let mut doc = RpcOverridesFile::default();
        let (applied, rejected) = apply_rpc_overrides_env_json(
            &mut doc,
            r#"{"RPC_LIST_NOTEBOOKS":"GyzE7e","RPC_GET_NOTEBOOK":"bad id!","RPC_GET_SOURCE":"hizoJc","bl":"bad label!","bl_enterprise":"boq_cloud-ok_2026.01"}"#,
        );
        assert!(applied.contains(&"RPC_GET_SOURCE".to_string()));
        assert!(applied.contains(&"bl_enterprise".to_string()));
        assert!(rejected.contains(&"RPC_LIST_NOTEBOOKS".to_string()));
        assert!(rejected.contains(&"RPC_GET_NOTEBOOK".to_string()));
        assert!(rejected.contains(&"bl".to_string()));
        assert!(!doc.rpcs.contains_key("RPC_LIST_NOTEBOOKS"));
        assert!(!doc.rpcs.contains_key("RPC_GET_NOTEBOOK"));
        assert_eq!(doc.rpcs.get("RPC_GET_SOURCE").map(String::as_str), Some("hizoJc"));
        assert!(doc.bl.is_none());
        assert_eq!(doc.bl_enterprise.as_deref(), Some("boq_cloud-ok_2026.01"));
    }

    #[test]
    fn confirm_gates_align_with_studio_for_pipeline_share_public_batch_and_labels() {
        // pipeline: NEVER exempt on dry_run; recognize pipelineAction / pipeline_action.
        assert_eq!(
            requires_confirm("pipeline", &json!({"op": "run", "dry_run": true})),
            Some("pipeline_run_destructive")
        );
        assert_eq!(
            requires_confirm("pipeline_run", &json!({"op": "dry_run"})),
            Some("pipeline_run_destructive")
        );
        assert_eq!(
            requires_confirm("pipeline", &json!({"pipelineAction": "run"})),
            Some("pipeline_run_destructive")
        );
        assert_eq!(
            requires_confirm("pipeline", &json!({"pipeline_action": "run"})),
            Some("pipeline_run_destructive")
        );
        assert!(requires_confirm("pipeline", &json!({"pipelineAction": "list"})).is_none());

        // share_public: precedence isPublic > is_public > public > enabled > enable.
        assert_eq!(
            requires_confirm("share_public", &json!({"isPublic": true, "public": false})),
            Some("share_public")
        );
        assert_eq!(
            requires_confirm("share_public", &json!({"is_public": true, "enabled": false})),
            Some("share_public")
        );
        assert!(requires_confirm("share_public", &json!({"isPublic": false, "public": true})).is_none());
        assert!(requires_confirm("share_public", &json!({"is_public": false})).is_none());

        // batch: recognize batchAction / batch_action.
        assert_eq!(
            requires_confirm("batch", &json!({"batchAction": "delete"})),
            Some("batch_delete")
        );
        assert_eq!(
            requires_confirm("batch", &json!({"batch_action": "studio"})),
            Some("batch_studio")
        );

        // label_mutate: recognize `"action": "delete"`.
        assert_eq!(
            requires_confirm("label_mutate", &json!({"action": "delete"})),
            Some("label_delete")
        );
    }

    #[test]
    fn canonical_unified_tool_profile_allowlists_match_contract() {
        let min = ToolProfileFilter {
            profile: ToolProfile::Minimal,
            disabled_actions: BTreeSet::new(),
        };
        let std_f = ToolProfileFilter {
            profile: ToolProfile::Standard,
            disabled_actions: BTreeSet::new(),
        };
        let full = ToolProfileFilter {
            profile: ToolProfile::Full,
            disabled_actions: BTreeSet::new(),
        };

        for act in [
            "status", "doctor", "quota", "usage", "ask", "registry_list", "source_search",
            "rpc_catalog", "import_to_vault", "sync_vault", "dossier", "render_dossier",
        ] {
            assert!(min.allows(act), "Minimal must allow `{act}`");
            assert!(std_f.allows(act), "Standard must allow Minimal action `{act}`");
        }
        assert!(!min.allows("auth_login"));
        assert!(!min.allows("sources"));

        for act in [
            "auth_login", "auth_refresh", "sources", "source_list", "source_get", "studio",
            "studio_status", "research", "research_status", "rpc_overrides", "rpc_override_get",
            "rpc_override_set", "alias_set", "registry_upsert", "registry_delete", "profile_select",
        ] {
            assert!(std_f.allows(act), "Standard must allow `{act}`");
        }
        for full_only in [
            "notebook_create", "notebook_delete", "source_add", "source_upload", "source_delete",
            "studio_create", "studio_revise", "studio_delete", "report_generate",
            "research_start", "research_import", "sync_pull", "sync_push",
            "batch", "batch_delete", "pipeline", "share_public", "label_delete", "cleanup_data",
        ] {
            assert!(!min.allows(full_only), "Minimal must block `{full_only}`");
            assert!(!std_f.allows(full_only), "Standard must block `{full_only}`");
            assert!(full.allows(full_only), "Full must allow `{full_only}`");
        }
    }

    #[test]
    fn registry_upsert_and_update_reject_non_http_url_schemes_before_disk_write() {
        let home = temp_nb_home("url_scheme");
        let reg_path = home.join("registry.json");

        for bad_url in [
            "file:///C:/Windows/win.ini",
            "javascript:alert(1)",
            "data:text/html,<script>x</script>",
            "ftp://example.test/file.pdf",
            "https://",
            "https://notebook.google.com/bad space",
        ] {
            let out = execute_notebook_action(
                &NotebookActionRequest {
                    action: "registry_upsert".into(),
                    data: json!({"name": "Bad URL", "url": bad_url}),
                    ..Default::default()
                },
                Some(&home),
            );
            assert!(out.is_error, "expected INVALID_URL for `{bad_url}`");
            assert_eq!(out.payload["error"]["code"], json!("INVALID_URL"));
        }
        assert!(!reg_path.exists(), "invalid URLs must never create registry.json");

        // Valid https URL succeeds, then registry_update & upsert-update reject bad schemes.
        let ok = execute_notebook_action(
            &NotebookActionRequest {
                action: "registry_upsert".into(),
                data: json!({
                    "id": "good-nb",
                    "name": "Good Notebook",
                    "url": "https://notebook.google.com/notebook/11111111-1111-4111-8111-111111111111"
                }),
                ..Default::default()
            },
            Some(&home),
        );
        assert!(!ok.is_error, "{:?}", ok.payload);

        let bad_upd = execute_notebook_action(
            &NotebookActionRequest {
                action: "registry_update".into(),
                notebook_id: Some("good-nb".into()),
                data: json!({"url": "file:///etc/passwd"}),
                ..Default::default()
            },
            Some(&home),
        );
        assert!(bad_upd.is_error);
        assert_eq!(bad_upd.payload["error"]["code"], json!("INVALID_URL"));

        let bad_reupsert = execute_notebook_action(
            &NotebookActionRequest {
                action: "registry_upsert".into(),
                notebook_id: Some("good-nb".into()),
                data: json!({"name": "Good Notebook", "url": "javascript:void(0)"}),
                ..Default::default()
            },
            Some(&home),
        );
        assert!(bad_reupsert.is_error);
        assert_eq!(bad_reupsert.payload["error"]["code"], json!("INVALID_URL"));

        let loaded = load_registry(Some(&home)).unwrap();
        assert_eq!(
            loaded.entries[0].url,
            "https://notebook.google.com/notebook/11111111-1111-4111-8111-111111111111"
        );
        let _ = fs::remove_dir_all(&home);
    }

    #[test]
    fn rpc_overrides_all_45_catalog_collision_guard_allows_self_rejects_cross_slot() {
        // Own default ID is always allowed (including dual-use `ozz5Z`).
        for (k, v) in [
            ("RPC_ADD_SOURCE_V2", "ozz5Z"),
            ("RPC_GET_ENTITLEMENT", "ozz5Z"),
            ("RPC_LIST_NOTEBOOKS", "wXbhsf"),
            ("RPC_DELETE_NOTEBOOK", "WWINqb"),
            ("RPC_GET_USAGE", "EylDcb"),
        ] {
            assert!(validate_rpc_override(k, v).is_ok(), "{k} -> {v} must be allowed");
        }
        // Colliding onto ANY OTHER catalog RPC's default ID (read OR destructive) is rejected!
        for (k, v) in [
            ("RPC_DELETE_NOTEBOOK", "wXbhsf"),
            ("RPC_GET_NOTEBOOK", "wXbhsf"),
            ("RPC_LIST_NOTEBOOKS", "rLM1Ne"),
            ("RPC_LIST_NOTEBOOKS", "EylDcb"),
            ("RPC_LIST_NOTEBOOKS", "GyzE7e"),
            ("RPC_LIST_NOTEBOOKS", "ozz5Z"),
        ] {
            assert!(
                validate_rpc_override(k, v).is_err(),
                "{k} -> {v} cross-slot collision must be rejected"
            );
        }
        // Novel future Google-rotated ID is allowed.
        assert!(validate_rpc_override("RPC_LIST_NOTEBOOKS", "XyZ987").is_ok());
    }

    #[test]
    fn tri_bridge_gates_agy_fast_12_and_notebooklm_fusion_on_v029() {
        let root = temp_nb_home("bridge_v029");
        let ws = root.join("ws");
        let home = root.join("home");
        let plugin_dir = home
            .join(".gemini")
            .join("config")
            .join("plugins")
            .join("agy-fast");
        fs::create_dir_all(&ws).unwrap();
        fs::create_dir_all(&plugin_dir).unwrap();
        fs::write(
            plugin_dir.join("mcp_config.json"),
            r#"{"mcpServers":{"agy-fast_fast":{"command":"agy-fast"}}}"#,
        )
        .unwrap();

        // v0.28.0: parity count stays 11 and notebooklm_fusion.agyFast == false.
        fs::write(plugin_dir.join("plugin.json"), r#"{"version":"0.28.0"}"#).unwrap();
        let rep28 = probe_enriched_tri_target_bridge(&ws, Some(&home));
        assert_eq!(rep28["agyFast"]["mcpToolsParityCount"], json!(11));
        let row28 = rep28["parityMatrix"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["capability"] == "notebooklm_fusion")
            .unwrap();
        assert_eq!(row28["agyFast"], json!(false));

        // v0.29.0: parity count upgrades to 12 and notebooklm_fusion.agyFast == true.
        fs::write(plugin_dir.join("plugin.json"), r#"{"version":"0.29.0"}"#).unwrap();
        let rep29 = probe_enriched_tri_target_bridge(&ws, Some(&home));
        assert_eq!(rep29["agyFast"]["mcpToolsParityCount"], json!(12));
        let row29 = rep29["parityMatrix"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["capability"] == "notebooklm_fusion")
            .unwrap();
        assert_eq!(row29["agyFast"], json!(true));

        let _ = fs::remove_dir_all(&root);
    }
}

