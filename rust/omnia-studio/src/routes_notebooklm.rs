//! Studio v5 HTTP routes mounting `omnia-notebook::remote` (`/api/v5/notebooklm/*`)
//! for Tri-Target OmniNotebook Fusion (`Omnia` <-> `agy-fast` <-> `Antigravity`).
//!
//! Security & Contract Invariants:
//! - Strictly loopback-bound (`127.0.0.1` / `::1`) with `Host` + `Origin` port parity enforced by `http.rs`.
//! - `405 Method Not Allowed` on unsupported HTTP methods for every known `/api/v5/notebooklm/*` path.
//! - `strip_local_path_fields` + secret-key scrubbing + `SecretRedactor::redact_json` on every JSON response.
//! - Mandatory `ConfirmGate` (`confirm: true`) on all destructive & quota-consuming operations.
//! - Non-bypass visible-browser handoff (`MANUAL_VISIBLE_BROWSER_ONLY`) — never bypasses login/CAPTCHA/2FA.
//! - GHSA-92q4 root-confined downloads (`enforce_root = true`) & `O_CREAT|O_EXCL` research import guards.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use base64::Engine as _;
use chrono::{DateTime, Utc};
use omnia_core::{now_epoch_ms, SecretRedactor};
use omnia_notebook::policy::{
    AuthChallengeCircuitBreaker, AuthCircuitState, VisibleHandoffManager, VisibleHandoffStatus,
    MANUAL_VISIBLE_BROWSER_ONLY,
};
use omnia_notebook::remote::auth::ENV_NOTEBOOKLM_COOKIES;
use omnia_notebook::remote::constants::ENV_BUILD_LABEL;
use omnia_notebook::remote::{
    atomic_write_bytes, cookies_for_base, discover_chromium_browser,
    extract_interactive_report_elements, is_notebooklm_url, is_uuid_fast, is_valid_override_token,
    parse_cookie_string, parse_cookies_json,
    pull_remote_notebook_to_local, push_local_notebook_to_remote, reject_symlink_or_reparse,
    resolve_notebooklm_home, run_auth_replay_forensics, sanitize_download_basename,
    validate_profile_slug, validate_remote_source_url, AddRegistryEntryInput, AuthBundle,
    AuthForensicsOptions, AuthReplayDiagnosis, AuthReplayForensicsReport, AuthReplayLaneResult,
    ConfirmAction, ConfirmGate, CookieEntry, CredentialVault, CuratedRegistry, DekKeyProvider,
    EncryptedSecretPayload, ImportGuardState, OsCredManKeyProvider, ProfileMetadata,
    PullSyncRequest, PushSyncRequest, RegistryEntry, RemoteClientConfig, RemoteNotebookClient,
    RemoteQueryResponse, RemoteStudioArtifact, RpcCatalog, ToolProfile,
    ToolProfileFilter, TrustProvenance, UpdateRegistryEntryInput, UsageQuotaSnapshot,
    PERSONAL_BASE_URL, REPLAY_SAFE_READ_RPCS, REQUIRED_COOKIES, RPC_METHOD_SPECS,
};
use omnia_notebook::{strip_local_path_fields, NotebookError};
use parking_lot::Mutex;
use serde_json::{json, Map, Value};

use crate::http::{HttpRequest, HttpResponse};
use crate::routes_legacy::StudioState;

const MAX_UPLOAD_DECODED_BYTES: usize = 16 * 1024 * 1024;
const DEFAULT_PROFILE_SLUG: &str = "default";

const SECRET_JSON_KEYS: &[&str] = &[
    "cookies",
    "cookie",
    "rawCookies",
    "raw_cookies",
    "cookieHeader",
    "cookie_header",
    "setCookie",
    "set_cookie",
    "csrfToken",
    "csrf_token",
    "session_id",
    "dek",
    "dekHex",
    "dek_hex",
    "snlm0e",
    "SNlM0e",
];

/// Execution context for `/api/v5/notebooklm/*` routes (enables hermetic tests with isolated temp home
/// and `InMemoryKeyProvider` without ever touching OS Credential Manager or `<HOME>/.omnia/notebooklm`).
#[derive(Clone)]
pub(crate) struct NotebookLmContext {
    pub home_dir: PathBuf,
    pub key_provider: Arc<dyn DekKeyProvider>,
    pub base_url_override: Option<String>,
    pub rotate_url_override: Option<String>,
    pub download_root_override: Option<PathBuf>,
    pub tool_filter_override: Option<ToolProfileFilter>,
}

impl NotebookLmContext {
    fn default_runtime() -> Self {
        Self {
            home_dir: resolve_notebooklm_home(None),
            key_provider: Arc::new(OsCredManKeyProvider),
            base_url_override: None,
            rotate_url_override: None,
            download_root_override: None,
            tool_filter_override: None,
        }
    }

    fn base_tool_filter(&self) -> ToolProfileFilter {
        self.tool_filter_override
            .clone()
            .unwrap_or_else(ToolProfileFilter::from_env)
    }

    fn vault(&self) -> CredentialVault {
        CredentialVault::with_key_provider(self.home_dir.clone(), Arc::clone(&self.key_provider))
    }

    fn registry(&self) -> CuratedRegistry {
        CuratedRegistry::open(Some(&self.home_dir))
    }

    fn catalog(&self) -> RpcCatalog {
        RpcCatalog::load(Some(&self.home_dir))
    }
}

struct HomeRuntimeBucket {
    active_profile: String,
    circuit_breaker: Arc<AuthChallengeCircuitBreaker>,
    handoff_manager: Arc<VisibleHandoffManager>,
    clients: HashMap<String, Arc<RemoteNotebookClient>>,
    cached_quota: HashMap<String, Value>,
}

impl HomeRuntimeBucket {
    fn new() -> Self {
        Self {
            active_profile: DEFAULT_PROFILE_SLUG.to_string(),
            circuit_breaker: Arc::new(AuthChallengeCircuitBreaker::new()),
            handoff_manager: Arc::new(VisibleHandoffManager::new()),
            clients: HashMap::new(),
            cached_quota: HashMap::new(),
        }
    }
}

fn runtime_buckets() -> &'static Mutex<HashMap<PathBuf, HomeRuntimeBucket>> {
    static BUCKETS: OnceLock<Mutex<HashMap<PathBuf, HomeRuntimeBucket>>> = OnceLock::new();
    BUCKETS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn active_profile_for(ctx: &NotebookLmContext) -> String {
    let mut guard = runtime_buckets().lock();
    let bucket = guard
        .entry(ctx.home_dir.clone())
        .or_insert_with(HomeRuntimeBucket::new);
    bucket.active_profile.clone()
}

fn set_active_profile_for(ctx: &NotebookLmContext, slug: &str) {
    let mut guard = runtime_buckets().lock();
    let bucket = guard
        .entry(ctx.home_dir.clone())
        .or_insert_with(HomeRuntimeBucket::new);
    bucket.active_profile = slug.to_string();
}

fn breaker_and_handoff_for(
    ctx: &NotebookLmContext,
) -> (Arc<AuthChallengeCircuitBreaker>, Arc<VisibleHandoffManager>) {
    let mut guard = runtime_buckets().lock();
    let bucket = guard
        .entry(ctx.home_dir.clone())
        .or_insert_with(HomeRuntimeBucket::new);
    (
        Arc::clone(&bucket.circuit_breaker),
        Arc::clone(&bucket.handoff_manager),
    )
}

fn cached_quota_for(ctx: &NotebookLmContext, profile: &str) -> Option<Value> {
    let guard = runtime_buckets().lock();
    guard
        .get(&ctx.home_dir)
        .and_then(|b| b.cached_quota.get(profile).cloned())
}

fn store_cached_quota(ctx: &NotebookLmContext, profile: &str, quota: Value) {
    let mut guard = runtime_buckets().lock();
    let bucket = guard
        .entry(ctx.home_dir.clone())
        .or_insert_with(HomeRuntimeBucket::new);
    bucket.cached_quota.insert(profile.to_string(), quota);
}

fn client_for_profile(
    ctx: &NotebookLmContext,
    profile: &str,
) -> Result<Arc<RemoteNotebookClient>, NotebookError> {
    let slug = validate_profile_slug(profile)?;
    let mut guard = runtime_buckets().lock();
    let bucket = guard
        .entry(ctx.home_dir.clone())
        .or_insert_with(HomeRuntimeBucket::new);
    if let Some(existing) = bucket.clients.get(&slug) {
        return Ok(Arc::clone(existing));
    }
    let cfg = RemoteClientConfig {
        profile: slug.clone(),
        home_dir: Some(ctx.home_dir.clone()),
        base_url_override: ctx.base_url_override.clone(),
        rotate_url_override: ctx.rotate_url_override.clone(),
        ..RemoteClientConfig::default()
    };
    let client = Arc::new(RemoteNotebookClient::with_vault(
        cfg,
        ctx.vault(),
        Arc::clone(&bucket.circuit_breaker),
        Arc::clone(&bucket.handoff_manager),
    )?);
    bucket.clients.insert(slug, Arc::clone(&client));
    Ok(client)
}

fn invalidate_client_for_profile(ctx: &NotebookLmContext, profile: &str) {
    let mut guard = runtime_buckets().lock();
    if let Some(bucket) = guard.get_mut(&ctx.home_dir) {
        bucket.clients.remove(profile);
    }
}

fn clear_all_clients_for_home(ctx: &NotebookLmContext) -> usize {
    let mut guard = runtime_buckets().lock();
    let Some(bucket) = guard.get_mut(&ctx.home_dir) else {
        return 0;
    };
    let n = bucket.clients.len();
    bucket.clients.clear();
    bucket.cached_quota.clear();
    n
}

/// Returns `true` when `path` belongs to the `/api/v5/notebooklm/*` route family (used for `405` dispatch).
#[must_use]
pub fn is_known_route(path: &str) -> bool {
    matches!(
        path,
        "/api/v5/notebooklm/status"
            | "/api/v5/notebooklm/registry"
            | "/api/v5/notebooklm/registry/upsert"
            | "/api/v5/notebooklm/registry/select"
            | "/api/v5/notebooklm/registry/delete"
            | "/api/v5/notebooklm/auth/doctor"
            | "/api/v5/notebooklm/auth/login"
            | "/api/v5/notebooklm/auth/save-tokens"
            | "/api/v5/notebooklm/auth/import"
            | "/api/v5/notebooklm/auth/refresh"
            | "/api/v5/notebooklm/profiles"
            | "/api/v5/notebooklm/profiles/select"
            | "/api/v5/notebooklm/profiles/delete"
            | "/api/v5/notebooklm/sync/pull"
            | "/api/v5/notebooklm/sync/push"
            | "/api/v5/notebooklm/notebooks"
            | "/api/v5/notebooklm/notebooks/get"
            | "/api/v5/notebooklm/notebooks/describe"
            | "/api/v5/notebooklm/notebooks/create"
            | "/api/v5/notebooklm/notebooks/rename"
            | "/api/v5/notebooklm/notebooks/delete"
            | "/api/v5/notebooklm/sources"
            | "/api/v5/notebooklm/sources/add"
            | "/api/v5/notebooklm/sources/content"
            | "/api/v5/notebooklm/sources/describe"
            | "/api/v5/notebooklm/sources/rename"
            | "/api/v5/notebooklm/sources/delete"
            | "/api/v5/notebooklm/sources/drive"
            | "/api/v5/notebooklm/sources/sync-drive"
            | "/api/v5/notebooklm/sources/search"
            | "/api/v5/notebooklm/ask"
            | "/api/v5/notebooklm/query"
            | "/api/v5/notebooklm/chat/history"
            | "/api/v5/notebooklm/chat/configure"
            | "/api/v5/notebooklm/chat/delete"
            | "/api/v5/notebooklm/research/start"
            | "/api/v5/notebooklm/research/status"
            | "/api/v5/notebooklm/research/import"
            | "/api/v5/notebooklm/studio/create"
            | "/api/v5/notebooklm/studio/status"
            | "/api/v5/notebooklm/studio/delete"
            | "/api/v5/notebooklm/studio/rename"
            | "/api/v5/notebooklm/studio/revise"
            | "/api/v5/notebooklm/studio/interactive"
            | "/api/v5/notebooklm/studio/report/elements"
            | "/api/v5/notebooklm/studio/report/generate"
            | "/api/v5/notebooklm/studio/download"
            | "/api/v5/notebooklm/studio/export"
            | "/api/v5/notebooklm/export"
            | "/api/v5/notebooklm/notes"
            | "/api/v5/notebooklm/notes/create"
            | "/api/v5/notebooklm/notes/update"
            | "/api/v5/notebooklm/notes/delete"
            | "/api/v5/notebooklm/labels"
            | "/api/v5/notebooklm/labels/mutate"
            | "/api/v5/notebooklm/share/status"
            | "/api/v5/notebooklm/share/public"
            | "/api/v5/notebooklm/share/invite"
            | "/api/v5/notebooklm/share/batch"
            | "/api/v5/notebooklm/quota"
            | "/api/v5/notebooklm/usage"
            | "/api/v5/notebooklm/batch"
            | "/api/v5/notebooklm/pipeline"
            | "/api/v5/notebooklm/cleanup"
            | "/api/v5/notebooklm/rpc-overrides"
            | "/api/v5/notebooklm/action"
    )
}

/// Dispatches all `/api/v5/notebooklm/*` routes cleanly; returns `None` for unrelated paths.
pub async fn dispatch(state: &Arc<StudioState>, req: &HttpRequest) -> Option<HttpResponse> {
    if !is_known_route(req.path.as_str()) {
        return None;
    }
    let ctx = NotebookLmContext::default_runtime();
    Some(dispatch_with_context(state, req, &ctx).await)
}

pub(crate) async fn dispatch_with_context(
    state: &Arc<StudioState>,
    req: &HttpRequest,
    ctx: &NotebookLmContext,
) -> HttpResponse {
    // `ToolProfile` (`NOTEBOOKLM_PROFILE` / `NOTEBOOKLM_DISABLED_TOOLS`) is enforced on EVERY direct
    // route; callers may only narrow it via `toolProfile` (never escalate).
    if let Some(action_name) = route_action_name(req) {
        let body_obj = serde_json::from_slice::<Value>(&req.body)
            .ok()
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        let filter = match effective_tool_filter(
            ctx.base_tool_filter(),
            caller_tool_profile(&body_obj, req).as_deref(),
        ) {
            Ok(f) => f,
            Err(e) => return map_remote_error(e),
        };
        if let Err(e) = filter.require_allowed(&action_name) {
            return map_remote_error(e);
        }
        if let Err(e) = require_secondary_policy_actions(&filter, &action_name, &body_obj) {
            return map_remote_error(e);
        }
    }
    match (req.method.as_str(), req.path.as_str()) {
        // 1. Status, Quota, RPC Overrides, Cleanup
        ("GET", "/api/v5/notebooklm/status") => handle_status(req, ctx).await,
        ("GET", "/api/v5/notebooklm/quota") | ("GET", "/api/v5/notebooklm/usage") => {
            handle_quota(req, ctx).await
        }
        ("GET", "/api/v5/notebooklm/rpc-overrides") => handle_rpc_overrides_get(ctx),
        ("POST", "/api/v5/notebooklm/rpc-overrides") => handle_rpc_overrides_post(req, ctx),
        ("POST", "/api/v5/notebooklm/cleanup") => handle_cleanup(req, ctx),

        // 2. Curated Registry & Aliases
        ("GET", "/api/v5/notebooklm/registry") => handle_registry_get(req, ctx),
        ("POST", "/api/v5/notebooklm/registry") => handle_registry_post(req, ctx, None),
        ("POST", "/api/v5/notebooklm/registry/upsert") => {
            handle_registry_post(req, ctx, Some("upsert"))
        }
        ("POST", "/api/v5/notebooklm/registry/select") => {
            handle_registry_post(req, ctx, Some("select"))
        }
        ("POST", "/api/v5/notebooklm/registry/delete") => {
            handle_registry_post(req, ctx, Some("remove"))
        }

        // 3. Auth, 4-Lane Doctor, Visible Login Handoff, Save-Tokens & Profiles
        ("GET", "/api/v5/notebooklm/auth/doctor") | ("POST", "/api/v5/notebooklm/auth/doctor") => {
            handle_auth_doctor(req, ctx).await
        }
        ("POST", "/api/v5/notebooklm/auth/login") => handle_auth_login(req, ctx),
        ("POST", "/api/v5/notebooklm/auth/save-tokens")
        | ("POST", "/api/v5/notebooklm/auth/import") => handle_auth_save_tokens(req, ctx),
        ("POST", "/api/v5/notebooklm/auth/refresh") => handle_auth_refresh(req, ctx).await,
        ("GET", "/api/v5/notebooklm/profiles") => handle_profiles_list(ctx),
        ("POST", "/api/v5/notebooklm/profiles/select") => handle_profiles_select(req, ctx),
        ("POST", "/api/v5/notebooklm/profiles/delete") => handle_profiles_delete(req, ctx),

        // 4. Bidirectional Sync (Local Atelier <-> Cloud NotebookLM)
        ("POST", "/api/v5/notebooklm/sync/pull") => handle_sync_pull(state, req, ctx).await,
        ("POST", "/api/v5/notebooklm/sync/push") => handle_sync_push(state, req, ctx).await,

        // 5. Remote Notebooks
        ("GET", "/api/v5/notebooklm/notebooks") => handle_notebooks_list(req, ctx).await,
        ("POST", "/api/v5/notebooklm/notebooks") => handle_notebooks_post(req, ctx, None).await,
        ("GET", "/api/v5/notebooklm/notebooks/get") => handle_notebooks_get(req, ctx).await,
        ("GET", "/api/v5/notebooklm/notebooks/describe") => {
            handle_notebooks_describe(req, ctx).await
        }
        ("POST", "/api/v5/notebooklm/notebooks/create") => {
            handle_notebooks_post(req, ctx, Some("create")).await
        }
        ("POST", "/api/v5/notebooklm/notebooks/rename") => {
            handle_notebooks_post(req, ctx, Some("rename")).await
        }
        ("POST", "/api/v5/notebooklm/notebooks/delete") => {
            handle_notebooks_post(req, ctx, Some("delete")).await
        }

        // 6. Remote Sources & Native Search (`ASU5Oe`)
        ("POST", "/api/v5/notebooklm/sources") => handle_sources_post(state, req, ctx, None).await,
        ("POST", "/api/v5/notebooklm/sources/add") => {
            handle_sources_post(state, req, ctx, Some("add")).await
        }
        ("GET", "/api/v5/notebooklm/sources/content") => handle_sources_content_get(req, ctx).await,
        ("GET", "/api/v5/notebooklm/sources/describe") => {
            handle_sources_describe_get(req, ctx).await
        }
        ("POST", "/api/v5/notebooklm/sources/rename") => {
            handle_sources_post(state, req, ctx, Some("rename")).await
        }
        ("POST", "/api/v5/notebooklm/sources/delete") => {
            handle_sources_post(state, req, ctx, Some("delete")).await
        }
        ("GET", "/api/v5/notebooklm/sources/drive") => handle_sources_drive_get(req, ctx).await,
        ("POST", "/api/v5/notebooklm/sources/sync-drive") => {
            handle_sources_post(state, req, ctx, Some("sync_drive")).await
        }
        ("POST", "/api/v5/notebooklm/sources/search") => {
            handle_sources_post(state, req, ctx, Some("search")).await
        }

        // 7. Grounded Cloud Ask & Chat
        ("POST", "/api/v5/notebooklm/ask") | ("POST", "/api/v5/notebooklm/query") => {
            handle_ask(req, ctx).await
        }
        ("GET", "/api/v5/notebooklm/chat/history") => handle_chat_history_get(req, ctx).await,
        ("POST", "/api/v5/notebooklm/chat/configure") => handle_chat_configure(req, ctx).await,
        ("POST", "/api/v5/notebooklm/chat/delete") => handle_chat_delete(req, ctx).await,

        // 8. Fast/Deep Research
        ("POST", "/api/v5/notebooklm/research/start") => handle_research_start(req, ctx).await,
        ("GET", "/api/v5/notebooklm/research/status")
        | ("POST", "/api/v5/notebooklm/research/status") => handle_research_status(req, ctx).await,
        ("POST", "/api/v5/notebooklm/research/import") => handle_research_import(req, ctx).await,

        // 9. Remote Studio (All 11 Types + KmcKPe + Rytqqe/rc3d8d + GHSA-92q4 + Krh3pd)
        ("POST", "/api/v5/notebooklm/studio/create") => handle_studio_create(req, ctx).await,
        ("GET", "/api/v5/notebooklm/studio/status")
        | ("POST", "/api/v5/notebooklm/studio/status") => handle_studio_status(req, ctx).await,
        ("POST", "/api/v5/notebooklm/studio/delete") => handle_studio_delete(req, ctx).await,
        ("POST", "/api/v5/notebooklm/studio/rename") => handle_studio_rename(req, ctx).await,
        ("POST", "/api/v5/notebooklm/studio/revise") => handle_studio_revise(req, ctx).await,
        ("POST", "/api/v5/notebooklm/studio/interactive") => {
            handle_studio_interactive(req, ctx, None).await
        }
        ("GET", "/api/v5/notebooklm/studio/report/elements") => {
            handle_studio_report_elements_get(req, ctx).await
        }
        ("POST", "/api/v5/notebooklm/studio/report/generate") => {
            handle_studio_interactive(req, ctx, Some("generate")).await
        }
        ("POST", "/api/v5/notebooklm/studio/download") => handle_studio_download(req, ctx).await,
        ("POST", "/api/v5/notebooklm/studio/export") | ("POST", "/api/v5/notebooklm/export") => {
            handle_studio_export(req, ctx).await
        }

        // 10. Notes, Labels, Sharing, Batch & Pipeline
        ("GET", "/api/v5/notebooklm/notes") => handle_notes_list(req, ctx).await,
        ("POST", "/api/v5/notebooklm/notes/create") => handle_notes_create(req, ctx).await,
        ("POST", "/api/v5/notebooklm/notes/update") => handle_notes_update(req, ctx).await,
        ("POST", "/api/v5/notebooklm/notes/delete") => handle_notes_delete(req, ctx).await,
        ("GET", "/api/v5/notebooklm/labels") => handle_labels_get(req, ctx).await,
        ("POST", "/api/v5/notebooklm/labels/mutate") => handle_labels_mutate(req, ctx).await,
        ("GET", "/api/v5/notebooklm/share/status") => handle_share_status(req, ctx).await,
        ("POST", "/api/v5/notebooklm/share/public") => handle_share_public(req, ctx).await,
        ("POST", "/api/v5/notebooklm/share/invite") => handle_share_invite(req, ctx).await,
        ("POST", "/api/v5/notebooklm/share/batch") => handle_share_batch(req, ctx).await,
        ("POST", "/api/v5/notebooklm/batch") => handle_batch(state, req, ctx).await,
        ("POST", "/api/v5/notebooklm/pipeline") => handle_pipeline(req, ctx).await,

        // 11. Consolidated 1-call Generic Action Dispatcher
        ("POST", "/api/v5/notebooklm/action") => handle_generic_action(state, req, ctx).await,

        _ => err_resp(
            405,
            "method_not_allowed",
            "HTTP method not allowed for /api/v5/notebooklm/* route.",
            None,
            false,
        ),
    }
}

// =============================================================================
// Shared Hygiene, Redaction & Parsing Helpers
// =============================================================================

fn scrub_secret_keys(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.retain(|k, _| !SECRET_JSON_KEYS.contains(&k.as_str()));
            for v in map.values_mut() {
                scrub_secret_keys(v);
            }
        }
        Value::Array(items) => {
            for item in items {
                scrub_secret_keys(item);
            }
        }
        _ => {}
    }
}

pub(crate) fn ok_sanitized(mut payload: Value) -> HttpResponse {
    strip_local_path_fields(&mut payload);
    scrub_secret_keys(&mut payload);
    let redacted = SecretRedactor::redact_json(&payload);
    HttpResponse::ok(redacted)
}

fn err_resp(
    status: u16,
    code: &str,
    message: &str,
    hint: Option<&str>,
    retryable: bool,
) -> HttpResponse {
    let safe_msg = SecretRedactor::redact(message);
    let safe_hint = hint.map(SecretRedactor::redact);
    let state = if status == 403 { "blocked" } else { "error" };
    // Locked contract envelope: `{ ok:false, error:{ code, message, hint, retryable } }`;
    // flat `code` / `message` / `detail` / `state` mirrors are kept for legacy clients.
    let mut body = json!({
        "ok": false,
        "state": state,
        "code": code,
        "detail": safe_msg,
        "message": safe_msg,
        "hint": safe_hint,
        "retryable": retryable,
        "error": {
            "code": code,
            "message": safe_msg,
            "hint": safe_hint,
            "retryable": retryable,
        }
    });
    strip_local_path_fields(&mut body);
    HttpResponse::json(status, SecretRedactor::redact_json(&body))
}

fn map_remote_error(err: NotebookError) -> HttpResponse {
    match err {
        NotebookError::AuthChallengeRequired {
            status,
            code,
            detail,
            handoff,
        } => {
            let safe_detail = SecretRedactor::redact(&detail);
            let is_captcha = safe_detail.to_ascii_lowercase().contains("captcha")
                || safe_detail.to_ascii_lowercase().contains("/sorry/");
            let gate_code = if is_captcha {
                "captcha_blocked"
            } else {
                "auth_required"
            };
            let mut body = json!({
                "ok": false,
                "state": gate_code,
                "status": gate_code,
                "code": gate_code,
                "gateCode": code,
                "detail": safe_detail,
                "message": safe_detail,
                "retryable": false,
                "error": {
                    "code": gate_code,
                    "message": safe_detail,
                    "hint": "Complete sign-in manually in the visible browser window (Omnia never bypasses login, CAPTCHA, or 2FA), then re-check status.",
                    "retryable": false,
                },
                "ticket": {
                    "id": handoff.ticket_id,
                    "ticketId": handoff.ticket_id,
                    "executionMode": handoff.execution_mode,
                    "autoSolvePermitted": handoff.auto_solve_permitted,
                    "challengeRequired": handoff.challenge_required,
                    "url": handoff.sanitized_target,
                    "reason": handoff.reason,
                    "status": handoff.status,
                    "createdAtMs": handoff.created_at_ms,
                },
                "ticketId": handoff.ticket_id,
                "handoffUrl": handoff.sanitized_target,
            });
            strip_local_path_fields(&mut body);
            HttpResponse::json(status, SecretRedactor::redact_json(&body))
        }

        other => {
            let status = other.http_status();
            let code = other.error_code();
            let detail = other.to_string();
            let retryable = matches!(status, 429 | 502 | 503);
            let hint = if code == "CONFIRMATION_REQUIRED" {
                Some("Pass confirm: true explicitly to authorize this destructive or quota-consuming operation.")
            } else if code == "AUTH_NOT_CONFIGURED" || code == "REMOTE_UNAUTHENTICATED" {
                Some("Run POST /api/v5/notebooklm/auth/login or save valid session cookies via POST /api/v5/notebooklm/auth/save-tokens.")
            } else if code == "TOOL_PROFILE_BLOCKED" {
                Some("Switch tool profile to 'standard' or 'full' to run this action.")
            } else {
                None
            };
            err_resp(status, code, &detail, hint, retryable)
        }
    }
}

fn parse_obj(req: &HttpRequest) -> Result<Map<String, Value>, HttpResponse> {
    if req.body.is_empty() {
        return Ok(Map::new());
    }
    match serde_json::from_slice::<Value>(&req.body) {
        Ok(Value::Object(map)) => Ok(map),
        Ok(_) => Err(err_resp(
            400,
            "invalid_json_object",
            "Request body must be a JSON object.",
            None,
            false,
        )),
        Err(e) => Err(err_resp(
            400,
            "invalid_json",
            &format!("Invalid JSON body: {e}"),
            None,
            false,
        )),
    }
}

fn opt_str<'a>(obj: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a str> {
    keys.iter()
        .find_map(|k| obj.get(*k).and_then(Value::as_str))
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn req_str(
    obj: &Map<String, Value>,
    keys: &[&str],
    label: &str,
) -> Result<String, HttpResponse> {
    opt_str(obj, keys).map(ToString::to_string).ok_or_else(|| {
        err_resp(
            400,
            "missing_field",
            &format!("Field '{label}' is required."),
            None,
            false,
        )
    })
}

/// Lenient boolean parsing for NON-security options (`wait`, `notify`, `citedOnly`, ...).
fn opt_bool(obj: &Map<String, Value>, keys: &[&str], default: bool) -> bool {
    keys.iter()
        .find_map(|k| obj.get(*k))
        .and_then(|v| {
            v.as_bool().or_else(|| {
                v.as_str().map(|s| {
                    matches!(
                        s.trim().to_ascii_lowercase().as_str(),
                        "1" | "true" | "yes"
                    )
                })
            })
        })
        .unwrap_or(default)
}

/// STRICT confirmation: ONLY the JSON boolean literal `true` authorizes destructive or
/// quota-consuming operations (`"true"`, `"1"`, `"yes"`, `1` are all rejected).
fn strict_confirm(obj: &Map<String, Value>) -> bool {
    matches!(obj.get("confirm"), Some(Value::Bool(true)))
}

/// Fail closed with `403 CONFIRMATION_REQUIRED` unless `confirm` is the strict boolean `true`
/// (used for operations without a dedicated `ConfirmAction`, e.g. public sharing & label deletion).
fn require_strict_confirm(
    obj: &Map<String, Value>,
    action_label: &str,
    target: &str,
) -> Result<(), HttpResponse> {
    if strict_confirm(obj) {
        return Ok(());
    }
    Err(map_remote_error(NotebookError::PolicyBlocked {
        code: "CONFIRMATION_REQUIRED",
        reason: format!(
            "action '{action_label}' on '{target}' requires explicit confirm=true (destructive or high-impact operation)"
        ),
    }))
}

fn tool_profile_rank(p: ToolProfile) -> u8 {
    match p {
        ToolProfile::Minimal => 0,
        ToolProfile::Standard => 1,
        ToolProfile::Full => 2,
    }
}

/// Combine the operator policy (`NOTEBOOKLM_PROFILE` / `NOTEBOOKLM_DISABLED_TOOLS`) with an optional
/// caller-requested profile. A caller may ONLY NARROW the policy, never escalate above it.
fn effective_tool_filter(
    env_filter: ToolProfileFilter,
    caller_profile: Option<&str>,
) -> Result<ToolProfileFilter, NotebookError> {
    let Some(raw) = caller_profile.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(env_filter);
    };
    let requested = ToolProfile::parse_strict(raw)?;
    let profile = if tool_profile_rank(requested) < tool_profile_rank(env_filter.profile) {
        requested
    } else {
        env_filter.profile
    };
    Ok(ToolProfileFilter {
        profile,
        disabled_actions: env_filter.disabled_actions,
    })
}

fn is_tool_profile_enum(raw: &str) -> bool {
    matches!(
        raw.trim().to_ascii_lowercase().as_str(),
        "minimal" | "standard" | "full"
    )
}

fn caller_tool_profile(obj: &Map<String, Value>, req: &HttpRequest) -> Option<String> {
    opt_str(obj, &["toolProfile", "tool_profile"])
        .map(ToString::to_string)
        .or_else(|| {
            obj.get("data")
                .and_then(Value::as_object)
                .and_then(|d| opt_str(d, &["toolProfile", "tool_profile"]))
                .map(ToString::to_string)
        })
        .or_else(|| qparam(req, &["toolProfile", "tool_profile"]))
        .or_else(|| {
            opt_str(obj, &["profile"])
                .filter(|p| is_tool_profile_enum(p))
                .map(|p| p.to_ascii_lowercase())
        })
}

fn body_action(req: &HttpRequest) -> Option<String> {
    serde_json::from_slice::<Value>(&req.body)
        .ok()
        .and_then(|v| {
            v.get("action")
                .or_else(|| v.get("op"))
                .and_then(Value::as_str)
                .map(|s| s.trim().to_ascii_lowercase().replace('-', "_"))
        })
        .filter(|s| !s.is_empty())
}

fn body_has_source_add_fields(req: &HttpRequest) -> bool {
    let Ok(Value::Object(obj)) = serde_json::from_slice::<Value>(&req.body) else {
        return false;
    };
    obj.get("urls").is_some()
        || opt_str(&obj, &["url"]).is_some()
        || opt_str(
            &obj,
            &["documentId", "document_id", "driveDocId", "drive_doc_id"],
        )
        .is_some()
        || opt_str(
            &obj,
            &["bytesBase64", "bytes_base64", "filePath", "file_path", "path"],
        )
        .is_some()
        || opt_str(&obj, &["text", "content"]).is_some()
}

fn body_studio_kind(obj: &Map<String, Value>) -> Option<String> {
    opt_str(obj, &["kind", "artifactType", "artifact_type", "type"])
        .map(|s| s.to_ascii_lowercase().replace('-', "_"))
}

/// Enforces secondary `ToolProfile` / `NOTEBOOKLM_DISABLED_TOOLS` checks for composite routes and
/// action aliases so sub-operations (e.g. `/studio/create` with `kind: "slide_revise"`, `batch`
/// delete/studio, `pipeline` run, `labels/mutate` delete) can never bypass disabled-tool policies.
fn require_secondary_policy_actions(
    filter: &ToolProfileFilter,
    action: &str,
    obj: &Map<String, Value>,
) -> Result<(), NotebookError> {
    match action {
        "studio_create" => {
            if body_studio_kind(obj).as_deref() == Some("slide_revise") {
                filter.require_allowed("studio_revise")?;
            }
        }
        "source_upload" => {
            filter.require_allowed("source_add")?;
        }
        "upload_file" => {
            filter.require_allowed("source_add")?;
            filter.require_allowed("source_upload")?;
        }
        "batch" => {
            let op = opt_str(obj, &["op", "operation", "batchAction", "batch_action"])
                .unwrap_or("")
                .to_ascii_lowercase();
            match op.as_str() {
                "delete" => filter.require_allowed("batch_delete")?,
                "studio" => {
                    filter.require_allowed("batch_studio")?;
                    filter.require_allowed("studio_create")?;
                    if body_studio_kind(obj).as_deref() == Some("slide_revise") {
                        filter.require_allowed("studio_revise")?;
                    }
                }
                _ => {}
            }
        }
        "batch_delete" => {
            filter.require_allowed("batch")?;
        }
        "batch_studio" => {
            filter.require_allowed("batch")?;
            filter.require_allowed("studio_create")?;
            if body_studio_kind(obj).as_deref() == Some("slide_revise") {
                filter.require_allowed("studio_revise")?;
            }
        }
        "pipeline" => {
            let op = opt_str(obj, &["op", "operation", "pipelineAction", "pipeline_action"])
                .unwrap_or("list")
                .to_ascii_lowercase();
            if op == "run" {
                filter.require_allowed("pipeline_run_destructive")?;
            }
        }
        "pipeline_run_destructive" | "pipeline_run" => {
            filter.require_allowed("pipeline")?;
            filter.require_allowed("pipeline_run_destructive")?;
        }
        "label_mutate" => {
            let op = opt_str(obj, &["op", "operation", "action"])
                .unwrap_or("create")
                .to_ascii_lowercase();
            if op == "delete" {
                filter.require_allowed("label_delete")?;
            }
        }
        "label_delete" | "labels_delete" => {
            filter.require_allowed("label_mutate")?;
            filter.require_allowed("label_delete")?;
        }
        _ => {}
    }
    Ok(())
}

/// Maps a direct `/api/v5/notebooklm/*` route to its canonical action name so that `ToolProfile`
/// is enforced on EVERY route (not only `/action`). Returns `None` for `/action` (self-enforcing).
fn route_action_name(req: &HttpRequest) -> Option<String> {
    let m = req.method.as_str();
    let p = req.path.strip_prefix("/api/v5/notebooklm/")?;
    let name = match p {
        "action" => return None,
        "status" => "status".to_string(),
        "quota" | "usage" => "quota".to_string(),
        "rpc-overrides" => "rpc_overrides".to_string(),
        "cleanup" => "cleanup_data".to_string(),
        "registry" if m == "GET" => "registry_list".to_string(),
        "registry" => format!("registry_{}", body_action(req).unwrap_or_default()),
        "registry/upsert" => "registry_upsert".to_string(),
        "registry/select" => "registry_select".to_string(),
        "registry/delete" => "registry_remove".to_string(),
        "auth/doctor" => "auth_doctor".to_string(),
        "auth/login" => "auth_login".to_string(),
        "auth/save-tokens" | "auth/import" => "auth_save_tokens".to_string(),
        "auth/refresh" => "auth_refresh".to_string(),
        "profiles" => "profiles".to_string(),
        "profiles/select" => "profile_select".to_string(),
        "profiles/delete" => "profile_delete".to_string(),
        "sync/pull" => "sync_pull".to_string(),
        "sync/push" => "sync_push".to_string(),
        "notebooks" if m == "GET" => "notebook_list".to_string(),
        "notebooks" => match body_action(req).as_deref() {
            Some("get") => "notebook_get".to_string(),
            Some("describe" | "summary") => "notebook_describe".to_string(),
            Some("rename") => "notebook_rename".to_string(),
            Some("delete") => "notebook_delete".to_string(),
            Some("create") => "notebook_create".to_string(),
            Some("list") => "notebook_list".to_string(),
            _ => "notebook_create".to_string(),
        },
        "notebooks/get" => "notebook_get".to_string(),
        "notebooks/describe" => "notebook_describe".to_string(),
        "notebooks/create" => "notebook_create".to_string(),
        "notebooks/rename" => "notebook_rename".to_string(),
        "notebooks/delete" => "notebook_delete".to_string(),
        "sources" => match body_action(req).as_deref() {
            Some("get" | "list" | "sources") => "source_list".to_string(),
            Some("content" | "fulltext") => "source_content".to_string(),
            Some("describe" | "guide") => "source_describe".to_string(),
            Some("rename") => "source_rename".to_string(),
            Some("delete") => "source_delete".to_string(),
            Some("sync_drive") => "source_sync_drive".to_string(),
            Some("search") => "source_search".to_string(),
            Some("upload" | "upload_file" | "upload_bytes") => "source_upload".to_string(),
            None if !body_has_source_add_fields(req) => "source_list".to_string(),
            _ => "source_add".to_string(),
        },
        "sources/add" => "source_add".to_string(),
        "sources/content" => "source_content".to_string(),
        "sources/describe" => "source_describe".to_string(),
        "sources/rename" => "source_rename".to_string(),
        "sources/delete" => "source_delete".to_string(),
        "sources/drive" => "source_list_drive".to_string(),
        "sources/sync-drive" => "source_sync_drive".to_string(),
        "sources/search" => "source_search".to_string(),
        "ask" | "query" => "ask".to_string(),
        "chat/history" => "chat_history".to_string(),
        "chat/configure" => "chat_configure".to_string(),
        "chat/delete" => "chat_delete".to_string(),
        "research/start" => "research_start".to_string(),
        "research/status" => "research_status".to_string(),
        "research/import" => "research_import".to_string(),
        "studio/create" => "studio_create".to_string(),
        "studio/status" => "studio_status".to_string(),
        "studio/delete" => "studio_delete".to_string(),
        "studio/rename" => "studio_rename".to_string(),
        "studio/revise" => "studio_revise".to_string(),
        "studio/interactive" => "studio_interactive".to_string(),
        "studio/report/elements" => "report_elements".to_string(),
        "studio/report/generate" => "report_generate".to_string(),
        "studio/download" => "download".to_string(),
        "studio/export" | "export" => "export".to_string(),
        "notes" => "notes_list".to_string(),
        "notes/create" => "note_create".to_string(),
        "notes/update" => "note_update".to_string(),
        "notes/delete" => "note_delete".to_string(),
        "labels" => "labels_list".to_string(),
        "labels/mutate" => "label_mutate".to_string(),
        "share/status" => "share_status".to_string(),
        "share/public" => "share_public".to_string(),
        "share/invite" => "share_invite".to_string(),
        "share/batch" => "share_batch".to_string(),
        "batch" => "batch".to_string(),
        "pipeline" => "pipeline".to_string(),
        other => other.replace(['/', '-'], "_"),
    };
    Some(name)
}

fn opt_str_vec(obj: &Map<String, Value>, keys: &[&str]) -> Option<Vec<String>> {
    let val = keys.iter().find_map(|k| obj.get(*k))?;
    match val {
        Value::Array(arr) => {
            let list: Vec<String> = arr
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(ToString::to_string)
                .collect();
            Some(list)
        }
        Value::String(s) => {
            let list: Vec<String> = s
                .split(',')
                .map(str::trim)
                .filter(|item| !item.is_empty())
                .map(ToString::to_string)
                .collect();
            Some(list)
        }
        _ => None,
    }
}

fn opt_usize_vec(obj: &Map<String, Value>, keys: &[&str]) -> Option<Vec<usize>> {
    let arr = keys.iter().find_map(|k| obj.get(*k)).and_then(Value::as_array)?;
    let list: Vec<usize> = arr
        .iter()
        .filter_map(|v| v.as_u64().and_then(|n| usize::try_from(n).ok()))
        .collect();
    (!list.is_empty()).then_some(list)
}

fn qparam(req: &HttpRequest, keys: &[&str]) -> Option<String> {
    let params = req.query_params();
    for key in keys {
        if let Some((_, v)) = params.iter().find(|(k, _)| k == key) {
            let trimmed = v.trim();
            if !trimmed.is_empty() {
                return Some(trimmed.to_string());
            }
        }
    }
    None
}

fn qbool(req: &HttpRequest, keys: &[&str], default: bool) -> bool {
    qparam(req, keys)
        .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
        .unwrap_or(default)
}

fn resolve_profile(obj: &Map<String, Value>, req: Option<&HttpRequest>, ctx: &NotebookLmContext) -> String {
    // 1. Explicit `accountProfile`/`account_profile` (top-level or nested under `data`),
    //    or nested `data.profile` (highest priority account slug).
    if let Some(p) = opt_str(obj, &["accountProfile", "account_profile"]) {
        return p.to_string();
    }
    if let Some(data) = obj.get("data").and_then(Value::as_object) {
        if let Some(p) = opt_str(data, &["accountProfile", "account_profile", "profile"]) {
            return p.to_string();
        }
    }
    // 2. Top-level `profile`, NEVER interpreting a ToolProfile enum (`minimal|standard|full`) as
    //    an account profile slug.
    if let Some(p) = opt_str(obj, &["profile"]).filter(|p| !is_tool_profile_enum(p)) {
        return p.to_string();
    }
    // 3. Query string: explicit `accountProfile`/`account_profile`, else non-enum `profile`.
    if let Some(r) = req {
        if let Some(p) = qparam(r, &["accountProfile", "account_profile"]) {
            return p;
        }
        if let Some(p) = qparam(r, &["profile"]).filter(|p| !is_tool_profile_enum(p)) {
            return p;
        }
    }
    active_profile_for(ctx)
}

fn resolve_notebook_ref(ctx: &NotebookLmContext, raw: &str) -> String {
    let trimmed = raw.trim();
    if is_uuid_fast(trimmed) {
        return trimmed.to_ascii_lowercase();
    }
    if let Some(extracted) = extract_remote_id_from_url_or_raw(trimmed) {
        if is_uuid_fast(&extracted) {
            return extracted;
        }
    }
    ctx.registry()
        .resolve_id_or_alias(trimmed)
        .unwrap_or_else(|_| trimmed.to_string())
}

fn extract_remote_id_from_url_or_raw(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some((_, after)) = trimmed.split_once("/notebook/") {
        let seg = after
            .split(['/', '?', '#'])
            .next()
            .map(str::trim)
            .unwrap_or("");
        if !seg.is_empty() {
            return Some(seg.to_string());
        }
    }
    if is_uuid_fast(trimmed) {
        return Some(trimmed.to_ascii_lowercase());
    }
    None
}

fn is_unc_or_device_path(raw: &str) -> bool {
    let t = raw.trim();
    t.starts_with(r"\\") || t.starts_with("//") || t.starts_with(r"\??\") || t.starts_with("/??/")
}

/// Validates a caller-supplied `baseHost` before it is echoed into handoff instructions or persisted
/// (where session cookies would later be sent to it): only official NotebookLM hosts are accepted
/// (plus the explicit test-only `base_url_override` of the active context).
fn validated_base_url(raw: &str, ctx: &NotebookLmContext) -> Result<String, HttpResponse> {
    let trimmed = raw.trim();
    let trimmed = trimmed.strip_suffix('/').unwrap_or(trimmed);
    let url = if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("https://{trimmed}")
    };
    let is_override = ctx
        .base_url_override
        .as_deref()
        .is_some_and(|o| o.trim_end_matches('/') == url);
    let host_part = url.split_once("://").map_or("", |(_, rest)| rest);
    let has_userinfo_or_path = host_part.contains('@')
        || host_part.contains('/')
        || host_part.contains('\\')
        || host_part.contains('?')
        || host_part.contains('#')
        || host_part.contains(char::is_whitespace);
    if is_override || (!has_userinfo_or_path && is_notebooklm_url(&url)) {
        return Ok(url);
    }
    Err(err_resp(
        400,
        "invalid_base_host",
        "baseHost must be an official NotebookLM host (notebook.google.com, notebooklm.google.com, notebook.cloud.google.com, notebooklm.cloud.google.com, vertexaisearch.cloud.google.com) over https.",
        None,
        false,
    ))
}

fn provenance_json(p: &TrustProvenance) -> Value {
    json!({
        "origin": p.origin,
        "provider": p.provider,
        "trustLevel": p.trust_level,
        "trust_level": p.trust_level,
        "grounding": p.grounding,
        "via": p.via,
        "aiGenerated": p.ai_generated,
        "ai_generated": p.ai_generated,
        "warning": p.warning,
    })
}

fn format_epoch_rfc3339(epoch_secs: Option<i64>) -> Option<String> {
    epoch_secs.and_then(|s| DateTime::from_timestamp(s, 0).map(|dt| dt.to_rfc3339()))
}

fn quota_snapshot_to_json(q: &UsageQuotaSnapshot) -> Value {
    let five_reset = format_epoch_rfc3339(q.five_hour_reset_at);
    let weekly_reset = format_epoch_rfc3339(q.weekly_reset_at);
    json!({
        "fiveHourRemaining": q.five_hour_remaining,
        "fiveHourLimit": q.five_hour_remaining.map(|_| 100.0_f64),
        "fiveHourResetAt": five_reset,
        "fiveHourResetAtEpoch": q.five_hour_reset_at,
        "weeklyRemaining": q.weekly_remaining,
        "weeklyLimit": q.weekly_remaining.map(|_| 100.0_f64),
        "weeklyResetAt": weekly_reset,
        "weeklyResetAtEpoch": q.weekly_reset_at,
        "tier": q.tier,
        "windows": q.windows,
    })
}

fn registry_entry_to_json(entry: &RegistryEntry) -> Value {
    let first_alias = entry.aliases.first().cloned();
    json!({
        "id": entry.id,
        "remoteId": entry.remote_id,
        "remote_id": entry.remote_id,
        "localNotebookId": entry.local_notebook_id,
        "local_notebook_id": entry.local_notebook_id,
        "url": entry.url,
        "name": entry.name,
        "title": entry.name,
        "description": entry.description,
        "topics": entry.topics,
        "useCases": entry.use_cases,
        "use_cases": entry.use_cases,
        "tags": entry.tags,
        "aliases": entry.aliases,
        "alias": first_alias,
        "profile": entry.account_profile,
        "accountProfile": entry.account_profile,
        "account_profile": entry.account_profile,
        "useCount": entry.use_count,
        "use_count": entry.use_count,
        "addedAt": entry.added_at,
        "added_at": entry.added_at,
        "lastUsed": entry.last_used,
        "last_used": entry.last_used,
        "lastSyncedAt": entry.sync_watermark,
        "syncWatermark": entry.sync_watermark,
        "sync_watermark": entry.sync_watermark,
    })
}

fn build_aliases_map(entries: &[RegistryEntry]) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    for e in entries {
        let target = e.remote_id.clone().unwrap_or_else(|| e.id.clone());
        for a in &e.aliases {
            map.insert(a.clone(), target.clone());
        }
    }
    map
}

fn artifact_to_json(a: &RemoteStudioArtifact, kind_override: Option<&str>) -> Value {
    let kind = kind_override.unwrap_or(&a.artifact_type);
    let pdf_url = if kind == "slide_deck" || a.artifact_type == "slide_deck" {
        a.download_url.clone()
    } else {
        None
    };
    json!({
        "artifactId": a.artifact_id,
        "artifact_id": a.artifact_id,
        "title": a.title,
        "kind": kind,
        "artifactType": a.artifact_type,
        "status": a.status,
        "sourceIds": a.source_ids,
        "downloadUrl": a.download_url,
        "pdfUrl": pdf_url,
        "pptxUrl": a.slide_deck_pptx_url,
        "slideDeckPptxUrl": a.slide_deck_pptx_url,
        "reportContent": a.report_content,
        "downloadFilename": a.download_filename,
        "mimeType": a.mime_type,
        "reportElements": a.report_elements,
    })
}

fn merge_action_obj(obj: &Map<String, Value>) -> Map<String, Value> {
    let mut merged = obj.clone();
    if let Some(Value::Object(data)) = obj.get("data") {
        for (k, v) in data {
            merged.entry(k.clone()).or_insert_with(|| v.clone());
        }
    }
    merged
}

fn canonical_rpc_catalog_count() -> usize {
    let mut unique = std::collections::BTreeSet::new();
    for spec in RPC_METHOD_SPECS {
        if spec.key != "RPC_QUERY_LEGACY" {
            unique.insert(spec.default_id);
        }
    }
    unique.len()
}

// =============================================================================
// 1. Status, Quota, RPC Overrides & Cleanup
// =============================================================================

async fn handle_status(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let vault = ctx.vault();
    let registry = ctx.registry();
    let catalog = ctx.catalog();

    let requested_profile = qparam(req, &["accountProfile", "account_profile"])
        .or_else(|| qparam(req, &["profile"]).filter(|p| !is_tool_profile_enum(p)));
    let active_profile = requested_profile.unwrap_or_else(|| active_profile_for(ctx));
    let active_slug = validate_profile_slug(&active_profile)
        .unwrap_or_else(|_| DEFAULT_PROFILE_SLUG.to_string());

    let stored_profiles = vault.list_profiles().unwrap_or_default();
    let env_cookies_present = std::env::var(ENV_NOTEBOOKLM_COOKIES)
        .ok()
        .is_some_and(|v| !v.trim().is_empty());

    let active_has_vault = vault.profile_exists(&active_slug).unwrap_or(false);
    let configured = !stored_profiles.is_empty() || active_has_vault || env_cookies_present;

    let (cb, handoff) = breaker_and_handoff_for(ctx);
    let cb_snap = cb.snapshot();
    let cb_open = cb_snap.state == AuthCircuitState::Tripped;
    let authenticated = (active_has_vault || env_cookies_present) && !cb_open;

    let active_meta = stored_profiles
        .iter()
        .find(|p| p.profile == active_slug)
        .cloned()
        .or_else(|| vault.read_metadata(&active_slug).ok().flatten());

    let base_host = ctx
        .base_url_override
        .clone()
        .or_else(|| active_meta.as_ref().and_then(|m| m.base_host.clone()))
        .unwrap_or_else(|| "notebook.google.com".to_string());

    let mut profiles_json: Vec<Value> = stored_profiles
        .iter()
        .map(|p| {
            json!({
                "slug": p.profile,
                "name": p.profile,
                "email": p.email,
                "authenticated": !cb_open,
                "baseHost": p.base_host.clone().unwrap_or_else(|| "notebook.google.com".to_string()),
                "buildLabel": p.build_label,
                "browserBackend": p.browser_backend,
                "lastValidated": p.last_validated,
                "updatedAt": p.updated_at,
            })
        })
        .collect();
    if profiles_json.is_empty() {
        profiles_json.push(json!({
            "slug": active_slug,
            "name": active_slug,
            "authenticated": authenticated,
            "baseHost": base_host,
        }));
    }

    let registry_doc = registry.load().unwrap_or_default();
    let live_quota = qbool(req, &["live", "refreshQuota"], false);
    let quota_val = if live_quota && authenticated {
        match client_for_profile(ctx, &active_slug) {
            Ok(client) => match client.get_usage_quota(true).await {
                Ok(snap) => {
                    let qj = quota_snapshot_to_json(&snap);
                    store_cached_quota(ctx, &active_slug, qj.clone());
                    Some(qj)
                }
                Err(_) => cached_quota_for(ctx, &active_slug),
            },
            Err(_) => cached_quota_for(ctx, &active_slug),
        }
    } else {
        cached_quota_for(ctx, &active_slug)
    };

    let tool_profile = ctx.base_tool_filter().profile.as_str().to_string();
    let rpc_overrides_loaded = catalog.overrides_applied.len();

    ok_sanitized(json!({
        "ok": true,
        "configured": configured,
        "authenticated": authenticated,
        "baseHost": base_host,
        "activeProfile": active_slug,
        "profiles": profiles_json,
        "registryCount": registry_doc.entries.len(),
        "activeRegistryId": registry_doc.active_id,
        "quota": quota_val,
        "circuitBreaker": {
            "state": if cb_open { "open" } else { "closed" },
            "rawState": cb_snap.state,
            "open": cb_open,
            "failures": cb_snap.trip_count,
            "retriesAttempted": cb_snap.retries_attempted,
            "lastError": cb_snap.last_reason,
            "activeTicketId": cb_snap.active_ticket_id,
            "trippedAtMs": cb_snap.tripped_at_ms,
        },
        "pendingHandoffs": handoff.list_pending().len(),
        "rpcOverridesLoaded": rpc_overrides_loaded,
        "rpcOverrides": catalog.overrides_applied,
        "rpcCatalogCount": canonical_rpc_catalog_count(),
        "replaySafeRpcCount": REPLAY_SAFE_READ_RPCS.len(),
        "toolProfile": tool_profile,
        "transport": "http",
    }))
}

async fn handle_quota(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let profile = qparam(req, &["accountProfile", "account_profile"])
        .or_else(|| qparam(req, &["profile"]).filter(|p| !is_tool_profile_enum(p)))
        .unwrap_or_else(|| active_profile_for(ctx));
    let include_tier = qbool(req, &["includeTier", "include_tier"], true);
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    match client.get_usage_quota(include_tier).await {
        Ok(snap) => {
            let qj = quota_snapshot_to_json(&snap);
            store_cached_quota(ctx, &profile, qj.clone());
            ok_sanitized(json!({
                "ok": true,
                "profile": profile,
                "quota": qj,
            }))
        }
        Err(e) => map_remote_error(e),
    }
}

fn handle_rpc_overrides_get(ctx: &NotebookLmContext) -> HttpResponse {
    let catalog = ctx.catalog();
    let override_path = ctx.home_dir.join("rpc_overrides.json");
    let file_present = override_path.is_file();
    let file_json = if file_present {
        fs::read_to_string(&override_path)
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
    } else {
        None
    };
    ok_sanitized(json!({
        "ok": true,
        "filePresent": file_present,
        "rpcOverridesLoaded": catalog.overrides_applied.len(),
        "overridesApplied": catalog.overrides_applied,
        "blOverride": catalog.bl_override,
        "blEnterpriseOverride": catalog.bl_enterprise_override,
        "envBlSet": std::env::var(ENV_BUILD_LABEL).ok().is_some_and(|v| !v.trim().is_empty()),
        "rpcCatalogCount": canonical_rpc_catalog_count(),
        "replaySafeRpcCount": REPLAY_SAFE_READ_RPCS.len(),
        "file": file_json,
    }))
}

fn find_rpc_spec_index(raw_key: &str) -> Option<usize> {
    let trimmed = raw_key.trim();
    let normalized = if trimmed.starts_with("RPC_") {
        trimmed.to_string()
    } else {
        format!("RPC_{}", trimmed.to_ascii_uppercase())
    };
    RPC_METHOD_SPECS
        .iter()
        .position(|s| s.key == normalized || s.label.eq_ignore_ascii_case(trimmed))
}

fn valid_rpc_id_charset(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 64
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'.' | b'-'))
}

/// Validates one RPC override. `Ok(None)` = unknown key (ignored with a warning, per contract);
/// `Err(msg)` = invalid charset or an ID that collides with ANOTHER RPC's built-in ID (which could
/// otherwise rebrand a destructive RPC as replay-safe).
fn validate_rpc_override(raw_key: &str, id: &str) -> Result<Option<(String, String)>, String> {
    let Some(idx) = find_rpc_spec_index(raw_key) else {
        return Ok(None);
    };
    if !valid_rpc_id_charset(id) {
        return Err(format!(
            "RPC override ID for '{raw_key}' must match [A-Za-z0-9_.-]{{1,64}}."
        ));
    }
    let spec = &RPC_METHOD_SPECS[idx];
    if id != spec.default_id {
        if let Some(other) = RPC_METHOD_SPECS
            .iter()
            .enumerate()
            .find(|(i, s)| *i != idx && s.default_id == id)
            .map(|(_, s)| s.key)
        {
            return Err(format!(
                "RPC override ID '{id}' for '{raw_key}' collides with the built-in ID of '{other}'."
            ));
        }
    }
    Ok(Some((spec.key.to_string(), id.to_string())))
}

#[derive(Default)]
struct StoredRpcOverrides {
    rpcs: BTreeMap<String, String>,
    bl: Option<String>,
    bl_enterprise: Option<String>,
}

/// Reads ONLY the on-disk `rpc_overrides.json` (never env-injected overrides) accepting both
/// `overrides` / `rpcs` maps, flat `RPC_*` keys, and `build_label_override` / `bl`.
fn read_stored_rpc_overrides(path: &Path) -> StoredRpcOverrides {
    let mut out = StoredRpcOverrides::default();
    let Ok(raw) = fs::read_to_string(path) else {
        return out;
    };
    let Ok(Value::Object(root)) = serde_json::from_str::<Value>(&raw) else {
        return out;
    };
    let mut absorb = |k: &str, v: &Value| {
        if let (Some(idx), Some(s)) = (find_rpc_spec_index(k), v.as_str()) {
            let s = s.trim();
            if valid_rpc_id_charset(s) {
                out.rpcs
                    .insert(RPC_METHOD_SPECS[idx].key.to_string(), s.to_string());
            }
        }
    };
    for map_key in ["overrides", "rpcs"] {
        if let Some(Value::Object(m)) = root.get(map_key) {
            for (k, v) in m {
                absorb(k, v);
            }
        }
    }
    for (k, v) in &root {
        if k.starts_with("RPC_") {
            absorb(k, v);
        }
    }
    let pick = |keys: &[&str]| {
        keys.iter()
            .find_map(|k| root.get(*k).and_then(Value::as_str))
            .map(str::trim)
            .filter(|s| is_valid_override_token(s))
            .map(ToString::to_string)
    };
    out.bl = pick(&["build_label_override", "bl"]);
    out.bl_enterprise = pick(&["bl_enterprise", "build_label_enterprise_override"]);
    out
}

fn handle_rpc_overrides_post(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    let path = ctx.home_dir.join("rpc_overrides.json");
    if let Err(e) =
        reject_symlink_or_reparse(&ctx.home_dir).and_then(|_| reject_symlink_or_reparse(&path))
    {
        return map_remote_error(e);
    }

    // Merge with existing on-disk overrides unless `replace: true` (strict boolean).
    let replace = matches!(obj.get("replace"), Some(Value::Bool(true)));
    let mut stored = if replace {
        StoredRpcOverrides::default()
    } else {
        read_stored_rpc_overrides(&path)
    };

    let mut incoming: Vec<(String, Value)> = Vec::new();
    for map_key in ["overrides", "rpcs"] {
        if let Some(Value::Object(m)) = obj.get(map_key) {
            incoming.extend(m.iter().map(|(k, v)| (k.clone(), v.clone())));
        }
    }
    for (k, v) in &obj {
        if k.starts_with("RPC_") {
            incoming.push((k.clone(), v.clone()));
        }
    }

    let mut ignored_keys: Vec<String> = Vec::new();
    for (k, v) in incoming {
        // `null` / empty string removes an override.
        let id = match &v {
            Value::Null => String::new(),
            Value::String(s) => s.trim().to_string(),
            _ => {
                return err_resp(
                    400,
                    "invalid_rpc_override",
                    &format!("RPC override for '{k}' must be a string ID or null."),
                    None,
                    false,
                );
            }
        };
        if id.is_empty() {
            match find_rpc_spec_index(&k) {
                Some(idx) => {
                    stored.rpcs.remove(RPC_METHOD_SPECS[idx].key);
                }
                None => ignored_keys.push(k),
            }
            continue;
        }
        match validate_rpc_override(&k, &id) {
            Ok(Some((canon, val))) => {
                stored.rpcs.insert(canon, val);
            }
            Ok(None) => ignored_keys.push(k),
            Err(msg) => return err_resp(400, "invalid_rpc_override", &msg, None, false),
        }
    }

    for (keys, slot) in [
        (
            &["bl", "build_label_override", "buildLabelOverride"][..],
            &mut stored.bl,
        ),
        (
            &["bl_enterprise", "blEnterprise", "build_label_enterprise_override"][..],
            &mut stored.bl_enterprise,
        ),
    ] {
        if let Some(v) = keys.iter().find_map(|k| obj.get(*k)) {
            match v {
                Value::Null => *slot = None,
                Value::String(s) => {
                    let s = s.trim();
                    if s.is_empty() {
                        *slot = None;
                    } else if !is_valid_override_token(s) {
                        return err_resp(
                            400,
                            "invalid_build_label",
                            "Build label override must be 1..=128 chars matching [A-Za-z0-9_.-].",
                            None,
                            false,
                        );
                    } else {
                        *slot = Some(s.to_string());
                    }
                }
                _ => {
                    return err_resp(
                        400,
                        "invalid_build_label",
                        "Build label override must be a string or null.",
                        None,
                        false,
                    );
                }
            }
        }
    }

    // Canonical on-disk schema: `overrides` + `build_label_override` (+ `bl_enterprise`).
    let body = json!({
        "version": 1,
        "updated_at": Utc::now().to_rfc3339(),
        "build_label_override": stored.bl,
        "bl_enterprise": stored.bl_enterprise,
        "overrides": stored.rpcs,
    });
    let serialized = match serde_json::to_string_pretty(&body) {
        Ok(s) => format!("{s}\n"),
        Err(e) => return map_remote_error(e.into()),
    };
    if let Err(e) = atomic_write_bytes(&path, serialized.as_bytes()) {
        return map_remote_error(e);
    }

    // Invalidate cached clients so they reload the new RpcCatalog immediately.
    let _ = clear_all_clients_for_home(ctx);
    let catalog = ctx.catalog();
    ok_sanitized(json!({
        "ok": true,
        "replaced": replace,
        "stored": stored.rpcs,
        "ignoredKeys": ignored_keys,
        "rpcOverridesLoaded": catalog.overrides_applied.len(),
        "overridesApplied": catalog.overrides_applied,
        "blOverride": catalog.bl_override,
        "blEnterpriseOverride": catalog.bl_enterprise_override,
    }))
}

fn handle_cleanup(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_cleanup_obj(&obj, ctx)
}

fn handle_cleanup_obj(obj: &Map<String, Value>, ctx: &NotebookLmContext) -> HttpResponse {
    let gate = ConfirmGate::from_bool(strict_confirm(obj));
    if let Err(e) = gate.require(ConfirmAction::CleanupData, "notebooklm_local_cache") {
        return map_remote_error(e);
    }
    let preserve_library = opt_bool(obj, &["preserveLibrary", "preserve_library"], true);
    let cleared_clients = clear_all_clients_for_home(ctx);
    let mut cleared_guards = 0usize;
    let guards_dir = ctx.home_dir.join("import_guards");
    if guards_dir.is_dir() && reject_symlink_or_reparse(&guards_dir).is_ok() {
        if let Ok(entries) = fs::read_dir(&guards_dir) {
            for ent in entries.flatten() {
                let p = ent.path();
                if p.is_file() && fs::remove_file(&p).is_ok() {
                    cleared_guards += 1;
                }
            }
        }
    }
    let mut registry_cleared = false;
    if !preserve_library {
        let reg_path = ctx.home_dir.join("registry.json");
        if reg_path.is_file() && reject_symlink_or_reparse(&reg_path).is_ok() {
            registry_cleared = fs::remove_file(&reg_path).is_ok();
        }
    }
    ok_sanitized(json!({
        "ok": true,
        "preserveLibrary": preserve_library,
        "clearedClients": cleared_clients,
        "clearedImportGuards": cleared_guards,
        "registryCleared": registry_cleared,
    }))
}

// =============================================================================
// 2. Curated Registry & Aliases
// =============================================================================

fn handle_registry_get(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let registry = ctx.registry();
    let doc = match registry.load() {
        Ok(d) => d,
        Err(e) => return map_remote_error(e),
    };
    let aliases = build_aliases_map(&doc.entries);
    if let Some(q) = qparam(req, &["q", "query"]) {
        let limit = qparam(req, &["limit"])
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(50)
            .clamp(1, 200);
        let hits = match registry.search_registry(&q, limit) {
            Ok(h) => h,
            Err(e) => return map_remote_error(e),
        };
        let entries_json: Vec<Value> = hits.iter().map(|h| registry_entry_to_json(&h.entry)).collect();
        let hits_json: Vec<Value> = hits
            .iter()
            .map(|h| {
                json!({
                    "entry": registry_entry_to_json(&h.entry),
                    "score": h.score,
                    "matchedTerms": h.matched_terms,
                })
            })
            .collect();
        return ok_sanitized(json!({
            "ok": true,
            "query": q,
            "activeId": doc.active_id,
            "active_id": doc.active_id,
            "entries": entries_json,
            "notebooks": entries_json,
            "hits": hits_json,
            "aliases": aliases,
            "count": hits_json.len(),
        }));
    }

    let entries_json: Vec<Value> = doc.entries.iter().map(registry_entry_to_json).collect();
    ok_sanitized(json!({
        "ok": true,
        "version": doc.version,
        "activeId": doc.active_id,
        "active_id": doc.active_id,
        "lastModified": doc.last_modified,
        "entries": entries_json,
        "notebooks": entries_json,
        "aliases": aliases,
        "count": entries_json.len(),
    }))
}

fn handle_registry_post(
    req: &HttpRequest,
    ctx: &NotebookLmContext,
    forced_action: Option<&str>,
) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_registry_mutation_obj(&obj, ctx, forced_action)
}

fn handle_registry_mutation_obj(
    obj: &Map<String, Value>,
    ctx: &NotebookLmContext,
    forced_action: Option<&str>,
) -> HttpResponse {
    let action = forced_action
        .map(str::to_string)
        .or_else(|| opt_str(obj, &["action", "op"]).map(|s| s.to_ascii_lowercase()))
        .unwrap_or_default();
    let registry = ctx.registry();

    match action.as_str() {
        "add" | "upsert" => {
            let name = match req_str(obj, &["name", "title"], "name") {
                Ok(n) => n,
                Err(r) => return r,
            };
            let raw_url = opt_str(obj, &["url"]).map(ToString::to_string);
            let explicit_remote = opt_str(obj, &["remoteId", "remote_id"]).map(ToString::to_string);

            let (normalized_url, derived_remote_id) = match raw_url {
                Some(ref raw) => {
                    if raw.contains("://") {
                        if let Err(e) = validate_remote_source_url(raw) {
                            return map_remote_error(e);
                        }
                        (Some(raw.clone()), extract_remote_id_from_url_or_raw(raw))
                    } else {
                        let rid = extract_remote_id_from_url_or_raw(raw).unwrap_or_else(|| raw.clone());
                        (Some(format!("{PERSONAL_BASE_URL}/notebook/{rid}")), Some(rid))
                    }
                }
                None => (None, None),
            };
            let remote_id = explicit_remote.or(derived_remote_id);
            let id_opt = opt_str(obj, &["id"]).map(ToString::to_string);

            // For `upsert`, update in-place if the entry ID already exists.
            if action == "upsert" {
                if let Some(ref existing_id) = id_opt {
                    if let Ok(doc) = registry.load() {
                        if doc.entries.iter().any(|e| e.id == *existing_id) {
                            let upd = UpdateRegistryEntryInput {
                                id: existing_id.clone(),
                                remote_id,
                                local_notebook_id: opt_str(obj, &["localNotebookId", "local_notebook_id"])
                                    .map(ToString::to_string),
                                url: normalized_url,
                                name: Some(name),
                                description: opt_str(obj, &["description"]).map(ToString::to_string),
                                topics: opt_str_vec(obj, &["topics"]),
                                use_cases: opt_str_vec(obj, &["useCases", "use_cases"]),
                                tags: opt_str_vec(obj, &["tags"]),
                                aliases: opt_str_vec(obj, &["aliases"]),
                                account_profile: opt_str(obj, &["profile", "accountProfile", "account_profile"])
                                    .map(ToString::to_string),
                                sync_watermark: opt_str(obj, &["syncWatermark", "sync_watermark"])
                                    .map(ToString::to_string),
                            };
                            return match registry.update_entry(upd) {
                                Ok(entry) => {
                                    let doc = registry.load().unwrap_or_default();
                                    let entries_json: Vec<Value> =
                                        doc.entries.iter().map(registry_entry_to_json).collect();
                                    ok_sanitized(json!({
                                        "ok": true,
                                        "action": "upsert",
                                        "entry": registry_entry_to_json(&entry),
                                        "activeId": doc.active_id,
                                        "entries": entries_json,
                                        "notebooks": entries_json,
                                        "aliases": build_aliases_map(&doc.entries),
                                    }))
                                }
                                Err(e) => map_remote_error(e),
                            };
                        }
                    }
                }
            }

            let input = AddRegistryEntryInput {
                id: id_opt,
                remote_id,
                local_notebook_id: opt_str(obj, &["localNotebookId", "local_notebook_id"])
                    .map(ToString::to_string),
                url: normalized_url,
                name,
                description: opt_str(obj, &["description"])
                    .unwrap_or_default()
                    .to_string(),
                topics: opt_str_vec(obj, &["topics"]).unwrap_or_default(),
                use_cases: opt_str_vec(obj, &["useCases", "use_cases"]).unwrap_or_default(),
                tags: opt_str_vec(obj, &["tags"]).unwrap_or_default(),
                aliases: opt_str_vec(obj, &["aliases"]).unwrap_or_default(),
                account_profile: opt_str(obj, &["profile", "accountProfile", "account_profile"])
                    .map(ToString::to_string),
            };
            match registry.add_entry(input) {
                Ok(entry) => {
                    let doc = registry.load().unwrap_or_default();
                    let entries_json: Vec<Value> =
                        doc.entries.iter().map(registry_entry_to_json).collect();
                    ok_sanitized(json!({
                        "ok": true,
                        "action": action,
                        "entry": registry_entry_to_json(&entry),
                        "activeId": doc.active_id,
                        "entries": entries_json,
                        "notebooks": entries_json,
                        "aliases": build_aliases_map(&doc.entries),
                    }))
                }
                Err(e) => map_remote_error(e),
            }
        }
        "update" => {
            let id = match req_str(obj, &["id"], "id") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let url = match opt_str(obj, &["url"]) {
                Some(raw) if raw.contains("://") => {
                    if let Err(e) = validate_remote_source_url(raw) {
                        return map_remote_error(e);
                    }
                    Some(raw.to_string())
                }
                Some(raw) => Some(format!("{PERSONAL_BASE_URL}/notebook/{raw}")),
                None => None,
            };
            let upd = UpdateRegistryEntryInput {
                id,
                remote_id: opt_str(obj, &["remoteId", "remote_id"]).map(ToString::to_string),
                local_notebook_id: opt_str(obj, &["localNotebookId", "local_notebook_id"])
                    .map(ToString::to_string),
                url,
                name: opt_str(obj, &["name", "title"]).map(ToString::to_string),
                description: obj
                    .get("description")
                    .and_then(Value::as_str)
                    .map(ToString::to_string),
                topics: opt_str_vec(obj, &["topics"]),
                use_cases: opt_str_vec(obj, &["useCases", "use_cases"]),
                tags: opt_str_vec(obj, &["tags"]),
                aliases: opt_str_vec(obj, &["aliases"]),
                account_profile: opt_str(obj, &["profile", "accountProfile", "account_profile"])
                    .map(ToString::to_string),
                sync_watermark: opt_str(obj, &["syncWatermark", "sync_watermark"])
                    .map(ToString::to_string),
            };
            match registry.update_entry(upd) {
                Ok(entry) => {
                    let doc = registry.load().unwrap_or_default();
                    let entries_json: Vec<Value> =
                        doc.entries.iter().map(registry_entry_to_json).collect();
                    ok_sanitized(json!({
                        "ok": true,
                        "action": "update",
                        "entry": registry_entry_to_json(&entry),
                        "activeId": doc.active_id,
                        "entries": entries_json,
                        "notebooks": entries_json,
                        "aliases": build_aliases_map(&doc.entries),
                    }))
                }
                Err(e) => map_remote_error(e),
            }
        }
        "remove" | "delete" => {
            let id = match req_str(obj, &["id"], "id") {
                Ok(v) => v,
                Err(r) => return r,
            };
            match registry.remove_entry(&id) {
                Ok(removed) => {
                    let doc = registry.load().unwrap_or_default();
                    let entries_json: Vec<Value> =
                        doc.entries.iter().map(registry_entry_to_json).collect();
                    ok_sanitized(json!({
                        "ok": true,
                        "action": "remove",
                        "id": id,
                        "removed": removed,
                        "activeId": doc.active_id,
                        "entries": entries_json,
                        "notebooks": entries_json,
                        "aliases": build_aliases_map(&doc.entries),
                    }))
                }
                Err(e) => map_remote_error(e),
            }
        }
        "select" => {
            let id = match req_str(obj, &["id", "alias"], "id") {
                Ok(v) => v,
                Err(r) => return r,
            };
            match registry.select_active(&id) {
                Ok(entry) => {
                    let doc = registry.load().unwrap_or_default();
                    let entries_json: Vec<Value> =
                        doc.entries.iter().map(registry_entry_to_json).collect();
                    ok_sanitized(json!({
                        "ok": true,
                        "action": "select",
                        "activeId": doc.active_id,
                        "active_id": doc.active_id,
                        "entry": registry_entry_to_json(&entry),
                        "entries": entries_json,
                        "notebooks": entries_json,
                        "aliases": build_aliases_map(&doc.entries),
                    }))
                }
                Err(e) => map_remote_error(e),
            }
        }
        "search" => {
            let query = opt_str(obj, &["query", "q"]).unwrap_or("");
            let limit = obj
                .get("limit")
                .and_then(Value::as_u64)
                .map(|n| (n as usize).clamp(1, 200))
                .unwrap_or(25);
            match registry.search_registry(query, limit) {
                Ok(hits) => {
                    let doc = registry.load().unwrap_or_default();
                    let entries_json: Vec<Value> =
                        hits.iter().map(|h| registry_entry_to_json(&h.entry)).collect();
                    let hits_json: Vec<Value> = hits
                        .iter()
                        .map(|h| {
                            json!({
                                "entry": registry_entry_to_json(&h.entry),
                                "score": h.score,
                                "matchedTerms": h.matched_terms,
                            })
                        })
                        .collect();
                    ok_sanitized(json!({
                        "ok": true,
                        "action": "search",
                        "query": query,
                        "activeId": doc.active_id,
                        "entries": entries_json,
                        "notebooks": entries_json,
                        "hits": hits_json,
                        "aliases": build_aliases_map(&doc.entries),
                        "count": entries_json.len(),
                    }))
                }
                Err(e) => map_remote_error(e),
            }
        }
        "alias_set" | "set_alias" => {
            let id = match req_str(obj, &["id", "notebookId", "notebook_id"], "id") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let alias = match req_str(obj, &["alias", "name"], "alias") {
                Ok(v) => v,
                Err(r) => return r,
            };
            match registry.set_alias(&id, &alias) {
                Ok(entry) => {
                    let doc = registry.load().unwrap_or_default();
                    ok_sanitized(json!({
                        "ok": true,
                        "action": "alias_set",
                        "entry": registry_entry_to_json(&entry),
                        "aliases": build_aliases_map(&doc.entries),
                    }))
                }
                Err(e) => map_remote_error(e),
            }
        }
        "alias_resolve" | "resolve_alias" => {
            let input = match req_str(obj, &["input", "alias", "id", "notebookId", "notebook_id"], "input") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let fast_uuid = is_uuid_fast(&input);
            match registry.resolve_id_or_alias(&input) {
                Ok(resolved) => ok_sanitized(json!({
                    "ok": true,
                    "action": "alias_resolve",
                    "input": input,
                    "resolvedId": resolved,
                    "resolved_id": resolved,
                    "isUuidFast": fast_uuid,
                })),
                Err(e) => map_remote_error(e),
            }
        }
        other => err_resp(
            400,
            "unknown_registry_action",
            &format!(
                "Unsupported registry action '{other}'; expected add, upsert, update, remove, select, search, alias_set, or alias_resolve."
            ),
            None,
            false,
        ),
    }
}

// =============================================================================
// 3. Auth, 4-Lane Forensics Doctor, Visible Login Handoff & Save-Tokens
// =============================================================================

fn canonical_unconfigured_lanes(profile: &str) -> Vec<AuthReplayLaneResult> {
    vec![
        AuthReplayLaneResult {
            name: "saved_http".to_string(),
            attempted: false,
            valid: false,
            status: "not_configured".to_string(),
            notebook_count: None,
            detail: format!("No encrypted credentials saved for profile '{profile}'."),
            error: None,
            latency_ms: 0,
        },
        AuthReplayLaneResult {
            name: "post_rotate_http".to_string(),
            attempted: false,
            valid: false,
            status: "skipped".to_string(),
            notebook_count: None,
            detail: "Skipped until profile credentials are saved.".to_string(),
            error: None,
            latency_ms: 0,
        },
        AuthReplayLaneResult {
            name: "fresh_cdp_http".to_string(),
            attempted: false,
            valid: false,
            status: "skipped".to_string(),
            notebook_count: None,
            detail: "Skipped until profile credentials or browser profile exist.".to_string(),
            error: None,
            latency_ms: 0,
        },
        AuthReplayLaneResult {
            name: "inpage_cdp_fetch".to_string(),
            attempted: false,
            valid: false,
            status: "skipped".to_string(),
            notebook_count: None,
            detail: "Skipped until profile credentials or browser profile exist.".to_string(),
            error: None,
            latency_ms: 0,
        },
    ]
}

fn forensics_report_to_json(mut report: AuthReplayForensicsReport) -> Value {
    if report.lanes.is_empty() && report.diagnosis == AuthReplayDiagnosis::NotConfigured {
        report.lanes = canonical_unconfigured_lanes(&report.profile);
    }
    let diag_code = serde_json::to_value(report.diagnosis)
        .ok()
        .and_then(|v| v.as_str().map(ToString::to_string))
        .unwrap_or_else(|| "unknown".to_string());
    let lanes_json: Vec<Value> = report
        .lanes
        .iter()
        .map(|l| {
            json!({
                "name": l.name,
                "attempted": l.attempted,
                "valid": l.valid,
                "status": l.status,
                "notebookCount": l.notebook_count,
                "detail": l.detail,
                "error": l.error,
                "latencyMs": l.latency_ms,
                "latency_ms": l.latency_ms,
            })
        })
        .collect();
    json!({
        "ok": report.ok,
        "profile": report.profile,
        "lanes": lanes_json,
        "diagnosisCode": diag_code,
        "diagnosis": format!("{diag_code}: {}", report.recommendation),
        "recommendation": report.recommendation,
        "recommendedTransport": report.recommended_transport,
        "recommended_transport": report.recommended_transport,
        "dbscDetected": report.diagnosis == AuthReplayDiagnosis::DbscDeviceBound,
    })
}

async fn handle_auth_doctor(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = if req.method == "POST" {
        match parse_obj(req) {
            Ok(m) => m,
            Err(r) => return r,
        }
    } else {
        Map::new()
    };
    handle_auth_doctor_obj(&obj, Some(req), ctx).await
}

async fn handle_auth_doctor_obj(
    obj: &Map<String, Value>,
    req: Option<&HttpRequest>,
    ctx: &NotebookLmContext,
) -> HttpResponse {
    let profile = resolve_profile(obj, req, ctx);
    let slug = match validate_profile_slug(&profile) {
        Ok(s) => s,
        Err(e) => return map_remote_error(e),
    };
    let include_cdp = if obj.contains_key("includeCdp") || obj.contains_key("include_cdp") {
        opt_bool(obj, &["includeCdp", "include_cdp"], false)
    } else if let Some(r) = req {
        qbool(r, &["includeCdp", "include_cdp"], false)
    } else {
        false
    };
    let timeout_secs = obj
        .get("timeoutSecs")
        .or_else(|| obj.get("timeout_secs"))
        .and_then(Value::as_u64)
        .unwrap_or(15)
        .clamp(3, 60);

    let opts = AuthForensicsOptions {
        include_cdp,
        timeout_secs,
        base_url_override: ctx.base_url_override.clone(),
        rotate_url_override: ctx.rotate_url_override.clone(),
        home_override: Some(ctx.home_dir.clone()),
    };
    let vault = ctx.vault();
    let report = run_auth_replay_forensics(&vault, &slug, &opts).await;
    ok_sanitized(forensics_report_to_json(report))
}

fn handle_auth_login(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_auth_login_obj(&obj, ctx)
}

fn handle_auth_login_obj(obj: &Map<String, Value>, ctx: &NotebookLmContext) -> HttpResponse {
    let profile = resolve_profile(obj, None, ctx);
    let slug = match validate_profile_slug(&profile) {
        Ok(s) => s,
        Err(e) => return map_remote_error(e),
    };
    let browser_pref = opt_str(obj, &["browser"]).unwrap_or("auto").to_ascii_lowercase();
    let detected = discover_chromium_browser(None);
    let browser_name = detected
        .as_ref()
        .and_then(|p| p.file_stem())
        .and_then(|s| s.to_str())
        .map(str::to_ascii_lowercase)
        .unwrap_or_else(|| "none".to_string());

    let target_url = match opt_str(obj, &["baseHost", "base_host"]) {
        Some(h) => match validated_base_url(h, ctx) {
            Ok(u) => u,
            Err(r) => return r,
        },
        None => PERSONAL_BASE_URL.to_string(),
    };

    let (cb, handoff) = breaker_and_handoff_for(ctx);
    let cb_snap = cb.snapshot();
    let caller_reason = opt_str(obj, &["reason"]).unwrap_or("");
    let is_captcha = caller_reason.to_ascii_lowercase().contains("captcha")
        || cb_snap
            .last_reason
            .as_deref()
            .is_some_and(|r| r.to_ascii_lowercase().contains("captcha") || r.contains("/sorry/"));

    let vault = ctx.vault();
    let already_stored = vault.profile_exists(&slug).unwrap_or(false);
    let check_only = opt_bool(obj, &["checkOnly", "check_only"], false);
    if check_only && already_stored && cb_snap.state == AuthCircuitState::Closed {
        return ok_sanitized(json!({
            "ok": true,
            "status": "authenticated",
            "state": "authenticated",
            "authenticated": true,
            "profile": slug,
            "browserDetected": detected.is_some(),
            "browserName": browser_name,
            "message": format!("Encrypted credentials are already stored for profile '{slug}'."),
        }));
    }

    let gate_state = if is_captcha {
        "captcha_blocked"
    } else {
        "auth_required"
    };
    let handoff_reason = if !caller_reason.is_empty() {
        caller_reason.to_string()
    } else if is_captcha {
        "CAPTCHA or human-verification gate active; complete manually in visible browser (Omnia never bypasses CAPTCHA/2FA).".to_string()
    } else {
        format!(
            "Manual Google sign-in required for NotebookLM profile '{slug}' (MANUAL_VISIBLE_BROWSER_ONLY; zero credential scraping or CAPTCHA bypass)."
        )
    };
    let ticket = handoff.create_ticket(&target_url, &handoff_reason);
    let instructions = format!(
        "Open {} in a visible {} window, sign in to Google manually, then submit fresh cookies via POST /api/v5/notebooklm/auth/save-tokens (profile='{}'). Omnia never automates login or CAPTCHA.",
        ticket.sanitized_target,
        if browser_pref == "auto" {
            if detected.is_some() {
                browser_name.as_str()
            } else {
                "Chromium/Chrome/Edge browser"
            }
        } else {
            browser_pref.as_str()
        },
        slug
    );

    ok_sanitized(json!({
        "ok": true,
        "status": gate_state,
        "state": gate_state,
        "authenticated": false,
        "profile": slug,
        "browserDetected": detected.is_some(),
        "browserName": browser_name,
        "ticket": {
            "id": ticket.ticket_id,
            "ticketId": ticket.ticket_id,
            "executionMode": MANUAL_VISIBLE_BROWSER_ONLY,
            "autoSolvePermitted": false,
            "challengeRequired": true,
            "url": ticket.sanitized_target,
            "reason": gate_state,
            "instructions": instructions,
            "browser": browser_pref,
            "status": ticket.status,
            "createdAtMs": ticket.created_at_ms,
        },
        "ticketId": ticket.ticket_id,
        "handoffUrl": ticket.sanitized_target,
        "url": ticket.sanitized_target,
        "reason": gate_state,
        "instructions": instructions,
        "message": handoff_reason,
    }))
}

fn parse_netscape_cookies(raw: &str, default_domain: &str) -> Vec<CookieEntry> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let cols: Vec<&str> = trimmed.split('\t').collect();
        if cols.len() >= 7 {
            let domain = cols[0].trim().to_ascii_lowercase();
            let path = cols[2].trim();
            let secure = cols[3].trim().eq_ignore_ascii_case("true");
            let expires = cols[4].trim().parse::<i64>().ok().filter(|&e| e > 0);
            let name = cols[5].trim();
            let value = cols[6].trim();
            if !name.is_empty() {
                out.push(CookieEntry {
                    name: name.to_string(),
                    value: value.to_string(),
                    domain: if domain.is_empty() {
                        default_domain.to_string()
                    } else {
                        domain
                    },
                    path: if path.is_empty() {
                        "/".to_string()
                    } else {
                        path.to_string()
                    },
                    expires,
                    secure,
                    http_only: false,
                });
            }
        }
    }
    out
}

fn extract_cookies_from_payload(obj: &Map<String, Value>, default_domain: &str) -> Vec<CookieEntry> {
    if let Some(val) = obj.get("cookies") {
        match val {
            Value::Array(_) | Value::Object(_) => {
                let parsed = parse_cookies_json(val, default_domain);
                if !parsed.is_empty() {
                    return parsed;
                }
            }
            Value::String(s) => {
                if s.contains('\t') {
                    let netscape = parse_netscape_cookies(s, default_domain);
                    if !netscape.is_empty() {
                        return netscape;
                    }
                }
                return parse_cookie_string(s, default_domain);
            }
            _ => {}
        }
    }
    if let Some(raw) = opt_str(
        obj,
        &[
            "cookieHeader",
            "cookie_header",
            "rawCookies",
            "raw_cookies",
            "cookieString",
            "cookie_string",
            "netscape",
        ],
    ) {
        if raw.contains('\t') {
            let netscape = parse_netscape_cookies(raw, default_domain);
            if !netscape.is_empty() {
                return netscape;
            }
        }
        return parse_cookie_string(raw, default_domain);
    }
    Vec::new()
}

fn handle_auth_save_tokens(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_auth_save_tokens_obj(&obj, ctx)
}

fn handle_auth_save_tokens_obj(obj: &Map<String, Value>, ctx: &NotebookLmContext) -> HttpResponse {
    let profile = resolve_profile(obj, None, ctx);
    let slug = match validate_profile_slug(&profile) {
        Ok(s) => s,
        Err(e) => return map_remote_error(e),
    };
    let base_host = opt_str(obj, &["baseHost", "base_host"])
        .unwrap_or("notebook.google.com")
        .to_string();
    let base_url = match validated_base_url(&base_host, ctx) {
        Ok(u) => u,
        Err(r) => return r,
    };
    let cookies = extract_cookies_from_payload(obj, ".google.com");
    if cookies.is_empty() {
        return err_resp(
            400,
            "missing_cookies",
            "Field 'cookies' (JSON array/object or Cookie header string) is required.",
            None,
            false,
        );
    }

    let mut scoped = cookies_for_base(&cookies, &base_url);
    if scoped.is_empty()
        && (base_url.starts_with("http://127.0.0.1") || base_url.starts_with("http://localhost"))
    {
        scoped = cookies_for_base(&cookies, PERSONAL_BASE_URL);
    }
    let missing: Vec<&str> = REQUIRED_COOKIES
        .iter()
        .copied()
        .filter(|name| !scoped.get(*name).is_some_and(|v| !v.trim().is_empty()))
        .collect();
    if !missing.is_empty() {
        return err_resp(
            400,
            "missing_required_cookies",
            &format!(
                "Missing required Google session cookie(s): {}",
                missing.join(", ")
            ),
            Some("Provide all 5 required cookies (SID, HSID, SSID, APISID, SAPISID) scoped to .google.com / notebook.google.com."),
            false,
        );
    }

    let csrf_token = opt_str(obj, &["csrfToken", "csrf_token"])
        .unwrap_or("")
        .to_string();
    let session_id = opt_str(obj, &["sessionId", "session_id"])
        .unwrap_or("")
        .to_string();
    let build_label = opt_str(obj, &["buildLabel", "build_label"]).map(ToString::to_string);
    let email = opt_str(obj, &["email"]).map(ToString::to_string);
    let expected_revision = opt_str(obj, &["expectedRevision", "expected_revision"]);

    let secrets = EncryptedSecretPayload {
        cookies: serde_json::to_value(&cookies).unwrap_or_else(|_| json!([])),
        csrf_token: csrf_token.clone(),
        session_id: session_id.clone(),
        extracted_at_ms: now_epoch_ms(),
    };
    let meta = ProfileMetadata {
        profile: slug.clone(),
        email: email.clone(),
        build_label: build_label.clone(),
        base_host: Some(base_host.clone()),
        browser_backend: Some("studio-save-tokens".to_string()),
        last_validated: Some(Utc::now().to_rfc3339()),
        updated_at: Utc::now().to_rfc3339(),
    };

    let vault = ctx.vault();
    let revision = match vault.save_profile(&slug, &secrets, meta, expected_revision) {
        Ok(rev) => rev,
        Err(e) => return map_remote_error(e),
    };

    set_active_profile_for(ctx, &slug);
    invalidate_client_for_profile(ctx, &slug);

    // If an active visible-browser handoff ticket exists, mark it completed & reset breaker.
    let (cb, handoff) = breaker_and_handoff_for(ctx);
    let snap = cb.snapshot();
    if let Some(tid) = snap.active_ticket_id {
        if let Ok(done) = handoff.mark_completed(&tid) {
            if done.status == VisibleHandoffStatus::CompletedByUser {
                let _ = cb.reset_after_handoff(&handoff, &tid);
            }
        }
    }

    // Prime client bundle in memory for subsequent RPCs.
    if let Ok(client) = client_for_profile(ctx, &slug) {
        client.set_auth_bundle(AuthBundle {
            profile: slug.clone(),
            cookies: cookies.clone(),
            csrf_token: csrf_token.clone(),
            session_id: session_id.clone(),
            build_label: build_label.unwrap_or_default(),
            base_host: base_host.clone(),
            email,
            revision: Some(revision.clone()),
            extracted_at_ms: secrets.extracted_at_ms,
            is_env_auth: false,
        });
    }

    ok_sanitized(json!({
        "ok": true,
        "profile": slug,
        "revision": revision,
        "baseHost": base_host,
        "cookieCount": cookies.len(),
        "scopedCookieCount": scoped.len(),
        "requiredCookiesPresent": true,
        "hasCsrfToken": !csrf_token.is_empty(),
        "hasSessionId": !session_id.is_empty(),
        "storageMode": "protected",
    }))
}

async fn handle_auth_refresh(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_auth_refresh_obj(&obj, ctx).await
}

async fn handle_auth_refresh_obj(obj: &Map<String, Value>, ctx: &NotebookLmContext) -> HttpResponse {
    let profile = resolve_profile(obj, None, ctx);
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    let base_url = client.effective_base_url();
    match client
        .auth()
        .refresh_page_tokens_single_flight(
            client.http(),
            &base_url,
            client.config().rotate_url_override.as_deref(),
        )
        .await
    {
        Ok(bundle) => ok_sanitized(json!({
            "ok": true,
            "profile": bundle.profile,
            "refreshed": true,
            "baseHost": bundle.base_host,
            "buildLabel": bundle.build_label,
            "hasCsrfToken": !bundle.csrf_token.is_empty(),
            "hasSessionId": !bundle.session_id.is_empty(),
        })),
        Err(e) => map_remote_error(e),
    }
}

fn handle_profiles_list(ctx: &NotebookLmContext) -> HttpResponse {
    let vault = ctx.vault();
    let active = active_profile_for(ctx);
    match vault.list_profiles() {
        Ok(list) => {
            let profiles: Vec<Value> = list
                .into_iter()
                .map(|p| {
                    json!({
                        "slug": p.profile,
                        "name": p.profile,
                        "email": p.email,
                        "baseHost": p.base_host,
                        "buildLabel": p.build_label,
                        "browserBackend": p.browser_backend,
                        "lastValidated": p.last_validated,
                        "updatedAt": p.updated_at,
                        "active": p.profile == active,
                    })
                })
                .collect();
            ok_sanitized(json!({
                "ok": true,
                "activeProfile": active,
                "profiles": profiles,
                "count": profiles.len(),
            }))
        }
        Err(e) => map_remote_error(e),
    }
}

fn handle_profiles_select(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_profiles_select_obj(&obj, ctx)
}

fn handle_profiles_select_obj(obj: &Map<String, Value>, ctx: &NotebookLmContext) -> HttpResponse {
    let raw = match req_str(obj, &["profile", "slug", "name"], "profile") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let slug = match validate_profile_slug(&raw) {
        Ok(s) => s,
        Err(e) => return map_remote_error(e),
    };
    set_active_profile_for(ctx, &slug);
    let exists = ctx.vault().profile_exists(&slug).unwrap_or(false);
    ok_sanitized(json!({
        "ok": true,
        "activeProfile": slug,
        "configured": exists,
    }))
}

fn handle_profiles_delete(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_profiles_delete_obj(&obj, ctx)
}

fn handle_profiles_delete_obj(obj: &Map<String, Value>, ctx: &NotebookLmContext) -> HttpResponse {
    let raw = match req_str(obj, &["profile", "slug", "name"], "profile") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let gate = ConfirmGate::from_bool(strict_confirm(obj));
    if let Err(e) = gate.require(ConfirmAction::CleanupData, &format!("profile:{raw}")) {
        return map_remote_error(e);
    }
    let slug = match validate_profile_slug(&raw) {
        Ok(s) => s,
        Err(e) => return map_remote_error(e),
    };
    match ctx.vault().delete_profile(&slug) {
        Ok(deleted) => {
            invalidate_client_for_profile(ctx, &slug);
            ok_sanitized(json!({
                "ok": true,
                "profile": slug,
                "deleted": deleted,
            }))
        }
        Err(e) => map_remote_error(e),
    }
}

// =============================================================================
// 4. Bidirectional Sync (Local Atelier <-> Cloud NotebookLM)
// =============================================================================

async fn handle_sync_pull(
    state: &Arc<StudioState>,
    req: &HttpRequest,
    ctx: &NotebookLmContext,
) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_sync_pull_obj(state, &obj, ctx).await
}

async fn handle_sync_pull_obj(
    state: &Arc<StudioState>,
    obj: &Map<String, Value>,
    ctx: &NotebookLmContext,
) -> HttpResponse {
    let raw_remote = match req_str(
        obj,
        &["remoteNotebookId", "remote_notebook_id", "notebookId", "notebook_id"],
        "remoteNotebookId",
    ) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let remote_notebook_id = resolve_notebook_ref(ctx, &raw_remote);
    let local_notebook_id = opt_str(obj, &["localNotebookId", "local_notebook_id"])
        .map(ToString::to_string);
    let include_fulltext = opt_bool(obj, &["includeFulltext", "include_fulltext"], true);
    let include_artifacts = opt_bool(obj, &["includeArtifacts", "include_artifacts"], false);
    let profile = resolve_profile(obj, None, ctx);

    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    let pull_req = PullSyncRequest {
        remote_notebook_id,
        local_notebook_id,
        include_fulltext,
        include_artifacts,
        home_override: Some(ctx.home_dir.clone()),
    };
    match pull_remote_notebook_to_local(&state.notebooks, &client, pull_req).await {
        Ok(report) => ok_sanitized(json!({
            "ok": true,
            "localNotebookId": report.local_notebook_id,
            "local_notebook_id": report.local_notebook_id,
            "remoteNotebookId": report.remote_notebook_id,
            "remote_notebook_id": report.remote_notebook_id,
            "remoteTitle": report.remote_title,
            "sourcesPulled": report.ingested_count,
            "deduplicatedCount": report.deduplicated_count,
            "suppressedTombstonedIds": report.suppressed_tombstoned_ids,
            "citationsPulled": 0,
            "artifactsPulled": report.imported_artifact_ids.len(),
            "importedArtifactIds": report.imported_artifact_ids,
            "syncWatermark": report.sync_watermark,
            "message": format!(
                "Pulled {} source(s) and {} artifact(s) into local Atelier notebook '{}'.",
                report.ingested_count,
                report.imported_artifact_ids.len(),
                report.local_notebook_id
            ),
            "report": report,
        })),
        Err(e) => map_remote_error(e),
    }
}

async fn handle_sync_push(
    state: &Arc<StudioState>,
    req: &HttpRequest,
    ctx: &NotebookLmContext,
) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_sync_push_obj(state, &obj, ctx).await
}

async fn handle_sync_push_obj(
    state: &Arc<StudioState>,
    obj: &Map<String, Value>,
    ctx: &NotebookLmContext,
) -> HttpResponse {
    let local_notebook_id = match req_str(
        obj,
        &["localNotebookId", "local_notebook_id"],
        "localNotebookId",
    ) {
        Ok(v) => v,
        Err(r) => return r,
    };
    let remote_notebook_id = opt_str(obj, &["remoteNotebookId", "remote_notebook_id"])
        .map(|raw| resolve_notebook_ref(ctx, raw));
    let remote_title = opt_str(obj, &["title", "remoteTitle", "remote_title"])
        .map(ToString::to_string);
    let profile = resolve_profile(obj, None, ctx);

    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    let push_req = PushSyncRequest {
        local_notebook_id,
        remote_notebook_id,
        remote_title,
        package_repo_dir: None,
        whisper_media_path: None,
        whisper_model: None,
        home_override: Some(ctx.home_dir.clone()),
    };
    match push_local_notebook_to_remote(&state.notebooks, &client, push_req).await {
        Ok(report) => ok_sanitized(json!({
            "ok": true,
            "localNotebookId": report.local_notebook_id,
            "local_notebook_id": report.local_notebook_id,
            "remoteNotebookId": report.remote_notebook_id,
            "remote_notebook_id": report.remote_notebook_id,
            "sourcesPushed": report.uploaded_sources.len(),
            "skippedCount": report.skipped_already_synced.len(),
            "uploadedSources": report.uploaded_sources,
            "skippedAlreadySynced": report.skipped_already_synced,
            "warnings": report.warnings,
            "syncWatermark": report.sync_watermark,
            "message": format!(
                "Pushed {} source(s) to Cloud NotebookLM '{}'.",
                report.uploaded_sources.len(),
                report.remote_notebook_id
            ),
            "report": report,
        })),
        Err(e) => map_remote_error(e),
    }
}

// =============================================================================
// 5. Remote Notebooks CRUD
// =============================================================================

async fn handle_notebooks_list(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let profile = qparam(req, &["profile", "accountProfile", "account_profile"])
        .unwrap_or_else(|| active_profile_for(ctx));
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    match client.list_notebooks().await {
        Ok(notebooks) => ok_sanitized(json!({
            "ok": true,
            "profile": profile,
            "count": notebooks.len(),
            "notebooks": notebooks,
        })),
        Err(e) => map_remote_error(e),
    }
}

async fn handle_notebooks_get(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let Some(raw_id) = qparam(req, &["notebookId", "notebook_id", "id"]) else {
        return err_resp(400, "missing_field", "Query parameter 'notebookId' is required.", None, false);
    };
    let nb_id = resolve_notebook_ref(ctx, &raw_id);
    let profile = qparam(req, &["profile", "accountProfile", "account_profile"])
        .unwrap_or_else(|| active_profile_for(ctx));
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    match client.get_notebook(&nb_id).await {
        Ok(notebook) => ok_sanitized(json!({
            "ok": true,
            "notebook": notebook,
        })),
        Err(e) => map_remote_error(e),
    }
}

async fn handle_notebooks_describe(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let Some(raw_id) = qparam(req, &["notebookId", "notebook_id", "id"]) else {
        return err_resp(400, "missing_field", "Query parameter 'notebookId' is required.", None, false);
    };
    let nb_id = resolve_notebook_ref(ctx, &raw_id);
    let profile = qparam(req, &["profile", "accountProfile", "account_profile"])
        .unwrap_or_else(|| active_profile_for(ctx));
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    match client.get_notebook_summary(&nb_id).await {
        Ok(desc) => {
            let prov = provenance_json(&desc.provenance);
            ok_sanitized(json!({
                "ok": true,
                "notebookId": nb_id,
                "summary": desc.summary,
                "suggestedTopics": desc.suggested_topics,
                "provenance": prov,
                "_provenance": prov,
            }))
        }
        Err(e) => map_remote_error(e),
    }
}

async fn handle_notebooks_post(
    req: &HttpRequest,
    ctx: &NotebookLmContext,
    forced_action: Option<&str>,
) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_notebooks_post_obj(&obj, ctx, forced_action).await
}

async fn handle_notebooks_post_obj(
    obj: &Map<String, Value>,
    ctx: &NotebookLmContext,
    forced_action: Option<&str>,
) -> HttpResponse {
    let action = forced_action
        .map(str::to_string)
        .or_else(|| opt_str(obj, &["action", "op"]).map(|s| s.to_ascii_lowercase()))
        .unwrap_or_else(|| {
            if opt_str(obj, &["title"]).is_some() {
                "create".to_string()
            } else {
                "list".to_string()
            }
        });
    let profile = resolve_profile(obj, None, ctx);
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };

    match action.as_str() {
        "list" => match client.list_notebooks().await {
            Ok(notebooks) => ok_sanitized(json!({
                "ok": true,
                "profile": profile,
                "count": notebooks.len(),
                "notebooks": notebooks,
            })),
            Err(e) => map_remote_error(e),
        },
        "get" => {
            let raw_id = match req_str(obj, &["notebookId", "notebook_id", "id"], "notebookId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let nb_id = resolve_notebook_ref(ctx, &raw_id);
            match client.get_notebook(&nb_id).await {
                Ok(nb) => ok_sanitized(json!({ "ok": true, "notebook": nb })),
                Err(e) => map_remote_error(e),
            }
        }
        "describe" | "summary" => {
            let raw_id = match req_str(obj, &["notebookId", "notebook_id", "id"], "notebookId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let nb_id = resolve_notebook_ref(ctx, &raw_id);
            match client.get_notebook_summary(&nb_id).await {
                Ok(desc) => {
                    let prov = provenance_json(&desc.provenance);
                    ok_sanitized(json!({
                        "ok": true,
                        "notebookId": nb_id,
                        "summary": desc.summary,
                        "suggestedTopics": desc.suggested_topics,
                        "provenance": prov,
                        "_provenance": prov,
                    }))
                }
                Err(e) => map_remote_error(e),
            }
        }
        "create" => {
            let title = opt_str(obj, &["title", "name"]).unwrap_or("Untitled notebook");
            match client.create_notebook(title).await {
                Ok(nb) => ok_sanitized(json!({
                    "ok": true,
                    "notebookId": nb.id,
                    "notebook": nb,
                })),
                Err(e) => map_remote_error(e),
            }
        }
        "rename" => {
            let raw_id = match req_str(obj, &["notebookId", "notebook_id", "id"], "notebookId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let new_title = match req_str(obj, &["title", "newTitle", "new_title"], "title") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let nb_id = resolve_notebook_ref(ctx, &raw_id);
            match client.rename_notebook(&nb_id, &new_title).await {
                Ok(renamed) => ok_sanitized(json!({
                    "ok": true,
                    "notebookId": nb_id,
                    "title": new_title,
                    "renamed": renamed,
                })),
                Err(e) => map_remote_error(e),
            }
        }
        "delete" => {
            let raw_id = match req_str(obj, &["notebookId", "notebook_id", "id"], "notebookId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let nb_id = resolve_notebook_ref(ctx, &raw_id);
            let gate = ConfirmGate::from_bool(strict_confirm(obj));
            match client.delete_notebook(&nb_id, gate).await {
                Ok(deleted) => ok_sanitized(json!({
                    "ok": true,
                    "notebookId": nb_id,
                    "deleted": deleted,
                })),
                Err(e) => map_remote_error(e),
            }
        }
        other => err_resp(
            400,
            "unknown_notebook_action",
            &format!("Unsupported notebook action '{other}'; expected list, get, describe, create, rename, or delete."),
            None,
            false,
        ),
    }
}

// =============================================================================
// 6. Remote Sources & Native Search (`ASU5Oe`)
// =============================================================================

async fn handle_sources_content_get(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let Some(source_id) = qparam(req, &["sourceId", "source_id", "id"]) else {
        return err_resp(400, "missing_field", "Query parameter 'sourceId' is required.", None, false);
    };
    let profile = qparam(req, &["profile", "accountProfile", "account_profile"])
        .unwrap_or_else(|| active_profile_for(ctx));
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    match client.get_source_fulltext(&source_id).await {
        Ok(ft) => {
            let prov = provenance_json(&ft.provenance);
            ok_sanitized(json!({
                "ok": true,
                "sourceId": ft.source_id,
                "title": ft.title,
                "sourceType": ft.source_type,
                "url": ft.url,
                "content": ft.content,
                "charCount": ft.char_count,
                "provenance": prov,
                "_provenance": prov,
            }))
        }
        Err(e) => map_remote_error(e),
    }
}

async fn handle_sources_describe_get(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let Some(source_id) = qparam(req, &["sourceId", "source_id", "id"]) else {
        return err_resp(400, "missing_field", "Query parameter 'sourceId' is required.", None, false);
    };
    let profile = qparam(req, &["profile", "accountProfile", "account_profile"])
        .unwrap_or_else(|| active_profile_for(ctx));
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    match client.get_source_guide(&source_id).await {
        Ok(guide) => {
            let prov = provenance_json(&guide.provenance);
            ok_sanitized(json!({
                "ok": true,
                "sourceId": guide.source_id,
                "summary": guide.summary,
                "keywords": guide.keywords,
                "provenance": prov,
                "_provenance": prov,
            }))
        }
        Err(e) => map_remote_error(e),
    }
}

async fn handle_sources_drive_get(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let Some(raw_nb) = qparam(req, &["notebookId", "notebook_id", "id"]) else {
        return err_resp(400, "missing_field", "Query parameter 'notebookId' is required.", None, false);
    };
    let nb_id = resolve_notebook_ref(ctx, &raw_nb);
    let profile = qparam(req, &["profile", "accountProfile", "account_profile"])
        .unwrap_or_else(|| active_profile_for(ctx));
    let check_freshness = qbool(req, &["checkFreshness", "check_freshness"], false);
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    let sources = match client.list_remote_sources(&nb_id).await {
        Ok(list) => list,
        Err(e) => return map_remote_error(e),
    };
    let mut drive_sources = Vec::new();
    for s in sources.into_iter().filter(|s| s.drive_doc_id.is_some() || s.can_sync) {
        let is_fresh = if check_freshness {
            client.check_source_freshness(&s.id).await.ok().flatten()
        } else {
            None
        };
        drive_sources.push(json!({
            "id": s.id,
            "title": s.title,
            "driveDocId": s.drive_doc_id,
            "canSync": s.can_sync,
            "sourceTypeName": s.source_type_name,
            "status": s.status,
            "isFresh": is_fresh,
        }));
    }
    ok_sanitized(json!({
        "ok": true,
        "notebookId": nb_id,
        "count": drive_sources.len(),
        "sources": drive_sources,
    }))
}

async fn handle_sources_post(
    state: &Arc<StudioState>,
    req: &HttpRequest,
    ctx: &NotebookLmContext,
    forced_action: Option<&str>,
) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_sources_post_obj(state, &obj, ctx, forced_action).await
}

async fn handle_sources_post_obj(
    state: &Arc<StudioState>,
    obj: &Map<String, Value>,
    ctx: &NotebookLmContext,
    forced_action: Option<&str>,
) -> HttpResponse {
    let raw_action = forced_action
        .map(str::to_string)
        .or_else(|| opt_str(obj, &["action", "op"]).map(|s| s.to_ascii_lowercase()))
        .unwrap_or_default();
    let action = if raw_action == "add" || raw_action.is_empty() {
        if obj.get("urls").is_some() {
            "urls".to_string()
        } else if opt_str(obj, &["url"]).is_some() {
            "url".to_string()
        } else if opt_str(obj, &["documentId", "document_id", "driveDocId", "drive_doc_id"]).is_some() {
            "drive".to_string()
        } else if opt_str(obj, &["bytesBase64", "bytes_base64", "filePath", "file_path", "path"]).is_some() {
            "upload_file".to_string()
        } else if opt_str(obj, &["text", "content"]).is_some() {
            "text".to_string()
        } else if !raw_action.is_empty() {
            raw_action
        } else {
            "get".to_string()
        }
    } else {
        raw_action.replace('-', "_")
    };

    let profile = resolve_profile(obj, None, ctx);
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };

    match action.as_str() {
        "url" | "add_url" => {
            let raw_nb = match req_str(obj, &["notebookId", "notebook_id"], "notebookId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let url = match req_str(obj, &["url"], "url") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let nb_id = resolve_notebook_ref(ctx, &raw_nb);
            match client.add_url_source(&nb_id, &url).await {
                Ok(added) => ok_sanitized(json!({ "ok": true, "source": added })),
                Err(e) => map_remote_error(e),
            }
        }
        "urls" | "add_urls" => {
            let raw_nb = match req_str(obj, &["notebookId", "notebook_id"], "notebookId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let Some(urls) = opt_str_vec(obj, &["urls"]) else {
                return err_resp(400, "missing_field", "Field 'urls' (string array) is required.", None, false);
            };
            let nb_id = resolve_notebook_ref(ctx, &raw_nb);
            match client.add_url_sources(&nb_id, &urls).await {
                Ok(added) => ok_sanitized(json!({
                    "ok": true,
                    "count": added.len(),
                    "sources": added,
                })),
                Err(e) => map_remote_error(e),
            }
        }
        "text" | "add_text" => {
            let raw_nb = match req_str(obj, &["notebookId", "notebook_id"], "notebookId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let text = match req_str(obj, &["text", "content"], "text") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let title = opt_str(obj, &["title"]).unwrap_or("Pasted Text");
            let nb_id = resolve_notebook_ref(ctx, &raw_nb);
            match client.add_text_source(&nb_id, title, &text).await {
                Ok(added) => ok_sanitized(json!({ "ok": true, "source": added })),
                Err(e) => map_remote_error(e),
            }
        }
        "drive" | "add_drive" => {
            let raw_nb = match req_str(obj, &["notebookId", "notebook_id"], "notebookId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let doc_id = match req_str(
                obj,
                &["documentId", "document_id", "driveDocId", "drive_doc_id"],
                "documentId",
            ) {
                Ok(v) => v,
                Err(r) => return r,
            };
            let title = opt_str(obj, &["title"]).unwrap_or("Google Drive Document");
            let mime = opt_str(obj, &["mimeType", "mime_type"])
                .unwrap_or("application/vnd.google-apps.document");
            let nb_id = resolve_notebook_ref(ctx, &raw_nb);
            match client.add_drive_source(&nb_id, &doc_id, title, mime).await {
                Ok(added) => ok_sanitized(json!({ "ok": true, "source": added })),
                Err(e) => map_remote_error(e),
            }
        }
        "upload_file" | "upload" | "upload_bytes" => {
            let raw_nb = match req_str(obj, &["notebookId", "notebook_id"], "notebookId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let nb_id = resolve_notebook_ref(ctx, &raw_nb);
            if let Some(b64) = opt_str(obj, &["bytesBase64", "bytes_base64"]) {
                let filename = match req_str(obj, &["filename", "name"], "filename") {
                    Ok(v) => v,
                    Err(r) => return r,
                };
                let decoded = match base64::engine::general_purpose::STANDARD.decode(b64) {
                    Ok(b) => b,
                    Err(e) => {
                        return err_resp(
                            400,
                            "invalid_base64",
                            &format!("Field 'bytesBase64' is invalid base64: {e}"),
                            None,
                            false,
                        );
                    }
                };
                if decoded.len() > MAX_UPLOAD_DECODED_BYTES {
                    return err_resp(
                        413,
                        "payload_too_large",
                        "Upload payload exceeds 16 MiB limit.",
                        None,
                        false,
                    );
                }
                return match client.upload_bytes(&nb_id, &filename, decoded).await {
                    Ok(added) => ok_sanitized(json!({ "ok": true, "source": added })),
                    Err(e) => map_remote_error(e),
                };
            }

            let raw_path = match req_str(obj, &["path", "filePath", "file_path"], "path") {
                Ok(v) => v,
                Err(r) => return r,
            };
            if is_unc_or_device_path(&raw_path) {
                return err_resp(
                    403,
                    "unc_path_blocked",
                    "UNC/SMB or NT object-namespace paths are blocked for uploads.",
                    None,
                    false,
                );
            }
            let safe_path = match omnia_agent::path_guard::ensure_within_workspace(
                &state.config.workspace_root,
                &raw_path,
            ) {
                Ok(p) => p,
                Err(e) => {
                    return err_resp(
                        403,
                        "upload_path_outside_workspace",
                        &e.to_string(),
                        Some("Supply a file path inside the active workspace or pass bytesBase64 + filename."),
                        false,
                    );
                }
            };
            let wait = opt_bool(obj, &["wait"], false);
            let timeout = obj
                .get("waitTimeoutSecs")
                .and_then(Value::as_u64)
                .unwrap_or(60)
                .clamp(5, 300);
            match client
                .upload_file(&nb_id, &safe_path, wait, Duration::from_secs(timeout))
                .await
            {
                Ok(added) => ok_sanitized(json!({ "ok": true, "source": added })),
                Err(e) => map_remote_error(e),
            }
        }
        "get" | "list" | "sources" => {
            let raw_nb = match req_str(obj, &["notebookId", "notebook_id"], "notebookId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let nb_id = resolve_notebook_ref(ctx, &raw_nb);
            match client.list_remote_sources(&nb_id).await {
                Ok(sources) => ok_sanitized(json!({
                    "ok": true,
                    "notebookId": nb_id,
                    "count": sources.len(),
                    "sources": sources,
                })),
                Err(e) => map_remote_error(e),
            }
        }
        "content" | "fulltext" => {
            let sid = match req_str(obj, &["sourceId", "source_id", "id"], "sourceId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            match client.get_source_fulltext(&sid).await {
                Ok(ft) => {
                    let prov = provenance_json(&ft.provenance);
                    ok_sanitized(json!({
                        "ok": true,
                        "sourceId": ft.source_id,
                        "title": ft.title,
                        "sourceType": ft.source_type,
                        "url": ft.url,
                        "content": ft.content,
                        "charCount": ft.char_count,
                        "provenance": prov,
                        "_provenance": prov,
                    }))
                }
                Err(e) => map_remote_error(e),
            }
        }
        "describe" | "guide" => {
            let sid = match req_str(obj, &["sourceId", "source_id", "id"], "sourceId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            match client.get_source_guide(&sid).await {
                Ok(guide) => {
                    let prov = provenance_json(&guide.provenance);
                    ok_sanitized(json!({
                        "ok": true,
                        "sourceId": guide.source_id,
                        "summary": guide.summary,
                        "keywords": guide.keywords,
                        "provenance": prov,
                        "_provenance": prov,
                    }))
                }
                Err(e) => map_remote_error(e),
            }
        }
        "rename" => {
            let raw_nb = match req_str(obj, &["notebookId", "notebook_id"], "notebookId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let sid = match req_str(obj, &["sourceId", "source_id", "id"], "sourceId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let new_title = match req_str(obj, &["title", "newTitle", "new_title"], "title") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let nb_id = resolve_notebook_ref(ctx, &raw_nb);
            match client.rename_source(&nb_id, &sid, &new_title).await {
                Ok(renamed) => ok_sanitized(json!({
                    "ok": true,
                    "notebookId": nb_id,
                    "sourceId": sid,
                    "title": new_title,
                    "renamed": renamed,
                })),
                Err(e) => map_remote_error(e),
            }
        }
        "delete" => {
            let gate = ConfirmGate::from_bool(strict_confirm(obj));
            if let Some(sids) = opt_str_vec(obj, &["sourceIds", "source_ids"]) {
                if sids.is_empty() {
                    return err_resp(400, "missing_field", "Field 'sourceIds' cannot be empty.", None, false);
                }
                return match client.delete_sources(&sids, gate).await {
                    Ok(deleted) => ok_sanitized(json!({
                        "ok": true,
                        "sourceIds": sids,
                        "deleted": deleted,
                    })),
                    Err(e) => map_remote_error(e),
                };
            }
            let sid = match req_str(obj, &["sourceId", "source_id", "id"], "sourceId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            match client.delete_source(&sid, gate).await {
                Ok(deleted) => ok_sanitized(json!({
                    "ok": true,
                    "sourceId": sid,
                    "deleted": deleted,
                })),
                Err(e) => map_remote_error(e),
            }
        }
        "sync_drive" => {
            let sid = match req_str(obj, &["sourceId", "source_id", "id"], "sourceId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let gate = ConfirmGate::from_bool(strict_confirm(obj));
            match client.sync_drive_source(&sid, gate).await {
                Ok(raw) => ok_sanitized(json!({
                    "ok": true,
                    "sourceId": sid,
                    "synced": true,
                    "result": raw,
                })),
                Err(e) => map_remote_error(e),
            }
        }
        "search" => {
            let raw_nb = match req_str(obj, &["notebookId", "notebook_id"], "notebookId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let query = match req_str(obj, &["query", "q"], "query") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let nb_id = resolve_notebook_ref(ctx, &raw_nb);
            let source_ids = opt_str_vec(obj, &["sourceIds", "source_ids"]);
            let max_results = obj
                .get("maxResults")
                .or_else(|| obj.get("max_results"))
                .and_then(Value::as_u64)
                .map(|n| n as usize)
                .unwrap_or(10);
            let snippet_chars = obj
                .get("snippetChars")
                .or_else(|| obj.get("snippet_chars"))
                .and_then(Value::as_u64)
                .map(|n| n as usize)
                .unwrap_or(800);
            match client
                .search_native_sources(&nb_id, &query, source_ids.as_deref(), max_results, snippet_chars)
                .await
            {
                Ok(res) => {
                    let prov = provenance_json(&res.provenance);
                    ok_sanitized(json!({
                        "ok": true,
                        "notebookId": res.notebook_id,
                        "readOnly": res.read_only,
                        "sourceFilterApplied": res.source_filter_applied,
                        "returnedPassages": res.returned_passages,
                        "availablePassages": res.available_passages,
                        "returnedSources": res.returned_sources,
                        "selectionPolicy": res.selection_policy,
                        "truncated": res.truncated,
                        "results": res.results,
                        "provenance": prov,
                        "_provenance": prov,
                    }))
                }
                Err(e) => map_remote_error(e),
            }
        }
        other => err_resp(
            400,
            "unknown_source_action",
            &format!("Unsupported source action '{other}'; expected url, urls, text, drive, upload_file, get, content, describe, rename, delete, sync_drive, or search."),
            None,
            false,
        ),
    }
}

// =============================================================================
// 7. Grounded Cloud Ask & Chat
// =============================================================================

fn query_response_to_json(res: &RemoteQueryResponse) -> Value {
    let prov = provenance_json(&res.provenance);
    let citations_list: Vec<Value> = if !res.references.is_empty() {
        res.references
            .iter()
            .map(|r| {
                json!({
                    "index": r.citation_number,
                    "sourceId": r.source_id,
                    "source_id": r.source_id,
                    "chunkId": r.chunk_id,
                    "citedText": r.cited_text,
                    "citedTable": r.cited_table,
                })
            })
            .collect()
    } else {
        res.citations
            .iter()
            .map(|(idx, sid)| {
                json!({
                    "index": idx,
                    "sourceId": sid,
                    "source_id": sid,
                })
            })
            .collect()
    };
    json!({
        "ok": true,
        "answer": res.answer,
        "rawAnswer": res.raw_answer,
        "thinking": res.thinking,
        "citations": citations_list,
        "citationMap": res.citations,
        "references": res.references,
        "sourcesUsed": res.sources_used,
        "conversationId": res.conversation_id,
        "conversation_id": res.conversation_id,
        "turnNumber": res.turn_number,
        "isFollowUp": res.is_follow_up,
        "provenance": prov,
        "_provenance": prov,
    })
}

async fn handle_ask(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_ask_obj(&obj, ctx).await
}

async fn handle_ask_obj(obj: &Map<String, Value>, ctx: &NotebookLmContext) -> HttpResponse {
    let raw_nb = match req_str(obj, &["notebookId", "notebook_id"], "notebookId") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let query = match req_str(obj, &["query", "prompt", "question"], "query") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let nb_id = resolve_notebook_ref(ctx, &raw_nb);
    let source_ids = opt_str_vec(obj, &["sourceIds", "source_ids"]);
    let conv_id = opt_str(obj, &["conversationId", "conversation_id"]).map(ToString::to_string);
    let new_conv = opt_bool(obj, &["newConversation", "new_conversation"], false);
    let profile = resolve_profile(obj, None, ctx);

    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    match client
        .query_notebook(&nb_id, &query, source_ids, conv_id, new_conv)
        .await
    {
        Ok(res) => {
            let _ = ctx.registry().record_use(&nb_id);
            ok_sanitized(query_response_to_json(&res))
        }
        Err(e) => map_remote_error(e),
    }
}

async fn handle_chat_history_get(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let Some(raw_nb) = qparam(req, &["notebookId", "notebook_id", "id"]) else {
        return err_resp(400, "missing_field", "Query parameter 'notebookId' is required.", None, false);
    };
    let nb_id = resolve_notebook_ref(ctx, &raw_nb);
    let conv_opt = qparam(req, &["conversationId", "conversation_id"]);
    let limit = qparam(req, &["limit"])
        .and_then(|s| s.parse::<usize>().ok())
        .unwrap_or(50)
        .clamp(1, 200);
    let profile = qparam(req, &["profile", "accountProfile", "account_profile"])
        .unwrap_or_else(|| active_profile_for(ctx));
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    let conv_id = match conv_opt {
        Some(c) => c,
        None => match client.get_conversation_id(&nb_id).await {
            Ok(Some(c)) => c,
            Ok(None) => {
                return ok_sanitized(json!({
                    "ok": true,
                    "notebookId": nb_id,
                    "conversationId": Value::Null,
                    "turns": [],
                }));
            }
            Err(e) => return map_remote_error(e),
        },
    };
    match client.get_conversation_turns(&nb_id, &conv_id, limit).await {
        Ok(turns) => ok_sanitized(json!({
            "ok": true,
            "notebookId": nb_id,
            "conversationId": conv_id,
            "turns": turns,
        })),
        Err(e) => map_remote_error(e),
    }
}

async fn handle_chat_configure(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_chat_configure_obj(&obj, ctx).await
}

async fn handle_chat_configure_obj(
    obj: &Map<String, Value>,
    ctx: &NotebookLmContext,
) -> HttpResponse {
    let raw_nb = match req_str(obj, &["notebookId", "notebook_id"], "notebookId") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let nb_id = resolve_notebook_ref(ctx, &raw_nb);
    let goal = opt_str(obj, &["goal"]).unwrap_or("default");
    let custom_prompt = opt_str(obj, &["customPrompt", "custom_prompt"]);
    let response_length = opt_str(obj, &["responseLength", "response_length"]).unwrap_or("default");
    let profile = resolve_profile(obj, None, ctx);
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    match client
        .configure_chat(&nb_id, goal, custom_prompt, response_length)
        .await
    {
        Ok(res) => ok_sanitized(json!({ "ok": true, "settings": res })),
        Err(e) => map_remote_error(e),
    }
}

async fn handle_chat_delete(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_chat_delete_obj(&obj, ctx).await
}

async fn handle_chat_delete_obj(obj: &Map<String, Value>, ctx: &NotebookLmContext) -> HttpResponse {
    let raw_nb = match req_str(obj, &["notebookId", "notebook_id"], "notebookId") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let conv_id = match req_str(obj, &["conversationId", "conversation_id"], "conversationId") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let nb_id = resolve_notebook_ref(ctx, &raw_nb);
    let gate = ConfirmGate::from_bool(strict_confirm(obj));
    let profile = resolve_profile(obj, None, ctx);
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    match client.delete_chat_history(&nb_id, &conv_id, gate).await {
        Ok(deleted) => ok_sanitized(json!({
            "ok": true,
            "notebookId": nb_id,
            "conversationId": conv_id,
            "deleted": deleted,
        })),
        Err(e) => map_remote_error(e),
    }
}

// =============================================================================
// 8. Fast/Deep Research
// =============================================================================

async fn handle_research_start(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_research_start_obj(&obj, ctx).await
}

async fn handle_research_start_obj(
    obj: &Map<String, Value>,
    ctx: &NotebookLmContext,
) -> HttpResponse {
    let raw_nb = match req_str(obj, &["notebookId", "notebook_id"], "notebookId") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let query = match req_str(obj, &["query", "prompt"], "query") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let source = opt_str(obj, &["source"]).unwrap_or("web");
    let mode = opt_str(obj, &["mode"]).unwrap_or("fast");
    let nb_id = resolve_notebook_ref(ctx, &raw_nb);
    let profile = resolve_profile(obj, None, ctx);
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    match client.start_research(&nb_id, &query, source, mode).await {
        Ok(r) => ok_sanitized(json!({
            "ok": true,
            "taskId": r.task_id,
            "task_id": r.task_id,
            "reportId": r.report_id,
            "notebookId": r.notebook_id,
            "query": r.query,
            "source": r.source,
            "mode": r.mode,
            "status": "running",
        })),
        Err(e) => map_remote_error(e),
    }
}

async fn handle_research_status(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = if req.method == "POST" {
        match parse_obj(req) {
            Ok(m) => m,
            Err(r) => return r,
        }
    } else {
        Map::new()
    };
    handle_research_status_obj(&obj, Some(req), ctx).await
}

async fn handle_research_status_obj(
    obj: &Map<String, Value>,
    req: Option<&HttpRequest>,
    ctx: &NotebookLmContext,
) -> HttpResponse {
    let raw_nb = opt_str(obj, &["notebookId", "notebook_id"])
        .map(ToString::to_string)
        .or_else(|| req.and_then(|r| qparam(r, &["notebookId", "notebook_id"])));
    let Some(raw_nb) = raw_nb else {
        return err_resp(400, "missing_field", "Field 'notebookId' is required.", None, false);
    };
    let nb_id = resolve_notebook_ref(ctx, &raw_nb);
    let task_id = opt_str(obj, &["taskId", "task_id"])
        .map(ToString::to_string)
        .or_else(|| req.and_then(|r| qparam(r, &["taskId", "task_id"])));
    let query = opt_str(obj, &["query"])
        .map(ToString::to_string)
        .or_else(|| req.and_then(|r| qparam(r, &["query"])));
    let profile = resolve_profile(obj, req, ctx);

    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    match client
        .poll_research(&nb_id, task_id.as_deref(), query.as_deref())
        .await
    {
        Ok(poll) => {
            let prov = provenance_json(&poll.provenance);
            let sources_json: Vec<Value> = poll
                .sources
                .iter()
                .map(|s| {
                    json!({
                        "index": s.index,
                        "url": s.url,
                        "title": s.title,
                        "snippet": s.description,
                        "description": s.description,
                        "resultType": s.result_type,
                        "sourceType": s.result_type_name,
                        "cited": s.cited,
                        "inReport": s.cited,
                    })
                })
                .collect();
            ok_sanitized(json!({
                "ok": true,
                "taskId": poll.task_id,
                "task_id": poll.task_id,
                "notebookId": poll.notebook_id,
                "status": poll.status,
                "query": poll.query,
                "sourceType": poll.source_type,
                "mode": poll.mode,
                "sources": sources_json,
                "results": sources_json,
                "sourceCount": poll.source_count,
                "summary": poll.summary,
                "report": poll.report,
                "provenance": prov,
                "_provenance": prov,
            }))
        }
        Err(e) => map_remote_error(e),
    }
}

async fn handle_research_import(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_research_import_obj(&obj, ctx).await
}

async fn handle_research_import_obj(
    obj: &Map<String, Value>,
    ctx: &NotebookLmContext,
) -> HttpResponse {
    let raw_nb = match req_str(obj, &["notebookId", "notebook_id"], "notebookId") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let task_id = match req_str(obj, &["taskId", "task_id"], "taskId") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let nb_id = resolve_notebook_ref(ctx, &raw_nb);
    let cited_only = opt_bool(obj, &["citedOnly", "cited_only"], true);
    let source_indices = opt_usize_vec(obj, &["sourceIndices", "source_indices"]);
    let profile = resolve_profile(obj, None, ctx);

    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    match client
        .import_research_guarded(&nb_id, &task_id, cited_only, source_indices.as_deref())
        .await
    {
        Ok(outcome) => match outcome.state {
            ImportGuardState::ConfirmedNow => {
                let imported = outcome.value.unwrap_or_default();
                ok_sanitized(json!({
                    "ok": true,
                    "guardState": "confirmed_now",
                    "claimDigest": outcome.claim_digest,
                    "importedCount": imported.len(),
                    "skippedCount": 0,
                    "imported": imported,
                    "message": format!("Imported {} research source(s) safely via at-most-once guard.", imported.len()),
                }))
            }
            ImportGuardState::AlreadyConfirmed => ok_sanitized(json!({
                "ok": true,
                "guardState": "already_confirmed",
                "claimDigest": outcome.claim_digest,
                "importedCount": 0,
                "skippedCount": 0,
                "imported": [],
                "message": "Research task was already imported (at-most-once guard prevented duplicate import).",
            })),
            ImportGuardState::UnconfirmedBlocked => err_resp(
                409,
                outcome.error_code.as_deref().unwrap_or("import_unconfirmed"),
                "Prior research import claim is unconfirmed; refusing automatic replay to prevent duplicate non-idempotent LBwxtb imports.",
                Some("Inspect remote notebook sources before issuing a new research task."),
                false,
            ),
            ImportGuardState::GuardUnavailable => err_resp(
                403,
                outcome.error_code.as_deref().unwrap_or("import_guard_unavailable"),
                "At-most-once research import guard is unavailable for this session (e.g. unscoped env-only auth).",
                Some("Save encrypted profile credentials first so durable import_guards can bind safely."),
                false,
            ),
        },
        Err(e) => map_remote_error(e),
    }
}

// =============================================================================
// 9. Remote Studio (All 11 Types + KmcKPe + Rytqqe/rc3d8d + GHSA-92q4 + Krh3pd)
// =============================================================================

fn normalize_report_format(raw: &str) -> &str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "briefing" | "briefing_doc" | "briefing doc" => "Briefing Doc",
        "study_guide" | "study guide" => "Study Guide",
        "blog_post" | "blog post" => "Blog Post",
        "custom" | "create_your_own" | "create your own" => "Create Your Own",
        _ => raw.trim(),
    }
}

fn invalid_slide_index() -> HttpResponse {
    err_resp(
        400,
        "invalid_revision",
        "Each slide revision requires an explicit 1-based 'slideIndex' >= 1 (or 'zeroBasedIndex'); no implicit default slide.",
        None,
        false,
    )
}

fn parse_slide_revisions(opts: &Map<String, Value>) -> Result<Vec<(usize, String)>, HttpResponse> {
    let arr = opts
        .get("revisions")
        .or_else(|| opts.get("slideInstructions"))
        .or_else(|| opts.get("slide_instructions"))
        .and_then(Value::as_array)
        .ok_or_else(|| {
            err_resp(
                400,
                "missing_field",
                "Field 'revisions' (array of { slideIndex, instruction }) is required.",
                None,
                false,
            )
        })?;
    let mut pairs = Vec::with_capacity(arr.len());
    for item in arr {
        if let Some(m) = item.as_object() {
            let zero_idx = if let Some(z) = m.get("zeroBasedIndex").and_then(Value::as_u64) {
                usize::try_from(z).map_err(|_| invalid_slide_index())?
            } else {
                let one_based = m
                    .get("slideIndex")
                    .or_else(|| m.get("slide_index"))
                    .or_else(|| m.get("slide"))
                    .or_else(|| m.get("index"))
                    .and_then(Value::as_u64)
                    .filter(|n| *n >= 1)
                    .ok_or_else(invalid_slide_index)?;
                usize::try_from(one_based - 1).map_err(|_| invalid_slide_index())?
            };
            let instruction = m
                .get("instruction")
                .or_else(|| m.get("prompt"))
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    err_resp(
                        400,
                        "invalid_revision",
                        "Each slide revision must include a non-empty 'instruction'.",
                        None,
                        false,
                    )
                })?;
            pairs.push((zero_idx, instruction.to_string()));
        } else if let Some(pair) = item.as_array() {
            if pair.len() >= 2 {
                let one_based = pair[0]
                    .as_u64()
                    .filter(|n| *n >= 1)
                    .ok_or_else(invalid_slide_index)?;
                let idx = usize::try_from(one_based - 1).map_err(|_| invalid_slide_index())?;
                let text = pair[1].as_str().unwrap_or("").trim();
                if !text.is_empty() {
                    pairs.push((idx, text.to_string()));
                }
            }
        }
    }
    if pairs.is_empty() {
        return Err(err_resp(
            400,
            "missing_revisions",
            "At least one slide revision instruction is required.",
            None,
            false,
        ));
    }
    Ok(pairs)
}

async fn handle_studio_create(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_studio_create_obj(&obj, ctx).await
}

async fn handle_studio_create_obj(
    obj: &Map<String, Value>,
    ctx: &NotebookLmContext,
) -> HttpResponse {
    let raw_kind = opt_str(obj, &["kind", "artifactType", "artifact_type", "type"])
        .unwrap_or("audio_overview")
        .to_ascii_lowercase()
        .replace('-', "_");
    let gate = ConfirmGate::from_bool(strict_confirm(obj));
    let confirm_action = if raw_kind == "slide_revise" {
        ConfirmAction::StudioRevise
    } else {
        ConfirmAction::StudioCreate
    };
    if let Err(e) = gate.require(confirm_action, &raw_kind) {
        return map_remote_error(e);
    }

    let raw_nb = match req_str(obj, &["notebookId", "notebook_id"], "notebookId") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let nb_id = resolve_notebook_ref(ctx, &raw_nb);
    let profile = resolve_profile(obj, None, ctx);
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };

    let mut opts = obj
        .get("options")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    for (k, v) in obj {
        opts.entry(k.clone()).or_insert_with(|| v.clone());
    }
    let source_ids = opt_str_vec(&opts, &["sourceIds", "source_ids"]);
    let language = opt_str(&opts, &["language"]).unwrap_or("en");
    let focus_prompt = opt_str(
        &opts,
        &["focusPrompt", "focus_prompt", "customPrompt", "custom_prompt", "description"],
    )
    .unwrap_or("");

    // Support `CloudNotebookLmDrawer.tsx` sending `kind: "slide_revise"` to `/studio/create`.
    if raw_kind == "slide_revise" {
        let filter = match effective_tool_filter(
            ctx.base_tool_filter(),
            opt_str(&opts, &["toolProfile", "tool_profile"]),
        ) {
            Ok(f) => f,
            Err(e) => return map_remote_error(e),
        };
        if let Err(e) = filter.require_allowed("studio_revise") {
            return map_remote_error(e);
        }
        let artifact_id = match req_str(&opts, &["artifactId", "artifact_id"], "artifactId") {
            Ok(v) => v,
            Err(r) => return r,
        };
        let pairs = match parse_slide_revisions(&opts) {
            Ok(p) => p,
            Err(r) => return r,
        };
        return match client.revise_slide_deck(&artifact_id, &pairs, gate).await {
            Ok(art) => {
                let mut v = artifact_to_json(&art, Some("slide_deck"));
                if let Some(m) = v.as_object_mut() {
                    m.insert("ok".to_string(), Value::Bool(true));
                    m.insert("action".to_string(), json!("slide_revise"));
                    m.insert("revisedSlides".to_string(), json!(pairs.len()));
                }
                ok_sanitized(v)
            }
            Err(e) => map_remote_error(e),
        };
    }

    match raw_kind.as_str() {
        "audio" | "audio_overview" => {
            let format = opt_str(&opts, &["format", "audioFormat", "audio_format"])
                .unwrap_or("deep_dive");
            let length = opt_str(&opts, &["length", "audioLength", "audio_length"])
                .unwrap_or("default");
            match client
                .create_audio_overview(&nb_id, source_ids, format, length, language, focus_prompt, gate)
                .await
            {
                Ok(art) => studio_create_ok(&art, "audio_overview"),
                Err(e) => map_remote_error(e),
            }
        }
        "report" => {
            let fmt = normalize_report_format(
                opt_str(&opts, &["format", "reportFormat", "report_format"])
                    .unwrap_or("Briefing Doc"),
            );
            match client
                .create_report(&nb_id, source_ids, fmt, focus_prompt, language, gate)
                .await
            {
                Ok(art) => studio_create_ok(&art, "report"),
                Err(e) => map_remote_error(e),
            }
        }
        "video" | "video_overview" => {
            let format = opt_str(&opts, &["format", "videoFormat", "video_format"])
                .unwrap_or("explainer");
            let style = opt_str(&opts, &["style", "visualStyle", "visual_style"]);
            let style_prompt = opt_str(&opts, &["visualStylePrompt", "visual_style_prompt"])
                .unwrap_or("");
            match client
                .create_video_overview(
                    &nb_id,
                    source_ids,
                    format,
                    style,
                    style_prompt,
                    language,
                    focus_prompt,
                    gate,
                )
                .await
            {
                Ok(art) => studio_create_ok(&art, "video_overview"),
                Err(e) => map_remote_error(e),
            }
        }
        "flashcards" => {
            let difficulty = opt_str(&opts, &["difficulty"]).unwrap_or("medium");
            match client
                .create_flashcards(&nb_id, source_ids, difficulty, focus_prompt, gate)
                .await
            {
                Ok(art) => studio_create_ok(&art, "flashcards"),
                Err(e) => map_remote_error(e),
            }
        }
        "quiz" => {
            let difficulty = opt_str(&opts, &["difficulty"]).unwrap_or("medium");
            let question_count = opts
                .get("questionCount")
                .or_else(|| opts.get("question_count"))
                .and_then(Value::as_i64)
                .map(|n| n.clamp(1, 50) as i32)
                .unwrap_or_else(|| match opt_str(&opts, &["amount"]).unwrap_or("standard") {
                    "fewer" => 5,
                    "more" => 15,
                    _ => 10,
                });
            match client
                .create_quiz(&nb_id, source_ids, question_count, difficulty, focus_prompt, gate)
                .await
            {
                Ok(art) => studio_create_ok(&art, "quiz"),
                Err(e) => map_remote_error(e),
            }
        }
        "mind_map" | "mindmap" => {
            let title = opt_str(&opts, &["title"]).unwrap_or("Mind Map");
            match client.generate_mind_map(&nb_id, source_ids, gate).await {
                Ok((mm_json, sids)) => match client.save_mind_map(&nb_id, &mm_json, &sids, title).await {
                    Ok(saved) => ok_sanitized(json!({
                        "ok": true,
                        "artifactId": saved.mind_map_id,
                        "artifact_id": saved.mind_map_id,
                        "kind": "mind_map",
                        "status": "completed",
                        "title": saved.title,
                        "mindMapJson": saved.mind_map_json,
                    })),
                    Err(e) => map_remote_error(e),
                },
                Err(e) => map_remote_error(e),
            }
        }
        "infographic" => {
            let orientation = opt_str(&opts, &["orientation"]).unwrap_or("landscape");
            let detail = opt_str(&opts, &["detail", "detailLevel", "detail_level"])
                .unwrap_or("standard");
            let style = opt_str(&opts, &["style", "visualStyle", "visual_style"])
                .unwrap_or("auto_select");
            match client
                .create_infographic(
                    &nb_id,
                    source_ids,
                    orientation,
                    detail,
                    style,
                    language,
                    focus_prompt,
                    gate,
                )
                .await
            {
                Ok(art) => studio_create_ok(&art, "infographic"),
                Err(e) => map_remote_error(e),
            }
        }
        "slide_deck" | "slides" => {
            let format = opt_str(&opts, &["format", "slideFormat", "slide_format"])
                .unwrap_or("detailed_deck");
            let length = opt_str(&opts, &["length", "slideLength", "slide_length"])
                .unwrap_or("default");
            match client
                .create_slide_deck(&nb_id, source_ids, format, length, language, focus_prompt, gate)
                .await
            {
                Ok(art) => studio_create_ok(&art, "slide_deck"),
                Err(e) => map_remote_error(e),
            }
        }
        "data_table" => {
            let desc = if focus_prompt.is_empty() {
                "Structured comparative table of key entities and facts from the sources."
            } else {
                focus_prompt
            };
            match client
                .create_data_table(&nb_id, source_ids, desc, language, gate)
                .await
            {
                Ok(art) => studio_create_ok(&art, "data_table"),
                Err(e) => map_remote_error(e),
            }
        }
        "data_table_xlsx" | "file" => {
            let desc = if focus_prompt.is_empty() {
                "Spreadsheet-ready XLSX comparative dataset extracted from the sources."
            } else {
                focus_prompt
            };
            match client
                .create_data_table(&nb_id, source_ids, desc, language, gate)
                .await
            {
                Ok(art) => studio_create_ok(&art, "data_table_xlsx"),
                Err(e) => map_remote_error(e),
            }
        }
        "interactive_report" => {
            let template = opt_str(&opts, &["template"]);
            match client
                .create_interactive_report(&nb_id, source_ids, template, focus_prompt, language, gate)
                .await
            {
                Ok(art) => studio_create_ok(&art, "interactive_report"),
                Err(e) => map_remote_error(e),
            }
        }
        other => err_resp(
            400,
            "invalid_studio_kind",
            &format!(
                "Unsupported Studio kind '{other}'; expected one of audio_overview, video_overview, report, interactive_report, mind_map, flashcards, quiz, slide_deck, infographic, data_table, data_table_xlsx, or slide_revise."
            ),
            None,
            false,
        ),
    }
}

fn studio_create_ok(art: &RemoteStudioArtifact, kind: &str) -> HttpResponse {
    let mut v = artifact_to_json(art, Some(kind));
    if let Some(m) = v.as_object_mut() {
        m.insert("ok".to_string(), Value::Bool(true));
        m.insert(
            "message".to_string(),
            json!(format!("Studio artifact '{kind}' accepted ({}).", art.status)),
        );
    }
    ok_sanitized(v)
}

async fn handle_studio_status(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = if req.method == "POST" {
        match parse_obj(req) {
            Ok(m) => m,
            Err(r) => return r,
        }
    } else {
        Map::new()
    };
    handle_studio_status_obj(&obj, Some(req), ctx).await
}

async fn handle_studio_status_obj(
    obj: &Map<String, Value>,
    req: Option<&HttpRequest>,
    ctx: &NotebookLmContext,
) -> HttpResponse {
    let raw_nb = opt_str(obj, &["notebookId", "notebook_id"])
        .map(ToString::to_string)
        .or_else(|| req.and_then(|r| qparam(r, &["notebookId", "notebook_id"])));
    let Some(raw_nb) = raw_nb else {
        return err_resp(400, "missing_field", "Field 'notebookId' is required.", None, false);
    };
    let nb_id = resolve_notebook_ref(ctx, &raw_nb);
    let profile = resolve_profile(obj, req, ctx);
    let include_mind_maps = opt_bool(obj, &["includeMindMaps", "include_mind_maps"], false)
        || req.is_some_and(|r| qbool(r, &["includeMindMaps", "include_mind_maps"], false));
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    let artifacts = match client.poll_studio_status(&nb_id).await {
        Ok(list) => list,
        Err(e) => return map_remote_error(e),
    };
    let mind_maps = if include_mind_maps {
        client.list_mind_maps(&nb_id).await.unwrap_or_default()
    } else {
        Vec::new()
    };
    let artifacts_json: Vec<Value> = artifacts.iter().map(|a| artifact_to_json(a, None)).collect();
    ok_sanitized(json!({
        "ok": true,
        "notebookId": nb_id,
        "count": artifacts_json.len(),
        "artifacts": artifacts_json,
        "mindMaps": mind_maps,
    }))
}

async fn handle_studio_delete(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_studio_delete_obj(&obj, ctx).await
}

async fn handle_studio_delete_obj(
    obj: &Map<String, Value>,
    ctx: &NotebookLmContext,
) -> HttpResponse {
    let artifact_id = match req_str(obj, &["artifactId", "artifact_id", "id"], "artifactId") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let gate = ConfirmGate::from_bool(strict_confirm(obj));
    if let Err(e) = gate.require(ConfirmAction::StudioDelete, &artifact_id) {
        return map_remote_error(e);
    }
    let nb_id = opt_str(obj, &["notebookId", "notebook_id"]).map(|r| resolve_notebook_ref(ctx, r));
    let profile = resolve_profile(obj, None, ctx);
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    match client
        .delete_studio_artifact(&artifact_id, nb_id.as_deref(), gate)
        .await
    {
        Ok(deleted) => ok_sanitized(json!({
            "ok": true,
            "artifactId": artifact_id,
            "deleted": deleted,
        })),
        Err(e) => map_remote_error(e),
    }
}

async fn handle_studio_rename(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_studio_rename_obj(&obj, ctx).await
}

async fn handle_studio_rename_obj(
    obj: &Map<String, Value>,
    ctx: &NotebookLmContext,
) -> HttpResponse {
    let artifact_id = match req_str(obj, &["artifactId", "artifact_id", "id"], "artifactId") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let new_title = match req_str(obj, &["title", "newTitle", "new_title"], "title") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let profile = resolve_profile(obj, None, ctx);
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    match client.rename_studio_artifact(&artifact_id, &new_title).await {
        Ok(renamed) => ok_sanitized(json!({
            "ok": true,
            "artifactId": artifact_id,
            "title": new_title,
            "renamed": renamed,
        })),
        Err(e) => map_remote_error(e),
    }
}

async fn handle_studio_revise(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_studio_revise_obj(&obj, ctx).await
}

async fn handle_studio_revise_obj(
    obj: &Map<String, Value>,
    ctx: &NotebookLmContext,
) -> HttpResponse {
    let artifact_id = match req_str(obj, &["artifactId", "artifact_id", "id"], "artifactId") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let gate = ConfirmGate::from_bool(strict_confirm(obj));
    if let Err(e) = gate.require(ConfirmAction::StudioRevise, &artifact_id) {
        return map_remote_error(e);
    }
    let pairs = match parse_slide_revisions(obj) {
        Ok(p) => p,
        Err(r) => return r,
    };
    let profile = resolve_profile(obj, None, ctx);
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    match client.revise_slide_deck(&artifact_id, &pairs, gate).await {
        Ok(art) => studio_create_ok(&art, "slide_deck"),
        Err(e) => map_remote_error(e),
    }
}

async fn handle_studio_report_elements_get(
    req: &HttpRequest,
    ctx: &NotebookLmContext,
) -> HttpResponse {
    let Some(raw_nb) = qparam(req, &["notebookId", "notebook_id"]) else {
        return err_resp(400, "missing_field", "Query parameter 'notebookId' is required.", None, false);
    };
    let Some(artifact_id) = qparam(req, &["artifactId", "artifact_id", "id"]) else {
        return err_resp(400, "missing_field", "Query parameter 'artifactId' is required.", None, false);
    };
    let nb_id = resolve_notebook_ref(ctx, &raw_nb);
    let profile = qparam(req, &["profile", "accountProfile", "account_profile"])
        .unwrap_or_else(|| active_profile_for(ctx));
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    match client.get_artifact_raw(&nb_id, &artifact_id).await {
        Ok(Some(raw)) => {
            let elements = extract_interactive_report_elements(&raw);
            let described = client.describe_artifact(&nb_id, &artifact_id).await.ok().flatten();
            ok_sanitized(json!({
                "ok": true,
                "notebookId": nb_id,
                "artifactId": artifact_id,
                "elements": elements,
                "artifact": described.as_ref().map(|a| artifact_to_json(a, Some("interactive_report"))),
            }))
        }
        Ok(None) => err_resp(
            404,
            "not_found",
            &format!("Interactive report artifact '{artifact_id}' not found."),
            None,
            false,
        ),
        Err(e) => map_remote_error(e),
    }
}

async fn handle_studio_interactive(
    req: &HttpRequest,
    ctx: &NotebookLmContext,
    forced_action: Option<&str>,
) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_studio_interactive_obj(&obj, ctx, forced_action).await
}

async fn handle_studio_interactive_obj(
    obj: &Map<String, Value>,
    ctx: &NotebookLmContext,
    forced_action: Option<&str>,
) -> HttpResponse {
    let action = forced_action
        .map(str::to_string)
        .or_else(|| opt_str(obj, &["action", "op"]).map(|s| s.to_ascii_lowercase()))
        .unwrap_or_else(|| "generate".to_string());
    let raw_nb = match req_str(obj, &["notebookId", "notebook_id"], "notebookId") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let artifact_id = match req_str(obj, &["artifactId", "artifact_id", "elementId", "element_id"], "artifactId") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let nb_id = resolve_notebook_ref(ctx, &raw_nb);
    let profile = resolve_profile(obj, None, ctx);
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };

    match action.as_str() {
        "elements" | "describe" | "get" => match client.get_artifact_raw(&nb_id, &artifact_id).await {
            Ok(Some(raw)) => {
                let elements = extract_interactive_report_elements(&raw);
                ok_sanitized(json!({
                    "ok": true,
                    "notebookId": nb_id,
                    "artifactId": artifact_id,
                    "elements": elements,
                }))
            }
            Ok(None) => err_resp(404, "not_found", "Artifact not found.", None, false),
            Err(e) => map_remote_error(e),
        },
        "generate" | "start" | "kickoff" => {
            let gate = ConfirmGate::from_bool(strict_confirm(obj));
            if let Err(e) = gate.require(ConfirmAction::StudioCreate, &artifact_id) {
                return map_remote_error(e);
            }
            let steering = opt_str(obj, &["steeringPrompt", "steering_prompt", "prompt", "focusPrompt"])
                .unwrap_or("");
            let language = opt_str(obj, &["language"]).unwrap_or("en");
            let source_ids = opt_str_vec(obj, &["sourceIds", "source_ids"]);
            let mut settings = BTreeMap::new();
            if let Some(Value::Object(sm)) = obj.get("settings") {
                for (k, v) in sm {
                    if let Some(n) = v.as_i64().and_then(|x| i32::try_from(x).ok()) {
                        settings.insert(k.clone(), n);
                    }
                }
            }
            match client
                .start_artifact_generation(&nb_id, &artifact_id, steering, language, source_ids, &settings, gate)
                .await
            {
                Ok(art) => studio_create_ok(&art, &art.artifact_type),
                Err(e) => map_remote_error(e),
            }
        }
        other => err_resp(
            400,
            "unknown_interactive_action",
            &format!("Unsupported studio interactive action '{other}'; expected elements, describe, or generate."),
            None,
            false,
        ),
    }
}

async fn handle_studio_download(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_studio_download_obj(&obj, ctx).await
}

async fn handle_studio_download_obj(
    obj: &Map<String, Value>,
    ctx: &NotebookLmContext,
) -> HttpResponse {
    let raw_nb = match req_str(obj, &["notebookId", "notebook_id"], "notebookId") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let nb_id = resolve_notebook_ref(ctx, &raw_nb);
    let raw_kind = opt_str(obj, &["artifactType", "artifact_type", "kind", "type"])
        .unwrap_or("audio")
        .to_ascii_lowercase()
        .replace('-', "_");
    let artifact_type = match raw_kind.as_str() {
        "audio_overview" | "audio" => "audio",
        "video_overview" | "video" => "video",
        "slides" | "slide_deck" => "slide_deck",
        "infographic" => "infographic",
        "report" => "report",
        "interactive_report" => "interactive_report",
        "data_table_xlsx" | "file" => "data_table_xlsx",
        other => other,
    };
    let artifact_id = opt_str(obj, &["artifactId", "artifact_id"]);
    let slide_format = opt_str(obj, &["slideFormat", "slide_format", "format"]);

    let raw_out = opt_str(obj, &["outputPath", "output_path", "filename", "path"]);
    let output_path = match raw_out {
        Some(raw) => {
            if is_unc_or_device_path(raw) {
                return err_resp(
                    403,
                    "DOWNLOAD_PATH_INVALID",
                    "UNC/SMB or NT object-namespace paths are blocked for downloads.",
                    None,
                    false,
                );
            }
            PathBuf::from(raw)
        }
        None => {
            let ext = match (artifact_type, slide_format) {
                ("audio", _) => "m4a",
                ("video", _) => "mp4",
                ("infographic", _) => "png",
                ("slide_deck", Some("pptx")) => "pptx",
                ("slide_deck", _) => "pdf",
                ("report" | "interactive_report", _) => "md",
                ("data_table_xlsx", _) => "xlsx",
                _ => "bin",
            };
            let base = sanitize_download_basename(
                artifact_id.unwrap_or(artifact_type),
                artifact_type,
                64,
            );
            PathBuf::from(format!("{base}.{ext}"))
        }
    };

    let profile = resolve_profile(obj, None, ctx);
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };

    let root_override = ctx.download_root_override.as_deref();
    let res = if matches!(artifact_type, "report" | "interactive_report") {
        client
            .download_report_markdown(&nb_id, artifact_id, &output_path, root_override, true)
            .await
    } else {
        client
            .download_studio_binary(
                &nb_id,
                artifact_type,
                artifact_id,
                slide_format,
                &output_path,
                root_override,
                true,
            )
            .await
    };

    match res {
        Ok(receipt) => {
            // Expose only safe basename label (never raw host filesystem absolute path!).
            let basename = Path::new(&receipt.saved_path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("artifact")
                .to_string();
            ok_sanitized(json!({
                "ok": true,
                "artifactType": receipt.artifact_type,
                "artifactId": receipt.artifact_id,
                "savedFilename": basename,
                "savedLabel": format!("<DOWNLOAD_ROOT>/{basename}"),
                "bytesWritten": receipt.bytes_written,
            }))
        }
        Err(e) => map_remote_error(e),
    }
}

async fn handle_studio_export(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_studio_export_obj(&obj, ctx).await
}

async fn handle_studio_export_obj(
    obj: &Map<String, Value>,
    ctx: &NotebookLmContext,
) -> HttpResponse {
    let raw_nb = match req_str(obj, &["notebookId", "notebook_id"], "notebookId") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let artifact_id = match req_str(obj, &["artifactId", "artifact_id", "id"], "artifactId") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let nb_id = resolve_notebook_ref(ctx, &raw_nb);
    let title = opt_str(obj, &["title"]).unwrap_or("NotebookLM Export");
    let export_type = opt_str(obj, &["exportType", "export_type", "type"]).unwrap_or("docs");
    let content = opt_str(obj, &["content"]);
    let profile = resolve_profile(obj, None, ctx);
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    match client
        .export_artifact(&nb_id, &artifact_id, title, export_type, content)
        .await
    {
        Ok(receipt) => ok_sanitized(json!({
            "ok": receipt.status == "success",
            "status": receipt.status,
            "url": receipt.url,
            "message": receipt.message,
        })),
        Err(e) => map_remote_error(e),
    }
}

// =============================================================================
// 10. Notes, Labels, Sharing, Batch & Pipeline
// =============================================================================

async fn handle_notes_list(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let Some(raw_nb) = qparam(req, &["notebookId", "notebook_id"]) else {
        return err_resp(400, "missing_field", "Query parameter 'notebookId' is required.", None, false);
    };
    let nb_id = resolve_notebook_ref(ctx, &raw_nb);
    let profile = qparam(req, &["profile", "accountProfile", "account_profile"])
        .unwrap_or_else(|| active_profile_for(ctx));
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    let notes = match client.list_notes(&nb_id).await {
        Ok(n) => n,
        Err(e) => return map_remote_error(e),
    };
    let mind_maps = client.list_mind_maps(&nb_id).await.unwrap_or_default();
    ok_sanitized(json!({
        "ok": true,
        "notebookId": nb_id,
        "notes": notes,
        "mindMaps": mind_maps,
    }))
}

async fn handle_notes_create(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_notes_create_obj(&obj, ctx).await
}

async fn handle_notes_create_obj(obj: &Map<String, Value>, ctx: &NotebookLmContext) -> HttpResponse {
    let raw_nb = match req_str(obj, &["notebookId", "notebook_id"], "notebookId") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let nb_id = resolve_notebook_ref(ctx, &raw_nb);
    let title = opt_str(obj, &["title"]).unwrap_or("New Note");
    let content = opt_str(obj, &["content", "text"]).unwrap_or("");
    let profile = resolve_profile(obj, None, ctx);
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    match client.create_note(&nb_id, title, content).await {
        Ok(note) => ok_sanitized(json!({ "ok": true, "note": note })),
        Err(e) => map_remote_error(e),
    }
}

async fn handle_notes_update(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_notes_update_obj(&obj, ctx).await
}

async fn handle_notes_update_obj(obj: &Map<String, Value>, ctx: &NotebookLmContext) -> HttpResponse {
    let raw_nb = match req_str(obj, &["notebookId", "notebook_id"], "notebookId") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let note_id = match req_str(obj, &["noteId", "note_id", "id"], "noteId") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let nb_id = resolve_notebook_ref(ctx, &raw_nb);
    let title = opt_str(obj, &["title"]);
    let content = opt_str(obj, &["content", "text"]);
    let profile = resolve_profile(obj, None, ctx);
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    match client.update_note(&nb_id, &note_id, title, content).await {
        Ok(note) => ok_sanitized(json!({ "ok": true, "note": note })),
        Err(e) => map_remote_error(e),
    }
}

async fn handle_notes_delete(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_notes_delete_obj(&obj, ctx).await
}

async fn handle_notes_delete_obj(obj: &Map<String, Value>, ctx: &NotebookLmContext) -> HttpResponse {
    let raw_nb = match req_str(obj, &["notebookId", "notebook_id"], "notebookId") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let note_id = match req_str(obj, &["noteId", "note_id", "id"], "noteId") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let nb_id = resolve_notebook_ref(ctx, &raw_nb);
    let gate = ConfirmGate::from_bool(strict_confirm(obj));
    let profile = resolve_profile(obj, None, ctx);
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    match client.delete_note(&nb_id, &note_id, gate).await {
        Ok(deleted) => ok_sanitized(json!({
            "ok": true,
            "notebookId": nb_id,
            "noteId": note_id,
            "deleted": deleted,
        })),
        Err(e) => map_remote_error(e),
    }
}

async fn handle_labels_get(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let profile = qparam(req, &["profile", "accountProfile", "account_profile"])
        .unwrap_or_else(|| active_profile_for(ctx));
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    if qbool(req, &["collections"], false) {
        let allow_probe = qbool(req, &["allowTempProbe", "allow_temp_probe"], false);
        return match client.list_collections(allow_probe).await {
            Ok(collections) => ok_sanitized(json!({ "ok": true, "collections": collections })),
            Err(e) => map_remote_error(e),
        };
    }
    let Some(raw_nb) = qparam(req, &["notebookId", "notebook_id"]) else {
        return err_resp(400, "missing_field", "Query parameter 'notebookId' is required.", None, false);
    };
    let nb_id = resolve_notebook_ref(ctx, &raw_nb);
    match client.auto_label(&nb_id).await {
        Ok(labels) => ok_sanitized(json!({
            "ok": true,
            "notebookId": nb_id,
            "labels": labels,
        })),
        Err(e) => map_remote_error(e),
    }
}

async fn handle_labels_mutate(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_labels_mutate_obj(&obj, ctx).await
}

async fn handle_labels_mutate_obj(
    obj: &Map<String, Value>,
    ctx: &NotebookLmContext,
) -> HttpResponse {
    let op = opt_str(obj, &["op", "operation", "action"])
        .unwrap_or("create")
        .to_ascii_lowercase();
    if op == "delete" {
        let target = opt_str(obj, &["notebookId", "notebook_id"]).unwrap_or("labels");
        if let Err(r) = require_strict_confirm(obj, "labels_delete", target) {
            return r;
        }
    }
    let raw_nb = match req_str(obj, &["notebookId", "notebook_id"], "notebookId") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let nb_id = resolve_notebook_ref(ctx, &raw_nb);
    let profile = resolve_profile(obj, None, ctx);
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };

    match op.as_str() {
        "auto_label" => match client.auto_label(&nb_id).await {
            Ok(labels) => ok_sanitized(json!({ "ok": true, "labels": labels })),
            Err(e) => map_remote_error(e),
        },
        "reorganize" => {
            let unlabeled = opt_bool(obj, &["unlabeledOnly", "unlabeled_only"], false);
            match client.reorganize_labels(&nb_id, unlabeled).await {
                Ok(labels) => ok_sanitized(json!({ "ok": true, "labels": labels })),
                Err(e) => map_remote_error(e),
            }
        }
        "create" => {
            let name = match req_str(obj, &["name"], "name") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let emoji = opt_str(obj, &["emoji"]).unwrap_or("");
            match client.create_label(&nb_id, &name, emoji).await {
                Ok(labels) => ok_sanitized(json!({ "ok": true, "labels": labels })),
                Err(e) => map_remote_error(e),
            }
        }
        "rename" => {
            let lid = match req_str(obj, &["labelId", "label_id"], "labelId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let new_name = match req_str(obj, &["name", "newName", "new_name"], "name") {
                Ok(v) => v,
                Err(r) => return r,
            };
            match client.rename_label(&nb_id, &lid, &new_name).await {
                Ok(ok) => ok_sanitized(json!({ "ok": true, "renamed": ok })),
                Err(e) => map_remote_error(e),
            }
        }
        "emoji" => {
            let lid = match req_str(obj, &["labelId", "label_id"], "labelId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let emoji = match req_str(obj, &["emoji"], "emoji") {
                Ok(v) => v,
                Err(r) => return r,
            };
            match client.set_label_emoji(&nb_id, &lid, &emoji).await {
                Ok(ok) => ok_sanitized(json!({ "ok": true, "updated": ok })),
                Err(e) => map_remote_error(e),
            }
        }
        "move" => {
            let lid = match req_str(obj, &["labelId", "label_id"], "labelId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let sid = match req_str(obj, &["sourceId", "source_id"], "sourceId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            match client.move_source_to_label(&nb_id, &lid, &sid).await {
                Ok(ok) => ok_sanitized(json!({ "ok": true, "moved": ok })),
                Err(e) => map_remote_error(e),
            }
        }
        "delete" => {
            if let Err(r) = require_strict_confirm(obj, "labels_delete", &nb_id) {
                return r;
            }
            let Some(lids) = opt_str_vec(obj, &["labelIds", "label_ids"]) else {
                return err_resp(400, "missing_field", "Field 'labelIds' is required.", None, false);
            };
            match client
                .delete_labels_confirmed(&nb_id, &lids, ConfirmGate::from_bool(strict_confirm(obj)))
                .await
            {
                Ok(ok) => ok_sanitized(json!({ "ok": true, "deleted": ok })),
                Err(e) => map_remote_error(e),
            }
        }
        other => err_resp(
            400,
            "unknown_label_op",
            &format!("Unsupported label op '{other}'; expected create, reorganize, rename, emoji, move, delete, or auto_label."),
            None,
            false,
        ),
    }
}

async fn handle_share_status(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let Some(raw_nb) = qparam(req, &["notebookId", "notebook_id"]) else {
        return err_resp(400, "missing_field", "Query parameter 'notebookId' is required.", None, false);
    };
    let nb_id = resolve_notebook_ref(ctx, &raw_nb);
    let profile = qparam(req, &["profile", "accountProfile", "account_profile"])
        .unwrap_or_else(|| active_profile_for(ctx));
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    match client.get_share_status(&nb_id).await {
        Ok(st) => ok_sanitized(json!({ "ok": true, "notebookId": nb_id, "share": st })),
        Err(e) => map_remote_error(e),
    }
}

async fn handle_share_public(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_share_public_obj(&obj, ctx).await
}

async fn handle_share_public_obj(obj: &Map<String, Value>, ctx: &NotebookLmContext) -> HttpResponse {
    let raw_nb = match req_str(obj, &["notebookId", "notebook_id"], "notebookId") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let nb_id = resolve_notebook_ref(ctx, &raw_nb);
    let is_public = opt_bool(obj, &["isPublic", "is_public", "public"], false);
    if is_public {
        if let Err(r) = require_strict_confirm(obj, "share_public", &nb_id) {
            return r;
        }
    }
    let profile = resolve_profile(obj, None, ctx);
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    match client
        .set_public_access_confirmed(&nb_id, is_public, ConfirmGate::from_bool(strict_confirm(obj)))
        .await
    {
        Ok(link) => ok_sanitized(json!({
            "ok": true,
            "notebookId": nb_id,
            "isPublic": is_public,
            "publicLink": link,
        })),
        Err(e) => map_remote_error(e),
    }
}

async fn handle_share_invite(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_share_invite_obj(&obj, ctx).await
}

async fn handle_share_invite_obj(obj: &Map<String, Value>, ctx: &NotebookLmContext) -> HttpResponse {
    let raw_nb = match req_str(obj, &["notebookId", "notebook_id"], "notebookId") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let email = match req_str(obj, &["email"], "email") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let role = opt_str(obj, &["role"]).unwrap_or("viewer");
    let notify = opt_bool(obj, &["notify"], true);
    let message = opt_str(obj, &["message"]).unwrap_or("");
    let nb_id = resolve_notebook_ref(ctx, &raw_nb);
    let profile = resolve_profile(obj, None, ctx);
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    match client
        .add_collaborator(&nb_id, &email, role, notify, message)
        .await
    {
        Ok(invited) => ok_sanitized(json!({
            "ok": true,
            "notebookId": nb_id,
            "email": email,
            "role": role,
            "invited": invited,
        })),
        Err(e) => map_remote_error(e),
    }
}

async fn handle_share_batch(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_share_batch_obj(&obj, ctx).await
}

async fn handle_share_batch_obj(obj: &Map<String, Value>, ctx: &NotebookLmContext) -> HttpResponse {
    let raw_nb = match req_str(obj, &["notebookId", "notebook_id"], "notebookId") {
        Ok(v) => v,
        Err(r) => return r,
    };
    let gate = ConfirmGate::from_bool(strict_confirm(obj));
    if let Err(e) = gate.require(ConfirmAction::ShareBatch, &raw_nb) {
        return map_remote_error(e);
    }
    let Some(arr) = obj.get("recipients").and_then(Value::as_array) else {
        return err_resp(400, "missing_field", "Field 'recipients' array is required.", None, false);
    };
    let mut pairs = Vec::with_capacity(arr.len());
    for r in arr {
        if let Some(m) = r.as_object() {
            if let Some(email) = m.get("email").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                let role = m.get("role").and_then(Value::as_str).unwrap_or("viewer");
                pairs.push((email.to_string(), role.to_string()));
            }
        }
    }
    let notify = opt_bool(obj, &["notify"], true);
    let message = opt_str(obj, &["message"]).unwrap_or("");
    let nb_id = resolve_notebook_ref(ctx, &raw_nb);
    let profile = resolve_profile(obj, None, ctx);
    let client = match client_for_profile(ctx, &profile) {
        Ok(c) => c,
        Err(e) => return map_remote_error(e),
    };
    match client
        .add_collaborators_bulk(&nb_id, &pairs, notify, message, gate)
        .await
    {
        Ok(invited) => ok_sanitized(json!({
            "ok": true,
            "notebookId": nb_id,
            "count": pairs.len(),
            "invited": invited,
        })),
        Err(e) => map_remote_error(e),
    }
}

async fn handle_batch(
    state: &Arc<StudioState>,
    req: &HttpRequest,
    ctx: &NotebookLmContext,
) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_batch_obj(state, &obj, ctx).await
}

async fn handle_batch_obj(
    state: &Arc<StudioState>,
    obj: &Map<String, Value>,
    ctx: &NotebookLmContext,
) -> HttpResponse {
    let op = opt_str(obj, &["op", "operation", "batchAction", "batch_action"])
        .unwrap_or("")
        .to_ascii_lowercase();
    let gate = ConfirmGate::from_bool(strict_confirm(obj));
    match op.as_str() {
        "delete" => {
            if let Err(e) = gate.require(ConfirmAction::BatchDelete, "batch_notebooks") {
                return map_remote_error(e);
            }
            let Some(ids) = opt_str_vec(obj, &["notebookIds", "notebook_ids"]) else {
                return err_resp(400, "missing_field", "Field 'notebookIds' is required.", None, false);
            };
            let profile = resolve_profile(obj, None, ctx);
            let client = match client_for_profile(ctx, &profile) {
                Ok(c) => c,
                Err(e) => return map_remote_error(e),
            };
            let mut results = Vec::new();
            for raw in ids {
                let nb_id = resolve_notebook_ref(ctx, &raw);
                let ok = client.delete_notebook(&nb_id, gate).await.unwrap_or(false);
                results.push(json!({ "notebookId": nb_id, "deleted": ok }));
            }
            ok_sanitized(json!({ "ok": true, "op": "delete", "results": results }))
        }
        "studio" => {
            if let Err(e) = gate.require(ConfirmAction::BatchStudio, "batch_studio") {
                return map_remote_error(e);
            }
            let Some(ids) = opt_str_vec(obj, &["notebookIds", "notebook_ids"]) else {
                return err_resp(400, "missing_field", "Field 'notebookIds' is required.", None, false);
            };
            let mut results = Vec::new();
            for raw in ids {
                let mut child = obj.clone();
                child.insert("notebookId".to_string(), json!(raw));
                let resp = handle_studio_create_obj(&child, ctx).await;
                let body: Value = serde_json::from_slice(&resp.body).unwrap_or_else(|_| json!({}));
                results.push(json!({ "notebookId": raw, "status": resp.status, "result": body }));
            }
            ok_sanitized(json!({ "ok": true, "op": "studio", "results": results }))
        }
        "query" | "ask" => {
            let Some(ids) = opt_str_vec(obj, &["notebookIds", "notebook_ids"]) else {
                return err_resp(400, "missing_field", "Field 'notebookIds' is required.", None, false);
            };
            let query = match req_str(obj, &["query", "prompt"], "query") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let mut results = Vec::new();
            for raw in ids {
                let mut child = obj.clone();
                child.insert("notebookId".to_string(), json!(raw));
                child.insert("query".to_string(), json!(query));
                let resp = handle_ask_obj(&child, ctx).await;
                let body: Value = serde_json::from_slice(&resp.body).unwrap_or_else(|_| json!({}));
                results.push(json!({ "notebookId": raw, "status": resp.status, "result": body }));
            }
            ok_sanitized(json!({ "ok": true, "op": "query", "results": results }))
        }
        "add_source" => {
            let Some(ids) = opt_str_vec(obj, &["notebookIds", "notebook_ids"]) else {
                return err_resp(400, "missing_field", "Field 'notebookIds' is required.", None, false);
            };
            let mut results = Vec::new();
            for raw in ids {
                let mut child = obj.clone();
                child.insert("notebookId".to_string(), json!(raw));
                child.remove("action");
                child.remove("op");
                let resp = handle_sources_post_obj(state, &child, ctx, Some("add")).await;
                let body: Value = serde_json::from_slice(&resp.body).unwrap_or_else(|_| json!({}));
                results.push(json!({ "notebookId": raw, "status": resp.status, "result": body }));
            }
            ok_sanitized(json!({ "ok": true, "op": "add_source", "results": results }))
        }
        "create" => {
            let titles = opt_str_vec(obj, &["titles"])
                .or_else(|| opt_str(obj, &["title"]).map(|t| vec![t.to_string()]));
            let Some(titles) = titles.filter(|t| !t.is_empty()) else {
                return err_resp(400, "missing_field", "Field 'titles' (string array) is required.", None, false);
            };
            let profile = resolve_profile(obj, None, ctx);
            let client = match client_for_profile(ctx, &profile) {
                Ok(c) => c,
                Err(e) => return map_remote_error(e),
            };
            let mut results = Vec::new();
            for title in titles {
                match client.create_notebook(&title).await {
                    Ok(nb) => results.push(json!({ "title": title, "status": 200, "notebookId": nb.id })),
                    Err(e) => {
                        results.push(json!({ "title": title, "status": e.http_status(), "error": e.error_code() }));
                    }
                }
            }
            ok_sanitized(json!({ "ok": true, "op": "create", "results": results }))
        }
        other => err_resp(
            400,
            "unknown_batch_op",
            &format!("Unsupported batch op '{other}'; expected query, add_source, create, delete, or studio."),
            None,
            false,
        ),
    }
}

async fn handle_pipeline(req: &HttpRequest, ctx: &NotebookLmContext) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    handle_pipeline_obj(&obj, ctx).await
}

async fn handle_pipeline_obj(obj: &Map<String, Value>, _ctx: &NotebookLmContext) -> HttpResponse {
    let op = opt_str(obj, &["op", "operation", "pipelineAction", "pipeline_action"])
        .unwrap_or("list")
        .to_ascii_lowercase();
    match op.as_str() {
        // No server-side pipelines are defined yet: report the honest (empty) catalog.
        "list" => ok_sanitized(json!({
            "ok": true,
            "pipelines": [],
            "implemented": false,
            "message": "No server-side pipelines are registered; compose studio/research/sources actions via POST /api/v5/notebooklm/action instead.",
        })),
        "run" => {
            // `run` is ALWAYS confirm-gated (strict boolean true), regardless of any
            // caller-supplied hint such as `destructive:false`.
            let gate = ConfirmGate::from_bool(strict_confirm(obj));
            if let Err(e) = gate.require(
                ConfirmAction::PipelineRunDestructive,
                opt_str(obj, &["pipelineId", "pipeline_id", "name"]).unwrap_or("pipeline"),
            ) {
                return map_remote_error(e);
            }
            err_resp(
                501,
                "not_implemented",
                "Server-side pipeline execution is not implemented; no steps were run.",
                Some("Run each step explicitly via POST /api/v5/notebooklm/action (research_start, research_import, studio_create, ...)."),
                false,
            )
        }
        "create" => err_resp(
            501,
            "not_implemented",
            "Pipeline creation is not implemented; no pipeline was stored.",
            Some("Run each step explicitly via POST /api/v5/notebooklm/action."),
            false,
        ),
        other => err_resp(
            400,
            "unknown_pipeline_op",
            &format!("Unsupported pipeline op '{other}'; expected list, create, or run."),
            None,
            false,
        ),
    }
}

// =============================================================================
// 11. Consolidated Generic Action Dispatcher (`POST /api/v5/notebooklm/action`)
// =============================================================================

async fn handle_generic_action(
    state: &Arc<StudioState>,
    req: &HttpRequest,
    ctx: &NotebookLmContext,
) -> HttpResponse {
    let raw_obj = match parse_obj(req) {
        Ok(m) => m,
        Err(r) => return r,
    };
    let mut obj = merge_action_obj(&raw_obj);
    let action = match req_str(&obj, &["action"], "action") {
        Ok(a) => a.to_ascii_lowercase().replace('-', "_"),
        Err(r) => return r,
    };

    // Enforce ToolProfile (`minimal|standard|full`): the operator policy (`NOTEBOOKLM_PROFILE` /
    // `NOTEBOOKLM_DISABLED_TOOLS`) is the ceiling; the caller may ONLY narrow it (never escalate).
    // `profile` doubles as a tool-profile hint when it is exactly minimal|standard|full and no
    // explicit `accountProfile` is supplied; any other value stays an account profile slug.
    let mut caller_tp = opt_str(&obj, &["toolProfile", "tool_profile"]).map(ToString::to_string);
    if caller_tp.is_none() {
        if let Some(prof_raw) = opt_str(&raw_obj, &["profile"]) {
            if is_tool_profile_enum(prof_raw) {
                caller_tp = Some(prof_raw.to_ascii_lowercase());
                if opt_str(&obj, &["profile"]).is_some_and(is_tool_profile_enum) {
                    obj.remove("profile");
                }
            }
        }
    }
    let filter = match effective_tool_filter(ctx.base_tool_filter(), caller_tp.as_deref()) {
        Ok(f) => f,
        Err(e) => return map_remote_error(e),
    };

    if filter.disabled_actions.contains(&action) {
        return map_remote_error(NotebookError::PolicyBlocked {
            code: "TOOL_PROFILE_BLOCKED",
            reason: format!("action '{action}' is blocked by active disabled list"),
        });
    }
    let policy_action = match action.as_str() {
        "sources" | "source_get" => "source_list",
        other => other,
    };
    if let Err(e) = filter.require_allowed(policy_action) {
        return map_remote_error(e);
    }
    if let Err(e) = require_secondary_policy_actions(&filter, policy_action, &obj) {
        return map_remote_error(e);
    }

    match action.as_str() {
        "status" | "get_health" | "auth_status" => handle_status(req, ctx).await,
        "auth_doctor" | "doctor" => handle_auth_doctor_obj(&obj, None, ctx).await,
        "auth_login" | "setup_auth" | "login" => handle_auth_login_obj(&obj, ctx),
        "auth_save_tokens" | "auth_import" | "save_tokens" => {
            handle_auth_save_tokens_obj(&obj, ctx)
        }
        "auth_refresh" | "refresh_auth" => handle_auth_refresh_obj(&obj, ctx).await,
        "profiles" | "profile_list" => handle_profiles_list(ctx),
        "profile_select" => handle_profiles_select_obj(&obj, ctx),
        "profile_delete" => handle_profiles_delete_obj(&obj, ctx),
        "registry_list" => handle_registry_get(req, ctx),
        "registry_add" => handle_registry_mutation_obj(&obj, ctx, Some("add")),
        "registry_upsert" => handle_registry_mutation_obj(&obj, ctx, Some("upsert")),
        "registry_update" => handle_registry_mutation_obj(&obj, ctx, Some("update")),
        "registry_remove" | "registry_delete" => {
            handle_registry_mutation_obj(&obj, ctx, Some("remove"))
        }
        "registry_select" | "select_notebook" => {
            handle_registry_mutation_obj(&obj, ctx, Some("select"))
        }
        "registry_search" | "search_notebooks" => {
            handle_registry_mutation_obj(&obj, ctx, Some("search"))
        }
        "alias_set" => handle_registry_mutation_obj(&obj, ctx, Some("alias_set")),
        "alias_resolve" => handle_registry_mutation_obj(&obj, ctx, Some("alias_resolve")),
        "notebook_list" | "list_notebooks" => {
            handle_notebooks_post_obj(&obj, ctx, Some("list")).await
        }
        "notebook_get" | "get_notebook" => handle_notebooks_post_obj(&obj, ctx, Some("get")).await,
        "notebook_describe" => handle_notebooks_post_obj(&obj, ctx, Some("describe")).await,
        "notebook_create" => handle_notebooks_post_obj(&obj, ctx, Some("create")).await,
        "notebook_rename" => handle_notebooks_post_obj(&obj, ctx, Some("rename")).await,
        "notebook_delete" => handle_notebooks_post_obj(&obj, ctx, Some("delete")).await,
        "source_list" | "source_get" | "sources" => {
            handle_sources_post_obj(state, &obj, ctx, Some("get")).await
        }
        "source_add" => handle_sources_post_obj(state, &obj, ctx, Some("add")).await,
        "source_upload" | "upload_file" => {
            handle_sources_post_obj(state, &obj, ctx, Some("upload_file")).await
        }
        "source_content" | "source_fulltext" => {
            handle_sources_post_obj(state, &obj, ctx, Some("content")).await
        }
        "source_describe" => handle_sources_post_obj(state, &obj, ctx, Some("describe")).await,
        "source_rename" => handle_sources_post_obj(state, &obj, ctx, Some("rename")).await,
        "source_delete" => handle_sources_post_obj(state, &obj, ctx, Some("delete")).await,
        "source_sync_drive" => handle_sources_post_obj(state, &obj, ctx, Some("sync_drive")).await,
        "source_search" => handle_sources_post_obj(state, &obj, ctx, Some("search")).await,
        "source_list_drive" => {
            let nb = match req_str(&obj, &["notebookId", "notebook_id"], "notebookId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let mut synth = req.clone();
            synth.query = format!("notebookId={nb}");
            handle_sources_drive_get(&synth, ctx).await
        }
        "ask" | "ask_question" | "query" | "notebook_query" => handle_ask_obj(&obj, ctx).await,
        "chat_history" => {
            let nb = match req_str(&obj, &["notebookId", "notebook_id"], "notebookId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let mut synth = req.clone();
            synth.query = format!("notebookId={nb}");
            handle_chat_history_get(&synth, ctx).await
        }
        "chat_configure" => handle_chat_configure_obj(&obj, ctx).await,
        "chat_delete" => handle_chat_delete_obj(&obj, ctx).await,
        "research_start" => handle_research_start_obj(&obj, ctx).await,
        "research_status" => handle_research_status_obj(&obj, None, ctx).await,
        "research_import" => handle_research_import_obj(&obj, ctx).await,
        "studio_create" => handle_studio_create_obj(&obj, ctx).await,
        "studio_status" => handle_studio_status_obj(&obj, None, ctx).await,
        "studio_rename" => handle_studio_rename_obj(&obj, ctx).await,
        "studio_delete" => handle_studio_delete_obj(&obj, ctx).await,
        "studio_revise" => handle_studio_revise_obj(&obj, ctx).await,
        "studio_interactive" | "report_generate" => {
            handle_studio_interactive_obj(&obj, ctx, Some("generate")).await
        }
        "report_elements" => handle_studio_interactive_obj(&obj, ctx, Some("elements")).await,
        "download" | "studio_download" => handle_studio_download_obj(&obj, ctx).await,
        "export" | "studio_export" => handle_studio_export_obj(&obj, ctx).await,
        "notes_list" => {
            let nb = match req_str(&obj, &["notebookId", "notebook_id"], "notebookId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let mut synth = req.clone();
            synth.query = format!("notebookId={nb}");
            handle_notes_list(&synth, ctx).await
        }
        "note_create" => handle_notes_create_obj(&obj, ctx).await,
        "note_update" => handle_notes_update_obj(&obj, ctx).await,
        "note_delete" => handle_notes_delete_obj(&obj, ctx).await,
        "labels_list" => {
            let nb = match req_str(&obj, &["notebookId", "notebook_id"], "notebookId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let mut synth = req.clone();
            synth.query = format!("notebookId={nb}");
            handle_labels_get(&synth, ctx).await
        }
        "label_mutate" => handle_labels_mutate_obj(&obj, ctx).await,
        "label_delete" | "labels_delete" => {
            obj.insert("op".to_string(), json!("delete"));
            obj.remove("operation");
            handle_labels_mutate_obj(&obj, ctx).await
        }
        "share_status" => {
            let nb = match req_str(&obj, &["notebookId", "notebook_id"], "notebookId") {
                Ok(v) => v,
                Err(r) => return r,
            };
            let mut synth = req.clone();
            synth.query = format!("notebookId={nb}");
            handle_share_status(&synth, ctx).await
        }
        "share_public" => handle_share_public_obj(&obj, ctx).await,
        "share_invite" => handle_share_invite_obj(&obj, ctx).await,
        "share_batch" => handle_share_batch_obj(&obj, ctx).await,
        "quota" | "usage" => {
            let profile = resolve_profile(&obj, None, ctx);
            let mut synth = req.clone();
            synth.query = format!("profile={profile}&includeTier=true");
            handle_quota(&synth, ctx).await
        }
        "sync_pull" => handle_sync_pull_obj(state, &obj, ctx).await,
        "sync_push" => handle_sync_push_obj(state, &obj, ctx).await,
        "batch" => handle_batch_obj(state, &obj, ctx).await,
        "batch_delete" => {
            obj.insert("op".to_string(), json!("delete"));
            obj.remove("operation");
            obj.remove("batchAction");
            obj.remove("batch_action");
            handle_batch_obj(state, &obj, ctx).await
        }
        "batch_studio" => {
            obj.insert("op".to_string(), json!("studio"));
            obj.remove("operation");
            obj.remove("batchAction");
            obj.remove("batch_action");
            handle_batch_obj(state, &obj, ctx).await
        }
        "pipeline" => handle_pipeline_obj(&obj, ctx).await,
        "pipeline_run_destructive" | "pipeline_run" => {
            obj.insert("op".to_string(), json!("run"));
            obj.remove("operation");
            obj.remove("pipelineAction");
            obj.remove("pipeline_action");
            handle_pipeline_obj(&obj, ctx).await
        }
        "cleanup_data" | "cleanup" => handle_cleanup_obj(&obj, ctx),
        "rpc_overrides" => {
            if obj.get("overrides").is_some()
                || obj.get("rpcs").is_some()
                || obj.get("bl").is_some()
                || obj.get("build_label_override").is_some()
            {
                let mut synth = req.clone();
                synth.body = serde_json::to_vec(&Value::Object(obj)).unwrap_or_default();
                handle_rpc_overrides_post(&synth, ctx)
            } else {
                handle_rpc_overrides_get(ctx)
            }
        }
        other => err_resp(
            400,
            "unknown_action",
            &format!("Unknown NotebookLM action '{other}'."),
            Some("Use GET /api/v5/notebooklm/status or a valid canonical action such as registry_list, notebook_list, ask, research_start, studio_create, quota, sync_pull, or sync_push."),
            false,
        ),
    }
}

// =============================================================================
// Tri-Target Bridge Parity Enrichment (honest, probe-derived `notebooklm_fusion` row)
// =============================================================================

type McpProbeCacheKey = (PathBuf, u64, u128);

fn mcp_probe_cache() -> &'static Mutex<HashMap<McpProbeCacheKey, Option<Vec<String>>>> {
    static CACHE: OnceLock<Mutex<HashMap<McpProbeCacheKey, Option<Vec<String>>>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn staged_omnia_binary_candidates(workspace_root: &Path) -> Vec<PathBuf> {
    let bin_name = if cfg!(windows) { "omnia.exe" } else { "omnia" };
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(parent) = exe.parent() {
            dirs.push(parent.to_path_buf());
        }
    }
    dirs.push(workspace_root.join("target").join("release"));
    if let Ok(td) = std::env::var("CARGO_TARGET_DIR") {
        let t = td.trim();
        if !t.is_empty() {
            dirs.push(PathBuf::from(t).join("release"));
        }
    }
    #[cfg(windows)]
    {
        dirs.push(PathBuf::from(r"D:\OmniaData\build\omnia-rust-native-release"));
        dirs.push(PathBuf::from(r"D:\OmniaData\build\omnia-rust-workspace\release"));
    }
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = dirs
        .into_iter()
        .map(|d| d.join(bin_name))
        .filter_map(|p| {
            let meta = fs::symlink_metadata(&p).ok()?;
            (meta.is_file() && !meta.file_type().is_symlink())
                .then(|| (meta.modified().unwrap_or(std::time::UNIX_EPOCH), p))
        })
        .collect();
    found.sort_by_key(|a| std::cmp::Reverse(a.0));
    found.into_iter().map(|(_, p)| p).collect()
}

/// Live-probes a staged `omnia --mcp` binary via newline-delimited JSON-RPC `tools/list`
/// (`initialize` + `tools/list`, stdin closed, 4s hard timeout). Returns the REAL tool names, or
/// `None` when the binary cannot be probed.
fn probe_mcp_tool_names(binary: &Path) -> Option<Vec<String>> {
    use std::io::{BufRead, BufReader, Write};
    use std::process::{Command, Stdio};

    let meta = fs::metadata(binary).ok()?;
    let mtime_ns = meta
        .modified()
        .ok()
        .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_nanos());
    let key: McpProbeCacheKey = (binary.to_path_buf(), meta.len(), mtime_ns);
    if let Some(hit) = mcp_probe_cache().lock().get(&key) {
        return hit.clone();
    }

    let mut cmd = Command::new(binary);
    cmd.arg("--mcp")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let result = (|| -> Option<Vec<String>> {
        let mut child = cmd.spawn().ok()?;
        let mut stdin = child.stdin.take()?;
        let stdout = child.stdout.take()?;
        let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2024-11-05","capabilities":{},"clientInfo":{"name":"omnia-studio-probe","version":"1"}}}"#;
        let list = r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#;
        let _ = writeln!(stdin, "{init}");
        let _ = writeln!(stdin, "{list}");
        drop(stdin);

        let (tx, rx) = std::sync::mpsc::channel::<Vec<String>>();
        std::thread::spawn(move || {
            for line in BufReader::new(stdout).lines().map_while(Result::ok) {
                let Ok(v) = serde_json::from_str::<Value>(line.trim()) else {
                    continue;
                };
                if v.get("id").and_then(Value::as_i64) == Some(2) {
                    let names: Vec<String> = v
                        .get("result")
                        .and_then(|r| r.get("tools"))
                        .and_then(Value::as_array)
                        .map(|a| {
                            a.iter()
                                .filter_map(|t| t.get("name").and_then(Value::as_str))
                                .map(ToString::to_string)
                                .collect()
                        })
                        .unwrap_or_default();
                    let _ = tx.send(names);
                    return;
                }
            }
        });
        let names = rx.recv_timeout(Duration::from_secs(4)).ok();
        let _ = child.kill();
        let _ = child.wait();
        names.filter(|n| !n.is_empty())
    })();
    mcp_probe_cache().lock().insert(key, result.clone());
    result
}

fn probe_omnia_mcp_tool_names(workspace_root: &Path) -> Option<Vec<String>> {
    staged_omnia_binary_candidates(workspace_root)
        .iter()
        .find_map(|bin| probe_mcp_tool_names(bin))
}

fn version_at_least(raw: &str, major: u64, minor: u64) -> bool {
    let mut it = raw
        .trim()
        .trim_start_matches('v')
        .split('.')
        .map(|p| p.split(|c: char| !c.is_ascii_digit()).next().unwrap_or("").parse::<u64>().ok());
    match (it.next().flatten(), it.next().flatten()) {
        (Some(a), Some(b)) => (a, b) >= (major, minor),
        _ => false,
    }
}

/// Enriches `probe_tri_target_bridge` output with the 13th `notebooklm_fusion` row using REAL
/// evidence only: the live `omnia --mcp` `tools/list` probe (never a forged `omnia_notebook`) and the
/// installed `agy-fast` plugin version (`>= 0.29.0` ships the 12th lazy tool `notebook_studio`).
pub(crate) fn enrich_tri_target_bridge_report(workspace_root: &Path, report: &mut Value) {
    let probed = probe_omnia_mcp_tool_names(workspace_root);
    let skill_present = workspace_root
        .join(".agents")
        .join("skills")
        .join("notebooklm-studio")
        .join("SKILL.md")
        .is_file();
    apply_notebooklm_fusion(report, probed, skill_present);
}

pub(crate) fn apply_notebooklm_fusion(
    report: &mut Value,
    probed_omnia_tools: Option<Vec<String>>,
    skill_present: bool,
) {
    let Some(root) = report.as_object_mut() else {
        return;
    };

    // 1. Omnia pillar: replace the static list ONLY with the live-probed `tools/list` result.
    let mut omnia_count = 0usize;
    let mut omnia_has_notebook_tool = false;
    let probe_source = if probed_omnia_tools.is_some() {
        "live_tools_list"
    } else {
        "static_probe_unverified"
    };
    if let Some(omnia) = root.get_mut("omnia").and_then(Value::as_object_mut) {
        if let Some(names) = probed_omnia_tools {
            omnia.insert("mcpTools".to_string(), json!(names));
        }
        if let Some(arr) = omnia.get("mcpTools").and_then(Value::as_array) {
            omnia_count = arr.len();
            omnia_has_notebook_tool = arr.iter().any(|v| v.as_str() == Some("omnia_notebook"));
        }
        omnia.insert("mcpToolsCount".to_string(), json!(omnia_count));
        omnia.insert("mcpToolsProbe".to_string(), json!(probe_source));
    }

    // 2. agy-fast pillar: version-derived lazy tool count (`>= 0.29.0` => 12 incl. `notebook_studio`).
    let mut agy_installed = false;
    let mut agy_count = 0usize;
    if let Some(af) = root.get_mut("agyFast").and_then(Value::as_object_mut) {
        agy_installed = af.get("installed").and_then(Value::as_bool).unwrap_or(false);
        let prev = af
            .get("mcpToolsParityCount")
            .and_then(Value::as_u64)
            .and_then(|n| usize::try_from(n).ok())
            .unwrap_or(0);
        let version_ok = af
            .get("version")
            .and_then(Value::as_str)
            .is_some_and(|v| version_at_least(v, 0, 29));
        agy_count = if agy_installed && version_ok {
            prev.max(12)
        } else {
            prev
        };
        af.insert("mcpToolsParityCount".to_string(), json!(agy_count));
        af.insert(
            "mcpToolsProbe".to_string(),
            json!("plugin_version_derived"),
        );
    }
    let agy_has_notebook_tool = agy_installed && agy_count >= 12;

    root.insert(
        "unifiedMcpToolsCount".to_string(),
        json!(omnia_count + agy_count),
    );
    root.insert(
        "mcpToolBreakdown".to_string(),
        json!({
            "omnia": omnia_count,
            "agyFastLazy": agy_count,
            "totalUnified": omnia_count + agy_count,
            "omniaNotebookToolDetected": omnia_has_notebook_tool,
            "agyFastNotebookStudioInferred": agy_has_notebook_tool,
            "omniaProbe": probe_source,
        }),
    );

    // 3. 13th parity matrix row (`notebooklm_fusion`) reflecting detected reality.
    if let Some(matrix) = root.get_mut("parityMatrix").and_then(Value::as_array_mut) {
        if !matrix
            .iter()
            .any(|row| row.get("capability").and_then(Value::as_str) == Some("notebooklm_fusion"))
        {
            matrix.push(json!({
                "capability": "notebooklm_fusion",
                "omnia": omnia_has_notebook_tool,
                "agyFast": agy_has_notebook_tool,
                "antigravity": skill_present,
                "notes": format!(
                    "omnia_notebook MCP tool detected={omnia_has_notebook_tool} ({probe_source}); notebook_studio inferred from agy-fast version={agy_has_notebook_tool}; {omnia_count} Omnia + {agy_count} agy-fast = {} MCP tools; Studio HTTP /api/v5/notebooklm/* live",
                    omnia_count + agy_count
                ),
            }));
        }
        // Recompute parityScore consistently across all rows (3 cells per row).
        let total_cells = matrix.len() * 3;
        let active_cells: usize = matrix
            .iter()
            .map(|r| {
                usize::from(r.get("omnia").and_then(Value::as_bool).unwrap_or(false))
                    + usize::from(r.get("agyFast").and_then(Value::as_bool).unwrap_or(false))
                    + usize::from(r.get("antigravity").and_then(Value::as_bool).unwrap_or(false))
            })
            .sum();
        if let Some(score) = ((active_cells * 100) + (total_cells / 2)).checked_div(total_cells) {
            root.insert("parityScore".to_string(), json!(score.min(100)));
        }
    }
}


// =============================================================================
// Unit & Route Tests
// =============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::StudioConfig;
    use omnia_notebook::remote::InMemoryKeyProvider;
    use std::collections::BTreeMap;
    use std::sync::atomic::{AtomicU64, Ordering};

    fn make_test_env() -> (Arc<StudioState>, NotebookLmContext, PathBuf) {
        static CTR: AtomicU64 = AtomicU64::new(1);
        let id = CTR.fetch_add(1, Ordering::Relaxed);
        let tmp = std::env::temp_dir().join(format!(
            "omnia-studio-nlm-test-{}-{id}",
            std::process::id()
        ));
        let ws = tmp.join("ws");
        let ui = tmp.join("ui");
        let nlm_home = tmp.join("nlm-home");
        let dl_root = tmp.join("downloads");
        fs::create_dir_all(&ws).unwrap();
        fs::create_dir_all(&ui).unwrap();
        fs::create_dir_all(&nlm_home).unwrap();
        fs::create_dir_all(&dl_root).unwrap();

        let cfg = StudioConfig {
            host: "127.0.0.1".to_string(),
            port: 0,
            workspace_root: ws,
            ui_root: ui,
            db_path: None,
            runtime_url: None,
            runtime_timeout: Duration::from_millis(500),
            rollback_root: tmp.join("rollback"),
            ..StudioConfig::default()
        };
        let state = Arc::new(StudioState::new(cfg).unwrap());
        let ctx = NotebookLmContext {
            home_dir: nlm_home,
            key_provider: Arc::new(InMemoryKeyProvider::new()),
            base_url_override: None,
            rotate_url_override: None,
            download_root_override: Some(dl_root),
            tool_filter_override: None,
        };
        (state, ctx, tmp)
    }

    fn make_req(method: &str, path: &str, query: &str, body: Value) -> HttpRequest {
        let raw_body = if body.is_null() {
            Vec::new()
        } else {
            serde_json::to_vec(&body).unwrap()
        };
        HttpRequest {
            method: method.to_string(),
            target: if query.is_empty() {
                path.to_string()
            } else {
                format!("{path}?{query}")
            },
            path: path.to_string(),
            query: query.to_string(),
            headers: BTreeMap::new(),
            cookie_header_count: 0,
            body: raw_body,
        }
    }

    fn json_body(resp: &HttpResponse) -> Value {
        serde_json::from_slice(&resp.body).unwrap()
    }

    #[tokio::test]
    async fn status_and_405_method_enforcement_work_cleanly() {
        let (state, ctx, tmp) = make_test_env();
        let resp = dispatch_with_context(
            &state,
            &make_req("GET", "/api/v5/notebooklm/status", "", Value::Null),
            &ctx,
        )
        .await;
        assert_eq!(resp.status, 200);
        let body = json_body(&resp);
        assert_eq!(body["ok"], true);
        assert_eq!(body["activeProfile"], "default");
        assert_eq!(body["registryCount"], 0);
        assert_eq!(body["circuitBreaker"]["state"], "closed");
        assert_eq!(body["rpcOverridesLoaded"], 0);
        assert_eq!(body["replaySafeRpcCount"], 14);

        // Wrong verb on known route returns 405 Method Not Allowed
        let bad_verb = dispatch_with_context(
            &state,
            &make_req("DELETE", "/api/v5/notebooklm/status", "", Value::Null),
            &ctx,
        )
        .await;
        assert_eq!(bad_verb.status, 405);
        assert_eq!(json_body(&bad_verb)["code"], "method_not_allowed");

        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn registry_crud_search_and_alias_fast_path_roundtrip() {
        let (state, ctx, tmp) = make_test_env();

        // Add entry
        let add = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/registry",
                "",
                json!({
                    "action": "add",
                    "name": "Rust Protocol Architecture",
                    "url": "https://notebook.google.com/notebook/11111111-1111-4111-8111-111111111111",
                    "description": "Wire specs and batchexecute parsing",
                    "topics": ["rust", "batchexecute"],
                    "tags": ["core"]
                }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(add.status, 200);
        let add_j = json_body(&add);
        assert_eq!(add_j["ok"], true);
        let entry_id = add_j["entry"]["id"].as_str().unwrap().to_string();
        assert_eq!(
            add_j["entry"]["remoteId"],
            "11111111-1111-4111-8111-111111111111"
        );

        // Set alias & resolve alias + UUID fast-path
        let alias_set = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/registry",
                "",
                json!({ "action": "alias_set", "id": entry_id, "alias": "proto" }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(alias_set.status, 200);
        assert_eq!(
            json_body(&alias_set)["aliases"]["proto"],
            "11111111-1111-4111-8111-111111111111"
        );

        let resolve_alias = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/registry",
                "",
                json!({ "action": "alias_resolve", "input": "proto" }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(resolve_alias.status, 200);
        assert_eq!(
            json_body(&resolve_alias)["resolvedId"],
            "11111111-1111-4111-8111-111111111111"
        );
        assert_eq!(json_body(&resolve_alias)["isUuidFast"], false);

        let resolve_uuid = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/registry",
                "",
                json!({ "action": "alias_resolve", "input": "22222222-2222-4222-8222-222222222222" }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(resolve_uuid.status, 200);
        assert_eq!(json_body(&resolve_uuid)["isUuidFast"], true);

        // Search via POST and GET
        let search = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/registry",
                "",
                json!({ "action": "search", "query": "batchexecute" }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(search.status, 200);
        assert_eq!(json_body(&search)["count"], 1);

        // Update + Select + Remove
        let upd = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/registry",
                "",
                json!({ "action": "update", "id": entry_id, "name": "Rust Wire Specs" }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(upd.status, 200);
        assert_eq!(json_body(&upd)["entry"]["name"], "Rust Wire Specs");

        let sel = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/registry",
                "",
                json!({ "action": "select", "id": entry_id }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(sel.status, 200);
        assert_eq!(json_body(&sel)["activeId"], entry_id);

        let rem = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/registry",
                "",
                json!({ "action": "remove", "id": entry_id }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(rem.status, 200);
        assert_eq!(json_body(&rem)["removed"], true);
        assert_eq!(json_body(&rem)["entries"].as_array().unwrap().len(), 0);

        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn confirm_gate_denies_without_confirm_true_and_unknown_action_returns_400() {
        let (state, ctx, tmp) = make_test_env();

        // Studio create without confirm: true -> 403 CONFIRMATION_REQUIRED
        let studio_no_confirm = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/studio/create",
                "",
                json!({ "notebookId": "11111111-1111-4111-8111-111111111111", "kind": "audio_overview" }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(studio_no_confirm.status, 403);
        assert_eq!(json_body(&studio_no_confirm)["code"], "CONFIRMATION_REQUIRED");

        // Studio delete without confirm: true -> 403
        let studio_del = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/studio/delete",
                "",
                json!({ "artifactId": "art-1", "confirm": false }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(studio_del.status, 403);
        assert_eq!(json_body(&studio_del)["code"], "CONFIRMATION_REQUIRED");

        // Studio revise without confirm: true -> 403
        let studio_rev = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/studio/revise",
                "",
                json!({ "artifactId": "art-1", "revisions": [{ "slideIndex": 1, "instruction": "Tighten title" }] }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(studio_rev.status, 403);
        assert_eq!(json_body(&studio_rev)["code"], "CONFIRMATION_REQUIRED");

        // Notebook delete without confirm: true -> 403
        let nb_del = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/notebooks/delete",
                "",
                json!({ "notebookId": "11111111-1111-4111-8111-111111111111" }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(nb_del.status, 403);
        assert_eq!(json_body(&nb_del)["code"], "CONFIRMATION_REQUIRED");

        // Source delete & sync-drive without confirm: true -> 403
        let src_del = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/sources/delete",
                "",
                json!({ "sourceId": "src-1" }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(src_del.status, 403);

        let src_sync = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/sources/sync-drive",
                "",
                json!({ "sourceId": "src-1" }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(src_sync.status, 403);

        // Cleanup without confirm: true -> 403
        let cleanup_denied = dispatch_with_context(
            &state,
            &make_req("POST", "/api/v5/notebooklm/cleanup", "", json!({})),
            &ctx,
        )
        .await;
        assert_eq!(cleanup_denied.status, 403);

        // Generic action unknown -> 400
        let unknown = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/action",
                "",
                json!({ "action": "definitely_not_a_real_action" }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(unknown.status, 400);
        assert_eq!(json_body(&unknown)["code"], "unknown_action");

        // ToolProfile minimal blocks studio_create -> 403 TOOL_PROFILE_BLOCKED
        let profile_blocked = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/action",
                "",
                json!({ "action": "studio_create", "profile": "minimal", "confirm": true }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(profile_blocked.status, 403);
        assert_eq!(json_body(&profile_blocked)["code"], "TOOL_PROFILE_BLOCKED");

        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn save_tokens_validates_cookies_never_leaks_secrets_and_doctor_login_work() {
        let (state, ctx, tmp) = make_test_env();

        // Incomplete cookies -> 400 listing only missing names, never raw values
        let bad = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/auth/save-tokens",
                "",
                json!({
                    "profile": "work",
                    "cookies": "SID=DUMMY_SID_SECRET_VAL_12345"
                }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(bad.status, 400);
        assert_eq!(json_body(&bad)["code"], "missing_required_cookies");
        let bad_raw = String::from_utf8_lossy(&bad.body);
        assert!(!bad_raw.contains("DUMMY_SID_SECRET_VAL_12345"));

        // Valid 5 cookies -> 200 encrypted via CredentialVault, 0 raw cookies or CSRF in response
        let good = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/auth/save-tokens",
                "",
                json!({
                    "profile": "work",
                    "cookies": [
                        { "name": "SID", "value": "RAW_SID_SECRET_ALPHA=1", "domain": ".google.com" },
                        { "name": "HSID", "value": "RAW_HSID_SECRET_BETA", "domain": ".google.com" },
                        { "name": "SSID", "value": "RAW_SSID_SECRET_GAMMA", "domain": ".google.com" },
                        { "name": "APISID", "value": "RAW_APISID_SECRET_DELTA", "domain": ".google.com" },
                        { "name": "SAPISID", "value": "RAW_SAPISID_SECRET_EPS", "domain": ".google.com" }
                    ],
                    "csrfToken": "RAW_SNLM0E_SECRET_TOKEN",
                    "sessionId": "RAW_FDRFJE_SESSION_999"
                }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(good.status, 200);
        let good_raw = String::from_utf8_lossy(&good.body);
        for (idx, marker) in [
            "RAW_SID_SECRET_ALPHA",
            "RAW_HSID_SECRET_BETA",
            "RAW_SSID_SECRET_GAMMA",
            "RAW_APISID_SECRET_DELTA",
            "RAW_SAPISID_SECRET_EPS",
            "RAW_SNLM0E_SECRET_TOKEN",
            "RAW_FDRFJE_SESSION_999",
        ]
        .iter()
        .enumerate()
        {
            assert!(
                !good_raw.contains(marker),
                "leaked synthetic fixture marker #{idx} in response!"
            );
        }
        let good_j = json_body(&good);
        assert_eq!(good_j["ok"], true);
        assert_eq!(good_j["profile"], "work");
        assert_eq!(good_j["requiredCookiesPresent"], true);
        assert_eq!(good_j["storageMode"], "protected");

        // Auth login returns honest non-bypass VisibleHandoffTicket
        let login = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/auth/login",
                "",
                json!({ "profile": "work", "reason": "captcha challenge encountered" }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(login.status, 200);
        let login_j = json_body(&login);
        assert_eq!(login_j["status"], "captcha_blocked");
        assert_eq!(login_j["ticket"]["executionMode"], MANUAL_VISIBLE_BROWSER_ONLY);
        assert_eq!(login_j["ticket"]["autoSolvePermitted"], false);

        // Auth doctor on unconfigured profile returns 4 canonical lanes cleanly
        let doc = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/auth/doctor",
                "",
                json!({ "profile": "fresh_unconfigured" }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(doc.status, 200);
        let doc_j = json_body(&doc);
        assert_eq!(doc_j["diagnosisCode"], "not_configured");
        assert_eq!(doc_j["lanes"].as_array().unwrap().len(), 4);

        let _ = fs::remove_dir_all(tmp);
    }

    #[test]
    fn ok_sanitized_strips_local_path_fields_and_redacts_secrets() {
        let resp = ok_sanitized(json!({
            "ok": true,
            "local_path": "C:\\Users\\secret\\file.pdf",
            "absPath": "/home/secret/file.pdf",
            "filePath": "D:\\private\\doc.md",
            "cookies": "SID=NEVER_EMIT",
            "csrfToken": "SNLM0E_NEVER_EMIT",
            "nested": {
                "disk_path": "C:\\temp\\x",
                "note": "Authorization: Bearer sk-test-secret-token-1234567890"
            }
        }));
        let body = json_body(&resp);
        assert!(body.get("local_path").is_none());
        assert!(body.get("absPath").is_none());
        assert!(body.get("filePath").is_none());
        assert!(body.get("cookies").is_none());
        assert!(body.get("csrfToken").is_none());
        assert!(body["nested"].get("disk_path").is_none());
        let raw = String::from_utf8_lossy(&resp.body);
        assert!(!raw.contains("NEVER_EMIT"));
        assert!(!raw.contains("sk-test-secret-token-1234567890"));
    }

    fn sample_bridge_report(agy_version: &str, agy_installed: bool) -> Value {
        json!({
            "status": "ok",
            "omnia": {
                "mcpTools": ["omni_search_skills", "omnia_context_kernel"],
                "mcpToolsCount": 2
            },
            "agyFast": {
                "installed": agy_installed,
                "version": agy_version,
                "mcpToolsParityCount": 11
            },
            "antigravity": { "globalSkillsCount": 27 },
            "parityMatrix": [
                { "capability": "skill_routing", "omnia": true, "agyFast": true, "antigravity": true, "notes": "" }
            ],
            "parityScore": 100
        })
    }

    #[test]
    fn tri_target_enrichment_never_forges_omnia_notebook_and_reflects_probe_results() {
        // 1. Probe unavailable: the static tool list is NOT padded with `omnia_notebook`.
        let mut unprobed = sample_bridge_report("0.29.0", true);
        apply_notebooklm_fusion(&mut unprobed, None, false);
        assert_eq!(unprobed["omnia"]["mcpToolsCount"], 2);
        assert!(!unprobed["omnia"]["mcpTools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v.as_str() == Some("omnia_notebook")));
        assert_eq!(unprobed["omnia"]["mcpToolsProbe"], "static_probe_unverified");
        assert_eq!(unprobed["mcpToolBreakdown"]["omniaNotebookToolDetected"], false);
        assert_eq!(unprobed["agyFast"]["mcpToolsParityCount"], 12);
        assert_eq!(unprobed["mcpToolBreakdown"]["totalUnified"], 14);
        let m = unprobed["parityMatrix"].as_array().unwrap();
        assert_eq!(m.len(), 2);
        assert_eq!(m[1]["capability"], "notebooklm_fusion");
        assert_eq!(m[1]["omnia"], false);
        assert_eq!(m[1]["agyFast"], true);
        assert_eq!(m[1]["antigravity"], false);

        // 2. Live probe reports the 16th tool: row + counts reflect the real `tools/list`.
        let mut tools: Vec<String> = (0..15).map(|i| format!("tool_{i}")).collect();
        tools.push("omnia_notebook".to_string());
        let mut probed = sample_bridge_report("0.29.0", true);
        apply_notebooklm_fusion(&mut probed, Some(tools), true);
        assert_eq!(probed["omnia"]["mcpToolsCount"], 16);
        assert_eq!(probed["omnia"]["mcpToolsProbe"], "live_tools_list");
        assert_eq!(probed["mcpToolBreakdown"]["totalUnified"], 28);
        let m = probed["parityMatrix"].as_array().unwrap();
        assert_eq!(m[1]["omnia"], true);
        assert_eq!(m[1]["agyFast"], true);
        assert_eq!(m[1]["antigravity"], true);

        // 3. Older agy-fast (< 0.29.0) is NOT credited with the 12th tool.
        let mut old = sample_bridge_report("0.28.0", true);
        apply_notebooklm_fusion(&mut old, None, false);
        assert_eq!(old["agyFast"]["mcpToolsParityCount"], 11);
        assert_eq!(old["parityMatrix"][1]["agyFast"], false);
    }

    #[test]
    fn confirm_is_strict_boolean_and_tool_profile_only_narrows() {
        let s = |v: Value| strict_confirm(v.as_object().unwrap());
        assert!(s(json!({ "confirm": true })));
        for bad in [json!("true"), json!("1"), json!("yes"), json!(1), json!(false), Value::Null] {
            assert!(!s(json!({ "confirm": bad })));
        }
        assert!(!s(json!({})));

        // Operator policy `minimal`: caller `full`/`standard` can NEVER escalate.
        let env_min = ToolProfileFilter::new(ToolProfile::Minimal, std::iter::empty::<String>());
        let eff = effective_tool_filter(env_min.clone(), Some("full")).unwrap();
        assert_eq!(eff.profile, ToolProfile::Minimal);
        let eff = effective_tool_filter(env_min, Some("standard")).unwrap();
        assert_eq!(eff.profile, ToolProfile::Minimal);
        // Caller can narrow `full` -> `minimal`, and invalid names are rejected.
        let env_full = ToolProfileFilter::new(ToolProfile::Full, ["studio_create".to_string()]);
        let eff = effective_tool_filter(env_full.clone(), Some("minimal")).unwrap();
        assert_eq!(eff.profile, ToolProfile::Minimal);
        assert!(eff.disabled_actions.contains("studio_create"));
        assert!(effective_tool_filter(env_full, Some("godmode")).is_err());
    }

    #[test]
    fn rpc_override_validation_rejects_collisions_and_bad_charset() {
        // Own-ID rewrite is fine; unknown keys are ignored (not errors).
        assert!(matches!(
            validate_rpc_override("RPC_LIST_NOTEBOOKS", "wXbhsf"),
            Ok(Some((k, v))) if k == "RPC_LIST_NOTEBOOKS" && v == "wXbhsf"
        ));
        assert!(matches!(validate_rpc_override("RPC_DOES_NOT_EXIST", "abc123"), Ok(None)));
        assert!(validate_rpc_override("RPC_LIST_NOTEBOOKS", "bad id!").is_err());
        assert!(validate_rpc_override("RPC_LIST_NOTEBOOKS", "").is_err());
        // Collision: rebranding LIST_NOTEBOOKS to the built-in ID of the destructive notebook delete.
        let delete_id = RPC_METHOD_SPECS
            .iter()
            .find(|s| s.key == "RPC_DELETE_NOTEBOOK")
            .map(|s| s.default_id)
            .unwrap();
        let err = validate_rpc_override("RPC_LIST_NOTEBOOKS", delete_id).unwrap_err();
        assert!(err.contains("collides"));
    }

    #[test]
    fn base_host_validation_only_accepts_official_notebooklm_hosts() {
        let (_state, ctx, tmp) = make_test_env();
        for ok in ["notebook.google.com", "https://notebooklm.google.com/", "vertexaisearch.cloud.google.com"] {
            assert!(validated_base_url(ok, &ctx).is_ok(), "{ok}");
        }
        for bad in [
            "evil.example.com",
            "http://notebook.google.com",
            "https://notebook.google.com@evil.example.com",
            "https://evil.example.com/?x=notebook.google.com",
            "file:///etc/passwd",
            "https://evil.example.com#notebook.google.com",
        ] {
            assert!(validated_base_url(bad, &ctx).is_err(), "{bad}");
        }
        let _ = fs::remove_dir_all(tmp);
    }

    #[test]
    fn slide_revisions_require_explicit_one_based_index() {
        let good = json!({ "revisions": [{ "slideIndex": 3, "instruction": "Shorten" }] });
        assert_eq!(
            parse_slide_revisions(good.as_object().unwrap()).unwrap(),
            vec![(2usize, "Shorten".to_string())]
        );
        for bad in [
            json!({ "revisions": [{ "instruction": "No index" }] }),
            json!({ "revisions": [{ "slideIndex": 0, "instruction": "Zero" }] }),
            json!({ "revisions": [[0, "Zero pair"]] }),
        ] {
            let resp = parse_slide_revisions(bad.as_object().unwrap()).unwrap_err();
            assert_eq!(resp.status, 400);
        }
    }

    #[tokio::test]
    async fn strict_confirm_pipeline_labels_share_and_nested_error_envelope() {
        let (state, ctx, tmp) = make_test_env();

        // String "true" is NOT confirmation (strict JSON boolean only) and error is nested.
        let denied = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/studio/create",
                "",
                json!({ "notebookId": "11111111-1111-4111-8111-111111111111", "kind": "quiz", "confirm": "true" }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(denied.status, 403);
        let dj = json_body(&denied);
        assert_eq!(dj["ok"], false);
        assert_eq!(dj["error"]["code"], "CONFIRMATION_REQUIRED");
        assert!(dj["error"]["message"].is_string());
        assert_eq!(dj["error"]["retryable"], false);
        assert_eq!(dj["code"], "CONFIRMATION_REQUIRED");

        // Pipeline `run` is ALWAYS gated (even with `destructive:false`) and never fakes success.
        for body in [
            json!({ "op": "run", "notebookId": "n", "destructive": false, "studio": false }),
            json!({ "op": "run", "notebookId": "n", "confirm": "yes" }),
        ] {
            let r = dispatch_with_context(
                &state,
                &make_req("POST", "/api/v5/notebooklm/pipeline", "", body),
                &ctx,
            )
            .await;
            assert_eq!(r.status, 403);
            assert_eq!(json_body(&r)["error"]["code"], "CONFIRMATION_REQUIRED");
        }
        let confirmed = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/pipeline",
                "",
                json!({ "op": "run", "notebookId": "n", "confirm": true }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(confirmed.status, 501);
        assert_eq!(json_body(&confirmed)["error"]["code"], "not_implemented");
        let listed = dispatch_with_context(
            &state,
            &make_req("POST", "/api/v5/notebooklm/pipeline", "", json!({ "op": "list" })),
            &ctx,
        )
        .await;
        assert_eq!(listed.status, 200);
        assert_eq!(json_body(&listed)["pipelines"].as_array().unwrap().len(), 0);

        // Public sharing (enable) and label deletion require strict confirm.
        let share = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/share/public",
                "",
                json!({ "notebookId": "11111111-1111-4111-8111-111111111111", "isPublic": true }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(share.status, 403);
        let labels = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/labels/mutate",
                "",
                json!({ "notebookId": "11111111-1111-4111-8111-111111111111", "op": "delete", "labelIds": ["l1"] }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(labels.status, 403);

        // Untrusted baseHost never reaches the handoff instructions.
        let login = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/auth/login",
                "",
                json!({ "profile": "work", "baseHost": "https://evil.example.com" }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(login.status, 400);
        assert_eq!(json_body(&login)["error"]["code"], "invalid_base_host");

        // Non-merge-destroying rpc-overrides: second POST merges, collision rejected, replace works.
        let first = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/rpc-overrides",
                "",
                json!({ "overrides": { "RPC_LIST_NOTEBOOKS": "wXbhsf" } }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(first.status, 200);
        let second = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/rpc-overrides",
                "",
                json!({ "bl": "boq_test_label", "overrides": { "RPC_GET_NOTEBOOK": "rLM1Ne" } }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(second.status, 200);
        let sj = json_body(&second);
        assert_eq!(sj["stored"]["RPC_LIST_NOTEBOOKS"], "wXbhsf");
        assert_eq!(sj["stored"]["RPC_GET_NOTEBOOK"], "rLM1Ne");
        let on_disk: Value =
            serde_json::from_str(&fs::read_to_string(ctx.home_dir.join("rpc_overrides.json")).unwrap())
                .unwrap();
        assert_eq!(on_disk["build_label_override"], "boq_test_label");
        assert!(on_disk["overrides"].is_object());
        let collision = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/rpc-overrides",
                "",
                json!({ "overrides": { "RPC_LIST_NOTEBOOKS": "WWINqb" } }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(collision.status, 400);
        assert_eq!(json_body(&collision)["error"]["code"], "invalid_rpc_override");
        let replaced = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/rpc-overrides",
                "",
                json!({ "replace": true, "overrides": { "RPC_GET_NOTEBOOK": "rLM1Ne" } }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(replaced.status, 200);
        let rj = json_body(&replaced);
        assert!(rj["stored"].get("RPC_LIST_NOTEBOOKS").is_none());
        assert_eq!(rj["stored"]["RPC_GET_NOTEBOOK"], "rLM1Ne");

        let _ = fs::remove_dir_all(tmp);
    }


    #[tokio::test]
    async fn rpc_overrides_ghsa92q4_and_url_scheme_guards_enforce_fail_closed() {
        let (state, ctx, tmp) = make_test_env();

        // Hot-patch rpc_overrides.json via POST and verify GET + status reflect loaded overrides
        let set_ov = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/rpc-overrides",
                "",
                json!({
                    "bl": "boq_labs-tailwind-frontend_20261130.01_p0",
                    "overrides": { "RPC_LIST_NOTEBOOKS": "wXbhsf" }
                }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(set_ov.status, 200);
        assert_eq!(json_body(&set_ov)["rpcOverridesLoaded"], 2);

        let st = dispatch_with_context(
            &state,
            &make_req("GET", "/api/v5/notebooklm/status", "", Value::Null),
            &ctx,
        )
        .await;
        assert_eq!(st.status, 200);
        assert_eq!(json_body(&st)["rpcOverridesLoaded"], 2);

        // Save valid cookies so client-backed guards run cleanly
        let saved = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/auth/save-tokens",
                "",
                json!({
                    "profile": "default",
                    "cookies": "SID=s1; HSID=h1; SSID=ss1; APISID=a1; SAPISID=sa1",
                    "csrfToken": "tok-csrf"
                }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(saved.status, 200);

        // Disallowed URL schemes fail closed BEFORE any RPC
        let bad_url = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/sources",
                "",
                json!({
                    "action": "url",
                    "notebookId": "11111111-1111-4111-8111-111111111111",
                    "url": "file:///C:/Windows/win.ini"
                }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(bad_url.status, 403);
        assert_eq!(json_body(&bad_url)["code"], "DISALLOWED_URL_SCHEME");

        // GHSA-92q4 sensitive dir / traversal & UNC path fail closed on studio/download
        let bad_dl = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/studio/download",
                "",
                json!({
                    "notebookId": "11111111-1111-4111-8111-111111111111",
                    "kind": "report",
                    "outputPath": "../../.ssh/authorized_keys"
                }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(bad_dl.status, 403);

        let unc_dl = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/studio/download",
                "",
                json!({
                    "notebookId": "11111111-1111-4111-8111-111111111111",
                    "kind": "audio",
                    "outputPath": r"\\evil-server\share\out.m4a"
                }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(unc_dl.status, 403);
        assert_eq!(json_body(&unc_dl)["code"], "DOWNLOAD_PATH_INVALID");

        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn loopback_mock_roundtrip_ask_quota_sync_pull_and_generic_action() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();

        let mock_task = tokio::spawn(async move {
            for _ in 0..12 {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 16384];
                    let n = sock.read(&mut buf).await.unwrap_or(0);
                    let raw = String::from_utf8_lossy(&buf[..n]);
                    let first = raw.lines().next().unwrap_or("");
                    let body = if first.contains("GenerateFreeFormStreamed") {
                        let chunk = json!([[
                            "wrb.fr",
                            null,
                            json!([["Rust WAL guarantees atomic commits [1].", null, ["srv-conv-99", "h", 1], null, [1]]]).to_string(),
                            null,
                            null,
                            null,
                            "generic"
                        ]]).to_string();
                        format!(")]}}'\n{}\n{}\n", chunk.len(), chunk)
                    } else if first.contains("rpcids=EylDcb") {
                        let payload = json!([null, [[null, null, null, null, 1, [1_800_000_000], 20.0, 80.0], [null, null, null, null, 2, [1_800_500_000], 10.0, 90.0]]]).to_string();
                        let frame = json!([["wrb.fr", "EylDcb", payload, null, null, null, "generic"]]).to_string();
                        format!(")]}}'\n{}\n{}\n", frame.len(), frame)
                    } else if first.contains("rpcids=ozz5Z") {
                        let payload = json!([["NOTEBOOKLM_TIER_PRO"]]).to_string();
                        let frame = json!([["wrb.fr", "ozz5Z", payload, null, null, null, "generic"]]).to_string();
                        format!(")]}}'\n{}\n{}\n", frame.len(), frame)
                    } else if first.contains("rpcids=rLM1Ne") {
                        let payload = json!([[
                            "Cloud Architecture Notebook",
                            [[["src-remote-1"], "Design Spec", [null, null, null, null, 4], [null, 2]]],
                            "11111111-1111-4111-8111-111111111111",
                            "📘",
                            null,
                            [1, false]
                        ]]).to_string();
                        let frame = json!([["wrb.fr", "rLM1Ne", payload, null, null, null, "generic"]]).to_string();
                        format!(")]}}'\n{}\n{}\n", frame.len(), frame)
                    } else if first.contains("rpcids=hizoJc") {
                        let payload = json!([
                            [["src-remote-1"], "Design Spec", [null, null, null, null, 4]],
                            null,
                            null,
                            [[[null, null, "Pure Rust WAL architecture with zero unsafe code."]]]
                        ]).to_string();
                        let frame = json!([["wrb.fr", "hizoJc", payload, null, null, null, "generic"]]).to_string();
                        format!(")]}}'\n{}\n{}\n", frame.len(), frame)
                    } else {
                        let frame = json!([["wrb.fr", "hPTbtc", "[]", null, null, null, "generic"]]).to_string();
                        format!(")]}}'\n{}\n{}\n", frame.len(), frame)
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });

        let (state, mut ctx, tmp) = make_test_env();
        ctx.base_url_override = Some(format!("http://{addr}"));

        // Save tokens with CSRF token so direct RPC calls hit the loopback mock immediately
        let save = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/auth/save-tokens",
                "",
                json!({
                    "profile": "default",
                    "baseHost": format!("http://{addr}"),
                    "cookies": "SID=s; HSID=h; SSID=ss; APISID=a; SAPISID=sa",
                    "csrfToken": "mock-csrf",
                    "sessionId": "12345"
                }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(save.status, 200);

        // 1. GET /api/v5/notebooklm/quota (EylDcb + ozz5Z)
        let quota = dispatch_with_context(
            &state,
            &make_req("GET", "/api/v5/notebooklm/quota", "includeTier=true", Value::Null),
            &ctx,
        )
        .await;
        assert_eq!(quota.status, 200);
        let qj = json_body(&quota);
        assert_eq!(qj["ok"], true);
        assert_eq!(qj["quota"]["fiveHourRemaining"], 80.0);
        assert_eq!(qj["quota"]["weeklyRemaining"], 90.0);
        assert_eq!(qj["quota"]["tier"], "NOTEBOOKLM_TIER_PRO");

        // 2. POST /api/v5/notebooklm/ask
        let ask = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/ask",
                "",
                json!({
                    "notebookId": "11111111-1111-4111-8111-111111111111",
                    "query": "How does WAL work?",
                    "sourceIds": ["src-remote-1"]
                }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(ask.status, 200);
        let aj = json_body(&ask);
        assert_eq!(aj["ok"], true);
        assert!(aj["answer"].as_str().unwrap().contains("Rust WAL"));
        assert_eq!(aj["conversationId"], "srv-conv-99");
        assert_eq!(aj["provenance"]["origin"], "notebooklm");
        assert_eq!(aj["provenance"]["trustLevel"], "untrusted_external_rag");

        // 3. POST /api/v5/notebooklm/sync/pull into local StudioState.notebooks SQLite
        let pull = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/sync/pull",
                "",
                json!({ "remoteNotebookId": "11111111-1111-4111-8111-111111111111" }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(pull.status, 200);
        let pj = json_body(&pull);
        assert_eq!(pj["ok"], true);
        assert_eq!(pj["sourcesPulled"], 1);
        let local_id = pj["localNotebookId"].as_str().unwrap();
        assert!(state.notebooks.get_notebook(local_id).is_ok());

        // 4. POST /api/v5/notebooklm/action generic dispatcher -> status
        let act = dispatch_with_context(
            &state,
            &make_req("POST", "/api/v5/notebooklm/action", "", json!({ "action": "status" })),
            &ctx,
        )
        .await;
        assert_eq!(act.status, 200);
        assert_eq!(json_body(&act)["ok"], true);
        assert_eq!(json_body(&act)["quota"]["tier"], "NOTEBOOKLM_TIER_PRO");

        mock_task.abort();
        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn sources_alias_and_five_generic_actions_enforce_profiles_and_confirm_gates() {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        use tokio::net::TcpListener;

        // `#45` #1: `route_action_name` classifies `action:"sources"` as read `source_list` (not `source_add`).
        let sources_req = make_req(
            "POST",
            "/api/v5/notebooklm/sources",
            "",
            json!({ "action": "sources", "notebookId": "11111111-1111-4111-8111-111111111111" }),
        );
        assert_eq!(route_action_name(&sources_req).as_deref(), Some("source_list"));

        // Spin up a minimal loopback mock for `rLM1Ne` so `sources` succeeds end-to-end under Standard.
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let mock_task = tokio::spawn(async move {
            for _ in 0..4 {
                let Ok((mut sock, _)) = listener.accept().await else {
                    break;
                };
                tokio::spawn(async move {
                    let mut buf = vec![0u8; 8192];
                    let _ = sock.read(&mut buf).await;
                    let payload = json!([[
                        "Standard Profile Notebook",
                        [[["src-std-1"], "Spec Doc", [null, null, null, null, 4], [null, 2]]],
                        "11111111-1111-4111-8111-111111111111",
                        "📘",
                        null,
                        [1, false]
                    ]])
                    .to_string();
                    let frame = json!([["wrb.fr", "rLM1Ne", payload, null, null, null, "generic"]]).to_string();
                    let body = format!(")]}}'\n{}\n{}\n", frame.len(), frame);
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                        body.len(),
                        body
                    );
                    let _ = sock.write_all(resp.as_bytes()).await;
                });
            }
        });

        let (state, mut ctx, tmp) = make_test_env();
        ctx.base_url_override = Some(format!("http://{addr}"));
        let save = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/auth/save-tokens",
                "",
                json!({
                    "profile": "default",
                    "baseHost": format!("http://{addr}"),
                    "cookies": "SID=s; HSID=h; SSID=ss; APISID=a; SAPISID=sa",
                    "csrfToken": "mock-csrf",
                    "sessionId": "12345"
                }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(save.status, 200);

        // Under ToolProfile::Standard, BOTH `/sources` and `/action` with `action:"sources"` return 200.
        let mut std_ctx = ctx.clone();
        std_ctx.tool_filter_override = Some(ToolProfileFilter::new(ToolProfile::Standard, []));

        let direct_sources = dispatch_with_context(&state, &sources_req, &std_ctx).await;
        assert_eq!(direct_sources.status, 200);
        assert_eq!(json_body(&direct_sources)["count"], 1);

        let action_sources = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/action",
                "",
                json!({ "action": "sources", "notebookId": "11111111-1111-4111-8111-111111111111" }),
            ),
            &std_ctx,
        )
        .await;
        assert_eq!(action_sources.status, 200);
        assert_eq!(json_body(&action_sources)["count"], 1);

        // `#45` #2: All 5 advertised actions are dispatched on `/action` (never `400 unknown_action`)
        // and enforce strict `confirm: true` + `ToolProfile` gates.
        for (act, extra) in [
            ("batch_delete", json!({ "notebookIds": ["11111111-1111-4111-8111-111111111111"] })),
            ("batch_studio", json!({ "notebookIds": ["11111111-1111-4111-8111-111111111111"], "kind": "report" })),
            ("pipeline_run_destructive", json!({ "pipelineId": "p1", "dry_run": true })),
            ("label_delete", json!({ "notebookId": "11111111-1111-4111-8111-111111111111", "labelIds": ["l1"] })),
        ] {
            let mut body = extra.as_object().unwrap().clone();
            body.insert("action".to_string(), json!(act));
            let denied = dispatch_with_context(
                &state,
                &make_req("POST", "/api/v5/notebooklm/action", "", Value::Object(body.clone())),
                &ctx,
            )
            .await;
            assert_eq!(denied.status, 403, "expected 403 confirm gate for {act}");
            assert_eq!(json_body(&denied)["error"]["code"], "CONFIRMATION_REQUIRED");

            // String `"true"` cannot bypass confirm gate either.
            body.insert("confirm".to_string(), json!("true"));
            let denied_str = dispatch_with_context(
                &state,
                &make_req("POST", "/api/v5/notebooklm/action", "", Value::Object(body.clone())),
                &ctx,
            )
            .await;
            assert_eq!(denied_str.status, 403, "string confirm must fail closed for {act}");

            // Under Standard profile, all 4 destructive actions are blocked by ToolProfile.
            body.insert("confirm".to_string(), json!(true));
            let blocked_std = dispatch_with_context(
                &state,
                &make_req("POST", "/api/v5/notebooklm/action", "", Value::Object(body)),
                &std_ctx,
            )
            .await;
            assert_eq!(blocked_std.status, 403, "Standard profile must block {act}");
            assert_eq!(json_body(&blocked_std)["error"]["code"], "TOOL_PROFILE_BLOCKED");
        }

        // Confirmed `pipeline_run_destructive` returns honest 501 `not_implemented`.
        let pipe_confirmed = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/action",
                "",
                json!({ "action": "pipeline_run_destructive", "confirm": true }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(pipe_confirmed.status, 501);
        assert_eq!(json_body(&pipe_confirmed)["error"]["code"], "not_implemented");

        // `source_upload` routes into upload validation (blocks UNC path with 403 `unc_path_blocked`,
        // NOT `400 unknown_action`) and is blocked by Standard profile.
        let upload_unc = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/action",
                "",
                json!({
                    "action": "source_upload",
                    "notebookId": "11111111-1111-4111-8111-111111111111",
                    "path": r"\\evil-host\share\doc.pdf"
                }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(upload_unc.status, 403);
        assert_eq!(json_body(&upload_unc)["error"]["code"], "unc_path_blocked");

        let upload_std = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/action",
                "",
                json!({
                    "action": "source_upload",
                    "notebookId": "11111111-1111-4111-8111-111111111111",
                    "path": "notes.md"
                }),
            ),
            &std_ctx,
        )
        .await;
        assert_eq!(upload_std.status, 403);
        assert_eq!(json_body(&upload_std)["error"]["code"], "TOOL_PROFILE_BLOCKED");

        mock_task.abort();
        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn build_label_charset_studio_revise_policy_and_base_host_path_rejection() {
        let (state, mut ctx, tmp) = make_test_env();

        // `#46` #2 low: `bl` / `bl_enterprise` must match `[A-Za-z0-9_.-]{1,128}`.
        for bad_body in [
            json!({ "bl": "boq_bad label" }),
            json!({ "bl": "boq/evil" }),
            json!({ "bl": "boq;drop" }),
            json!({ "bl": "a".repeat(129) }),
            json!({ "bl_enterprise": "ent:bad" }),
        ] {
            let r = dispatch_with_context(
                &state,
                &make_req("POST", "/api/v5/notebooklm/rpc-overrides", "", bad_body),
                &ctx,
            )
            .await;
            assert_eq!(r.status, 400);
            assert_eq!(json_body(&r)["error"]["code"], "invalid_build_label");
        }
        let ok_bl = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/rpc-overrides",
                "",
                json!({ "bl": "boq_labs-2026.11_p0", "bl_enterprise": "boq_ent-2026.11_p0" }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(ok_bl.status, 200);
        assert_eq!(json_body(&ok_bl)["blOverride"], "boq_labs-2026.11_p0");

        // `#46` #4a: `NOTEBOOKLM_DISABLED_TOOLS=studio_revise` blocks `kind:"slide_revise"` on
        // `/studio/create`, `/action` (`studio_create`), and `/action` (`batch_studio`).
        ctx.tool_filter_override = Some(ToolProfileFilter::new(
            ToolProfile::Full,
            ["studio_revise".to_string()],
        ));
        for (path, body) in [
            (
                "/api/v5/notebooklm/studio/create",
                json!({
                    "notebookId": "11111111-1111-4111-8111-111111111111",
                    "kind": "slide_revise",
                    "artifactId": "art-1",
                    "revisions": [{ "slideIndex": 1, "instruction": "Tighten" }],
                    "confirm": true
                }),
            ),
            (
                "/api/v5/notebooklm/action",
                json!({
                    "action": "studio_create",
                    "notebookId": "11111111-1111-4111-8111-111111111111",
                    "kind": "slide_revise",
                    "artifactId": "art-1",
                    "confirm": true
                }),
            ),
            (
                "/api/v5/notebooklm/action",
                json!({
                    "action": "batch_studio",
                    "notebookIds": ["11111111-1111-4111-8111-111111111111"],
                    "kind": "slide_revise",
                    "confirm": true
                }),
            ),
        ] {
            let r = dispatch_with_context(&state, &make_req("POST", path, "", body), &ctx).await;
            assert_eq!(r.status, 403, "expected studio_revise block on {path}");
            assert_eq!(json_body(&r)["error"]["code"], "TOOL_PROFILE_BLOCKED");
        }
        // Regular `report` kind on `/studio/create` is NOT falsely blocked by `studio_revise` disable.
        let report_no_confirm = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/studio/create",
                "",
                json!({ "notebookId": "11111111-1111-4111-8111-111111111111", "kind": "report" }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(report_no_confirm.status, 403);
        assert_eq!(
            json_body(&report_no_confirm)["error"]["code"],
            "CONFIRMATION_REQUIRED"
        );

        // `#46` #4b: `validated_base_url` rejects path suffixes (`/` and `\`) on bare hostnames.
        ctx.tool_filter_override = None;
        for bad_host in [
            "notebook.google.com/foo",
            "https://notebook.google.com/foo",
            "notebook.google.com\\foo",
            "https://notebooklm.google.com//",
            "https://user@notebooklm.google.com",
        ] {
            let r = dispatch_with_context(
                &state,
                &make_req(
                    "POST",
                    "/api/v5/notebooklm/auth/login",
                    "",
                    json!({ "profile": "work", "baseHost": bad_host }),
                ),
                &ctx,
            )
            .await;
            assert_eq!(r.status, 400, "expected invalid_base_host for {bad_host}");
            assert_eq!(json_body(&r)["error"]["code"], "invalid_base_host");
        }
        for good_host in ["notebooklm.google.com", "https://notebooklm.google.com/"] {
            let r = dispatch_with_context(
                &state,
                &make_req(
                    "POST",
                    "/api/v5/notebooklm/auth/login",
                    "",
                    json!({ "profile": "work", "baseHost": good_host }),
                ),
                &ctx,
            )
            .await;
            assert_eq!(r.status, 200, "expected valid official host for {good_host}");
        }

        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn audit3_auth_login_standard_resolve_profile_rpc_collisions_and_catalog_count() {
        let (state, mut ctx, tmp) = make_test_env();

        // Warning #9: GET /status and GET /rpc-overrides report canonical 45 unique active RPC IDs.
        let status_resp = dispatch_with_context(
            &state,
            &make_req("GET", "/api/v5/notebooklm/status", "", Value::Null),
            &ctx,
        )
        .await;
        assert_eq!(status_resp.status, 200);
        assert_eq!(json_body(&status_resp)["rpcCatalogCount"], 45);

        let ov_get = dispatch_with_context(
            &state,
            &make_req("GET", "/api/v5/notebooklm/rpc-overrides", "", Value::Null),
            &ctx,
        )
        .await;
        assert_eq!(ov_get.status, 200);
        assert_eq!(json_body(&ov_get)["rpcCatalogCount"], 45);

        // Error #4: `resolve_profile` prioritizes `accountProfile` / `data.profile` and never
        // treats a top-level ToolProfile enum (`minimal|standard|full`) as an account slug.
        assert_eq!(
            resolve_profile(
                json!({ "profile": "standard", "data": { "profile": "work" } })
                    .as_object()
                    .unwrap(),
                None,
                &ctx,
            ),
            "work"
        );
        assert_eq!(
            resolve_profile(
                json!({ "profile": "standard" }).as_object().unwrap(),
                None,
                &ctx,
            ),
            "default"
        );
        assert_eq!(
            resolve_profile(
                json!({ "profile": "minimal" }).as_object().unwrap(),
                None,
                &ctx,
            ),
            "default"
        );
        assert_eq!(
            resolve_profile(
                json!({ "accountProfile": "standard" }).as_object().unwrap(),
                None,
                &ctx,
            ),
            "standard"
        );

        // Error #5 + #4 end-to-end: `POST /auth/login` is ALLOWED under `ToolProfile::Standard`
        // (no self-block) and extracts `data.profile="work"` when top-level `profile="standard"`.
        ctx.tool_filter_override = Some(ToolProfileFilter::new(ToolProfile::Standard, []));
        let direct_login = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/auth/login",
                "",
                json!({ "profile": "standard", "data": { "profile": "work" } }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(direct_login.status, 200);
        assert_eq!(json_body(&direct_login)["profile"], "work");

        let action_login = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/action",
                "",
                json!({ "action": "auth_login", "profile": "standard", "data": { "profile": "work" } }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(action_login.status, 200);
        assert_eq!(json_body(&action_login)["profile"], "work");

        let enum_only_login = dispatch_with_context(
            &state,
            &make_req(
                "POST",
                "/api/v5/notebooklm/auth/login",
                "",
                json!({ "profile": "standard" }),
            ),
            &ctx,
        )
        .await;
        assert_eq!(enum_only_login.status, 200);
        assert_eq!(json_body(&enum_only_login)["profile"], "default");

        // Error #7: `POST /rpc-overrides` allows setting a key to its OWN default ID (including
        // shared dual-use `ozz5Z` for `RPC_ADD_SOURCE_V2` / `RPC_GET_ENTITLEMENT`), while rejecting
        // collision with ANY OTHER spec's built-in ID (both read and destructive).
        ctx.tool_filter_override = None;
        for own_pair in [
            json!({ "overrides": { "RPC_ADD_SOURCE_V2": "ozz5Z" } }),
            json!({ "overrides": { "RPC_GET_ENTITLEMENT": "ozz5Z" } }),
        ] {
            let r = dispatch_with_context(
                &state,
                &make_req("POST", "/api/v5/notebooklm/rpc-overrides", "", own_pair),
                &ctx,
            )
            .await;
            assert_eq!(r.status, 200);
        }
        for bad_pair in [
            json!({ "overrides": { "RPC_DELETE_NOTEBOOK": "wXbhsf" } }),
            json!({ "overrides": { "RPC_LIST_NOTEBOOKS": "WWINqb" } }),
            json!({ "overrides": { "RPC_LIST_NOTEBOOKS": "rLM1Ne" } }),
            json!({ "overrides": { "RPC_LIST_NOTEBOOKS": "ozz5Z" } }),
        ] {
            let r = dispatch_with_context(
                &state,
                &make_req("POST", "/api/v5/notebooklm/rpc-overrides", "", bad_pair),
                &ctx,
            )
            .await;
            assert_eq!(r.status, 400);
            assert_eq!(json_body(&r)["error"]["code"], "invalid_rpc_override");
        }

        let _ = fs::remove_dir_all(tmp);
    }
}
