//! Single Source of Truth for NotebookLM Remote RPC IDs, URLs, CodeMappers,
//! 43-extension admission registry, 14-RPC replay-safe allowlist, and runtime
//! `rpc_overrides.json` hot-patch loader.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use url::Url;

use crate::error::NotebookError;

// =============================================================================
// Base URLs, Endpoints & Headers (Oct 2026 Personal + Enterprise)
// =============================================================================

/// Current Personal NotebookLM host (Google migrated from `notebooklm.google.com` in Oct 2026).
pub const PERSONAL_BASE_URL: &str = "https://notebook.google.com";
/// Legacy Personal NotebookLM host (now 301-redirects to `notebook.google.com`).
pub const LEGACY_BASE_URL: &str = "https://notebooklm.google.com";
/// Enterprise Google Cloud NotebookLM host.
pub const ENTERPRISE_CLOUD_BASE_URL: &str = "https://notebook.cloud.google.com";
/// Legacy Enterprise Cloud NotebookLM host.
pub const LEGACY_ENTERPRISE_CLOUD_BASE_URL: &str = "https://notebooklm.cloud.google.com";
/// Enterprise Vertex AI Search NotebookLM host.
pub const ENTERPRISE_VERTEX_BASE_URL: &str = "https://vertexaisearch.cloud.google.com";

/// Personal `batchexecute` RPC path.
pub const BATCHEXECUTE_PATH: &str = "/_/LabsTailwindUi/data/batchexecute";
/// Enterprise `batchexecute` RPC suffix (appended after enterprise location prefix).
pub const ENTERPRISE_BATCHEXECUTE_SUFFIX: &str = "/_/CloudNotebookLmUi/data/batchexecute";

/// Personal streamed query endpoint (`GenerateFreeFormStreamed`).
pub const QUERY_PATH: &str = "/_/LabsTailwindUi/data/google.internal.labs.tailwind.orchestration.v1.LabsTailwindOrchestrationService/GenerateFreeFormStreamed";
/// Enterprise streamed query suffix.
pub const ENTERPRISE_QUERY_SUFFIX: &str = "/_/CloudNotebookLmUi/data/google.cloud.notebooklm.v1main.NotebookService/GenerateFreeFormStreamed";

/// Resumable file upload path suffix.
pub const UPLOAD_PATH: &str = "/upload/_/";

/// Google identity session-cookie rotation endpoint (`*SIDCC` only).
pub const ROTATE_COOKIES_URL: &str = "https://accounts.google.com/RotateCookies";
/// Exact POST payload expected by Google's `RotateCookies` endpoint.
pub const ROTATE_COOKIES_BODY: &str = r#"[000,"-0000000000000000000"]"#;

/// Default Personal frontend build label (`bl`) fallback.
pub const DEFAULT_BL: &str = "boq_labs-tailwind-frontend_20260419.02_p0";
/// Default Enterprise frontend build label (`bl`) fallback.
pub const DEFAULT_BL_ENTERPRISE: &str = "boq_cloud-ml-notebooklm-ui_20260816.08_p0";

/// Platform-neutral Chrome User-Agent (deliberately omits `sec-ch-ua-platform` mismatches).
pub const USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/133.0.0.0 Safari/537.36";

/// Required core Google authentication cookies.
pub const REQUIRED_COOKIES: &[&str] = &["SID", "HSID", "SSID", "APISID", "SAPISID"];

/// Environment variable overriding `<HOME>/.omnia/notebooklm` for isolated tests/installs.
pub const ENV_NOTEBOOKLM_HOME: &str = "OMNIA_NOTEBOOKLM_HOME";
/// Environment variable supplying inline JSON RPC ID overrides.
pub const ENV_RPC_OVERRIDES: &str = "NOTEBOOKLM_RPC_OVERRIDES";
/// Environment variable overriding build label (`bl`).
pub const ENV_BUILD_LABEL: &str = "NOTEBOOKLM_BL";
/// Environment variable overriding UI locale (`hl`).
pub const ENV_HL: &str = "NOTEBOOKLM_HL";
/// Environment variable overriding base URL (e.g., Enterprise endpoint).
pub const ENV_BASE_URL: &str = "NOTEBOOKLM_BASE_URL";
/// Environment variable specifying Enterprise GCP region (default: `"global"`).
pub const ENV_ENTERPRISE_LOCATION: &str = "NOTEBOOKLM_LOCATION";
/// Environment variable specifying Enterprise GCP project ID.
pub const ENV_ENTERPRISE_PROJECT_ID: &str = "NOTEBOOKLM_PROJECT_ID";

/// Default RPC timeout in seconds.
pub const DEFAULT_RPC_TIMEOUT_SECS: u64 = 30;
/// Extended timeout for source ingestion and streamed queries in seconds.
pub const EXTENDED_TIMEOUT_SECS: u64 = 120;
/// Extended timeout for research imports and file streaming uploads in seconds.
pub const RESEARCH_IMPORT_TIMEOUT_SECS: u64 = 300;

/// Oct 2026 `CLIENT_CONTEXT` capability descriptor sent with queries, turns, usage, and collections.
#[must_use]
pub fn client_context_json() -> Value {
    json!([
        2,
        null,
        [1],
        [1, null, null, null, null, null, null, null, null, null, [1, 3]]
    ])
}

/// Returns `true` when `raw_url` points to a recognized NotebookLM origin (Personal, Legacy,
/// Enterprise Cloud, or Vertex AI Search). Rejects sign-in redirects (`accounts.google.com`),
/// malformed strings, and non-HTTPS schemes.
#[must_use]
pub fn is_notebooklm_url(raw_url: &str) -> bool {
    let Ok(parsed) = Url::parse(raw_url.trim()) else {
        return false;
    };
    if parsed.scheme() != "https" {
        return false;
    }
    matches!(
        parsed.host_str().map(str::to_ascii_lowercase).as_deref(),
        Some(
            "notebook.google.com"
                | "notebooklm.google.com"
                | "notebook.cloud.google.com"
                | "notebooklm.cloud.google.com"
                | "vertexaisearch.cloud.google.com"
        )
    )
}

/// Returns `true` when `base_url` targets an Enterprise Cloud / Vertex AI Search NotebookLM host.
#[must_use]
pub fn is_enterprise_base_url(base_url: &str) -> bool {
    let lower = base_url.to_ascii_lowercase();
    lower.contains("vertexaisearch.cloud.google.com") || lower.contains("cloud.google.com")
}

/// Compute the Enterprise URL prefix (`/{location}` or `/notebooklm/{location}`).
#[must_use]
pub fn enterprise_path_prefix(base_url: &str, location: &str) -> String {
    let loc = if location.trim().is_empty() {
        "global"
    } else {
        location.trim()
    };
    if base_url
        .to_ascii_lowercase()
        .contains("vertexaisearch.cloud.google.com")
    {
        format!("/notebooklm/{loc}")
    } else {
        format!("/{loc}")
    }
}

/// Resolve the shared `<HOME>/.omnia/notebooklm` directory (honoring `OMNIA_NOTEBOOKLM_HOME` first).
#[must_use]
pub fn resolve_notebooklm_home(override_home: Option<&Path>) -> PathBuf {
    if let Some(dir) = override_home {
        return dir.to_path_buf();
    }
    if let Ok(env_dir) = std::env::var(ENV_NOTEBOOKLM_HOME) {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    resolve_user_home_dir().join(".omnia").join("notebooklm")
}

/// Resolve the OS user home directory cleanly without external crate dependencies.
#[must_use]
pub fn resolve_user_home_dir() -> PathBuf {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        if !profile.trim().is_empty() {
            return PathBuf::from(profile);
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        if !home.trim().is_empty() {
            return PathBuf::from(home);
        }
    }
    if let (Ok(drive), Ok(path)) = (std::env::var("HOMEDRIVE"), std::env::var("HOMEPATH")) {
        let combined = format!("{drive}{path}");
        if !combined.trim().is_empty() {
            return PathBuf::from(combined);
        }
    }
    PathBuf::from(".")
}

// =============================================================================
// All 38+ `batchexecute` RPC IDs (Personal + Enterprise)
// =============================================================================

pub const RPC_LIST_NOTEBOOKS: &str = "wXbhsf";
pub const RPC_LIST_NOTEBOOKS_ENTERPRISE: &str = "rG2vCb";
pub const RPC_GET_NOTEBOOK: &str = "rLM1Ne";
pub const RPC_CREATE_NOTEBOOK: &str = "CCqFvf";
pub const RPC_RENAME_NOTEBOOK: &str = "s0tc2d";
pub const RPC_DELETE_NOTEBOOK: &str = "WWINqb";

pub const RPC_ADD_SOURCE: &str = "izAoDd";
pub const RPC_ADD_SOURCE_V2: &str = "ozz5Z";
pub const RPC_ADD_SOURCE_FILE: &str = "o4cbdc";
pub const RPC_SEARCH_RELEVANT_CHUNKS: &str = "ASU5Oe";
pub const RPC_GET_SOURCE: &str = "hizoJc";
pub const RPC_CHECK_FRESHNESS: &str = "yR9Yof";
pub const RPC_SYNC_DRIVE: &str = "FLmJqe";
pub const RPC_DELETE_SOURCE: &str = "tGMBJ";
pub const RPC_RENAME_SOURCE: &str = "b7Wfje";

pub const RPC_GET_CONVERSATIONS: &str = "hPTbtc";
pub const RPC_GET_CONVERSATION_TURNS: &str = "khqZz";
pub const RPC_DELETE_CHAT_HISTORY: &str = "J7Gthc";
pub const RPC_PREFERENCES: &str = "hT54vc";
pub const RPC_SETTINGS: &str = "ZwVcOc";
pub const RPC_GET_SUMMARY: &str = "VfAZjd";
pub const RPC_GET_SOURCE_GUIDE: &str = "tr032e";

pub const RPC_START_FAST_RESEARCH: &str = "Ljjv0c";
pub const RPC_START_DEEP_RESEARCH: &str = "QA9ei";
pub const RPC_POLL_RESEARCH: &str = "e3bVqc";
pub const RPC_IMPORT_RESEARCH: &str = "LBwxtb";

pub const RPC_CREATE_STUDIO: &str = "R7cb6c";
pub const RPC_POLL_STUDIO: &str = "gArtLc";
pub const RPC_DELETE_STUDIO: &str = "V5N4be";
pub const RPC_RENAME_ARTIFACT: &str = "rc3d8d";
pub const RPC_GET_ARTIFACT: &str = "v9rmvd";
pub const RPC_START_ARTIFACT: &str = "Rytqqe";
pub const RPC_REVISE_SLIDE_DECK: &str = "KmcKPe";

pub const RPC_GENERATE_MIND_MAP: &str = "yyryJe";
pub const RPC_CREATE_NOTE: &str = "CYK0Xb";
pub const RPC_GET_NOTES: &str = "cFji9";
pub const RPC_UPDATE_NOTE: &str = "cYAfTb";
pub const RPC_DELETE_NOTE: &str = "AH0mwd";

pub const RPC_LABEL_MANAGE: &str = "agX4Bc";
pub const RPC_LABEL_MUTATE: &str = "le8sX";
pub const RPC_LABEL_DELETE: &str = "GyzE7e";

pub const RPC_SHARE_NOTEBOOK: &str = "QDyure";
pub const RPC_GET_SHARE_STATUS: &str = "JFMDGd";
pub const RPC_EXPORT_ARTIFACT: &str = "Krh3pd";
pub const RPC_GET_USAGE: &str = "EylDcb";
/// Dual-use with `RPC_ADD_SOURCE_V2` (`ozz5Z`): returns subscription tier on homepage params.
pub const RPC_GET_ENTITLEMENT: &str = "ozz5Z";
/// Legacy non-streaming query RPC ID retained for wire compatibility.
pub const RPC_QUERY_LEGACY: &str = "ZAnZ8";

/// Strictly verified 14-RPC allowlist of read-only RPCs eligible for automatic retry/replay
/// after ambiguous HTTP 5xx/429 or gRPC `RESOURCE_EXHAUSTED` responses.
///
/// Dual-use RPCs (`ozz5Z` = add-source-v2 + entitlement, `cFji9` = list-notes + delete-sync)
/// and `ASU5Oe` (experimental retrieval) are STRICTLY EXCLUDED so uncertain writes never replay.
pub const REPLAY_SAFE_READ_RPCS: &[&str] = &[
    RPC_LIST_NOTEBOOKS,            // wXbhsf
    RPC_GET_NOTEBOOK,              // rLM1Ne
    RPC_GET_SOURCE,                // hizoJc
    RPC_CHECK_FRESHNESS,           // yR9Yof
    RPC_GET_CONVERSATIONS,         // hPTbtc
    RPC_GET_CONVERSATION_TURNS,    // khqZz
    RPC_GET_SUMMARY,               // VfAZjd
    RPC_GET_SOURCE_GUIDE,          // tr032e
    RPC_POLL_RESEARCH,             // e3bVqc
    RPC_POLL_STUDIO,               // gArtLc
    RPC_GET_ARTIFACT,              // v9rmvd
    RPC_GET_SHARE_STATUS,          // JFMDGd
    RPC_LIST_NOTEBOOKS_ENTERPRISE, // rG2vCb
    RPC_GET_USAGE,                 // EylDcb
];

/// Returns `true` ONLY if `rpc_id` is in the verified 14-RPC read-only allowlist.
#[must_use]
pub fn is_replay_safe_read_rpc(rpc_id: &str) -> bool {
    REPLAY_SAFE_READ_RPCS.contains(&rpc_id)
}

/// Declarative metadata descriptor for each known `batchexecute` RPC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct RpcMethodSpec {
    pub key: &'static str,
    pub default_id: &'static str,
    pub label: &'static str,
    pub replay_safe: bool,
    pub dual_use: bool,
    pub enterprise_only: bool,
}

/// Complete catalog of all known `batchexecute` RPC methods (covering all 38+ Personal & Enterprise IDs).
pub const RPC_METHOD_SPECS: &[RpcMethodSpec] = &[
    RpcMethodSpec { key: "RPC_LIST_NOTEBOOKS", default_id: RPC_LIST_NOTEBOOKS, label: "list_notebooks", replay_safe: true, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_LIST_NOTEBOOKS_ENTERPRISE", default_id: RPC_LIST_NOTEBOOKS_ENTERPRISE, label: "list_notebooks_enterprise", replay_safe: true, dual_use: false, enterprise_only: true },
    RpcMethodSpec { key: "RPC_GET_NOTEBOOK", default_id: RPC_GET_NOTEBOOK, label: "get_notebook", replay_safe: true, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_CREATE_NOTEBOOK", default_id: RPC_CREATE_NOTEBOOK, label: "create_notebook", replay_safe: false, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_RENAME_NOTEBOOK", default_id: RPC_RENAME_NOTEBOOK, label: "rename_notebook", replay_safe: false, dual_use: true, enterprise_only: false },
    RpcMethodSpec { key: "RPC_DELETE_NOTEBOOK", default_id: RPC_DELETE_NOTEBOOK, label: "delete_notebook", replay_safe: false, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_ADD_SOURCE", default_id: RPC_ADD_SOURCE, label: "add_source", replay_safe: false, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_ADD_SOURCE_V2", default_id: RPC_ADD_SOURCE_V2, label: "add_source_v2", replay_safe: false, dual_use: true, enterprise_only: false },
    RpcMethodSpec { key: "RPC_ADD_SOURCE_FILE", default_id: RPC_ADD_SOURCE_FILE, label: "add_source_file", replay_safe: false, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_SEARCH_RELEVANT_CHUNKS", default_id: RPC_SEARCH_RELEVANT_CHUNKS, label: "search_relevant_chunks", replay_safe: false, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_GET_SOURCE", default_id: RPC_GET_SOURCE, label: "get_source", replay_safe: true, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_CHECK_FRESHNESS", default_id: RPC_CHECK_FRESHNESS, label: "check_freshness", replay_safe: true, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_SYNC_DRIVE", default_id: RPC_SYNC_DRIVE, label: "sync_drive", replay_safe: false, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_DELETE_SOURCE", default_id: RPC_DELETE_SOURCE, label: "delete_source", replay_safe: false, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_RENAME_SOURCE", default_id: RPC_RENAME_SOURCE, label: "rename_source", replay_safe: false, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_GET_CONVERSATIONS", default_id: RPC_GET_CONVERSATIONS, label: "get_conversations", replay_safe: true, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_GET_CONVERSATION_TURNS", default_id: RPC_GET_CONVERSATION_TURNS, label: "get_conversation_turns", replay_safe: true, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_DELETE_CHAT_HISTORY", default_id: RPC_DELETE_CHAT_HISTORY, label: "delete_chat_history", replay_safe: false, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_PREFERENCES", default_id: RPC_PREFERENCES, label: "preferences", replay_safe: false, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_SETTINGS", default_id: RPC_SETTINGS, label: "settings", replay_safe: false, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_GET_SUMMARY", default_id: RPC_GET_SUMMARY, label: "get_summary", replay_safe: true, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_GET_SOURCE_GUIDE", default_id: RPC_GET_SOURCE_GUIDE, label: "get_source_guide", replay_safe: true, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_START_FAST_RESEARCH", default_id: RPC_START_FAST_RESEARCH, label: "start_fast_research", replay_safe: false, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_START_DEEP_RESEARCH", default_id: RPC_START_DEEP_RESEARCH, label: "start_deep_research", replay_safe: false, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_POLL_RESEARCH", default_id: RPC_POLL_RESEARCH, label: "poll_research", replay_safe: true, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_IMPORT_RESEARCH", default_id: RPC_IMPORT_RESEARCH, label: "import_research", replay_safe: false, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_CREATE_STUDIO", default_id: RPC_CREATE_STUDIO, label: "create_studio", replay_safe: false, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_POLL_STUDIO", default_id: RPC_POLL_STUDIO, label: "poll_studio", replay_safe: true, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_DELETE_STUDIO", default_id: RPC_DELETE_STUDIO, label: "delete_studio", replay_safe: false, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_RENAME_ARTIFACT", default_id: RPC_RENAME_ARTIFACT, label: "rename_artifact", replay_safe: false, dual_use: true, enterprise_only: false },
    RpcMethodSpec { key: "RPC_GET_ARTIFACT", default_id: RPC_GET_ARTIFACT, label: "get_artifact", replay_safe: true, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_START_ARTIFACT", default_id: RPC_START_ARTIFACT, label: "start_artifact", replay_safe: false, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_REVISE_SLIDE_DECK", default_id: RPC_REVISE_SLIDE_DECK, label: "revise_slide_deck", replay_safe: false, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_GENERATE_MIND_MAP", default_id: RPC_GENERATE_MIND_MAP, label: "generate_mind_map", replay_safe: false, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_CREATE_NOTE", default_id: RPC_CREATE_NOTE, label: "create_note", replay_safe: false, dual_use: true, enterprise_only: false },
    RpcMethodSpec { key: "RPC_GET_NOTES", default_id: RPC_GET_NOTES, label: "get_notes", replay_safe: false, dual_use: true, enterprise_only: false },
    RpcMethodSpec { key: "RPC_UPDATE_NOTE", default_id: RPC_UPDATE_NOTE, label: "update_note", replay_safe: false, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_DELETE_NOTE", default_id: RPC_DELETE_NOTE, label: "delete_note", replay_safe: false, dual_use: true, enterprise_only: false },
    RpcMethodSpec { key: "RPC_LABEL_MANAGE", default_id: RPC_LABEL_MANAGE, label: "label_manage", replay_safe: false, dual_use: true, enterprise_only: false },
    RpcMethodSpec { key: "RPC_LABEL_MUTATE", default_id: RPC_LABEL_MUTATE, label: "label_mutate", replay_safe: false, dual_use: true, enterprise_only: false },
    RpcMethodSpec { key: "RPC_LABEL_DELETE", default_id: RPC_LABEL_DELETE, label: "label_delete", replay_safe: false, dual_use: true, enterprise_only: false },
    RpcMethodSpec { key: "RPC_SHARE_NOTEBOOK", default_id: RPC_SHARE_NOTEBOOK, label: "share_notebook", replay_safe: false, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_GET_SHARE_STATUS", default_id: RPC_GET_SHARE_STATUS, label: "get_share_status", replay_safe: true, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_EXPORT_ARTIFACT", default_id: RPC_EXPORT_ARTIFACT, label: "export_artifact", replay_safe: false, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_GET_USAGE", default_id: RPC_GET_USAGE, label: "get_usage", replay_safe: true, dual_use: false, enterprise_only: false },
    RpcMethodSpec { key: "RPC_GET_ENTITLEMENT", default_id: RPC_GET_ENTITLEMENT, label: "get_entitlement", replay_safe: false, dual_use: true, enterprise_only: false },
    RpcMethodSpec { key: "RPC_QUERY_LEGACY", default_id: RPC_QUERY_LEGACY, label: "query_legacy", replay_safe: false, dual_use: false, enterprise_only: false },
];

/// On-disk schema of `<HOME>/.omnia/notebooklm/rpc_overrides.json`.
///
/// Direct serialization emits canonical keys (`overrides`, `build_label_override`);
/// deserialization also accepts legacy aliases (`rpcs`, `bl`, `build_label_enterprise_override`).
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct RpcOverridesFile {
    #[serde(
        default,
        rename = "build_label_override",
        alias = "bl",
        skip_serializing_if = "Option::is_none"
    )]
    pub bl: Option<String>,
    #[serde(
        default,
        alias = "build_label_enterprise_override",
        skip_serializing_if = "Option::is_none"
    )]
    pub bl_enterprise: Option<String>,
    #[serde(default, rename = "overrides", alias = "rpcs")]
    pub rpcs: BTreeMap<String, String>,
    /// Flat top-level `RPC_*` keys are also accepted for parity with `NOTEBOOKLM_RPC_OVERRIDES`.
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

/// Leniently parse `rpc_overrides.json` / `NOTEBOOKLM_RPC_OVERRIDES` text. Accepts BOTH the
/// `rpcs` + `bl` and the `overrides` + `build_label_override` schema (even if both are present),
/// plus flat top-level `RPC_*` keys. Returns `None` for non-object / invalid JSON.
#[must_use]
pub fn parse_rpc_overrides_text(raw: &str) -> Option<RpcOverridesFile> {
    let value: Value = serde_json::from_str(raw).ok()?;
    let obj = value.as_object()?;
    let pick_str = |keys: &[&str]| -> Option<String> {
        keys.iter()
            .find_map(|k| obj.get(*k).and_then(Value::as_str))
            .map(str::to_string)
    };
    let mut file = RpcOverridesFile {
        bl: pick_str(&["bl", "build_label_override"]),
        bl_enterprise: pick_str(&["bl_enterprise", "build_label_enterprise_override"]),
        ..Default::default()
    };
    for nested_key in ["rpcs", "overrides"] {
        if let Some(map) = obj.get(nested_key).and_then(Value::as_object) {
            for (k, v) in map {
                if let Some(s) = v.as_str() {
                    file.rpcs.insert(k.clone(), s.to_string());
                }
            }
        }
    }
    for (k, v) in obj {
        if matches!(
            k.as_str(),
            "bl" | "build_label_override"
                | "bl_enterprise"
                | "build_label_enterprise_override"
                | "rpcs"
                | "overrides"
        ) {
            continue;
        }
        file.extra.insert(k.clone(), v.clone());
    }
    Some(file)
}

/// Runtime-patchable RPC ID and build-label catalog.
#[derive(Debug, Clone)]
pub struct RpcCatalog {
    ids: BTreeMap<String, String>,
    replay_safe_ids: BTreeMap<String, bool>,
    pub bl_override: Option<String>,
    pub bl_enterprise_override: Option<String>,
    pub overrides_applied: Vec<String>,
    /// Human-readable reasons for every override entry that was rejected (charset / collision).
    pub overrides_rejected: Vec<String>,
}

/// Validate an RPC ID or build label override token against `[A-Za-z0-9_.-]+` (max 128 chars).
#[must_use]
pub fn is_valid_override_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= 128
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

fn truncate_for_log(raw: &str) -> String {
    raw.chars()
        .filter(|c| !c.is_control())
        .take(48)
        .collect::<String>()
}

impl Default for RpcCatalog {
    fn default() -> Self {
        let mut ids = BTreeMap::new();
        let mut replay_safe_ids = BTreeMap::new();
        for spec in RPC_METHOD_SPECS {
            ids.insert(spec.key.to_string(), spec.default_id.to_string());
            replay_safe_ids.insert(spec.default_id.to_string(), spec.replay_safe);
        }
        Self {
            ids,
            replay_safe_ids,
            bl_override: None,
            bl_enterprise_override: None,
            overrides_applied: Vec::new(),
            overrides_rejected: Vec::new(),
        }
    }
}

impl RpcCatalog {
    /// Load default RPC catalog and merge runtime overrides from `<home>/rpc_overrides.json`
    /// and (if set) the `NOTEBOOKLM_RPC_OVERRIDES` environment variable.
    #[must_use]
    pub fn load(home_override: Option<&Path>) -> Self {
        let mut catalog = Self::default();
        let home = resolve_notebooklm_home(home_override);
        let override_path = home.join("rpc_overrides.json");
        if let Ok(raw) = std::fs::read_to_string(&override_path) {
            if let Some(parsed) = parse_rpc_overrides_text(&raw) {
                catalog.apply_file(&parsed);
            }
        }
        if let Ok(raw_env) = std::env::var(ENV_RPC_OVERRIDES) {
            let trimmed = raw_env.trim();
            if !trimmed.is_empty() {
                if let Some(parsed) = parse_rpc_overrides_text(trimmed) {
                    catalog.apply_file(&parsed);
                }
            }
        }
        catalog
    }

    /// Apply overrides from a parsed `RpcOverridesFile`. Unknown keys are safely ignored and every
    /// rejected mapping is recorded in `overrides_rejected` (never silently trusted).
    pub fn apply_file(&mut self, file: &RpcOverridesFile) {
        if let Some(bl) = file.bl.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            if is_valid_override_token(bl) {
                self.bl_override = Some(bl.to_string());
                self.overrides_applied.push("bl".to_string());
            } else {
                self.overrides_rejected
                    .push(format!("bl: invalid charset '{}'", truncate_for_log(bl)));
            }
        }
        if let Some(bl_ent) = file
            .bl_enterprise
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if is_valid_override_token(bl_ent) {
                self.bl_enterprise_override = Some(bl_ent.to_string());
                self.overrides_applied.push("bl_enterprise".to_string());
            } else {
                self.overrides_rejected.push(format!(
                    "bl_enterprise: invalid charset '{}'",
                    truncate_for_log(bl_ent)
                ));
            }
        }
        for (k, v) in &file.rpcs {
            self.apply_single_override(k, v);
        }
        for (k, v) in &file.extra {
            if let Some(s) = v.as_str() {
                self.apply_single_override(k, s);
            }
        }
    }

    fn apply_single_override(&mut self, raw_key: &str, raw_val: &str) {
        let val = raw_val.trim();
        if val.is_empty() {
            return;
        }
        let normalized_key = if raw_key.starts_with("RPC_") {
            raw_key.to_string()
        } else {
            format!("RPC_{}", raw_key.to_ascii_uppercase())
        };
        let Some(spec) = RPC_METHOD_SPECS
            .iter()
            .find(|s| s.key == normalized_key || s.label.eq_ignore_ascii_case(raw_key))
        else {
            return;
        };
        if !is_valid_override_token(val) {
            self.overrides_rejected.push(format!(
                "{}: invalid RPC ID charset '{}' (allowed [A-Za-z0-9_.-]+)",
                spec.key,
                truncate_for_log(val)
            ));
            return;
        }
        // Collision guard: setting a key to its OWN default ID (`val == spec.default_id`,
        // including shared dual-use defaults like `RPC_ADD_SOURCE_V2`/`RPC_GET_ENTITLEMENT`
        // -> `"ozz5Z"`) is allowed; overriding ANY RPC key onto ANY OTHER RPC spec's default ID
        // (read OR mutating/destructive) is rejected.
        if val != spec.default_id {
            if let Some(other) = RPC_METHOD_SPECS
                .iter()
                .find(|o| o.key != spec.key && o.default_id == val)
            {
                self.overrides_rejected.push(format!(
                    "{}: override '{}' collides with built-in RPC {}",
                    spec.key, val, other.key
                ));
                return;
            }
        }
        self.ids.insert(spec.key.to_string(), val.to_string());
        if spec.replay_safe {
            self.replay_safe_ids.insert(val.to_string(), true);
        }
        self.overrides_applied.push(spec.key.to_string());
    }

    /// Look up the effective RPC ID for a canonical key (e.g. `"RPC_LIST_NOTEBOOKS"`).
    #[must_use]
    pub fn resolve<'a>(&'a self, key: &str, fallback: &'a str) -> &'a str {
        self.ids.get(key).map(String::as_str).unwrap_or(fallback)
    }

    /// Returns `true` ONLY when `rpc_id` corresponds to a verified read-only RPC in the
    /// 14-RPC replay-safe allowlist (including hot-patched IDs for those 14 methods).
    #[must_use]
    pub fn is_replay_safe(&self, rpc_id: &str) -> bool {
        if is_replay_safe_read_rpc(rpc_id) {
            return true;
        }
        self.replay_safe_ids.get(rpc_id).copied().unwrap_or(false)
    }

    /// Effective build label (`bl`), honoring `rpc_overrides.json` -> `NOTEBOOKLM_BL` -> session -> fallback.
    #[must_use]
    pub fn effective_bl(&self, is_enterprise: bool, session_bl: &str) -> String {
        if is_enterprise {
            if let Some(ov) = &self.bl_enterprise_override {
                return ov.clone();
            }
        } else if let Some(ov) = &self.bl_override {
            return ov.clone();
        }
        if let Ok(env_bl) = std::env::var(ENV_BUILD_LABEL) {
            if !env_bl.trim().is_empty() {
                return env_bl.trim().to_string();
            }
        }
        if !session_bl.trim().is_empty() {
            return session_bl.trim().to_string();
        }
        if is_enterprise {
            DEFAULT_BL_ENTERPRISE.to_string()
        } else {
            DEFAULT_BL.to_string()
        }
    }

    /// Return a map of all effective RPC keys -> IDs.
    #[must_use]
    pub fn all_ids(&self) -> &BTreeMap<String, String> {
        &self.ids
    }
}

// =============================================================================
// Bidirectional `CodeMapper`
// =============================================================================

/// Bidirectional case-insensitive name <-> integer code mapper for NotebookLM API enums.
#[derive(Debug, Clone)]
pub struct CodeMapper {
    entries: &'static [(&'static str, i32)],
    unknown_label: &'static str,
}

impl CodeMapper {
    #[must_use]
    pub const fn new(entries: &'static [(&'static str, i32)]) -> Self {
        Self {
            entries,
            unknown_label: "unknown",
        }
    }

    /// Look up the wire integer code for `name` (case-insensitive).
    pub fn get_code(&self, name: &str) -> Result<i32, NotebookError> {
        let norm = name.trim().to_ascii_lowercase();
        if norm.is_empty() {
            return Err(NotebookError::InvalidInput(format!(
                "empty option; valid options: {}",
                self.options_csv()
            )));
        }
        for &(k, v) in self.entries {
            if k.eq_ignore_ascii_case(&norm) {
                return Ok(v);
            }
        }
        Err(NotebookError::InvalidInput(format!(
            "unknown option '{name}'; valid options: {}",
            self.options_csv()
        )))
    }

    /// Look up the canonical name for an integer wire code, falling back to `"unknown"`.
    #[must_use]
    pub fn get_name(&self, code: Option<i32>) -> &'static str {
        let Some(c) = code else {
            return self.unknown_label;
        };
        for &(k, v) in self.entries {
            if v == c {
                return k;
            }
        }
        self.unknown_label
    }

    /// Comma-separated list of valid option names.
    #[must_use]
    pub fn options_csv(&self) -> String {
        self.entries
            .iter()
            .map(|(k, _)| *k)
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// All valid option names.
    #[must_use]
    pub fn names(&self) -> Vec<&'static str> {
        self.entries.iter().map(|(k, _)| *k).collect()
    }
}

// Ownership
pub const OWNERSHIP_MINE: i32 = 1;
pub const OWNERSHIP_SHARED: i32 = 2;

// Source Processing Status
pub const SOURCE_STATUS_PROCESSING: i32 = 1;
pub const SOURCE_STATUS_READY: i32 = 2;
pub const SOURCE_STATUS_ERROR: i32 = 3;
pub const SOURCE_STATUS_PREPARING: i32 = 5;

// Source Types
pub const SOURCE_TYPE_GOOGLE_DOCS: i32 = 1;
pub const SOURCE_TYPE_GOOGLE_OTHER: i32 = 2;
pub const SOURCE_TYPE_PDF: i32 = 3;
pub const SOURCE_TYPE_PASTED_TEXT: i32 = 4;
pub const SOURCE_TYPE_WEB_PAGE: i32 = 5;
pub const SOURCE_TYPE_GENERATED_TEXT: i32 = 8;
pub const SOURCE_TYPE_YOUTUBE: i32 = 9;
pub const SOURCE_TYPE_AUDIO: i32 = 10;
pub const SOURCE_TYPE_UPLOADED_FILE: i32 = 11;
pub const SOURCE_TYPE_IMAGE: i32 = 13;
pub const SOURCE_TYPE_WORD_DOC: i32 = 14;

pub const SOURCE_TYPES: CodeMapper = CodeMapper::new(&[
    ("google_docs", SOURCE_TYPE_GOOGLE_DOCS),
    ("google_slides_sheets", SOURCE_TYPE_GOOGLE_OTHER),
    ("pdf", SOURCE_TYPE_PDF),
    ("pasted_text", SOURCE_TYPE_PASTED_TEXT),
    ("web_page", SOURCE_TYPE_WEB_PAGE),
    ("generated_text", SOURCE_TYPE_GENERATED_TEXT),
    ("youtube", SOURCE_TYPE_YOUTUBE),
    ("audio", SOURCE_TYPE_AUDIO),
    ("uploaded_file", SOURCE_TYPE_UPLOADED_FILE),
    ("image", SOURCE_TYPE_IMAGE),
    ("word_doc", SOURCE_TYPE_WORD_DOC),
]);

// Studio Types (1..11)
pub const STUDIO_TYPE_AUDIO: i32 = 1;
pub const STUDIO_TYPE_REPORT: i32 = 2;
pub const STUDIO_TYPE_VIDEO: i32 = 3;
pub const STUDIO_TYPE_FLASHCARDS: i32 = 4; // Shared with Quiz (subtype 2) & Mind Map (subtype 4)
pub const STUDIO_TYPE_INFOGRAPHIC: i32 = 7;
pub const STUDIO_TYPE_SLIDE_DECK: i32 = 8;
pub const STUDIO_TYPE_DATA_TABLE: i32 = 9;
pub const STUDIO_TYPE_DATA_TABLE_XLSX: i32 = 10;
pub const STUDIO_TYPE_INTERACTIVE_REPORT: i32 = 11;

pub const STUDIO_TYPES: CodeMapper = CodeMapper::new(&[
    ("audio", STUDIO_TYPE_AUDIO),
    ("report", STUDIO_TYPE_REPORT),
    ("video", STUDIO_TYPE_VIDEO),
    ("flashcards", STUDIO_TYPE_FLASHCARDS),
    ("infographic", STUDIO_TYPE_INFOGRAPHIC),
    ("slide_deck", STUDIO_TYPE_SLIDE_DECK),
    ("data_table", STUDIO_TYPE_DATA_TABLE),
    ("data_table_xlsx", STUDIO_TYPE_DATA_TABLE_XLSX),
    ("interactive_report", STUDIO_TYPE_INTERACTIVE_REPORT),
]);

// Chat Configuration
pub const CHAT_GOAL_DEFAULT: i32 = 1;
pub const CHAT_GOAL_CUSTOM: i32 = 2;
pub const CHAT_GOAL_LEARNING_GUIDE: i32 = 3;

pub const CHAT_GOALS: CodeMapper = CodeMapper::new(&[
    ("default", CHAT_GOAL_DEFAULT),
    ("custom", CHAT_GOAL_CUSTOM),
    ("learning_guide", CHAT_GOAL_LEARNING_GUIDE),
]);

pub const CHAT_RESPONSE_DEFAULT: i32 = 1;
pub const CHAT_RESPONSE_LONGER: i32 = 4;
pub const CHAT_RESPONSE_SHORTER: i32 = 5;

pub const CHAT_RESPONSE_LENGTHS: CodeMapper = CodeMapper::new(&[
    ("default", CHAT_RESPONSE_DEFAULT),
    ("longer", CHAT_RESPONSE_LONGER),
    ("shorter", CHAT_RESPONSE_SHORTER),
]);

// Research
pub const RESEARCH_SOURCE_WEB: i32 = 1;
pub const RESEARCH_SOURCE_DRIVE: i32 = 2;
pub const RESEARCH_SOURCES: CodeMapper = CodeMapper::new(&[
    ("web", RESEARCH_SOURCE_WEB),
    ("drive", RESEARCH_SOURCE_DRIVE),
]);

pub const RESEARCH_MODE_FAST: i32 = 1;
pub const RESEARCH_MODE_DEEP: i32 = 5;
pub const RESEARCH_MODES: CodeMapper = CodeMapper::new(&[
    ("fast", RESEARCH_MODE_FAST),
    ("deep", RESEARCH_MODE_DEEP),
]);

pub const RESULT_TYPE_WEB: i32 = 1;
pub const RESULT_TYPE_GOOGLE_DOC: i32 = 2;
pub const RESULT_TYPE_GOOGLE_SLIDES: i32 = 3;
pub const RESULT_TYPE_DEEP_REPORT: i32 = 5;
pub const RESULT_TYPE_GOOGLE_SHEETS: i32 = 8;

pub const RESULT_TYPES: CodeMapper = CodeMapper::new(&[
    ("web", RESULT_TYPE_WEB),
    ("google_doc", RESULT_TYPE_GOOGLE_DOC),
    ("google_slides", RESULT_TYPE_GOOGLE_SLIDES),
    ("deep_report", RESULT_TYPE_DEEP_REPORT),
    ("google_sheets", RESULT_TYPE_GOOGLE_SHEETS),
]);

// Audio Options
pub const AUDIO_FORMAT_DEEP_DIVE: i32 = 1;
pub const AUDIO_FORMAT_BRIEF: i32 = 2;
pub const AUDIO_FORMAT_CRITIQUE: i32 = 3;
pub const AUDIO_FORMAT_DEBATE: i32 = 4;

pub const AUDIO_FORMATS: CodeMapper = CodeMapper::new(&[
    ("deep_dive", AUDIO_FORMAT_DEEP_DIVE),
    ("brief", AUDIO_FORMAT_BRIEF),
    ("critique", AUDIO_FORMAT_CRITIQUE),
    ("debate", AUDIO_FORMAT_DEBATE),
]);

pub const AUDIO_LENGTH_SHORT: i32 = 1;
pub const AUDIO_LENGTH_DEFAULT: i32 = 2;
pub const AUDIO_LENGTH_LONG: i32 = 3;

pub const AUDIO_LENGTHS: CodeMapper = CodeMapper::new(&[
    ("short", AUDIO_LENGTH_SHORT),
    ("default", AUDIO_LENGTH_DEFAULT),
    ("long", AUDIO_LENGTH_LONG),
]);

// Video Options
pub const VIDEO_FORMAT_EXPLAINER: i32 = 1;
pub const VIDEO_FORMAT_BRIEF: i32 = 2;
pub const VIDEO_FORMAT_CINEMATIC: i32 = 3;
pub const VIDEO_FORMAT_SHORT: i32 = 4;

pub const VIDEO_FORMATS: CodeMapper = CodeMapper::new(&[
    ("explainer", VIDEO_FORMAT_EXPLAINER),
    ("brief", VIDEO_FORMAT_BRIEF),
    ("cinematic", VIDEO_FORMAT_CINEMATIC),
    ("short", VIDEO_FORMAT_SHORT),
]);

pub const REPORT_VIDEO_FORMATS: CodeMapper = CodeMapper::new(&[
    ("explainer", VIDEO_FORMAT_EXPLAINER),
    ("cinematic", VIDEO_FORMAT_CINEMATIC),
    ("short", VIDEO_FORMAT_SHORT),
]);

pub const VIDEO_STYLES: CodeMapper = CodeMapper::new(&[
    ("auto_select", 1),
    ("custom", 2),
    ("classic", 3),
    ("whiteboard", 4),
    ("kawaii", 5),
    ("anime", 6),
    ("watercolor", 7),
    ("retro_print", 8),
    ("heritage", 9),
    ("paper_craft", 10),
]);

// Infographic Options
pub const INFOGRAPHIC_ORIENTATIONS: CodeMapper =
    CodeMapper::new(&[("landscape", 1), ("portrait", 2), ("square", 3)]);

pub const INFOGRAPHIC_DETAILS: CodeMapper =
    CodeMapper::new(&[("concise", 1), ("standard", 2), ("detailed", 3)]);

pub const INFOGRAPHIC_STYLES: CodeMapper = CodeMapper::new(&[
    ("auto_select", 1),
    ("sketch_note", 2),
    ("professional", 3),
    ("bento_grid", 4),
    ("editorial", 5),
    ("instructional", 6),
    ("bricks", 7),
    ("clay", 8),
    ("anime", 9),
    ("kawaii", 10),
    ("scientific", 11),
]);

// Slide Deck Options
pub const SLIDE_DECK_FORMATS: CodeMapper =
    CodeMapper::new(&[("detailed_deck", 1), ("presenter_slides", 2)]);

pub const SLIDE_DECK_LENGTHS: CodeMapper = CodeMapper::new(&[("short", 1), ("default", 3)]);
pub const REPORT_SLIDE_LENGTHS: CodeMapper = CodeMapper::new(&[("short", 2), ("default", 3)]);

// Flashcards / Quiz / Interactive Elements
pub const FLASHCARD_DIFFICULTIES: CodeMapper =
    CodeMapper::new(&[("easy", 1), ("medium", 2), ("hard", 3)]);
pub const FLASHCARD_COUNT_DEFAULT: i32 = 2;

pub const ELEMENT_AMOUNTS: CodeMapper =
    CodeMapper::new(&[("fewer", 1), ("standard", 2), ("more", 3)]);

pub const INTERACTIVE_REPORT_TEMPLATES: CodeMapper = CodeMapper::new(&[("learning_overview", 1)]);
pub const DEFAULT_INTERACTIVE_REPORT_TEMPLATE: &str = "learning_overview";
pub const INTERACTIVE_REPORT_ELEMENT_TYPES: &[i32] = &[1, 4, 8, 10, 14, 2, 3, 6];
pub const INTERACTIVE_REPORT_GET_TYPES: &[i32] = &[1, 4, 8, 10, 14, 2, 3, 6, 7];

// Sharing
pub const SHARE_ROLE_OWNER: i32 = 1;
pub const SHARE_ROLE_EDITOR: i32 = 2;
pub const SHARE_ROLE_VIEWER: i32 = 3;
pub const SHARE_ROLES: CodeMapper = CodeMapper::new(&[
    ("owner", SHARE_ROLE_OWNER),
    ("editor", SHARE_ROLE_EDITOR),
    ("viewer", SHARE_ROLE_VIEWER),
]);

pub const SHARE_ACCESS_RESTRICTED: i32 = 0;
pub const SHARE_ACCESS_PUBLIC: i32 = 1;
pub const SHARE_ACCESS_LEVELS: CodeMapper = CodeMapper::new(&[
    ("restricted", SHARE_ACCESS_RESTRICTED),
    ("public", SHARE_ACCESS_PUBLIC),
]);

// Export
pub const EXPORT_TYPE_DOCS: i32 = 1;
pub const EXPORT_TYPE_SHEETS: i32 = 2;
pub const EXPORT_TYPES: CodeMapper = CodeMapper::new(&[
    ("docs", EXPORT_TYPE_DOCS),
    ("sheets", EXPORT_TYPE_SHEETS),
]);

// Usage Windows
pub const USAGE_WINDOW_ROLLING: i32 = 1;
pub const USAGE_WINDOW_WEEKLY: i32 = 2;
pub const ENTITLEMENT_PRODUCT_ID: i32 = 627;

// Report Presets
pub const REPORT_FORMAT_BRIEFING_DOC: &str = "Briefing Doc";
pub const REPORT_FORMAT_STUDY_GUIDE: &str = "Study Guide";
pub const REPORT_FORMAT_BLOG_POST: &str = "Blog Post";
pub const REPORT_FORMAT_CUSTOM: &str = "Create Your Own";
pub const REPORT_FORMAT_INTERACTIVE: &str = "Interactive";

// =============================================================================
// Official 43-Extension Upload Admission Contract
// =============================================================================

/// Exact 43 officially supported NotebookLM local upload extensions (with leading dot).
pub const SUPPORTED_UPLOAD_EXTENSIONS: &[&str; 43] = &[
    ".pdf", ".txt", ".md", ".docx", ".csv", ".pptx", ".epub", ".avif", ".bmp", ".gif", ".heic",
    ".heif", ".ico", ".jp2", ".jpe", ".jpeg", ".jpg", ".png", ".tif", ".tiff", ".webp", ".3g2",
    ".3gp", ".aac", ".aif", ".aifc", ".aiff", ".amr", ".au", ".avi", ".cda", ".m4a", ".mid",
    ".mp3", ".mp4", ".mpeg", ".ogg", ".opus", ".ra", ".ram", ".snd", ".wav", ".wma",
];

/// Media extensions that may transiently report status=3 during upstream cloud transcription.
pub const TRANSIENT_MEDIA_EXTENSIONS: &[&str; 22] = &[
    ".3g2", ".3gp", ".aac", ".aif", ".aifc", ".aiff", ".amr", ".au", ".avi", ".cda", ".m4a",
    ".mid", ".mp3", ".mp4", ".mpeg", ".ogg", ".opus", ".ra", ".ram", ".snd", ".wav", ".wma",
];

/// Returns `true` if the lowercase extension (with or without leading dot) is in the 43-ext upload contract.
#[must_use]
pub fn is_supported_upload_extension(ext: &str) -> bool {
    let trimmed = ext.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return false;
    }
    let dotted = if trimmed.starts_with('.') {
        trimmed
    } else {
        format!(".{trimmed}")
    };
    SUPPORTED_UPLOAD_EXTENSIONS.contains(&dotted.as_str())
}

/// Returns `true` if the lowercase extension is a transient-status media upload format.
#[must_use]
pub fn is_transient_media_extension(ext: &str) -> bool {
    let trimmed = ext.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return false;
    }
    let dotted = if trimmed.starts_with('.') {
        trimmed
    } else {
        format!(".{trimmed}")
    };
    TRANSIENT_MEDIA_EXTENSIONS.contains(&dotted.as_str())
}
