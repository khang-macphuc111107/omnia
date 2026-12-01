//! Async `reqwest` [`RemoteNotebookClient`], uniform [`ConfirmGate`], bounded LRU
//! [`ConversationCache`] (fixing turn-1 `server_conv_id` KeyError), fail-closed 14-RPC
//! retry/backoff with `Retry-After`, layered auth recovery, and true chunked query streaming.

use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use uuid::Uuid;

use crate::error::NotebookError;
use crate::policy::{AuthChallengeCircuitBreaker, VisibleHandoffManager};
use crate::remote::auth::{
    cookies_for_base, format_cookie_header, AuthBundle, AuthManager,
};
use crate::remote::constants::{
    client_context_json, enterprise_path_prefix, is_enterprise_base_url, resolve_notebooklm_home,
    RpcCatalog, BATCHEXECUTE_PATH, CHAT_GOALS, CHAT_RESPONSE_LENGTHS, DEFAULT_RPC_TIMEOUT_SECS,
    ENTERPRISE_BATCHEXECUTE_SUFFIX, ENTERPRISE_QUERY_SUFFIX, ENV_BASE_URL,
    ENV_ENTERPRISE_LOCATION, ENV_ENTERPRISE_PROJECT_ID, ENV_HL, EXTENDED_TIMEOUT_SECS,
    OWNERSHIP_MINE, PERSONAL_BASE_URL, QUERY_PATH, RPC_CHECK_FRESHNESS, RPC_CREATE_NOTEBOOK,
    RPC_DELETE_CHAT_HISTORY, RPC_DELETE_NOTEBOOK, RPC_DELETE_SOURCE, RPC_GET_CONVERSATIONS,
    RPC_GET_CONVERSATION_TURNS, RPC_GET_NOTEBOOK, RPC_GET_SOURCE, RPC_GET_SOURCE_GUIDE,
    RPC_GET_SUMMARY, RPC_LIST_NOTEBOOKS, RPC_LIST_NOTEBOOKS_ENTERPRISE, RPC_RENAME_NOTEBOOK,
    RPC_RENAME_SOURCE, RPC_SYNC_DRIVE, SOURCE_STATUS_READY, SOURCE_TYPE_GOOGLE_DOCS,
    SOURCE_TYPE_GOOGLE_OTHER, SOURCE_TYPE_PDF, SOURCE_TYPE_WEB_PAGE, SOURCE_TYPE_WORD_DOC,
    SOURCE_TYPE_YOUTUBE, UPLOAD_PATH, USER_AGENT,
};
use crate::remote::crypto::{CredentialVault, DekKeyProvider};
use crate::remote::wire::{
    apply_ai_marker, build_batchexecute_body, extract_rpc_result, extract_text_from_blocks,
    parse_batchexecute_response, percent_encode_component, resolve_source_type_name,
    CitationReference, StreamedQueryAccumulator, StreamedQueryChunk, TrustProvenance, WireError,
};

// =============================================================================
// Uniform `ConfirmGate` (All Destructive & Quota-Consuming Operations)
// =============================================================================

/// Exhaustive set of destructive and quota-consuming actions guarded by [`ConfirmGate`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConfirmAction {
    NotebookDelete,
    SourceDelete,
    SourceSyncDrive,
    ChatDelete,
    StudioCreate,
    StudioDelete,
    StudioRevise,
    BatchDelete,
    BatchStudio,
    PipelineRunDestructive,
    ShareBatch,
    CleanupData,
    /// Enabling public (anyone-with-link) access on a notebook.
    SharePublic,
    /// Deleting one or more notebook source labels.
    LabelDelete,
}

impl ConfirmAction {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NotebookDelete => "notebook_delete",
            Self::SourceDelete => "source_delete",
            Self::SourceSyncDrive => "source_sync_drive",
            Self::ChatDelete => "chat_delete",
            Self::StudioCreate => "studio_create",
            Self::StudioDelete => "studio_delete",
            Self::StudioRevise => "studio_revise",
            Self::BatchDelete => "batch_delete",
            Self::BatchStudio => "batch_studio",
            Self::PipelineRunDestructive => "pipeline_run_destructive",
            Self::ShareBatch => "share_batch",
            Self::CleanupData => "cleanup_data",
            Self::SharePublic => "share_public",
            Self::LabelDelete => "label_delete",
        }
    }
}

/// Uniform fail-closed confirmation gate requiring explicit `confirm == true` for all
/// destructive and quota-consuming remote operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ConfirmGate {
    pub confirm: bool,
}

impl ConfirmGate {
    #[must_use]
    pub const fn confirmed() -> Self {
        Self { confirm: true }
    }

    #[must_use]
    pub const fn unconfirmed() -> Self {
        Self { confirm: false }
    }

    #[must_use]
    pub const fn from_bool(confirm: bool) -> Self {
        Self { confirm }
    }

    /// Fail closed with `CONFIRMATION_REQUIRED` when `self.confirm == false`.
    pub fn require(&self, action: ConfirmAction, target: &str) -> Result<(), NotebookError> {
        if self.confirm {
            return Ok(());
        }
        Err(NotebookError::PolicyBlocked {
            code: "CONFIRMATION_REQUIRED",
            reason: format!(
                "action '{}' on '{}' requires explicit confirm=true (destructive or quota-consuming operation)",
                action.as_str(),
                target
            ),
        })
    }
}

// =============================================================================
// Bounded LRU Conversation Cache (Fixes Turn-1 `server_conv_id` KeyError)
// =============================================================================

/// One cached Q&A turn for multi-turn follow-up queries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CachedConversationTurn {
    pub turn_number: usize,
    pub query: String,
    pub answer: String,
}

/// Telemetry snapshot of the bounded LRU conversation cache.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationCacheStats {
    pub conversations: usize,
    pub total_turns: usize,
    pub max_conversations: usize,
    pub max_turns_per_conversation: usize,
    pub max_chars_per_turn: usize,
}

/// Thread-safe bounded LRU conversation cache.
#[derive(Debug)]
pub struct ConversationCache {
    max_conversations: usize,
    max_turns_per_conversation: usize,
    max_chars_per_turn: usize,
    order: VecDeque<String>,
    entries: BTreeMap<String, Vec<CachedConversationTurn>>,
}

impl Default for ConversationCache {
    fn default() -> Self {
        Self::new(500, 50, 100_000)
    }
}

impl ConversationCache {
    #[must_use]
    pub fn new(
        max_conversations: usize,
        max_turns_per_conversation: usize,
        max_chars_per_turn: usize,
    ) -> Self {
        Self {
            max_conversations,
            max_turns_per_conversation,
            max_chars_per_turn,
            order: VecDeque::new(),
            entries: BTreeMap::new(),
        }
    }

    fn touch(&mut self, conv_id: &str) {
        if let Some(pos) = self.order.iter().position(|k| k == conv_id) {
            self.order.remove(pos);
        }
        self.order.push_back(conv_id.to_string());
    }

    /// Build Chrome's wire conversation history array:
    /// `[[answer, null, 2], [query, null, 1], ...]` in chronological order.
    pub fn build_wire_history(&mut self, conv_id: &str) -> Option<Value> {
        let turns = self.entries.get(conv_id)?.clone();
        if turns.is_empty() {
            return None;
        }
        self.touch(conv_id);
        let mut history = Vec::with_capacity(turns.len() * 2);
        for t in turns {
            history.push(json!([t.answer, null, 2]));
            history.push(json!([t.query, null, 1]));
        }
        Some(Value::Array(history))
    }

    /// Safely migrate a local turn-1 `client_conv_id` to the server-assigned `server_conv_id`.
    ///
    /// Fixes the upstream `KeyError` bug where turn 1 had not yet inserted `client_conv_id`
    /// into the cache before moving `server_conv_id` to MRU!
    pub fn migrate_conversation_id(&mut self, old_id: &str, server_id: &str) {
        if old_id == server_id || server_id.is_empty() {
            return;
        }
        if let Some(old_turns) = self.entries.remove(old_id) {
            if let Some(pos) = self.order.iter().position(|k| k == old_id) {
                self.order.remove(pos);
            }
            self.entries.insert(server_id.to_string(), old_turns);
            self.touch(server_id);
        } else if self.entries.contains_key(server_id) {
            self.touch(server_id);
        }
        // If neither `old_id` nor `server_id` exists yet (turn 1!), do nothing cleanly —
        // `record_turn(server_id, ...)` will insert it next.
    }

    /// Record a completed Q&A turn, enforcing per-turn truncation, per-conversation FIFO trim,
    /// and global LRU eviction.
    pub fn record_turn(&mut self, conv_id: &str, query: &str, answer: &str) -> usize {
        let truncated_answer = if self.max_chars_per_turn > 0
            && answer.chars().count() > self.max_chars_per_turn
        {
            answer.chars().take(self.max_chars_per_turn).collect()
        } else {
            answer.to_string()
        };

        if !self.entries.contains_key(conv_id) {
            if self.max_conversations > 0 && self.entries.len() >= self.max_conversations {
                if let Some(evicted) = self.order.pop_front() {
                    self.entries.remove(&evicted);
                }
            }
            self.entries.insert(conv_id.to_string(), Vec::new());
        }
        self.touch(conv_id);

        let list = self.entries.entry(conv_id.to_string()).or_default();
        let next_num = list.len() + 1;
        list.push(CachedConversationTurn {
            turn_number: next_num,
            query: query.to_string(),
            answer: truncated_answer,
        });

        if self.max_turns_per_conversation > 0 && list.len() > self.max_turns_per_conversation {
            let excess = list.len() - self.max_turns_per_conversation;
            list.drain(0..excess);
            for (idx, t) in list.iter_mut().enumerate() {
                t.turn_number = idx + 1;
            }
        }
        list.len()
    }

    pub fn get_turns(&mut self, conv_id: &str) -> Option<Vec<CachedConversationTurn>> {
        let turns = self.entries.get(conv_id)?.clone();
        self.touch(conv_id);
        Some(turns)
    }

    pub fn clear(&mut self, conv_id: &str) -> bool {
        if let Some(pos) = self.order.iter().position(|k| k == conv_id) {
            self.order.remove(pos);
        }
        self.entries.remove(conv_id).is_some()
    }

    #[must_use]
    pub fn stats(&self) -> ConversationCacheStats {
        ConversationCacheStats {
            conversations: self.entries.len(),
            total_turns: self.entries.values().map(Vec::len).sum(),
            max_conversations: self.max_conversations,
            max_turns_per_conversation: self.max_turns_per_conversation,
            max_chars_per_turn: self.max_chars_per_turn,
        }
    }
}

// =============================================================================
// Domain DTOs
// =============================================================================

/// Remote Notebook summary record parsed from `wXbhsf` / `rG2vCb` / `rLM1Ne`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteNotebook {
    pub id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub emoji: Option<String>,
    pub source_count: usize,
    pub sources: Vec<RemoteSourceSummary>,
    pub is_owned: bool,
    pub is_shared: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub created_at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub modified_at: Option<String>,
}

/// Lightweight source entry embedded inside notebook listings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteSourceSummary {
    pub id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_type: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_type_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drive_doc_id: Option<String>,
    pub can_sync: bool,
    pub status: i32,
}

/// AI-generated notebook summary + suggested questions (`VfAZjd`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteNotebookSummary {
    pub summary: String,
    pub suggested_topics: Vec<SuggestedTopic>,
    #[serde(rename = "_provenance")]
    pub provenance: TrustProvenance,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SuggestedTopic {
    pub question: String,
    pub prompt: String,
}

/// Full indexed text of a remote source (`hizoJc`) with paragraph + table flattening.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteSourceFulltext {
    pub source_id: String,
    pub title: String,
    pub source_type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    pub content: String,
    pub char_count: usize,
    #[serde(rename = "_provenance")]
    pub provenance: TrustProvenance,
}

/// AI source guide (`tr032e`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteSourceGuide {
    pub source_id: String,
    pub summary: String,
    pub keywords: Vec<String>,
    #[serde(rename = "_provenance")]
    pub provenance: TrustProvenance,
}

/// Result of a remote grounded query (`GenerateFreeFormStreamed`) with untrusted `_provenance`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RemoteQueryResponse {
    pub answer: String,
    pub raw_answer: String,
    pub thinking: String,
    pub conversation_id: String,
    pub sources_used: Vec<String>,
    pub citations: BTreeMap<usize, String>,
    pub references: Vec<CitationReference>,
    pub turn_number: usize,
    pub is_follow_up: bool,
    #[serde(rename = "_provenance")]
    pub provenance: TrustProvenance,
}

// =============================================================================
// Client Configuration & `RemoteNotebookClient`
// =============================================================================

/// Configuration for [`RemoteNotebookClient`].
#[derive(Debug, Clone)]
pub struct RemoteClientConfig {
    pub profile: String,
    pub home_dir: Option<PathBuf>,
    pub base_url_override: Option<String>,
    pub rotate_url_override: Option<String>,
    pub enterprise_location: Option<String>,
    pub enterprise_project_id: Option<String>,
    pub rpc_timeout: Duration,
    pub query_timeout: Duration,
    pub max_retries: u32,
    pub rate_limit_max_retries: u32,
    pub base_retry_delay_ms: u64,
    pub use_cdp_transport: bool,
    pub cdp_ws_url_override: Option<String>,
    pub apply_ai_marker_prefix: bool,
}

impl Default for RemoteClientConfig {
    fn default() -> Self {
        Self {
            profile: "default".to_string(),
            home_dir: None,
            base_url_override: None,
            rotate_url_override: None,
            enterprise_location: None,
            enterprise_project_id: None,
            rpc_timeout: Duration::from_secs(DEFAULT_RPC_TIMEOUT_SECS),
            query_timeout: Duration::from_secs(EXTENDED_TIMEOUT_SECS),
            max_retries: 3,
            rate_limit_max_retries: 3,
            base_retry_delay_ms: 500,
            use_cdp_transport: false,
            cdp_ws_url_override: None,
            apply_ai_marker_prefix: false,
        }
    }
}

/// Pure-Rust async client for Google NotebookLM (`batchexecute` + `GenerateFreeFormStreamed`
/// + Google Resumable Upload + Research + Studio + Downloads).
#[derive(Debug)]
pub struct RemoteNotebookClient {
    pub(crate) config: RemoteClientConfig,
    pub(crate) catalog: RpcCatalog,
    pub(crate) auth: Arc<AuthManager>,
    pub(crate) http: reqwest::Client,
    pub(crate) conversations: Mutex<ConversationCache>,
    pub(crate) reqid_counter: AtomicU64,
    pub(crate) source_rpc_version: Mutex<Option<&'static str>>,
}

impl RemoteNotebookClient {
    /// Construct a production client backed by OS Credential Manager (`omnia:notebooklm:dek:<profile>`).
    pub fn new(config: RemoteClientConfig) -> Result<Self, NotebookError> {
        let vault = CredentialVault::open_default(config.home_dir.as_deref());
        Self::with_vault(
            config,
            vault,
            Arc::new(AuthChallengeCircuitBreaker::new()),
            Arc::new(VisibleHandoffManager::new()),
        )
    }

    /// Construct a client using an explicit [`DekKeyProvider`] (e.g., `InMemoryKeyProvider` in tests).
    pub fn with_key_provider(
        config: RemoteClientConfig,
        key_provider: Arc<dyn DekKeyProvider>,
    ) -> Result<Self, NotebookError> {
        let home = resolve_notebooklm_home(config.home_dir.as_deref());
        let vault = CredentialVault::with_key_provider(home, key_provider);
        Self::with_vault(
            config,
            vault,
            Arc::new(AuthChallengeCircuitBreaker::new()),
            Arc::new(VisibleHandoffManager::new()),
        )
    }

    /// Construct a client sharing an existing vault, circuit breaker, and visible-handoff manager.
    pub fn with_vault(
        config: RemoteClientConfig,
        vault: CredentialVault,
        circuit_breaker: Arc<AuthChallengeCircuitBreaker>,
        handoff_manager: Arc<VisibleHandoffManager>,
    ) -> Result<Self, NotebookError> {
        let catalog = RpcCatalog::load(config.home_dir.as_deref());
        let auth = Arc::new(AuthManager::new(
            config.profile.clone(),
            vault,
            circuit_breaker,
            handoff_manager,
        ));
        let http = reqwest::Client::builder()
            .timeout(config.rpc_timeout)
            .redirect(reqwest::redirect::Policy::limited(5))
            .build()
            .map_err(|e| NotebookError::Http(format!("failed to build reqwest client: {e}")))?;

        Ok(Self {
            config,
            catalog,
            auth,
            http,
            conversations: Mutex::new(ConversationCache::default()),
            reqid_counter: AtomicU64::new(100_000),
            source_rpc_version: Mutex::new(None),
        })
    }

    /// Install an explicit in-memory [`AuthBundle`] (convenience helper for interactive login or tests).
    pub fn set_auth_bundle(&self, bundle: AuthBundle) {
        self.auth.set_bundle(bundle);
    }

    #[must_use]
    pub fn auth(&self) -> &AuthManager {
        &self.auth
    }

    #[must_use]
    pub fn catalog(&self) -> &RpcCatalog {
        &self.catalog
    }

    #[must_use]
    pub fn config(&self) -> &RemoteClientConfig {
        &self.config
    }

    #[must_use]
    pub fn http(&self) -> &reqwest::Client {
        &self.http
    }

    #[must_use]
    pub fn conversation_cache_stats(&self) -> ConversationCacheStats {
        self.conversations.lock().stats()
    }

    pub fn clear_conversation(&self, conversation_id: &str) -> bool {
        self.conversations.lock().clear(conversation_id)
    }

    pub fn cached_conversation_turns(
        &self,
        conversation_id: &str,
    ) -> Option<Vec<CachedConversationTurn>> {
        self.conversations.lock().get_turns(conversation_id)
    }

    /// Resolve effective NotebookLM base URL (override -> env -> profile `base_host` -> `https://notebook.google.com`).
    #[must_use]
    pub fn effective_base_url(&self) -> String {
        if let Some(ov) = &self.config.base_url_override {
            return ov.trim_end_matches('/').to_string();
        }
        if let Ok(env_url) = std::env::var(ENV_BASE_URL) {
            let trimmed = env_url.trim();
            if !trimmed.is_empty() {
                return trimmed.trim_end_matches('/').to_string();
            }
        }
        if let Some(b) = self.auth.current_bundle() {
            if !b.base_host.trim().is_empty() {
                return b.effective_base_url();
            }
        }
        PERSONAL_BASE_URL.to_string()
    }

    #[must_use]
    pub fn is_enterprise(&self) -> bool {
        is_enterprise_base_url(&self.effective_base_url())
    }

    #[must_use]
    pub fn enterprise_location(&self) -> String {
        self.config
            .enterprise_location
            .clone()
            .or_else(|| std::env::var(ENV_ENTERPRISE_LOCATION).ok())
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "global".to_string())
    }

    #[must_use]
    pub fn enterprise_project_id(&self) -> Option<String> {
        self.config
            .enterprise_project_id
            .clone()
            .or_else(|| std::env::var(ENV_ENTERPRISE_PROJECT_ID).ok())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }

    #[must_use]
    pub fn batchexecute_endpoint(&self) -> String {
        let base = self.effective_base_url();
        if self.is_enterprise() {
            let prefix = enterprise_path_prefix(&base, &self.enterprise_location());
            format!("{base}{prefix}{ENTERPRISE_BATCHEXECUTE_SUFFIX}")
        } else {
            format!("{base}{BATCHEXECUTE_PATH}")
        }
    }

    #[must_use]
    pub fn upload_endpoint(&self) -> String {
        let base = self.effective_base_url();
        if self.is_enterprise() {
            let prefix = enterprise_path_prefix(&base, &self.enterprise_location());
            format!("{base}{prefix}{UPLOAD_PATH}")
        } else {
            format!("{base}{UPLOAD_PATH}")
        }
    }

    #[must_use]
    pub fn query_endpoint(&self) -> String {
        let base = self.effective_base_url();
        if self.is_enterprise() {
            let prefix = enterprise_path_prefix(&base, &self.enterprise_location());
            format!("{base}{prefix}{ENTERPRISE_QUERY_SUFFIX}")
        } else {
            format!("{base}{QUERY_PATH}")
        }
    }

    /// Build the full `batchexecute` URL with `rpcids`, `source-path`, `bl`, `hl`, `rt=c`, and `f.sid`.
    #[must_use]
    pub fn build_batchexecute_url(
        &self,
        rpc_id: &str,
        source_path: &str,
        session_id: &str,
        session_bl: &str,
    ) -> String {
        let bl = self.catalog.effective_bl(self.is_enterprise(), session_bl);
        let hl = std::env::var(ENV_HL)
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "en".to_string());
        let sp = if source_path.trim().is_empty() {
            "/"
        } else {
            source_path
        };
        let mut url = format!(
            "{}?rpcids={}&source-path={}&bl={}&hl={}&rt=c",
            self.batchexecute_endpoint(),
            percent_encode_component(rpc_id),
            percent_encode_component(sp),
            percent_encode_component(&bl),
            percent_encode_component(&hl),
        );
        if !session_id.is_empty() {
            url.push_str("&f.sid=");
            url.push_str(&percent_encode_component(session_id));
        }
        url
    }

    pub(crate) fn cookie_header_for_base(&self, bundle: &AuthBundle) -> String {
        let base = self.effective_base_url();
        let mut map = cookies_for_base(&bundle.cookies, &base);
        // On loopback mock servers during tests, fallback to PERSONAL_BASE_URL scope if empty.
        if map.is_empty()
            && (base.starts_with("http://127.0.0.1") || base.starts_with("http://localhost"))
        {
            map = cookies_for_base(&bundle.cookies, PERSONAL_BASE_URL);
        }
        format_cookie_header(&map)
    }

    /// Execute a `batchexecute` RPC with:
    /// - `source-path` properly emitted,
    /// - fail-closed replay ONLY when `allow_server_retry && self.catalog.is_replay_safe(rpc_id)`,
    /// - exponential backoff + `Retry-After` support,
    /// - HTTP 400/401/403 & gRPC 16 layered auth recovery,
    /// - `af.httprm` session rotation and `Set-Cookie` merging (`split_once('=')`).
    pub async fn call_rpc(
        &self,
        rpc_key: &str,
        default_rpc_id: &str,
        params: &Value,
        source_path: &str,
        timeout_override: Option<Duration>,
        allow_server_retry: bool,
    ) -> Result<Option<Value>, NotebookError> {
        self.auth.circuit_breaker().check_allowed()?;
        let rpc_id = self.catalog.resolve(rpc_key, default_rpc_id).to_string();
        let can_replay_server_errors = allow_server_retry && self.catalog.is_replay_safe(&rpc_id);

        let mut auth_recovered_layer1 = false;
        let mut auth_recovered_layer2 = false;
        let mut server_attempt: u32 = 0;

        loop {
            let mut bundle = self.auth.load_or_resolve()?;
            if bundle.csrf_token.is_empty() && !self.config.use_cdp_transport {
                bundle = self
                    .auth
                    .refresh_page_tokens_single_flight(
                        &self.http,
                        &self.effective_base_url(),
                        self.config.rotate_url_override.as_deref(),
                    )
                    .await?;
            }

            let url = self.build_batchexecute_url(
                &rpc_id,
                source_path,
                &bundle.session_id,
                &bundle.build_label,
            );
            let body = build_batchexecute_body(&rpc_id, params, &bundle.csrf_token);
            let timeout = timeout_override.unwrap_or(self.config.rpc_timeout);

            // Optional DBSC-resilient in-page CDP transport
            let response_text = if self.config.use_cdp_transport {
                let ws_url = self
                    .config
                    .cdp_ws_url_override
                    .as_deref()
                    .ok_or_else(|| {
                        NotebookError::ProviderUnconfigured(
                            "CDP RPC transport enabled without active cdp_ws_url".to_string(),
                        )
                    })?;
                let cdp_resp =
                    crate::remote::cdp::cdp_fetch_batchexecute(ws_url, &url, &body, timeout)
                        .await?;
                if matches!(cdp_resp.status_code, 400 | 401 | 403) {
                    return Err(NotebookError::PolicyBlocked {
                        code: "REMOTE_UNAUTHENTICATED",
                        reason: format!("CDP fetch returned HTTP {}", cdp_resp.status_code),
                    });
                }
                if cdp_resp.status_code >= 400 {
                    return Err(NotebookError::Http(format!(
                        "CDP fetch returned HTTP {}",
                        cdp_resp.status_code
                    )));
                }
                cdp_resp.text
            } else {
                let base = self.effective_base_url();
                let mut req = self
                    .http
                    .post(&url)
                    .timeout(timeout)
                    .header(
                        "Content-Type",
                        "application/x-www-form-urlencoded;charset=UTF-8",
                    )
                    .header("Origin", &base)
                    .header("Referer", format!("{base}/"))
                    .header("X-Same-Domain", "1")
                    .header("User-Agent", USER_AGENT)
                    .header("Cookie", self.cookie_header_for_base(&bundle))
                    .body(body);
                if !bundle.csrf_token.is_empty() {
                    req = req.header("X-Goog-Csrf-Token", &bundle.csrf_token);
                }

                let resp = match req.send().await {
                    Ok(r) => r,
                    Err(e) if e.is_connect() && server_attempt < self.config.max_retries => {
                        // Connection never established -> safe to retry even for mutations.
                        let delay = self.backoff_delay(server_attempt, None);
                        server_attempt += 1;
                        tokio::time::sleep(delay).await;
                        continue;
                    }
                    Err(e) => {
                        return Err(NotebookError::Http(format!(
                            "RPC {rpc_id} transport error: {e}"
                        )));
                    }
                };

                let status = resp.status().as_u16();
                let retry_after = parse_retry_after_header(resp.headers());
                let set_cookies: Vec<String> = resp
                    .headers()
                    .get_all(reqwest::header::SET_COOKIE)
                    .iter()
                    .filter_map(|v| v.to_str().ok().map(str::to_string))
                    .collect();
                if !set_cookies.is_empty() {
                    self.auth.record_set_cookies(&set_cookies, ".google.com");
                }

                if status == 429 || (500..600).contains(&status) {
                    let ceiling = if status == 429 {
                        self.config.rate_limit_max_retries
                    } else {
                        self.config.max_retries
                    };
                    if can_replay_server_errors && server_attempt < ceiling {
                        let delay = self.backoff_delay(server_attempt, retry_after);
                        server_attempt += 1;
                        tokio::time::sleep(delay).await;
                        continue;
                    }
                    return Err(NotebookError::Http(format!(
                        "RPC {rpc_id} failed with HTTP {status} (replay_safe={can_replay_server_errors})"
                    )));
                }

                if matches!(status, 400 | 401 | 403) {
                    if !auth_recovered_layer1 {
                        auth_recovered_layer1 = true;
                        let _ = self
                            .auth
                            .refresh_page_tokens_single_flight(
                                &self.http,
                                &base,
                                self.config.rotate_url_override.as_deref(),
                            )
                            .await?;
                        continue;
                    }
                    if !auth_recovered_layer2 {
                        auth_recovered_layer2 = true;
                        if self.auth.reload_if_newer()? {
                            continue;
                        }
                    }
                    return Err(NotebookError::PolicyBlocked {
                        code: "REMOTE_UNAUTHENTICATED",
                        reason: format!(
                            "RPC {rpc_id} rejected with HTTP {status} after auth recovery"
                        ),
                    });
                }

                if !(200..300).contains(&status) {
                    return Err(NotebookError::Http(format!(
                        "RPC {rpc_id} returned HTTP {status}"
                    )));
                }

                resp.text().await.map_err(|e| {
                    NotebookError::Http(format!("RPC {rpc_id} failed reading body: {e}"))
                })?
            };

            let parsed = parse_batchexecute_response(&response_text);
            match extract_rpc_result(&parsed, &rpc_id) {
                Ok(extracted) => {
                    if let Some(new_sid) = extracted.rotated_session_id {
                        self.auth.record_session_id(&new_sid);
                    }
                    return Ok(extracted.payload);
                }
                Err(WireError::Unauthenticated(msg)) => {
                    if !auth_recovered_layer1 {
                        auth_recovered_layer1 = true;
                        let base = self.effective_base_url();
                        let _ = self
                            .auth
                            .refresh_page_tokens_single_flight(
                                &self.http,
                                &base,
                                self.config.rotate_url_override.as_deref(),
                            )
                            .await?;
                        continue;
                    }
                    if !auth_recovered_layer2 {
                        auth_recovered_layer2 = true;
                        if self.auth.reload_if_newer()? {
                            continue;
                        }
                    }
                    return Err(WireError::Unauthenticated(msg).into());
                }
                Err(WireError::ResourceExhausted {
                    message,
                    detail_type,
                }) => {
                    if can_replay_server_errors && server_attempt < self.config.rate_limit_max_retries
                    {
                        let delay = self.backoff_delay(server_attempt, None);
                        server_attempt += 1;
                        tokio::time::sleep(delay).await;
                        continue;
                    }
                    return Err(WireError::ResourceExhausted {
                        message,
                        detail_type,
                    }
                    .into());
                }
                Err(other) => return Err(other.into()),
            }
        }
    }

    fn backoff_delay(&self, attempt: u32, retry_after: Option<Duration>) -> Duration {
        if let Some(ra) = retry_after {
            return ra.min(Duration::from_secs(60));
        }
        let mult = 1u64.checked_shl(attempt.min(6)).unwrap_or(64);
        Duration::from_millis(self.config.base_retry_delay_ms.saturating_mul(mult).min(30_000))
    }

    // =========================================================================
    // Core Notebook RPCs
    // =========================================================================

    /// List all remote notebooks (Personal `wXbhsf` or Enterprise `rG2vCb`).
    pub async fn list_notebooks(&self) -> Result<Vec<RemoteNotebook>, NotebookError> {
        let payload = if self.is_enterprise() {
            let loc = self.enterprise_location();
            let prefix = match self.enterprise_project_id() {
                Some(pid) => format!("projects/{pid}/locations/{loc}"),
                None => format!("locations/{loc}"),
            };
            self.call_rpc(
                "RPC_LIST_NOTEBOOKS_ENTERPRISE",
                RPC_LIST_NOTEBOOKS_ENTERPRISE,
                &json!([prefix, null, null, 1]),
                "/",
                None,
                true,
            )
            .await?
        } else {
            self.call_rpc(
                "RPC_LIST_NOTEBOOKS",
                RPC_LIST_NOTEBOOKS,
                &json!([null, 1, null, [2]]),
                "/",
                None,
                true,
            )
            .await?
        };

        let Some(val) = payload else {
            return Ok(Vec::new());
        };
        Ok(parse_notebook_list(&val))
    }

    /// Fetch raw `rLM1Ne` notebook payload.
    pub async fn get_notebook_raw(&self, notebook_id: &str) -> Result<Option<Value>, NotebookError> {
        self.call_rpc(
            "RPC_GET_NOTEBOOK",
            RPC_GET_NOTEBOOK,
            &json!([notebook_id, null, [2], null, 0]),
            &format!("/notebook/{notebook_id}"),
            None,
            true,
        )
        .await
    }

    /// Fetch structured [`RemoteNotebook`] details via `rLM1Ne`.
    pub async fn get_notebook(&self, notebook_id: &str) -> Result<RemoteNotebook, NotebookError> {
        let raw = self.get_notebook_raw(notebook_id).await?.ok_or_else(|| {
            NotebookError::NotFound {
                entity: "remote_notebook",
                id: notebook_id.to_string(),
            }
        })?;
        parse_single_notebook(&raw).ok_or_else(|| NotebookError::NotFound {
            entity: "remote_notebook",
            id: notebook_id.to_string(),
        })
    }

    /// Fetch AI-generated notebook summary + suggested questions (`VfAZjd`).
    pub async fn get_notebook_summary(
        &self,
        notebook_id: &str,
    ) -> Result<RemoteNotebookSummary, NotebookError> {
        let raw = self
            .call_rpc(
                "RPC_GET_SUMMARY",
                RPC_GET_SUMMARY,
                &json!([notebook_id, [2]]),
                &format!("/notebook/{notebook_id}"),
                None,
                true,
            )
            .await?;

        let mut summary = String::new();
        let mut suggested_topics = Vec::new();
        if let Some(raw_arr) = raw.as_ref().and_then(Value::as_array) {
            // Support both `[ [summary_str], [[topics]] ]` and `[ [ [summary_str], [[topics]], ... ], "tok" ]`.
            let inner = if raw_arr
                .first()
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .is_some_and(Value::is_array)
            {
                raw_arr.first().and_then(Value::as_array).unwrap_or(raw_arr)
            } else {
                raw_arr
            };
            if let Some(s) = inner
                .first()
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .and_then(Value::as_str)
            {
                summary = s.to_string();
            }
            if let Some(topics) = inner
                .get(1)
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .and_then(Value::as_array)
            {
                for topic in topics {
                    if let Some(t) = topic.as_array() {
                        if let (Some(q), Some(p)) =
                            (t.first().and_then(Value::as_str), t.get(1).and_then(Value::as_str))
                        {
                            suggested_topics.push(SuggestedTopic {
                                question: q.to_string(),
                                prompt: p.to_string(),
                            });
                        }
                    }
                }
            }
        }
        Ok(RemoteNotebookSummary {
            summary,
            suggested_topics,
            provenance: TrustProvenance::remote_notebooklm("batchexecute:VfAZjd"),
        })
    }

    /// Create a new remote notebook (`CCqFvf`).
    pub async fn create_notebook(&self, title: &str) -> Result<RemoteNotebook, NotebookError> {
        let params = json!([
            title,
            null,
            null,
            [2],
            [1, null, null, null, null, null, null, null, null, null, [1]]
        ]);
        let raw = self
            .call_rpc("RPC_CREATE_NOTEBOOK", RPC_CREATE_NOTEBOOK, &params, "/", None, false)
            .await?
            .ok_or_else(|| {
                NotebookError::Http("create_notebook returned empty payload".to_string())
            })?;
        let nb_id = raw
            .as_array()
            .and_then(|a| a.get(2))
            .and_then(Value::as_str)
            .or_else(|| {
                raw.as_array()
                    .and_then(|a| a.first())
                    .and_then(Value::as_array)
                    .and_then(|a| a.get(2))
                    .and_then(Value::as_str)
            })
            .ok_or_else(|| {
                NotebookError::Http("create_notebook did not return notebook_id".to_string())
            })?;
        Ok(RemoteNotebook {
            id: nb_id.to_string(),
            title: if title.trim().is_empty() {
                "Untitled notebook".to_string()
            } else {
                title.to_string()
            },
            emoji: None,
            source_count: 0,
            sources: Vec::new(),
            is_owned: true,
            is_shared: false,
            created_at: None,
            modified_at: None,
        })
    }

    /// Rename a remote notebook (`s0tc2d`).
    pub async fn rename_notebook(
        &self,
        notebook_id: &str,
        new_title: &str,
    ) -> Result<bool, NotebookError> {
        let params = json!([notebook_id, [[null, null, null, [null, new_title]]]]);
        let res = self
            .call_rpc(
                "RPC_RENAME_NOTEBOOK",
                RPC_RENAME_NOTEBOOK,
                &params,
                &format!("/notebook/{notebook_id}"),
                None,
                false,
            )
            .await?;
        Ok(res.is_some())
    }

    /// Configure remote chat goal (`default|custom|learning_guide`) and response length (`default|longer|shorter`).
    pub async fn configure_chat(
        &self,
        notebook_id: &str,
        goal: &str,
        custom_prompt: Option<&str>,
        response_length: &str,
    ) -> Result<Value, NotebookError> {
        let goal_code = CHAT_GOALS.get_code(goal)?;
        let length_code = CHAT_RESPONSE_LENGTHS.get_code(response_length)?;
        let goal_setting = if goal.eq_ignore_ascii_case("custom") {
            let prompt = custom_prompt
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| {
                    NotebookError::InvalidInput(
                        "custom_prompt is required when goal='custom'".to_string(),
                    )
                })?;
            if prompt.chars().count() > 10_000 {
                return Err(NotebookError::InvalidInput(
                    "custom_prompt exceeds 10000 characters".to_string(),
                ));
            }
            json!([goal_code, prompt])
        } else {
            json!([goal_code])
        };
        let params = json!([
            notebook_id,
            [[null, null, null, null, null, null, null, [goal_setting, [length_code]]]]
        ]);
        let res = self
            .call_rpc(
                "RPC_RENAME_NOTEBOOK",
                RPC_RENAME_NOTEBOOK,
                &params,
                &format!("/notebook/{notebook_id}"),
                None,
                false,
            )
            .await?;
        Ok(json!({
            "status": if res.is_some() { "success" } else { "error" },
            "notebook_id": notebook_id,
            "goal": goal,
            "response_length": response_length,
            "raw_settings": res.and_then(|v| v.as_array().and_then(|a| a.get(7)).cloned())
        }))
    }

    /// Permanently delete a remote notebook (`WWINqb`). Strictly requires `gate.confirm == true`!
    pub async fn delete_notebook(
        &self,
        notebook_id: &str,
        gate: ConfirmGate,
    ) -> Result<bool, NotebookError> {
        gate.require(ConfirmAction::NotebookDelete, notebook_id)?;
        let res = self
            .call_rpc(
                "RPC_DELETE_NOTEBOOK",
                RPC_DELETE_NOTEBOOK,
                &json!([[notebook_id], [2]]),
                "/",
                None,
                false,
            )
            .await?;
        Ok(res.is_some())
    }

    // =========================================================================
    // Source Read, Freshness, Sync & Delete RPCs
    // =========================================================================

    /// Fetch all sources in `notebook_id` with resolved source types, Drive IDs, URLs, and statuses.
    pub async fn list_remote_sources(
        &self,
        notebook_id: &str,
    ) -> Result<Vec<RemoteSourceSummary>, NotebookError> {
        let nb = self.get_notebook(notebook_id).await?;
        Ok(nb.sources)
    }

    /// Fetch full indexed text of a remote source (`hizoJc`) with paragraph + Markdown table flattening.
    pub async fn get_source_fulltext(
        &self,
        source_id: &str,
    ) -> Result<RemoteSourceFulltext, NotebookError> {
        let raw = self
            .call_rpc(
                "RPC_GET_SOURCE",
                RPC_GET_SOURCE,
                &json!([[source_id], [2], [2]]),
                "/",
                None,
                true,
            )
            .await?
            .ok_or_else(|| NotebookError::NotFound {
                entity: "remote_source",
                id: source_id.to_string(),
            })?;

        let arr = raw.as_array().ok_or_else(|| {
            NotebookError::Http("get_source returned non-array payload".to_string())
        })?;
        let meta_row = arr.first().and_then(Value::as_array);
        let title = meta_row
            .and_then(|m| m.get(1))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let metadata = meta_row
            .and_then(|m| m.get(2))
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]);
        let type_code = metadata
            .get(4)
            .and_then(Value::as_i64)
            .and_then(|n| i32::try_from(n).ok());
        let source_type = resolve_source_type_name(type_code, metadata);
        let url = extract_verified_source_url(type_code, metadata);
        let content = arr.get(3).map(extract_text_from_blocks).unwrap_or_default();
        let char_count = content.chars().count();

        Ok(RemoteSourceFulltext {
            source_id: source_id.to_string(),
            title,
            source_type,
            url,
            content,
            char_count,
            provenance: TrustProvenance::remote_notebooklm("batchexecute:hizoJc"),
        })
    }

    /// Fetch AI summary + keyword chips for a source (`tr032e`).
    pub async fn get_source_guide(
        &self,
        source_id: &str,
    ) -> Result<RemoteSourceGuide, NotebookError> {
        let raw = self
            .call_rpc(
                "RPC_GET_SOURCE_GUIDE",
                RPC_GET_SOURCE_GUIDE,
                &json!([[[[source_id]]]]),
                "/",
                None,
                true,
            )
            .await?;
        let mut summary = String::new();
        let mut keywords = Vec::new();
        if let Some(inner) = raw
            .as_ref()
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(Value::as_array)
        {
            if let Some(s) = inner
                .get(1)
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .and_then(Value::as_str)
            {
                summary = s.to_string();
            }
            if let Some(kw) = inner
                .get(2)
                .and_then(Value::as_array)
                .and_then(|a| a.first())
                .and_then(Value::as_array)
            {
                for item in kw {
                    if let Some(s) = item.as_str() {
                        keywords.push(s.to_string());
                    }
                }
            }
        }
        Ok(RemoteSourceGuide {
            source_id: source_id.to_string(),
            summary,
            keywords,
            provenance: TrustProvenance::remote_notebooklm("batchexecute:tr032e"),
        })
    }

    /// Check whether a Google Drive source is fresh (`true`) or stale (`false`) via `yR9Yof`.
    pub async fn check_source_freshness(&self, source_id: &str) -> Result<Option<bool>, NotebookError> {
        let raw = self
            .call_rpc(
                "RPC_CHECK_FRESHNESS",
                RPC_CHECK_FRESHNESS,
                &json!([null, [source_id], [2]]),
                "/",
                None,
                true,
            )
            .await?;
        Ok(raw
            .as_ref()
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(Value::as_array)
            .and_then(|inner| inner.get(1))
            .and_then(Value::as_bool))
    }

    /// Sync a Google Drive source (`FLmJqe`). Strictly requires `gate.confirm == true`!
    pub async fn sync_drive_source(
        &self,
        source_id: &str,
        gate: ConfirmGate,
    ) -> Result<Option<Value>, NotebookError> {
        gate.require(ConfirmAction::SourceSyncDrive, source_id)?;
        self.call_rpc(
            "RPC_SYNC_DRIVE",
            RPC_SYNC_DRIVE,
            &json!([null, [source_id], [2]]),
            "/",
            None,
            false,
        )
        .await
    }

    /// Rename a source inside a notebook (`b7Wfje`).
    pub async fn rename_source(
        &self,
        notebook_id: &str,
        source_id: &str,
        new_title: &str,
    ) -> Result<bool, NotebookError> {
        let res = self
            .call_rpc(
                "RPC_RENAME_SOURCE",
                RPC_RENAME_SOURCE,
                &json!([null, [source_id], [[[new_title]]]]),
                &format!("/notebook/{notebook_id}"),
                None,
                false,
            )
            .await?;
        Ok(res.is_some())
    }

    /// Permanently delete a single source (`tGMBJ`). Strictly requires `gate.confirm == true`!
    pub async fn delete_source(
        &self,
        source_id: &str,
        gate: ConfirmGate,
    ) -> Result<bool, NotebookError> {
        gate.require(ConfirmAction::SourceDelete, source_id)?;
        let res = self
            .call_rpc(
                "RPC_DELETE_SOURCE",
                RPC_DELETE_SOURCE,
                &json!([[[source_id]], [2]]),
                "/",
                None,
                false,
            )
            .await?;
        Ok(res.is_some())
    }

    /// Permanently delete multiple sources (`tGMBJ`). Strictly requires `gate.confirm == true`!
    pub async fn delete_sources(
        &self,
        source_ids: &[String],
        gate: ConfirmGate,
    ) -> Result<bool, NotebookError> {
        gate.require(
            ConfirmAction::BatchDelete,
            &format!("{} source(s)", source_ids.len()),
        )?;
        let wrapped: Vec<Value> = source_ids.iter().map(|s| json!([s])).collect();
        let res = self
            .call_rpc(
                "RPC_DELETE_SOURCE",
                RPC_DELETE_SOURCE,
                &json!([wrapped, [2]]),
                "/",
                None,
                false,
            )
            .await?;
        Ok(res.is_some())
    }

    // =========================================================================
    // Conversations & True Chunked Streamed Query (`GenerateFreeFormStreamed`)
    // =========================================================================

    /// Fetch the persistent server conversation ID for a notebook (`hPTbtc`).
    pub async fn get_conversation_id(
        &self,
        notebook_id: &str,
    ) -> Result<Option<String>, NotebookError> {
        let res = self
            .call_rpc(
                "RPC_GET_CONVERSATIONS",
                RPC_GET_CONVERSATIONS,
                &json!([[], null, notebook_id, 20]),
                &format!("/notebook/{notebook_id}"),
                None,
                true,
            )
            .await?;
        let Some(arr) = res.as_ref().and_then(Value::as_array) else {
            return Ok(None);
        };
        let level1 = arr.first().and_then(Value::as_array);
        let conv = level1.and_then(|l1| {
            l1.first().and_then(|l2| {
                l2.as_str()
                    .or_else(|| l2.as_array().and_then(|a| a.first()).and_then(Value::as_str))
            })
        });
        Ok(conv.map(str::to_string))
    }

    /// Fetch full server-side Q&A turn history (`khqZz`) in chronological order.
    pub async fn get_conversation_turns(
        &self,
        notebook_id: &str,
        conversation_id: &str,
        limit: usize,
    ) -> Result<Vec<CachedConversationTurn>, NotebookError> {
        let params = json!([
            client_context_json(),
            null,
            null,
            conversation_id,
            limit.max(1)
        ]);
        let res = self
            .call_rpc(
                "RPC_GET_CONVERSATION_TURNS",
                RPC_GET_CONVERSATION_TURNS,
                &params,
                &format!("/notebook/{notebook_id}"),
                None,
                true,
            )
            .await?;
        let Some(raw_turns) = res
            .as_ref()
            .and_then(Value::as_array)
            .and_then(|a| a.first())
            .and_then(Value::as_array)
        else {
            return Ok(Vec::new());
        };

        let mut pairs: Vec<(String, String)> = Vec::new();
        let mut pending_answer: Option<String> = None;
        for entry in raw_turns {
            let Some(e) = entry.as_array() else {
                continue;
            };
            let turn_type = e.get(2).and_then(Value::as_i64);
            if turn_type == Some(2) {
                let ans = e
                    .get(4)
                    .and_then(Value::as_array)
                    .and_then(|c| c.first())
                    .and_then(Value::as_array)
                    .and_then(|w| w.first())
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                pending_answer = Some(ans);
            } else if turn_type == Some(1) {
                if let (Some(q), Some(a)) = (e.get(3).and_then(Value::as_str), pending_answer.take())
                {
                    pairs.push((q.to_string(), a));
                }
            }
        }
        pairs.reverse();
        Ok(pairs
            .into_iter()
            .enumerate()
            .map(|(i, (query, answer))| CachedConversationTurn {
                turn_number: i + 1,
                query,
                answer,
            })
            .collect())
    }

    /// Permanently delete chat history (`J7Gthc`). Strictly requires `gate.confirm == true`!
    pub async fn delete_chat_history(
        &self,
        notebook_id: &str,
        conversation_id: &str,
        gate: ConfirmGate,
    ) -> Result<bool, NotebookError> {
        gate.require(ConfirmAction::ChatDelete, conversation_id)?;
        let params = json!([client_context_json(), conversation_id, null, 1]);
        let res = self
            .call_rpc(
                "RPC_DELETE_CHAT_HISTORY",
                RPC_DELETE_CHAT_HISTORY,
                &params,
                &format!("/notebook/{notebook_id}"),
                None,
                false,
            )
            .await?;
        self.conversations.lock().clear(conversation_id);
        Ok(res.is_some())
    }

    /// Ask a grounded question against a remote NotebookLM notebook (non-streaming wrapper).
    pub async fn query_notebook(
        &self,
        notebook_id: &str,
        query_text: &str,
        source_ids: Option<Vec<String>>,
        conversation_id: Option<String>,
        new_conversation: bool,
    ) -> Result<RemoteQueryResponse, NotebookError> {
        self.query_notebook_streaming(
            notebook_id,
            query_text,
            source_ids,
            conversation_id,
            new_conversation,
            |_| {},
        )
        .await
    }

    /// Ask a grounded question with true chunked streaming (`reqwest::Response::chunk()`),
    /// full citation/table extraction, untrusted `_provenance` envelope, auth recovery inside
    /// `query()`, and turn-1 `server_conv_id` safe migration!
    pub async fn query_notebook_streaming<F>(
        &self,
        notebook_id: &str,
        query_text: &str,
        source_ids: Option<Vec<String>>,
        conversation_id: Option<String>,
        new_conversation: bool,
        mut on_chunk: F,
    ) -> Result<RemoteQueryResponse, NotebookError>
    where
        F: FnMut(&StreamedQueryChunk),
    {
        self.auth.circuit_breaker().check_allowed()?;
        if query_text.trim().is_empty() {
            return Err(NotebookError::InvalidInput(
                "query_text cannot be empty".to_string(),
            ));
        }

        let resolved_sources = match source_ids {
            Some(ids) => ids,
            None => self
                .list_remote_sources(notebook_id)
                .await?
                .into_iter()
                .map(|s| s.id)
                .collect(),
        };

        let is_new_conversation = conversation_id.is_none();
        let (mut active_conv_id, wire_history) = match conversation_id {
            Some(cid) => {
                let hist = self.conversations.lock().build_wire_history(&cid);
                (cid, hist)
            }
            None if new_conversation || self.is_enterprise() => (Uuid::new_v4().to_string(), None),
            None => match self.get_conversation_id(notebook_id).await.ok().flatten() {
                Some(server_cid) => {
                    let hist = self.conversations.lock().build_wire_history(&server_cid);
                    (server_cid, hist)
                }
                None => (Uuid::new_v4().to_string(), None),
            },
        };

        let sources_array: Vec<Value> = resolved_sources.iter().map(|sid| json!([[sid]])).collect();
        let params = if self.is_enterprise() {
            let loc = self.enterprise_location();
            let resource_name = match self.enterprise_project_id() {
                Some(pid) => format!("projects/{pid}/locations/{loc}/notebooks/{notebook_id}"),
                None => format!("locations/{loc}/notebooks/{notebook_id}"),
            };
            json!([sources_array, query_text, { "70000": resource_name }])
        } else {
            json!([
                sources_array,
                query_text,
                wire_history,
                client_context_json(),
                active_conv_id,
                null,
                null,
                notebook_id,
                1
            ])
        };

        let params_json = serde_json::to_string(&params)?;
        let f_req_json = serde_json::to_string(&json!([null, params_json]))?;

        // Auth recovery loop inside query() (Layer 1 refresh + Layer 2 reload)
        let mut recovered_once = false;
        let parsed = loop {
            let mut bundle = self.auth.load_or_resolve()?;
            if bundle.csrf_token.is_empty() && !self.config.use_cdp_transport {
                bundle = self
                    .auth
                    .refresh_page_tokens_single_flight(
                        &self.http,
                        &self.effective_base_url(),
                        self.config.rotate_url_override.as_deref(),
                    )
                    .await?;
            }

            let reqid = self.reqid_counter.fetch_add(100_000, Ordering::Relaxed) + 100_000;
            let bl = self
                .catalog
                .effective_bl(self.is_enterprise(), &bundle.build_label);
            let hl = std::env::var(ENV_HL)
                .ok()
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| "en".to_string());
            let mut url = format!(
                "{}?bl={}&hl={}&_reqid={}&rt=c",
                self.query_endpoint(),
                percent_encode_component(&bl),
                percent_encode_component(&hl),
                reqid
            );
            if !bundle.session_id.is_empty() {
                url.push_str("&f.sid=");
                url.push_str(&percent_encode_component(&bundle.session_id));
            }

            let mut body_parts = vec![format!("f.req={}", percent_encode_component(&f_req_json))];
            if !bundle.csrf_token.is_empty() {
                body_parts.push(format!("at={}", percent_encode_component(&bundle.csrf_token)));
            }
            let body = format!("{}&", body_parts.join("&"));

            let base = self.effective_base_url();
            let mut req = self
                .http
                .post(&url)
                .timeout(self.config.query_timeout)
                .header(
                    "Content-Type",
                    "application/x-www-form-urlencoded;charset=UTF-8",
                )
                .header("Origin", &base)
                .header("Referer", format!("{base}/"))
                .header("X-Same-Domain", "1")
                .header("User-Agent", USER_AGENT)
                .header("Cookie", self.cookie_header_for_base(&bundle))
                .body(body);
            if !bundle.csrf_token.is_empty() {
                req = req.header("X-Goog-Csrf-Token", &bundle.csrf_token);
            }

            let mut resp = req
                .send()
                .await
                .map_err(|e| NotebookError::Http(format!("query transport failed: {e}")))?;

            let status = resp.status().as_u16();
            let set_cookies: Vec<String> = resp
                .headers()
                .get_all(reqwest::header::SET_COOKIE)
                .iter()
                .filter_map(|v| v.to_str().ok().map(str::to_string))
                .collect();
            if !set_cookies.is_empty() {
                self.auth.record_set_cookies(&set_cookies, ".google.com");
            }

            if matches!(status, 400 | 401 | 403) {
                if !recovered_once {
                    recovered_once = true;
                    let _ = self
                        .auth
                        .refresh_page_tokens_single_flight(
                            &self.http,
                            &base,
                            self.config.rotate_url_override.as_deref(),
                        )
                        .await?;
                    continue;
                }
                return Err(NotebookError::PolicyBlocked {
                    code: "REMOTE_UNAUTHENTICATED",
                    reason: format!("query endpoint rejected with HTTP {status} after auth recovery"),
                });
            }
            if !(200..300).contains(&status) {
                return Err(NotebookError::Http(format!(
                    "query endpoint returned HTTP {status}"
                )));
            }

            // True chunked streaming via `resp.chunk().await`
            let mut acc = StreamedQueryAccumulator::new();
            let mut line_buf = String::new();
            while let Some(chunk) = resp
                .chunk()
                .await
                .map_err(|e| NotebookError::Http(format!("query stream read error: {e}")))?
            {
                let piece = String::from_utf8_lossy(&chunk);
                line_buf.push_str(&piece);
                while let Some(nl_idx) = line_buf.find('\n') {
                    let line = line_buf[..nl_idx].to_string();
                    line_buf.drain(..=nl_idx);
                    if let Some(ev) = acc.push_line(&line) {
                        on_chunk(&ev);
                    }
                }
            }
            if !line_buf.trim().is_empty() {
                if let Some(ev) = acc.push_line(&line_buf) {
                    on_chunk(&ev);
                }
            }

            match acc.finish() {
                Ok(res) => break res,
                Err(WireError::Unauthenticated(_)) if !recovered_once => {
                    recovered_once = true;
                    let _ = self
                        .auth
                        .refresh_page_tokens_single_flight(
                            &self.http,
                            &base,
                            self.config.rotate_url_override.as_deref(),
                        )
                        .await?;
                    continue;
                }
                Err(e) => return Err(e.into()),
            }
        };

        // Apply any rotated `af.httprm` session ID emitted on the streamed response.
        if let Some(new_sid) = parsed.rotated_session_id.as_deref() {
            self.auth.record_session_id(new_sid);
        }

        // Safe turn-1 server_conv_id migration (no KeyError even if turn 1 was not cached yet!)
        if let Some(server_cid) = parsed.server_conv_id.as_deref() {
            if server_cid != active_conv_id {
                self.conversations
                    .lock()
                    .migrate_conversation_id(&active_conv_id, server_cid);
                active_conv_id = server_cid.to_string();
            }
        }

        let turn_number = if !parsed.answer.is_empty() {
            self.conversations
                .lock()
                .record_turn(&active_conv_id, query_text, &parsed.answer)
        } else {
            self.conversations
                .lock()
                .get_turns(&active_conv_id)
                .map_or(0, |t| t.len())
        };

        let answer = if self.config.apply_ai_marker_prefix {
            apply_ai_marker(&parsed.answer)
        } else {
            parsed.answer.clone()
        };

        Ok(RemoteQueryResponse {
            answer,
            raw_answer: parsed.answer,
            thinking: parsed.thinking,
            conversation_id: active_conv_id,
            sources_used: parsed.sources_used,
            citations: parsed.citations,
            references: parsed.references,
            turn_number,
            is_follow_up: !is_new_conversation,
            provenance: TrustProvenance::remote_notebooklm(if self.config.use_cdp_transport {
                "cdp_inpage"
            } else {
                "http_streamed"
            }),
        })
    }
}

// =============================================================================
// Helper Parsers (`Retry-After`, Notebook Rows, Verified Source URLs)
// =============================================================================

/// Parse HTTP `Retry-After` header (integer seconds).
#[must_use]
pub fn parse_retry_after_header(headers: &reqwest::header::HeaderMap) -> Option<Duration> {
    let raw = headers.get(reqwest::header::RETRY_AFTER)?.to_str().ok()?.trim();
    if let Ok(secs) = raw.parse::<u64>() {
        return Some(Duration::from_secs(secs.min(120)));
    }
    None
}

fn parse_ts_array(val: Option<&Value>) -> Option<String> {
    let secs = val?.as_array()?.first()?.as_i64()?;
    chrono::DateTime::from_timestamp(secs, 0).map(|dt| dt.format("%Y-%m-%dT%H:%M:%SZ").to_string())
}

pub(crate) fn extract_verified_source_url(
    source_type: Option<i32>,
    metadata: &[Value],
) -> Option<String> {
    let slot = match source_type {
        Some(SOURCE_TYPE_WEB_PAGE | SOURCE_TYPE_PDF) => metadata.get(7),
        Some(SOURCE_TYPE_YOUTUBE) => metadata.get(5),
        _ => None,
    };
    let raw = slot?.as_array()?.first()?.as_str()?.trim();
    if raw.is_empty() || raw.bytes().any(|b| b <= 0x20 || b == 0x7f) {
        return None;
    }
    let parsed = url::Url::parse(raw).ok()?;
    if matches!(parsed.scheme(), "http" | "https") && parsed.host_str().is_some() {
        Some(raw.to_string())
    } else {
        None
    }
}

fn parse_notebook_row(row: &[Value]) -> Option<RemoteNotebook> {
    if row.len() < 3 {
        return None;
    }
    let id = row.get(2).and_then(Value::as_str)?.to_string();
    if id.is_empty() {
        return None;
    }
    let title = row
        .first()
        .and_then(Value::as_str)
        .unwrap_or("Untitled")
        .to_string();
    let emoji = row.get(3).and_then(Value::as_str).map(str::to_string);

    let mut is_owned = true;
    let mut is_shared = false;
    let mut created_at = None;
    let mut modified_at = None;
    if let Some(meta) = row.get(5).and_then(Value::as_array) {
        if let Some(own) = meta
            .first()
            .and_then(Value::as_i64)
            .and_then(|n| i32::try_from(n).ok())
        {
            is_owned = own == OWNERSHIP_MINE;
        }
        if let Some(shared) = meta.get(1).and_then(Value::as_bool) {
            is_shared = shared;
        }
        modified_at = parse_ts_array(meta.get(5));
        created_at = parse_ts_array(meta.get(8));
    }

    let mut sources = Vec::new();
    if let Some(src_list) = row.get(1).and_then(Value::as_array) {
        for src in src_list {
            let Some(s) = src.as_array() else {
                continue;
            };
            let Some(sid) = s
                .first()
                .and_then(|v| {
                    v.as_str()
                        .or_else(|| v.as_array().and_then(|a| a.first()).and_then(Value::as_str))
                })
            else {
                continue;
            };
            let stitle = s
                .get(1)
                .and_then(Value::as_str)
                .unwrap_or("Untitled")
                .to_string();
            let smeta = s
                .get(2)
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let source_type = smeta
                .get(4)
                .and_then(Value::as_i64)
                .and_then(|n| i32::try_from(n).ok());
            let drive_doc_id = smeta
                .first()
                .and_then(Value::as_array)
                .and_then(|d| d.first())
                .and_then(Value::as_str)
                .or_else(|| {
                    if source_type == Some(SOURCE_TYPE_WORD_DOC) {
                        smeta
                            .get(9)
                            .and_then(Value::as_array)
                            .and_then(|d| d.first())
                            .and_then(Value::as_str)
                    } else {
                        None
                    }
                })
                .map(str::to_string);
            let can_sync = drive_doc_id.is_some()
                && matches!(
                    source_type,
                    Some(SOURCE_TYPE_GOOGLE_DOCS | SOURCE_TYPE_GOOGLE_OTHER | SOURCE_TYPE_WORD_DOC)
                );
            let url = extract_verified_source_url(source_type, smeta);
            let status = s
                .get(3)
                .and_then(Value::as_array)
                .and_then(|st| st.get(1))
                .and_then(Value::as_i64)
                .and_then(|n| i32::try_from(n).ok())
                .unwrap_or(SOURCE_STATUS_READY);

            sources.push(RemoteSourceSummary {
                id: sid.to_string(),
                title: stitle,
                source_type,
                source_type_name: Some(resolve_source_type_name(source_type, smeta)),
                url,
                drive_doc_id,
                can_sync,
                status,
            });
        }
    }

    let source_count = sources.len();
    Some(RemoteNotebook {
        id,
        title,
        emoji,
        source_count,
        sources,
        is_owned,
        is_shared,
        created_at,
        modified_at,
    })
}

fn parse_notebook_list(val: &Value) -> Vec<RemoteNotebook> {
    let Some(outer) = val.as_array() else {
        return Vec::new();
    };
    let list = outer
        .first()
        .and_then(Value::as_array)
        .filter(|first| first.first().is_some_and(Value::is_array))
        .unwrap_or(outer);

    let mut out = Vec::new();
    for item in list {
        if let Some(arr) = item.as_array() {
            if let Some(nb) = parse_notebook_row(arr) {
                out.push(nb);
            }
        }
    }
    out
}

fn parse_single_notebook(val: &Value) -> Option<RemoteNotebook> {
    let outer = val.as_array()?;
    if let Some(inner) = outer.first().and_then(Value::as_array) {
        if inner.len() >= 3 && inner[2].is_string() {
            return parse_notebook_row(inner);
        }
    }
    parse_notebook_row(outer)
}
