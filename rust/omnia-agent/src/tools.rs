//! Compact 7-Tool Execution Engine + Progressive Skills + Lazy Host Tools + Security Gate.
//!
//! Security & path invariants enforced on EVERY call:
//! - Every file path is resolved with `crate::path_guard::resolve_tool_path` (`unrestricted = true`
//!   in default `ApprovalMode::Yolo`, strict workspace containment in opt-in restricted modes).
//! - Every file, patch, and shell action is evaluated against `crate::permissions::PermissionsEngine`
//!   (explicit user Allow/Deny rules & opt-in `strict_safety_rules()`; Deny ALWAYS wins).
//! - Every `shell` command runs inside a Win32 Job Object (`spawn_supervised_command`) with
//!   closed stdin, concurrent stdout/stderr draining, hard timeout, and guaranteed 0 orphans.

use crate::agent_store::AgentStore;
use crate::ast_edit::{ast_edit_source, ast_grep_path, AstLang, AstRewriteOp};
use crate::checkpoint::TurnCheckpointStore;
use crate::context::WorkspaceContextBundle;
use crate::dap::{DapAttachRequest, DapInitialBreakpoint, DapLaunchRequest, DapManager};
use crate::dynamic_plugins::{CordisPluginManager, DynamicPluginToolDef};
use crate::edit::{
    edit_file_by_hashline_with_unrestricted, edit_file_by_symbol_block_with_unrestricted,
    edit_file_guarded_with_unrestricted, format_hashline, line_hash_tag,
    run_fast_compiler_syntax_check, FileReadTracker,
};
use crate::graph_locator::{verify_syntax_delta, WorkspaceGraphIndex};
use crate::hooks::{HookEvent, HookRegistry};
use crate::lsp::LazyLspManager;
use crate::mcp_client::{McpManager, McpServerConfig};
use crate::memory_engine::{dispatch_memory_tool_json, MemoryEngine};
use crate::output_compressor::compress_tool_output;
use crate::patch::{apply_codex_patch_with_unrestricted, parse_codex_patch, FilePatchOp};
use crate::path_guard::{resolve_tool_path, sanitize_windows_path};
use crate::permissions::{ApprovalMode, PermissionDecision, PermissionRule, PermissionsEngine};
use crate::plugin::{builtin_deferred_semantic_tools, DeferredToolRegistry, ToolSpec};
use crate::ptc::{run_code_sandbox, PtcInnerToolOutput, PtcRunRequest, PtcToolInvoker};
use crate::pty_session::{PtyCreateRequest, PtyKind, PtyManager};
use crate::recipes::{discover_recipes, parse_recipe_yaml, validate_and_render_recipe};
use crate::sanitizer::{atomic_write_bom_free, format_fail_fast_error, sanitize_untrusted_text};
use crate::search::SearchMode;
use crate::supervisor::spawn_supervised_command;
use crate::swarm_runtime::{dispatch_swarm_tool_json, SwarmRuntime};
use crate::test_time_scaling::{dispatch_test_scale_tool_json, TestTimeScalingConfig};
use crate::web_tools::{
    web_fetch, web_fetch_structured, web_search_multi, web_search_wave, BrowserToolManager,
    WebSearchOptions, WebSearchScope,
};
use aho_corasick::AhoCorasickBuilder;
use anyhow::{bail, Context, Result};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use std::time::{Duration, Instant};

const MAX_READ_LINES_DEFAULT: usize = 400;
const MAX_READ_CHARS: usize = 20_000;
const MAX_BATCH_READ_CHARS: usize = 56_000;
const MIN_BATCH_FILE_READ_CHARS: usize = 8_000;
const MAX_BATCH_READ_FILES: usize = 8;
const MAX_SHELL_OUTPUT_CHARS: usize = 20_000;
const MAX_TOOL_OUTPUT_CHARS: usize = 20_000;
const SHELL_COMPACT_MIN_CHARS: usize = 1_800;

/// Optional interactive approval callback used when `PermissionsEngine` returns `Ask`.
pub type InteractiveApprover = Arc<
    dyn Fn(String, String) -> std::pin::Pin<Box<dyn std::future::Future<Output = bool> + Send>>
        + Send
        + Sync,
>;

/// Pluggable async callback for external MCP / Studio host extension tools registered in `DeferredToolRegistry`.
pub type ExtensionToolHandler = Arc<
    dyn Fn(
            String,
            Value,
        ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String>> + Send>>
        + Send
        + Sync,
>;

#[derive(Debug, Clone)]
pub struct ToolExecOutput {
    pub content: String,
    pub is_error: bool,
    pub is_host_tool: bool,
    pub duration_ms: u64,
}

/// Deferred 18-crate Omnia capability tools registered in `DeferredToolRegistry` (zero Token-0
/// prompt bloat; discoverable via `discover_tools` and callable via `invoke_extension_tool` or
/// direct dispatch). When compiled with `--features computer-use`, also exposes all 21 pure-Rust
/// `omnia-computer` desktop/background-window tools under the `omnia_computer_*` namespace.
#[must_use]
pub fn builtin_deferred_18crate_tools() -> Vec<ToolSpec> {
    let mut specs = vec![
        ToolSpec {
            name: "omnia_notebook_query".into(),
            description: "Query Omnia Atelier Notebook / local ResearchVault grounded RAG sources with inline [S###]/[G###] citations.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "query": { "type": "string", "description": "Question or retrieval query" },
                    "top_k": { "type": "integer", "description": "Maximum grounded chunks (1..=20, default 6)" },
                    "tier": { "type": "string", "enum": ["all", "local", "global"] }
                },
                "required": ["query"],
                "additionalProperties": false
            }),
            read_only: true,
        },
        ToolSpec {
            name: "omnia_downloader_enqueue".into(),
            description: "Validate an HTTP(S) URL (SSRF-safe, DRM-free) and plan a 1-128 stream OmniDrive Pro chunked byte-range download outside the workspace.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "url": { "type": "string", "description": "Public HTTP(S) URL to validate/plan" },
                    "content_length_bytes": { "type": "integer", "description": "Known byte length for range planning (optional)" },
                    "streams": { "type": "integer", "description": "Concurrent streams 1..=128 (default 8)" },
                    "min_chunk_bytes": { "type": "integer", "description": "Minimum bytes per chunk (default 262144)" },
                    "staging_dir": { "type": "string", "description": "External staging directory outside workspace" },
                    "enqueue": { "type": "boolean", "description": "Forward to live host/Studio downloader when extension_handler is registered" }
                },
                "required": ["url"],
                "additionalProperties": false
            }),
            read_only: false,
        },
        ToolSpec {
            name: "omnia_browser_action".into(),
            description: "Drive Omnia's isolated WebSocket CDP headless/headed browser (launch, navigate, click, type, eval, screenshot, close; never touches live Thorium).".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["launch", "navigate", "click", "type", "eval", "screenshot", "close"] },
                    "session_id": { "type": "string" },
                    "url": { "type": "string" },
                    "headless": { "type": "boolean" },
                    "selector": { "type": "string" },
                    "x": { "type": "number" },
                    "y": { "type": "number" },
                    "text": { "type": "string" },
                    "expression": { "type": "string" }
                },
                "required": ["action"],
                "additionalProperties": false
            }),
            read_only: false,
        },
        ToolSpec {
            name: "omnia_net_lab".into(),
            description: "Run pure-Rust Pro Network Lab diagnostics: NIC/Wi-Fi/VPN/NAT/STUN identity, RFC 1035 DNS benchmark & leak check, or proxy/PAC/TLS waterfall.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["identity", "dns", "proxy_tls", "snapshot"] },
                    "probe_public_ip": { "type": "boolean", "description": "Probe public IP/GeoIP/STUN (default false for fast offline-safe local check)" },
                    "run_benchmark": { "type": "boolean", "description": "Run active UDP DNS benchmark (default false)" },
                    "query_domain": { "type": "string" },
                    "force": { "type": "boolean" }
                },
                "additionalProperties": false
            }),
            read_only: true,
        },
        ToolSpec {
            name: "omnia_hardware_snapshot".into(),
            description: "Collect zero-subprocess host hardware profile (RAM/VRAM/CPU tier) or live system snapshot (CPU%, disks, omnia-* RSS, listening TCP ports).".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "mode": { "type": "string", "enum": ["profile", "snapshot"] }
                },
                "additionalProperties": false
            }),
            read_only: true,
        },
        ToolSpec {
            name: "omnia_super_engine".into(),
            description: "Drive Omnia's executable unified /super-plan & /super-run orchestrator (status, capabilities, plan, run, cancel, steer, record_audit, complete; lossless .agents/super/engine_state.json).".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["status", "capabilities", "plan", "run", "cancel", "steer", "record_audit", "complete"] },
                    "goal": { "type": "string" },
                    "scaffold_artifacts": { "type": "boolean" },
                    "text": { "type": "string" },
                    "reason": { "type": "string" },
                    "reviewer": { "type": "string" },
                    "commit_sha": { "type": "string" },
                    "tree_sha": { "type": "string" },
                    "findings": { "type": "integer" },
                    "summary": { "type": "string" },
                    "sync_lessons": { "type": "boolean" }
                },
                "additionalProperties": false
            }),
            read_only: false,
        },
        ToolSpec {
            name: "omnia_learn_sync".into(),
            description: "Run 3-way atomic global /learn lesson sync across Antigravity, OmniaData, and Codex (with secret redaction and deduplication).".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "lesson": { "type": "string", "description": "Optional markdown lesson line to append to pending-global-lessons.md before syncing" }
                },
                "additionalProperties": false
            }),
            read_only: false,
        },
        ToolSpec {
            name: "omnia_proceed_policy".into(),
            description: "Read or update /auto-proceed policy (off | standard | full) in .agents/super/engine_state.json and audit log .agents/super/proceed-decisions.jsonl.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "action": { "type": "string", "enum": ["status", "set"] },
                    "policy": { "type": "string", "enum": ["off", "standard", "full"] },
                    "reason": { "type": "string" }
                },
                "additionalProperties": false
            }),
            read_only: false,
        },
        ToolSpec {
            name: "omnia_boost_escalate".into(),
            description: "Evaluate 2-strike RCA -> /boost cross-pool model & EffortLevel::Max escalation policy.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "current_model": { "type": "string" },
                    "strikes": { "type": "integer" }
                },
                "additionalProperties": false
            }),
            read_only: false,
        },
        ToolSpec {
            name: "omnia_arena_run".into(),
            description: "Inspect opt-in Test-Time Scaling / Multi-Model Arena status or run deterministic source slop scan.".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "mode": { "type": "string", "enum": ["status", "slop_scan"] },
                    "language": { "type": "string", "enum": ["rust", "python", "typescript"] },
                    "source": { "type": "string" }
                },
                "additionalProperties": false
            }),
            read_only: false,
        },
        ToolSpec {
            name: "omnia_artifact_inspect".into(),
            description: "Pure-Rust static binary, package, model & entropy/anomaly inspector (PE32/PE32+, ELF, Mach-O, WASM, GGUF, Safetensors, .pyc, ZIP/APK/JAR/Office, SQLite, JS/HTML/Text; Shannon entropy, imports/delay-load, security signals, anomalies & nextActions).".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "File path to inspect statically (relative to workspace or absolute in YOLO mode)" },
                    "inline_name": { "type": "string", "description": "Optional virtual filename when passing inline_text instead of path" },
                    "inline_text": { "type": "string", "description": "Optional inline text/JS/HTML content to inspect offline without reading disk" },
                    "max_bytes": { "type": "integer", "description": "Optional max byte cap to read (default 33554432 = 32 MiB)" },
                    "list_formats": { "type": "boolean", "description": "If true, return supported static inspection formats" }
                },
                "additionalProperties": false
            }),
            read_only: true,
        },
    ];

    #[cfg(feature = "computer-use")]
    {
        let cu = omnia_computer::computer_tools(omnia_computer::ComputerConfig::default());
        for s in cu.specs() {
            specs.push(ToolSpec {
                name: format!("omnia_{}", s.name),
                description: s.description,
                parameters: s.input_schema,
                read_only: s.effect == omnia_computer::ToolEffect::ReadOnly,
            });
        }
    }

    #[cfg(not(feature = "computer-use"))]
    {
        specs.push(ToolSpec {
            name: "omnia_computer_dispatch".into(),
            description: "Bridge to Omnia pure-Rust Windows computer-use tools (21 foreground UIA + background window tools; compile with --features computer-use or route via Studio /api/v5/computer/dispatch).".into(),
            parameters: json!({
                "type": "object",
                "properties": {
                    "tool": { "type": "string", "description": "Computer tool name, e.g. computer_windows or omnia_computer_snapshot" },
                    "arguments": { "type": "object", "additionalProperties": true }
                },
                "required": ["tool"],
                "additionalProperties": false
            }),
            read_only: false,
        });
    }

    specs
}

/// Weak-referenced canonical per-file async mutex preventing concurrent overlapping edits
/// to the same file (including case-aliased paths on Windows) with deadlock-free sorted multi-lock.
#[derive(Default)]
pub struct FileMutationLocks {
    locks: Mutex<BTreeMap<PathBuf, Weak<tokio::sync::Mutex<()>>>>,
}

impl FileMutationLocks {
    /// Resolves `path` onto a canonical lock key using the deepest existing ancestor so
    /// not-yet-created files and Windows case-aliases serialize on the exact same mutex.
    #[must_use]
    pub fn canonical_key(path: &Path) -> PathBuf {
        let mut probe = path.to_path_buf();
        let mut tail_parts = Vec::new();
        while !probe.exists() {
            let Some(name) = probe.file_name() else {
                break;
            };
            tail_parts.push(name.to_os_string());
            if !probe.pop() {
                break;
            }
        }
        let mut resolved = fs::canonicalize(&probe).unwrap_or(probe);
        for part in tail_parts.into_iter().rev() {
            resolved.push(part);
        }
        let clean = sanitize_windows_path(&resolved);
        #[cfg(windows)]
        {
            PathBuf::from(clean.to_string_lossy().to_ascii_lowercase())
        }
        #[cfg(not(windows))]
        {
            clean
        }
    }

    fn get_or_create_lock(&self, key: PathBuf) -> Arc<tokio::sync::Mutex<()>> {
        let mut map = self.locks.lock().unwrap();
        // Opportunistically prune released Weak entries so memory stays bounded.
        if map.len() > 64 {
            map.retain(|_, w| w.strong_count() > 0);
        }
        if let Some(existing) = map.get(&key).and_then(Weak::upgrade) {
            return existing;
        }
        let fresh = Arc::new(tokio::sync::Mutex::new(()));
        map.insert(key, Arc::downgrade(&fresh));
        fresh
    }

    /// Acquires exclusive mutation ownership for `path`, checking `cancel_flag` while waiting.
    pub async fn acquire(
        &self,
        path: &Path,
        cancel_flag: &AtomicBool,
    ) -> Result<tokio::sync::OwnedMutexGuard<()>> {
        let key = Self::canonical_key(path);
        let lock = self.get_or_create_lock(key);
        loop {
            if cancel_flag.load(Ordering::Relaxed) {
                bail!("file mutation cancelled while waiting for lock on `{}`", path.display());
            }
            match tokio::time::timeout(Duration::from_millis(50), lock.clone().lock_owned()).await {
                Ok(guard) => return Ok(guard),
                Err(_) => continue,
            }
        }
    }

    /// Acquires locks across multiple files in sorted canonical order (deadlock-free).
    pub async fn acquire_many(
        &self,
        paths: &[PathBuf],
        cancel_flag: &AtomicBool,
    ) -> Result<Vec<tokio::sync::OwnedMutexGuard<()>>> {
        let mut keys: Vec<PathBuf> = paths.iter().map(|p| Self::canonical_key(p)).collect();
        keys.sort();
        keys.dedup();
        let mut guards = Vec::with_capacity(keys.len());
        for key in keys {
            let lock = self.get_or_create_lock(key.clone());
            let guard = loop {
                if cancel_flag.load(Ordering::Relaxed) {
                    bail!(
                        "multi-file mutation cancelled while waiting for lock on `{}`",
                        key.display()
                    );
                }
                match tokio::time::timeout(Duration::from_millis(50), lock.clone().lock_owned())
                    .await
                {
                    Ok(g) => break g,
                    Err(_) => continue,
                }
            };
            guards.push(guard);
        }
        Ok(guards)
    }

    /// Prunes released weak references and returns the number of currently active file locks.
    #[must_use]
    pub fn active_lock_count(&self) -> usize {
        let mut map = self.locks.lock().unwrap();
        map.retain(|_, w| w.strong_count() > 0);
        map.len()
    }
}

#[derive(Clone)]
pub struct ToolRuntime {
    pub session_key: String,
    pub workspace_root: PathBuf,
    pub approval_mode: ApprovalMode,
    pub workspace_trusted: bool,
    pub permission_rules: Vec<PermissionRule>,
    pub read_tracker: FileReadTracker,
    pub graph_index: Arc<Mutex<WorkspaceGraphIndex>>,
    pub context_bundle: Arc<WorkspaceContextBundle>,
    pub db: Option<AgentStore>,
    pub approver: Option<InteractiveApprover>,
    pub cancel_flag: Arc<AtomicBool>,
    /// D6 CaMeL/ARGUS provenance taint flag: escalates subsequent `shell`/`write`/`edit`/`patch`
    /// from `Yolo`/`Write` -> `AlwaysAsk` if prompt-injection or Unicode tag smuggling was detected!
    pub tainted_by_injection_signal: Arc<AtomicBool>,
    /// D2 BLAKE3 + deflate copy-on-write turn checkpoint store (never writes inside user workspace).
    pub checkpoint_store: Arc<Mutex<TurnCheckpointStore>>,
    /// D7 KV-cache-invariant deferred MCP/extension tool registry (populated with semantic LSP/graph tools).
    pub deferred_tools: Arc<DeferredToolRegistry>,
    /// Lazy On-Demand LSP coordinator (`0 ms` cold start).
    pub lsp_manager: LazyLspManager,
    /// Optional host/MCP extension dispatcher.
    pub extension_handler: Option<ExtensionToolHandler>,
    /// Current active turn index stamped by `NativeSuperEngine`.
    pub current_turn: Arc<AtomicU32>,
    /// MCP 2026-07-28 client manager (stdio zero-flash, HTTP/SSE, OAuth PKCE/CIMD, tasks, search).
    pub mcp_manager: Arc<McpManager>,
    /// Persistent ConPTY interactive shell + Python REPL manager.
    pub pty_manager: Arc<PtyManager>,
    /// Debug Adapter Protocol client (`debugpy`, `lldb-dap`, `dlv`).
    pub dap_manager: Arc<DapManager>,
    /// Isolated WebSocket CDP browser manager (never touches Thorium).
    pub browser_manager: Arc<BrowserToolManager>,
    /// 25-event lifecycle hook registry (`exit 2` deterministic block).
    pub hook_registry: Arc<HookRegistry>,
    /// Cordis dynamic reversible plugin + Creator Mode manager.
    pub dynamic_plugins: Arc<CordisPluginManager>,
    /// Hindsight/Graphiti/HippoRAG/ACE memory engine.
    pub memory: Option<Arc<MemoryEngine>>,
    /// Bidirectional all-to-all peer-mesh swarm & advisor watchdog runtime.
    pub swarm: Arc<SwarmRuntime>,
    /// Test-time scaling configuration.
    pub tts_config: TestTimeScalingConfig,
    /// Lazily opened dual-tier persistent ResearchVault (`Local` + `Global` SQLite WAL RAG).
    pub research_vault: Arc<Mutex<Option<Arc<omnia_harness::research_vault::ResearchVault>>>>,
    /// Lazily opened persisted DeepThinkEngine (5-stage multi-hypothesis & falsification ledger).
    pub deep_think: Arc<Mutex<Option<Arc<omnia_harness::deep_think::DeepThinkEngine>>>>,
    /// Lazily opened 12-Artifact Proactive Lifecycle OS & 2-Tier Lessons store.
    pub artifact_os: Arc<Mutex<Option<Arc<omnia_harness::artifact_os::ArtifactOs>>>>,
    /// Lazily loaded Bilingual SkillRegistry + 1,001-entry Zero-Bloat Cold Vault.
    pub skill_registry: Arc<Mutex<Option<Arc<omnia_harness::skill_registry::SkillRegistry>>>>,
    /// Lazily initialized pure-Rust Windows computer-use dispatcher (only when `computer-use` feature is enabled).
    #[cfg(feature = "computer-use")]
    pub computer_tools: Arc<Mutex<Option<omnia_computer::ComputerTools>>>,
    /// Explicit per-tool handlers registered via `register_deferred_tool`.
    pub deferred_handlers: Arc<Mutex<HashMap<String, ExtensionToolHandler>>>,
    /// Dynamic read-only flag overrides for deferred tools.
    pub read_only_overrides: Arc<Mutex<HashSet<String>>>,
    /// Weak-referenced canonical per-file async mutex serializing overlapping file mutations.
    pub file_mutations: Arc<FileMutationLocks>,
}

impl ToolRuntime {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        workspace_root: PathBuf,
        approval_mode: ApprovalMode,
        workspace_trusted: bool,
        permission_rules: Vec<PermissionRule>,
        graph_index: Arc<Mutex<WorkspaceGraphIndex>>,
        context_bundle: Arc<WorkspaceContextBundle>,
        db: Option<AgentStore>,
        approver: Option<InteractiveApprover>,
        cancel_flag: Arc<AtomicBool>,
    ) -> Self {
        let session_key = format!("rt-{}", uuid::Uuid::new_v4());
        Self::new_with_session(
            session_key,
            workspace_root,
            approval_mode,
            workspace_trusted,
            permission_rules,
            graph_index,
            context_bundle,
            db,
            approver,
            cancel_flag,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new_with_session(
        session_key: String,
        workspace_root: PathBuf,
        approval_mode: ApprovalMode,
        workspace_trusted: bool,
        permission_rules: Vec<PermissionRule>,
        graph_index: Arc<Mutex<WorkspaceGraphIndex>>,
        context_bundle: Arc<WorkspaceContextBundle>,
        db: Option<AgentStore>,
        approver: Option<InteractiveApprover>,
        cancel_flag: Arc<AtomicBool>,
    ) -> Self {
        let clean_root = sanitize_windows_path(&workspace_root);
        let cp_store = TurnCheckpointStore::new(session_key.clone(), db.clone());
        let hook_registry = Arc::new(
            HookRegistry::load_from_workspace(&clean_root)
                .unwrap_or_else(|_| HookRegistry::new(&clean_root)),
        );
        let dynamic_plugins = Arc::new(CordisPluginManager::new(&clean_root));
        let _ = dynamic_plugins.discover(Some(&hook_registry));

        let mut deferred = DeferredToolRegistry::new();
        for spec in builtin_deferred_semantic_tools() {
            deferred.register(spec);
        }
        let mut ro_overrides = HashSet::new();
        for spec in builtin_deferred_18crate_tools() {
            if spec.read_only {
                ro_overrides.insert(spec.name.clone());
            }
            deferred.register(spec);
        }
        for (tool_name, def) in dynamic_plugins.active_tools() {
            if def.read_only {
                ro_overrides.insert(tool_name.clone());
            }
            deferred.register(ToolSpec {
                name: tool_name,
                description: def.description,
                parameters: def.parameters,
                read_only: def.read_only,
            });
        }
        let memory = if cfg!(test) && db.is_none() {
            MemoryEngine::open_in_memory().ok().map(Arc::new)
        } else {
            MemoryEngine::open_default(db.clone())
                .or_else(|_| MemoryEngine::open_in_memory())
                .ok()
                .map(Arc::new)
        };
        let swarm = Arc::new(SwarmRuntime::new(6, memory.clone()));

        Self {
            session_key,
            lsp_manager: LazyLspManager::new(clean_root.clone()),
            mcp_manager: Arc::new(McpManager::new(&clean_root)),
            pty_manager: Arc::new(PtyManager::new(&clean_root)),
            dap_manager: Arc::new(DapManager::new(&clean_root)),
            browser_manager: Arc::new(BrowserToolManager::new()),
            hook_registry,
            dynamic_plugins,
            memory,
            swarm,
            tts_config: TestTimeScalingConfig::default(),
            research_vault: Arc::new(Mutex::new(None)),
            deep_think: Arc::new(Mutex::new(None)),
            artifact_os: Arc::new(Mutex::new(None)),
            skill_registry: Arc::new(Mutex::new(None)),
            #[cfg(feature = "computer-use")]
            computer_tools: Arc::new(Mutex::new(None)),
            workspace_root: clean_root,
            approval_mode,
            workspace_trusted,
            permission_rules,
            read_tracker: FileReadTracker::new(),
            graph_index,
            context_bundle,
            db,
            approver,
            cancel_flag,
            tainted_by_injection_signal: Arc::new(AtomicBool::new(false)),
            checkpoint_store: Arc::new(Mutex::new(cp_store)),
            deferred_tools: Arc::new(deferred),
            extension_handler: None,
            current_turn: Arc::new(AtomicU32::new(1)),
            deferred_handlers: Arc::new(Mutex::new(HashMap::new())),
            read_only_overrides: Arc::new(Mutex::new(ro_overrides)),
            file_mutations: Arc::new(FileMutationLocks::default()),
        }
    }

    /// Registers a live deferred extension tool schema + executable async handler.
    pub fn register_deferred_tool(
        &mut self,
        spec: ToolSpec,
        read_only: bool,
        handler: ExtensionToolHandler,
    ) {
        let name = spec.name.clone();
        Arc::make_mut(&mut self.deferred_tools).register(spec);
        self.deferred_handlers.lock().unwrap().insert(name.clone(), handler);
        if read_only {
            self.read_only_overrides.lock().unwrap().insert(name);
        }
    }

    pub fn is_read_only_tool(name: &str) -> bool {
        matches!(
            name,
            "read_file"
                | "search_code"
                | "workspace_map"
                | "load_skill"
                | "discover_tools"
                | "lsp_query"
                | "graph_traverse"
                | "search_entity"
                | "ast_grep"
                | "web_fetch"
                | "web_search"
                | "verify_artifact"
                | "stem_verify"
                | "omni_skills"
                | "memory_recall"
                | "swarm_read"
                | "advisor_check"
                | "omni_kanban_list"
                | "omni_kb_search"
                | "omnia_notebook_query"
                | "omnia_net_lab"
                | "omnia_hardware_snapshot"
                | "omnia_artifact_inspect"
                | "omnia_computer_windows"
                | "omnia_computer_snapshot"
                | "omnia_computer_screenshot"
                | "omnia_computer_ocr"
                | "omnia_computer_find_text"
                | "omnia_computer_window_list"
                | "omnia_computer_window_screenshot"
                | "omnia_computer_window_ocr"
                | "omnia_computer_window_find_text"
        )
    }

    #[must_use]
    pub fn is_tool_read_only(&self, name: &str) -> bool {
        Self::is_read_only_tool(name) || self.read_only_overrides.lock().unwrap().contains(name)
    }

    fn format_post_edit_diagnostics(&self, abs: &Path, run_compiler_check: bool) -> Option<String> {
        let mut notes = Vec::new();
        if run_compiler_check {
            if let Some(compiler_diag) = run_fast_compiler_syntax_check(&self.workspace_root, abs) {
                notes.push(compiler_diag);
            }
        }
        let diags = self.lsp_manager.diagnostics_for_file(abs, 200);
        for d in diags.into_iter().take(12) {
            notes.push(format!(
                "[{}] {}:{}:{}: {}",
                d.source.as_deref().unwrap_or(&d.severity),
                d.severity,
                d.line,
                d.column,
                d.message
            ));
        }
        if notes.is_empty() {
            None
        } else {
            Some(notes.join("\n"))
        }
    }

    fn sanitize_and_track_taint(&self, raw: &str, label: &str) -> String {
        let rep = sanitize_untrusted_text(raw, label);
        if rep.tainted {
            self.tainted_by_injection_signal
                .store(true, Ordering::Relaxed);
        }
        rep.cleaned
    }
}

/// Deterministic head+tail truncation keeping omitted line/byte counts (`<= 4,500` tok / `15,500` chars).
#[must_use]
pub(crate) fn bound_head_tail_chars(input: &str, max_chars: usize) -> String {
    let total_chars = input.chars().count();
    if total_chars <= max_chars || max_chars < 512 {
        return input.to_owned();
    }
    let head_keep = (max_chars * 7) / 10;
    let tail_keep = max_chars.saturating_sub(head_keep).saturating_sub(140);
    let head: String = input.chars().take(head_keep).collect();
    let tail: String = input
        .chars()
        .skip(total_chars.saturating_sub(tail_keep))
        .collect();
    let omitted_chars = total_chars.saturating_sub(head_keep + tail_keep);
    let omitted_lines = input
        .chars()
        .skip(head_keep)
        .take(omitted_chars)
        .filter(|&c| c == '\n')
        .count();
    format!(
        "{head}\n\n[... truncated {omitted_chars} chars / {omitted_lines} lines to stay within <=4,500-token safe read budget ...]\n\n{tail}"
    )
}

impl ToolRuntime {

    #[inline]
    fn is_unrestricted_paths(&self) -> bool {
        matches!(self.approval_mode, ApprovalMode::Yolo)
    }

    pub async fn authorize(&self, perm_tool: &str, target: &str) -> Result<()> {
        self.authorize_any(&[perm_tool], target).await
    }

    /// Unified multi-alias permission evaluation:
    /// - Deny ALWAYS wins across every alias.
    /// - D6 Provenance Taint Escalation (`CaMeL`/`ARGUS`): in opt-in `ApprovalMode::Write`,
    ///   indirect prompt-injection taint escalates privileged actions to `AlwaysAsk`;
    ///   in default `ApprovalMode::Yolo`, never silently downgrades `Yolo -> AlwaysAsk`.
    /// - Allow wins if ANY alias evaluates to Allow (and none Deny).
    /// - Ask prompts the interactive `approver` AT MOST ONCE.
    pub async fn authorize_any(&self, perm_tools: &[&str], target: &str) -> Result<()> {
        let primary = perm_tools.first().copied().unwrap_or("tool");
        let is_privileged = perm_tools.iter().any(|a| {
            matches!(
                a.to_ascii_lowercase().as_str(),
                "bash" | "shell" | "write" | "edit" | "patch" | "extension"
            )
        });
        let tainted = self.tainted_by_injection_signal.load(Ordering::Relaxed);
        let effective_mode = if tainted
            && is_privileged
            && matches!(self.approval_mode, ApprovalMode::Write)
        {
            ApprovalMode::AlwaysAsk
        } else {
            self.approval_mode
        };

        let mut any_allow = false;
        let mut ask_reason = String::new();

        for &alias in perm_tools {
            let eval = PermissionsEngine::evaluate(
                &self.permission_rules,
                self.workspace_trusted,
                alias,
                target,
                effective_mode,
            );
            match eval.decision {
                PermissionDecision::Deny => {
                    bail!("Permission denied ({alias}): {}", eval.reason);
                }
                PermissionDecision::Allow => {
                    any_allow = true;
                }
                PermissionDecision::Ask => {
                    if ask_reason.is_empty() {
                        ask_reason = if tainted && effective_mode != self.approval_mode {
                            format!(
                                "Provenance taint escalated {:?} -> AlwaysAsk after prompt-injection/Unicode-tag signal ({})",
                                self.approval_mode, eval.reason
                            )
                        } else {
                            eval.reason
                        };
                    }
                }
            }
        }

        if any_allow {
            return Ok(());
        }

        if let Some(ref cb) = self.approver {
            let approved = cb(primary.to_string(), target.to_string()).await;
            if approved {
                Ok(())
            } else {
                bail!("User denied {primary} on '{target}'")
            }
        } else {
            bail!("Action requires interactive approval ({primary} on '{target}'): {ask_reason}")
        }
    }

    pub fn authorize_sync_non_interactive(&self, perm_tool: &str, target: &str) -> Result<()> {
        let eval = PermissionsEngine::evaluate(
            &self.permission_rules,
            self.workspace_trusted,
            perm_tool,
            target,
            self.approval_mode,
        );
        match eval.decision {
            PermissionDecision::Allow => Ok(()),
            PermissionDecision::Deny => bail!("Permission denied ({perm_tool}): {}", eval.reason),
            PermissionDecision::Ask => bail!(
                "Action requires approval ({perm_tool} on '{target}'): {}",
                eval.reason
            ),
        }
    }

    pub async fn execute(&self, tool_name: &str, args: &Value) -> ToolExecOutput {
        let t0 = Instant::now();
        let is_host = tool_name.starts_with("omni_") || tool_name.starts_with("mcp__");
        let (pre, effective_args) = match self.run_pre_tool_hook(tool_name, args, is_host, t0).await {
            Ok(pair) => pair,
            Err(blocked_out) => return blocked_out,
        };
        let res = if tool_name == "run_code" {
            self.exec_run_code(&effective_args).await
        } else {
            self.dispatch_non_ptc_tool(tool_name, &effective_args).await
        };
        self.finish_hooked_exec(tool_name, is_host, t0, pre, effective_args, res)
            .await
    }

    async fn execute_non_ptc(&self, tool_name: &str, args: &Value) -> ToolExecOutput {
        let t0 = Instant::now();
        let is_host = tool_name.starts_with("omni_") || tool_name.starts_with("mcp__");
        let (pre, effective_args) = match self.run_pre_tool_hook(tool_name, args, is_host, t0).await {
            Ok(pair) => pair,
            Err(blocked_out) => return blocked_out,
        };
        let res = if tool_name == "run_code" {
            Err(anyhow::anyhow!("recursive run_code inside PTC sandbox is forbidden"))
        } else {
            self.dispatch_non_ptc_tool(tool_name, &effective_args).await
        };
        self.finish_hooked_exec(tool_name, is_host, t0, pre, effective_args, res)
            .await
    }

    async fn run_pre_tool_hook(
        &self,
        tool_name: &str,
        args: &Value,
        is_host: bool,
        t0: Instant,
    ) -> std::result::Result<(crate::hooks::HookDispatchOutcome, Value), ToolExecOutput> {
        let pre = self
            .hook_registry
            .dispatch(
                HookEvent::PreToolUse,
                Some(tool_name),
                json!({ "tool": tool_name, "arguments": args }),
            )
            .await;
        if pre.blocked {
            return Err(ToolExecOutput {
                content: format!(
                    "Error: blocked by PreToolUse hook ({}): {}",
                    pre.blocking_hook_id.as_deref().unwrap_or("hook"),
                    pre.block_reason
                        .clone()
                        .unwrap_or_else(|| "deterministic exit 2 block".into())
                ),
                is_error: true,
                is_host_tool: is_host,
                duration_ms: t0.elapsed().as_millis() as u64,
            });
        }
        let effective_args = pre
            .revised_input
            .as_ref()
            .and_then(|v| v.get("arguments").cloned().or_else(|| Some(v.clone())))
            .unwrap_or_else(|| args.clone());
        Ok((pre, effective_args))
    }

    async fn finish_hooked_exec(
        &self,
        tool_name: &str,
        is_host: bool,
        t0: Instant,
        pre: crate::hooks::HookDispatchOutcome,
        effective_args: Value,
        res: Result<String>,
    ) -> ToolExecOutput {
        let duration_ms = t0.elapsed().as_millis() as u64;
        match res {
            Ok(mut content) => {
                let post = self
                    .hook_registry
                    .dispatch(
                        HookEvent::PostToolUse,
                        Some(tool_name),
                        json!({
                            "tool": tool_name,
                            "arguments": effective_args,
                            "duration_ms": duration_ms
                        }),
                    )
                    .await;
                let mut ctx_notes = pre.additional_context;
                ctx_notes.extend(post.additional_context);
                if !ctx_notes.is_empty() {
                    content.push_str("\n[hooks] ");
                    content.push_str(&ctx_notes.join(" | "));
                }
                let out_cap = if (tool_name == "read_file"
                    && effective_args.get("paths").and_then(Value::as_array).is_some())
                    || (tool_name == "run_code"
                        && effective_args
                            .get("code")
                            .and_then(Value::as_str)
                            .is_some_and(|c| c.contains("read_file") || c.contains("parallel(")))
                {
                    MAX_BATCH_READ_CHARS
                } else {
                    MAX_TOOL_OUTPUT_CHARS
                };
                ToolExecOutput {
                    content: cap_output_traceback_preserving(&content, out_cap),
                    is_error: false,
                    is_host_tool: is_host,
                    duration_ms,
                }
            }
            Err(err) => {
                let err_str = err.to_string();
                let (recovery_hint, next_actions) =
                    structured_error_recovery_hint(tool_name, &err_str);
                let _ = self
                    .hook_registry
                    .dispatch(
                        HookEvent::PostToolUseFailure,
                        Some(tool_name),
                        json!({
                            "tool": tool_name,
                            "error": err_str,
                            "recoveryHint": recovery_hint,
                            "nextActions": next_actions,
                            "duration_ms": duration_ms
                        }),
                    )
                    .await;
                let content = if err_str.trim_start().starts_with('{')
                    || err_str.contains("recovery_hint:")
                {
                    format!("Error: {err_str}")
                } else {
                    format!(
                        "Error: {err_str}\n[recovery_hint: {recovery_hint} | next_actions: {}]",
                        next_actions.join(", ")
                    )
                };
                ToolExecOutput {
                    content,
                    is_error: true,
                    is_host_tool: is_host,
                    duration_ms,
                }
            }
        }
    }

    async fn dispatch_non_ptc_tool(&self, tool_name: &str, args: &Value) -> Result<String> {
        match tool_name {
            "invoke_extension_tool" => self.exec_invoke_extension_tool(args).await,
            _ => self.dispatch_leaf_tool(tool_name, args).await,
        }
    }

    async fn dispatch_leaf_tool(&self, tool_name: &str, args: &Value) -> Result<String> {
        match tool_name {
            "read_file" => self.exec_read_file(args).await,
            "edit_file" => self.exec_edit_file(args).await,
            "apply_patch" | "patch_file" => self.exec_apply_patch(args).await,
            "write_file" => self.exec_write_file(args).await,
            "search_code" => self.exec_search_code(args).await,
            "workspace_map" => self.exec_workspace_map(args).await,
            "shell" => self.exec_shell(args).await,
            "load_skill" => self.exec_load_skill(args).await,
            "discover_tools" => self.exec_discover_tools(args).await,
            "lsp_query" => self.exec_lsp_query(args).await,
            "graph_traverse" => self.exec_graph_traverse(args),
            "search_entity" => self.exec_search_entity(args),
            "ast_grep" => self.exec_ast_grep(args).await,
            "ast_edit" => self.exec_ast_edit(args).await,
            "pty_exec" => self.exec_pty_exec(args).await,
            "dap" => self.exec_dap(args).await,
            "web_fetch" => self.exec_web_fetch(args).await,
            "web_search" => self.exec_web_search(args).await,
            "deep_research" => self.exec_deep_research(args).await,
            "deep_think" => self.exec_deep_think(args).await,
            "workspace_lifecycle" => self.exec_workspace_lifecycle(args).await,
            "skill_codify" => self.exec_skill_codify(args).await,
            "verify_artifact" => self.exec_verify_artifact(args).await,
            "stem_verify" => crate::builtin_stem::dispatch_stem_verify(args),
            "omni_skills" => self.exec_omni_skills(args).await,
            "browser" => self.exec_browser(args).await,
            "mcp_call" => self.exec_mcp_call(args).await,
            "mcp_manage" => self.exec_mcp_manage(args).await,
            "recipe_run" => self.exec_recipe_run(args).await,
            "plugin_manage" => self.exec_plugin_manage(args).await,
            "memory_recall" | "memory_retain" | "memory_reflect" | "memory_edit" => {
                let mem = self
                    .memory
                    .as_ref()
                    .context("memory engine unavailable")?;
                dispatch_memory_tool_json(mem, &self.workspace_root, tool_name, args)
            }
            "swarm_register" | "swarm_message" | "swarm_read" | "auto_parallel_plan"
            | "advisor_check" => dispatch_swarm_tool_json(&self.swarm, tool_name, args),
            "test_scale_run" | "omnia_arena_run" => {
                dispatch_test_scale_tool_json(&self.tts_config, args)
            }
            "omnia_notebook_query" => self.exec_omnia_notebook_query(args).await,
            "omnia_downloader_enqueue" => self.exec_omnia_downloader_enqueue(args).await,
            "omnia_browser_action" => self.exec_browser(args).await,
            "omnia_net_lab" => self.exec_omnia_net_lab(args).await,
            "omnia_hardware_snapshot" => self.exec_omnia_hardware_snapshot(args).await,
            "omnia_super_engine" => self.exec_omnia_super_engine(args).await,
            "omnia_learn_sync" => self.exec_omnia_learn_sync(args).await,
            "omnia_proceed_policy" => self.exec_omnia_proceed_policy(args).await,
            "omnia_boost_escalate" => self.exec_omnia_boost_escalate(args).await,
            "omnia_artifact_inspect" => self.exec_omnia_artifact_inspect(args).await,
            name if name == "omnia_computer_dispatch" || name.starts_with("omnia_computer_") => {
                self.exec_omnia_computer_tool(name, args).await
            }
            other => {
                let handler_opt = self.deferred_handlers.lock().unwrap().get(other).cloned();
                if let Some(h) = handler_opt {
                    self.authorize("extension", other).await?;
                    return h(other.to_owned(), args.clone()).await;
                }
                if other.starts_with("mcp__") || other.starts_with("omni_") {
                    return self.exec_host_tool(other, args).await;
                }
                if let Some((_, def)) = self
                    .dynamic_plugins
                    .active_tools()
                    .into_iter()
                    .find(|(n, _)| n == other)
                {
                    return self.exec_dynamic_plugin_tool(other, &def, args).await;
                }
                Err(anyhow::anyhow!(
                    "{}",
                    format_fail_fast_error(
                        "unknown tool",
                        "tool_name",
                        other,
                        "Use one of the active workspace tools, run_code, or discover_tools"
                    )
                ))
            }
        }
    }

    async fn read_single_file_formatted(
        &self,
        rel: &str,
        start_opt: Option<usize>,
        end_opt: Option<usize>,
        symbol_opt: Option<&str>,
        char_budget: usize,
    ) -> Result<String> {
        let abs = resolve_tool_path(&self.workspace_root, rel, self.is_unrestricted_paths())?;
        self.authorize("read", &abs.to_string_lossy()).await?;

        if abs.is_dir() {
            let mut items = Vec::new();
            for entry in fs::read_dir(&abs)?.flatten() {
                let mut name = entry.file_name().to_string_lossy().into_owned();
                if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                    name.push('/');
                }
                items.push(name);
            }
            items.sort();
            return Ok(format!(
                "Directory '{rel}' ({} entries):\n{}",
                items.len(),
                items.join("\n")
            ));
        }

        const MAX_READ_FILE_BYTES: u64 = 64 * 1024 * 1024;
        let file_meta = fs::metadata(&abs).with_context(|| {
            format_fail_fast_error(
                "failed to stat file",
                "path",
                rel,
                "Verify path exists via workspace_map or search_code",
            )
        })?;
        if file_meta.len() > MAX_READ_FILE_BYTES {
            bail!(
                "{}",
                format_fail_fast_error(
                    "file exceeds 64 MiB read_file safety cap",
                    "path",
                    &format!("{rel} ({} bytes)", file_meta.len()),
                    "Inspect targeted slices using search_code or bounded shell head/tail"
                )
            );
        }

        let raw_bytes = fs::read(&abs).with_context(|| {
            format_fail_fast_error(
                "failed to read file",
                "path",
                rel,
                "Verify path exists via workspace_map or search_code",
            )
        })?;
        let text = if crate::office_reader::is_supported_document_extension(&abs) {
            self.read_tracker.record_read(&abs, &raw_bytes);
            crate::office_reader::extract_document_text(&abs, &raw_bytes)?
                .unwrap_or_default()
                .replace("\r\n", "\n")
        } else {
            if raw_bytes.iter().take(4096).any(|&b| b == 0) {
                bail!(
                    "{}",
                    format_fail_fast_error(
                        "binary file cannot be read as UTF-8 text",
                        "path",
                        &format!("{rel} ({} bytes)", raw_bytes.len()),
                        "Inspect binary metadata via shell instead of read_file"
                    )
                );
            }
            // Record full file hash for Claude Code Pre-Read Guard
            self.read_tracker.record_read(&abs, &raw_bytes);
            String::from_utf8_lossy(&raw_bytes).replace("\r\n", "\n")
        };
        let lines: Vec<&str> = if text.is_empty() {
            Vec::new()
        } else {
            text.strip_suffix('\n')
                .unwrap_or(&text)
                .split('\n')
                .collect()
        };
        let total = lines.len();

        let rel_norm = abs
            .strip_prefix(&self.workspace_root)
            .unwrap_or(&abs)
            .to_string_lossy()
            .replace('\\', "/");

        // D5: Symbol-targeted AST span jump (`read_file(path, symbol="...")`)
        let (eff_start_opt, eff_end_opt, symbol_banner) = if let Some(sym_q) = symbol_opt {
            let mut g = self.graph_index.lock().unwrap();
            let _ = g.refresh();
            if let Some(sym) = g.find_symbol_span(&rel_norm, sym_q).cloned() {
                let s1 = (sym.start_line as usize).saturating_sub(2).max(1);
                let e1 = ((sym.end_line as usize) + 2).min(total.max(1));
                (
                    Some(s1),
                    Some(e1),
                    Some(format!(
                        "[symbol: {} ({}) L{}-L{}]\n",
                        sym.qualified_name,
                        sym.kind.label(),
                        sym.start_line,
                        sym.end_line
                    )),
                )
            } else {
                let avail: Vec<String> = g
                    .parsed_asts()
                    .get(&rel_norm)
                    .map(|a| {
                        a.symbols
                            .iter()
                            .take(12)
                            .map(|s| s.qualified_name.clone())
                            .collect()
                    })
                    .unwrap_or_default();
                bail!(
                    "{}",
                    format_fail_fast_error(
                        "AST symbol not found in file",
                        "symbol",
                        &format!("{sym_q} in {rel}"),
                        &format!("Use start_line/end_line or one of: [{}]", avail.join(", "))
                    )
                );
            }
        } else {
            (start_opt, end_opt, None)
        };

        // D5: cAST AST-boundary snap + skeleton auto-outline on unbounded oversized reads (>400 lines)
        let unbounded_oversized =
            eff_start_opt.is_none() && eff_end_opt.is_none() && total > MAX_READ_LINES_DEFAULT;
        let start_1 = eff_start_opt.map(|n| n.max(1)).unwrap_or(1);
        let default_end = if unbounded_oversized {
            let mut g = self.graph_index.lock().unwrap();
            if g.parsed_asts().is_empty() {
                let _ = g.refresh();
            }
            g.snap_line_to_ast_boundary(&rel_norm, 260, total)
        } else {
            (start_1 + MAX_READ_LINES_DEFAULT - 1).min(total)
        };
        let end_1 = eff_end_opt.map(|n| n.min(total)).unwrap_or(default_end);

        if start_1 > total && total > 0 {
            bail!(
                "{}",
                format_fail_fast_error(
                    "start_line exceeds file length",
                    "start_line",
                    &format!("{start_1} (file has {total} lines)"),
                    &format!("Pass start_line <= {total}")
                )
            );
        }

        let mut out = symbol_banner.unwrap_or_default();
        let mut shown_end = start_1.saturating_sub(1);
        let mut char_budget_hit = false;

        if !lines.is_empty() && start_1 <= end_1 {
            for idx in (start_1 - 1)..end_1 {
                let prev = if idx > 0 { lines[idx - 1].trim() } else { "" };
                let curr = lines[idx].trim();
                let next = if idx + 1 < total {
                    lines[idx + 1].trim()
                } else {
                    ""
                };
                let tag = line_hash_tag(prev, curr, next);
                let line_str = format!("{}\n", format_hashline(idx + 1, &tag, lines[idx]));
                if out.len() + line_str.len() > char_budget && !out.is_empty() {
                    char_budget_hit = true;
                    break;
                }
                out.push_str(&line_str);
                shown_end = idx + 1;
            }
        }

        if shown_end < total || start_1 > 1 || char_budget_hit {
            out.push_str(&format!(
                "[file: {rel} | showing lines {start_1}..{shown_end} of {total}]"
            ));
            if unbounded_oversized && shown_end < total {
                let g = self.graph_index.lock().unwrap();
                if let Some(skel) = g.render_ast_skeleton_after(&rel_norm, shown_end, total) {
                    out.push('\n');
                    out.push_str(skel.trim_end());
                }
            }
        }

        // D6: Strip invisible Unicode Tag/Bidi smuggling & track provenance taint!
        Ok(self.sanitize_and_track_taint(&out, &rel_norm))
    }

    async fn exec_read_file(&self, args: &Value) -> Result<String> {
        if let Some(paths_arr) = args.get("paths").and_then(|v| v.as_array()) {
            let mut rels: Vec<&str> = paths_arr
                .iter()
                .filter_map(|v| v.as_str())
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .collect();
            if !rels.is_empty() {
                let overflow = rels.len().saturating_sub(MAX_BATCH_READ_FILES);
                rels.truncate(MAX_BATCH_READ_FILES);
                let mut sections = Vec::with_capacity(rels.len());
                let mut remaining_budget = MAX_BATCH_READ_CHARS;
                let mut ok_count = 0usize;
                let mut err_count = 0usize;
                let count = rels.len();

                for (i, rel) in rels.iter().enumerate() {
                    let files_left = (count - i).max(1);
                    let file_budget = (remaining_budget / files_left)
                        .clamp(MIN_BATCH_FILE_READ_CHARS, MAX_READ_CHARS);
                    match self
                        .read_single_file_formatted(rel, None, None, None, file_budget)
                        .await
                    {
                        Ok(body) => {
                            ok_count += 1;
                            remaining_budget = remaining_budget.saturating_sub(body.len());
                            sections.push(format!("=== {rel} ===\n{}", body.trim_end()));
                        }
                        Err(e) => {
                            err_count += 1;
                            sections.push(format!("=== [ERROR] {rel} ===\n{e}"));
                        }
                    }
                }
                if overflow > 0 {
                    sections.push(format!(
                        "[note: capped batch read at {MAX_BATCH_READ_FILES} files; {overflow} extra path(s) omitted]"
                    ));
                }
                if ok_count == 0 && err_count > 0 {
                    bail!("{}", sections.join("\n\n"));
                }
                return Ok(sections.join("\n\n"));
            }
        }

        let rel = args.get("path").and_then(|v| v.as_str()).ok_or_else(|| {
            anyhow::anyhow!(
                "{}",
                format_fail_fast_error(
                    "missing required file path",
                    "path",
                    "missing",
                    "Provide string `path` or array `paths`"
                )
            )
        })?;
        let start_opt = args
            .get("start_line")
            .and_then(|v| v.as_u64())
            .map(|n| n as usize);
        let end_opt = args
            .get("end_line")
            .and_then(|v| v.as_u64())
            .map(|n| n as usize);
        let symbol_opt = args
            .get("symbol")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());
        self.read_single_file_formatted(rel, start_opt, end_opt, symbol_opt, MAX_READ_CHARS)
            .await
    }

    async fn exec_edit_file(&self, args: &Value) -> Result<String> {
        // Accept common search/replace argument aliases emitted by GPT/Gemini/Claude families.
        let str_arg = |keys: &[&str]| -> Option<&str> {
            keys.iter()
                .find_map(|k| args.get(*k).and_then(|v| v.as_str()))
        };
        let rel = str_arg(&["path", "file_path", "filepath", "file", "filename"])
            .context("edit_file requires string parameter 'path'")?;
        let new_str = str_arg(&[
            "new_string",
            "new_text",
            "new_str",
            "newText",
            "replacement",
            "replace",
        ])
        .context("edit_file requires string parameter 'new_string'")?;
        let start_anchor = str_arg(&["start_anchor", "anchor"])
            .map(str::trim)
            .filter(|s| !s.is_empty());
        let end_anchor = str_arg(&["end_anchor"])
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let unrestricted = self.is_unrestricted_paths();
        let abs = resolve_tool_path(&self.workspace_root, rel, unrestricted)?;
        self.authorize("edit", &abs.to_string_lossy()).await?;
        let _file_lock = self.file_mutations.acquire(&abs, &self.cancel_flag).await?;

        // D2: Capture Copy-on-Write BLAKE3 pre-mutation checkpoint
        let turn = self.current_turn.load(Ordering::Relaxed);
        self.checkpoint_store
            .lock()
            .unwrap()
            .record_pre_mutation(turn, rel, &abs);

        let symbol_block = args
            .get("symbol")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty());

        let res = if let Some(sa) = start_anchor {
            edit_file_by_hashline_with_unrestricted(
                &self.workspace_root,
                rel,
                sa,
                end_anchor,
                new_str,
                &self.read_tracker,
                unrestricted,
            )?
        } else if let Some(sym_name) = symbol_block {
            let span = {
                let mut g = self.graph_index.lock().unwrap();
                let _ = g.refresh();
                g.find_symbol_span(rel, sym_name)
                    .map(|s| (s.start_line as usize, s.end_line as usize))
            };
            let (s_line, e_line) = span.ok_or_else(|| {
                anyhow::anyhow!(
                    "{}",
                    format_fail_fast_error(
                        "symbol not found in file for syntactic block edit",
                        "symbol",
                        sym_name,
                        "Inspect exact symbol names via workspace_map or read_file"
                    )
                )
            })?;
            edit_file_by_symbol_block_with_unrestricted(
                &self.workspace_root,
                rel,
                sym_name,
                s_line,
                e_line,
                new_str,
                &self.read_tracker,
                unrestricted,
            )?
        } else {
            let old_str = str_arg(&[
                "old_string",
                "old_text",
                "old_str",
                "oldText",
                "search",
                "find",
            ])
            .ok_or_else(|| {
                anyhow::anyhow!(
                    "{}",
                    format_fail_fast_error(
                        "edit_file requires start_anchor, symbol, or old_string",
                        "old_string",
                        "missing",
                        "Pass `start_anchor` (e.g. '42:a3f'), `symbol`, or exact `old_string`"
                    )
                )
            })?;
            let replace_all = args
                .get("replace_all")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            edit_file_guarded_with_unrestricted(
                &self.workspace_root,
                rel,
                old_str,
                new_str,
                replace_all,
                &self.read_tracker,
                unrestricted,
            )?
        };

        let mut msg = format!(
            "Edited '{}' ({} replacement(s), mode={}, lines {}..{}).",
            res.path, res.replacements, res.match_mode, res.line_start, res.line_end
        );
        if !res.diff_preview.is_empty() {
            msg.push('\n');
            msg.push_str(&res.diff_preview);
        }
        if !res.syntax_diagnostics.is_empty() {
            msg.push('\n');
            msg.push_str(&res.syntax_diagnostics.join("\n"));
        }
        if let Some(live_diag) =
            self.format_post_edit_diagnostics(&abs, res.syntax_diagnostics.is_empty())
        {
            msg.push('\n');
            msg.push_str(&live_diag);
        }
        Ok(msg)
    }

    async fn exec_apply_patch(&self, args: &Value) -> Result<String> {
        let patch_text = args
            .get("patch")
            .and_then(|v| v.as_str())
            .context("apply_patch requires string parameter 'patch'")?;

        // Phase 1: Parse & validate ALL touched paths + explicit Deny rules BEFORE prompting!
        let unrestricted = self.is_unrestricted_paths();
        let ops = parse_codex_patch(patch_text)?;
        let mut touched_rel: Vec<String> = Vec::new();
        let mut ask_targets: Vec<String> = Vec::new();

        for op in &ops {
            let paths: Vec<&str> = match op {
                FilePatchOp::Add { path, .. } | FilePatchOp::Delete { path } => {
                    vec![path.as_str()]
                }
                FilePatchOp::Update { path, move_to, .. } => {
                    let mut v = vec![path.as_str()];
                    if let Some(dst) = move_to.as_deref() {
                        v.push(dst);
                    }
                    v
                }
            };
            for rel in paths {
                let abs = resolve_tool_path(&self.workspace_root, rel, unrestricted)?;
                let target_str = abs.to_string_lossy().into_owned();
                let mut file_allowed = false;
                for alias in ["patch", "write"] {
                    let eval = PermissionsEngine::evaluate(
                        &self.permission_rules,
                        self.workspace_trusted,
                        alias,
                        &target_str,
                        self.approval_mode,
                    );
                    match eval.decision {
                        PermissionDecision::Deny => {
                            bail!("Permission denied ({alias}) on '{rel}': {}", eval.reason);
                        }
                        PermissionDecision::Allow => {
                            file_allowed = true;
                        }
                        PermissionDecision::Ask => {}
                    }
                }
                if !file_allowed && !ask_targets.iter().any(|p| p == rel) {
                    ask_targets.push(rel.to_string());
                }
                if !touched_rel.iter().any(|p| p == rel) {
                    touched_rel.push(rel.to_string());
                }
            }
        }

        // Phase 2: If any file requires Ask (AlwaysAsk, untrusted non-Yolo, or D6 taint in opt-in Write), prompt ONCE
        let tainted = self.tainted_by_injection_signal.load(Ordering::Relaxed);
        if tainted
            && ask_targets.is_empty()
            && matches!(self.approval_mode, ApprovalMode::Write)
        {
            ask_targets = touched_rel.clone();
        }
        if !ask_targets.is_empty() {
            let summary_target = ask_targets.join(", ");
            if let Some(ref cb) = self.approver {
                let approved = cb("apply_patch".to_string(), summary_target.clone()).await;
                if !approved {
                    bail!("User denied apply_patch on [{summary_target}]");
                }
            } else {
                bail!("Action requires interactive approval (apply_patch on [{summary_target}])");
            }
        }

        // D2: Acquire deadlock-free sorted locks & snapshot all pre-mutation files before applying patch
        let touched_abs: Vec<PathBuf> = touched_rel
            .iter()
            .filter_map(|rel| resolve_tool_path(&self.workspace_root, rel, unrestricted).ok())
            .collect();
        let _file_locks = self
            .file_mutations
            .acquire_many(&touched_abs, &self.cancel_flag)
            .await?;
        let turn = self.current_turn.load(Ordering::Relaxed);
        {
            let mut cp = self.checkpoint_store.lock().unwrap();
            for rel in &touched_rel {
                if let Ok(abs) = resolve_tool_path(&self.workspace_root, rel, unrestricted) {
                    cp.record_pre_mutation(turn, rel, &abs);
                }
            }
        }

        // Phase 3: Apply atomically while STILL enforcing every explicit Deny rule in the inner callback
        let rules = &self.permission_rules;
        let trusted = self.workspace_trusted;
        let report =
            apply_codex_patch_with_unrestricted(&self.workspace_root, patch_text, unrestricted, |tool, abs| {
                let target_str = abs.to_string_lossy();
                for alias in [tool, "write"] {
                    let eval = PermissionsEngine::evaluate(
                        rules,
                        trusted,
                        alias,
                        &target_str,
                        ApprovalMode::Yolo,
                    );
                    if eval.decision == PermissionDecision::Deny {
                        bail!("Permission denied ({alias}): {}", eval.reason);
                    }
                }
                Ok(())
            })?;

        // Refresh read_tracker for updated/added files so follow-up edit_file works seamlessly
        for p in &report.touched_paths {
            if p.exists() {
                self.read_tracker.refresh_from_disk(p);
            }
        }

        let mut summary = String::from("Patch applied atomically:");
        if !report.added.is_empty() {
            summary.push_str(&format!("\n  added: {}", report.added.join(", ")));
        }
        if !report.updated.is_empty() {
            summary.push_str(&format!("\n  updated: {}", report.updated.join(", ")));
        }
        if !report.moved.is_empty() {
            let mv: Vec<String> = report
                .moved
                .iter()
                .map(|(a, b)| format!("{a} -> {b}"))
                .collect();
            summary.push_str(&format!("\n  moved: {}", mv.join(", ")));
        }
        if !report.deleted.is_empty() {
            summary.push_str(&format!("\n  deleted: {}", report.deleted.join(", ")));
        }
        if !report.diff_preview.is_empty() {
            summary.push('\n');
            summary.push_str(&report.diff_preview);
        }
        if !report.syntax_diagnostics.is_empty() {
            summary.push('\n');
            summary.push_str(&report.syntax_diagnostics.join("\n"));
        }
        for p in &report.touched_paths {
            if p.exists() {
                if let Some(live_diag) =
                    self.format_post_edit_diagnostics(p, report.syntax_diagnostics.is_empty())
                {
                    summary.push('\n');
                    summary.push_str(&live_diag);
                }
            }
        }
        Ok(summary)
    }

    async fn exec_write_file(&self, args: &Value) -> Result<String> {
        let rel = args
            .get("path")
            .and_then(|v| v.as_str())
            .context("write_file requires string parameter 'path'")?;
        let content = args
            .get("content")
            .and_then(|v| v.as_str())
            .context("write_file requires string parameter 'content'")?;

        let abs = resolve_tool_path(&self.workspace_root, rel, self.is_unrestricted_paths())?;
        self.authorize("write", &abs.to_string_lossy()).await?;
        let _file_lock = self.file_mutations.acquire(&abs, &self.cancel_flag).await?;

        // D2: Pre-mutation checkpoint + read prior text for D1 delta syntax verification & D8 BOM preservation
        let turn = self.current_turn.load(Ordering::Relaxed);
        self.checkpoint_store
            .lock()
            .unwrap()
            .record_pre_mutation(turn, rel, &abs);
        let before_text = fs::read_to_string(&abs).unwrap_or_default();
        let had_bom = before_text.starts_with('\u{FEFF}');

        // D8: BOM-free atomic temp-file-then-rename write
        atomic_write_bom_free(&abs, content, had_bom)
            .with_context(|| format!("failed to write '{rel}'"))?;
        let clean_content = if had_bom {
            content
        } else {
            content.strip_prefix('\u{FEFF}').unwrap_or(content)
        };
        self.read_tracker
            .record_read(&abs, clean_content.as_bytes());

        // D1: Zero-cost post-write AST, compiler & live LSP syntax verification
        let diags = verify_syntax_delta(rel, &before_text, clean_content, None).format_lines();
        let mut msg = format!(
            "Wrote '{}' ({} bytes, {} lines).",
            rel,
            clean_content.len(),
            clean_content.lines().count()
        );
        if !diags.is_empty() {
            msg.push('\n');
            msg.push_str(&diags.join("\n"));
        }
        if let Some(live_diag) = self.format_post_edit_diagnostics(&abs, diags.is_empty()) {
            msg.push('\n');
            msg.push_str(&live_diag);
        }
        Ok(msg)
    }

    async fn exec_search_code(&self, args: &Value) -> Result<String> {
        let query = args
            .get("query")
            .and_then(|v| v.as_str())
            .context("search_code requires string parameter 'query'")?
            .to_string();
        if query.trim().is_empty() {
            bail!("search_code query must not be empty");
        }
        let literal = args
            .get("literal")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let mode = SearchMode::parse(args.get("mode").and_then(|v| v.as_str()), literal, &query);
        let case_sensitive = args
            .get("case_sensitive")
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
        let context_lines = args
            .get("context_lines")
            .and_then(|v| v.as_u64())
            .map(|n| (n as usize).min(3))
            .unwrap_or(0);
        let max_matches = args
            .get("max_matches")
            .and_then(|v| v.as_u64())
            .map(|n| (n as usize).clamp(1, 200))
            .unwrap_or(60);

        let subpath = if let Some(sub) = args
            .get("path")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let abs = resolve_tool_path(&self.workspace_root, sub, self.is_unrestricted_paths())?;
            self.authorize("grep", &abs.to_string_lossy()).await?;
            let rel = abs
                .strip_prefix(&self.workspace_root)
                .unwrap_or(&abs)
                .to_string_lossy()
                .replace('\\', "/");
            if rel.is_empty() {
                None
            } else {
                Some(rel)
            }
        } else {
            self.authorize("grep", &self.workspace_root.to_string_lossy())
                .await?;
            None
        };

        let graph = Arc::clone(&self.graph_index);
        let rules = self.permission_rules.clone();
        let trusted = self.workspace_trusted;
        let approval = self.approval_mode;
        let out = tokio::task::spawn_blocking(move || -> Result<String> {
            let mut g = graph.lock().unwrap();
            let _ = g.refresh()?;
            let res = g.search(
                &query,
                mode,
                subpath.as_deref(),
                case_sensitive,
                context_lines,
                max_matches,
                &rules,
                trusted,
                approval,
            )?;
            Ok(res.formatted)
        })
        .await??;

        Ok(self.sanitize_and_track_taint(&out, "search_code"))
    }

    async fn exec_workspace_map(&self, args: &Value) -> Result<String> {
        let validated_subpath = if let Some(raw_sub) = args
            .get("subpath")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            let abs = resolve_tool_path(&self.workspace_root, raw_sub, self.is_unrestricted_paths())?;
            self.authorize("ls", &abs.to_string_lossy()).await?;
            let rel = abs
                .strip_prefix(&self.workspace_root)
                .unwrap_or(&abs)
                .to_string_lossy()
                .replace('\\', "/");
            if rel.is_empty() {
                None
            } else {
                Some(rel)
            }
        } else {
            self.authorize("ls", &self.workspace_root.to_string_lossy())
                .await?;
            None
        };
        let query = args.get("query").and_then(|v| v.as_str()).map(String::from);
        let focus_symbol = args
            .get("focus_symbol")
            .and_then(|v| v.as_str())
            .map(String::from);
        let hops = args
            .get("hops")
            .and_then(|v| v.as_u64())
            .map(|n| (n as usize).clamp(1, 2))
            .unwrap_or(1);
        let max_files = args
            .get("max_files")
            .and_then(|v| v.as_u64())
            .map(|n| (n as usize).clamp(5, 120))
            .unwrap_or(40);

        let graph = Arc::clone(&self.graph_index);
        let outline = tokio::task::spawn_blocking(move || -> Result<String> {
            let mut g = graph.lock().unwrap();
            let _ = g.refresh()?;
            let map = g.build_map_focused(
                validated_subpath.as_deref(),
                query.as_deref(),
                focus_symbol.as_deref(),
                hops,
                max_files,
            );
            Ok(map.outline_text)
        })
        .await??;

        Ok(outline)
    }

    async fn exec_shell(&self, args: &Value) -> Result<String> {
        let command = args
            .get("command")
            .and_then(|v| v.as_str())
            .context("shell requires string parameter 'command'")?;
        if command.trim().is_empty() {
            bail!("shell command must not be empty");
        }
        let timeout_secs = args
            .get("timeout_secs")
            .and_then(|v| v.as_u64())
            .map(|n| n.clamp(1, 180))
            .unwrap_or(60);
        let shell_choice = args
            .get("shell")
            .and_then(|v| v.as_str())
            .unwrap_or("auto")
            .to_string();

        // Unified alias authorization: Deny on EITHER "bash" or "shell" blocks; Allow on EITHER allows;
        // Ask prompts the user AT MOST ONCE!
        self.authorize_any(&["bash", "shell"], command).await?;

        let cwd = self.workspace_root.clone();
        let cmd_str = command.to_string();
        let cmd_for_run = cmd_str.clone();
        let cancel_flag = Arc::clone(&self.cancel_flag);
        // Opt-in OS sandbox: NEVER active in default ApprovalMode::Yolo unless caller explicitly
        // sets `sandbox: true` (preserving Z-01/Z-04 unrestricted default execution).
        let explicit_sandbox = args.get("sandbox").and_then(Value::as_bool).unwrap_or(false);
        let strict_env_sandbox = !matches!(self.approval_mode, ApprovalMode::Yolo)
            && std::env::var("OMNIA_SANDBOX_STRICT").ok().as_deref() == Some("1");
        let use_sandbox = explicit_sandbox || strict_env_sandbox;

        let res = tokio::task::spawn_blocking(move || {
            if use_sandbox {
                run_opt_in_sandboxed_shell(&cwd, &cmd_for_run, &shell_choice, timeout_secs)
            } else {
                run_supervised_shell(&cwd, &cmd_for_run, &shell_choice, timeout_secs, &cancel_flag)
            }
        })
        .await?;

        match res {
            Ok(out) => {
                let maybe_compressed = if out.len() > SHELL_COMPACT_MIN_CHARS {
                    let comp = compress_tool_output(&cmd_str, &out, "", None, None);
                    if let Some(first_line) = out.lines().next().filter(|l| l.starts_with("exit_code:")) {
                        if !comp.content.starts_with("exit_code:") {
                            format!("{first_line}\n{}", comp.content)
                        } else {
                            comp.content
                        }
                    } else {
                        comp.content
                    }
                } else {
                    out
                };
                Ok(self.sanitize_and_track_taint(&maybe_compressed, "shell"))
            }
            Err(e) => {
                let cleaned = self.sanitize_and_track_taint(&e.to_string(), "shell");
                bail!("{cleaned}")
            }
        }
    }

    async fn exec_load_skill(&self, args: &Value) -> Result<String> {
        let name = args
            .get("name")
            .and_then(|v| v.as_str())
            .context("load_skill requires string parameter 'name'")?;
        self.context_bundle.load_skill_body(name)
    }

    async fn exec_discover_tools(&self, args: &Value) -> Result<String> {
        let query = args
            .get("query")
            .and_then(|v| v.as_str())
            .context("discover_tools requires string parameter 'query'")?;
        let limit = args
            .get("limit")
            .and_then(|v| v.as_u64())
            .map(|n| (n as usize).clamp(1, 10))
            .unwrap_or(5);
        let hits = self.deferred_tools.discover(query, limit);
        let mcp_hits = self.mcp_manager.search_tools(query, limit);
        if hits.is_empty() && mcp_hits.is_empty() {
            return Ok(format!(
                "No deferred extension tools matched '{query}' (total deferred: {}).",
                self.deferred_tools.len()
            ));
        }
        if mcp_hits.is_empty() {
            return Ok(serde_json::to_string_pretty(&hits)?);
        }
        Ok(serde_json::to_string_pretty(&json!({
            "builtin_deferred": hits,
            "mcp_tools": mcp_hits,
        }))?)
    }

    async fn exec_invoke_extension_tool(&self, args: &Value) -> Result<String> {
        let name = args
            .get("name")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .context("invoke_extension_tool requires string parameter 'name'")?;
        if name == "invoke_extension_tool" || name == "discover_tools" || name == "run_code" {
            bail!("meta-tool `{name}` cannot be nested inside invoke_extension_tool");
        }
        let ext_args = args.get("arguments").cloned().unwrap_or_else(|| json!({}));

        let known_builtin = matches!(
            name,
            "lsp_query"
                | "graph_traverse"
                | "search_entity"
                | "ast_grep"
                | "ast_edit"
                | "pty_exec"
                | "dap"
                | "web_fetch"
                | "web_search"
                | "deep_research"
                | "deep_think"
                | "workspace_lifecycle"
                | "skill_codify"
                | "verify_artifact"
                | "stem_verify"
                | "omni_skills"
                | "browser"
                | "mcp_call"
                | "mcp_manage"
                | "recipe_run"
                | "plugin_manage"
                | "memory_recall"
                | "memory_retain"
                | "memory_reflect"
                | "memory_edit"
                | "swarm_register"
                | "swarm_message"
                | "swarm_read"
                | "auto_parallel_plan"
                | "advisor_check"
                | "test_scale_run"
                | "omnia_notebook_query"
                | "omnia_downloader_enqueue"
                | "omnia_browser_action"
                | "omnia_net_lab"
                | "omnia_hardware_snapshot"
                | "omnia_super_engine"
                | "omnia_learn_sync"
                | "omnia_proceed_policy"
                | "omnia_boost_escalate"
                | "omnia_arena_run"
                | "omnia_artifact_inspect"
        ) || name == "omnia_computer_dispatch"
            || name.starts_with("omnia_computer_");
        if known_builtin {
            return self.dispatch_leaf_tool(name, &ext_args).await;
        }
        let handler_opt = self.deferred_handlers.lock().unwrap().get(name).cloned();
        if let Some(h) = handler_opt {
            self.authorize("extension", name).await?;
            return h(name.to_string(), ext_args).await;
        }
        if name.starts_with("mcp__") || name.starts_with("omni_") {
            self.authorize("extension", name).await?;
            return self.exec_host_tool(name, &ext_args).await;
        }
        if let Some((_, def)) = self
            .dynamic_plugins
            .active_tools()
            .into_iter()
            .find(|(n, _)| n == name)
        {
            return self.exec_dynamic_plugin_tool(name, &def, &ext_args).await;
        }
        if self.deferred_tools.get(name).is_none() {
            bail!(
                "{}",
                format_fail_fast_error(
                    "unknown deferred extension tool",
                    "name",
                    name,
                    "Call discover_tools(query=...) first to inspect registered extension tool names"
                )
            );
        }
        self.authorize("extension", name).await?;
        if let Some(ref handler) = self.extension_handler {
            return handler(name.to_string(), ext_args).await;
        }
        bail!("deferred tool `{name}` has no registered executable handler (fail-closed)")
    }

    async fn exec_run_code(&self, args: &Value) -> Result<String> {
        let code = args
            .get("code")
            .and_then(Value::as_str)
            .context("run_code requires string parameter 'code'")?;
        self.authorize("extension", "run_code").await?;

        let req = PtcRunRequest {
            code: code.to_owned(),
            language: args
                .get("language")
                .and_then(Value::as_str)
                .map(str::to_owned),
            timeout_ms: args.get("timeout_ms").and_then(Value::as_u64),
            max_parallel_sub_calls: args
                .get("max_parallel_sub_calls")
                .and_then(Value::as_u64)
                .map(|n| n as usize),
        };
        let rt = self.clone();
        let invoker: PtcToolInvoker = Arc::new(move |tool_name, tool_args| {
            let rt = rt.clone();
            Box::pin(async move {
                if tool_name == "run_code" {
                    return PtcInnerToolOutput {
                        content: "recursive run_code inside PTC sandbox is forbidden".into(),
                        is_error: true,
                        duration_ms: 0,
                    };
                }
                let out = rt.execute_non_ptc(&tool_name, &tool_args).await;
                PtcInnerToolOutput {
                    content: out.content,
                    is_error: out.is_error,
                    duration_ms: out.duration_ms,
                }
            })
        });
        let res = run_code_sandbox(req, invoker).await?;
        let serialized = serde_json::to_string_pretty(&res)?;
        if !res.ok {
            bail!("{serialized}");
        }
        Ok(serialized)
    }

    async fn exec_lsp_query(&self, args: &Value) -> Result<String> {
        let action = args
            .get("action")
            .or_else(|| args.get("operation"))
            .and_then(Value::as_str)
            .unwrap_or("references");
        let rel_path = args
            .get("path")
            .and_then(Value::as_str)
            .context("lsp_query requires string parameter 'path'")?;
        let abs = resolve_tool_path(&self.workspace_root, rel_path, self.is_unrestricted_paths())?;
        let line = args.get("line").and_then(Value::as_u64).unwrap_or(1) as u32;
        let ch = args.get("character").and_then(Value::as_u64).unwrap_or(0) as u32;
        if action == "rename" {
            self.authorize("write", &abs.to_string_lossy()).await?;
            let new_name = args
                .get("new_name")
                .and_then(Value::as_str)
                .context("lsp_query rename requires string parameter 'new_name'")?
                .to_owned();
            let apply = args.get("apply").and_then(Value::as_bool).unwrap_or(true);
            let _file_lock = if apply {
                Some(self.file_mutations.acquire(&abs, &self.cancel_flag).await?)
            } else {
                None
            };
            let mgr = self.lsp_manager.clone();
            let rel_owned = rel_path.to_owned();
            let outcome = tokio::task::spawn_blocking(move || {
                mgr.rename_symbol(
                    &rel_owned,
                    line.max(1) as usize,
                    (ch as usize).saturating_add(1),
                    &new_name,
                    apply,
                )
            })
            .await??;
            if outcome.edits_applied > 0 {
                for mf in &outcome.files_modified {
                    if let Ok(mabs) =
                        resolve_tool_path(&self.workspace_root, mf, self.is_unrestricted_paths())
                    {
                        self.read_tracker.refresh_from_disk(&mabs);
                    }
                }
            }
            return Ok(serde_json::to_string_pretty(&outcome)?);
        }

        self.authorize("read", &abs.to_string_lossy()).await?;
        let sym = args.get("symbol").and_then(Value::as_str);
        let res = self
            .lsp_manager
            .query(action, rel_path, line, ch, sym, &self.graph_index)
            .await;
        Ok(serde_json::to_string_pretty(&res)?)
    }

    fn exec_graph_traverse(&self, args: &Value) -> Result<String> {
        let seed = args
            .get("seed")
            .and_then(Value::as_str)
            .context("graph_traverse requires string parameter 'seed'")?;
        let hops = args.get("hops").and_then(Value::as_u64).unwrap_or(2) as usize;
        let rep = {
            let mut g = self.graph_index.lock().unwrap();
            let _ = g.refresh();
            g.traverse_graph(seed, hops)
        };
        Ok(serde_json::to_string_pretty(&rep)?)
    }

    fn exec_search_entity(&self, args: &Value) -> Result<String> {
        let query = args
            .get("query")
            .and_then(Value::as_str)
            .context("search_entity requires string parameter 'query'")?;
        let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(15) as usize;
        let hits = {
            let mut g = self.graph_index.lock().unwrap();
            let _ = g.refresh();
            g.search_entity(query, limit)
        };
        Ok(serde_json::to_string_pretty(&hits)?)
    }

    async fn exec_ast_grep(&self, args: &Value) -> Result<String> {
        let pattern = args
            .get("pattern")
            .and_then(Value::as_str)
            .context("ast_grep requires string parameter 'pattern'")?
            .to_owned();
        let lang = args
            .get("lang")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(50) as usize;
        let target_abs = if let Some(rel) = args.get("path").and_then(Value::as_str) {
            let abs = resolve_tool_path(&self.workspace_root, rel, self.is_unrestricted_paths())?;
            self.authorize("read", &abs.to_string_lossy()).await?;
            Some(abs)
        } else {
            self.authorize("read", &self.workspace_root.to_string_lossy())
                .await?;
            None
        };
        let root = self.workspace_root.clone();
        let hits = tokio::task::spawn_blocking(move || {
            ast_grep_path(&root, target_abs.as_deref(), lang.as_deref(), &pattern, limit)
        })
        .await??;
        Ok(serde_json::to_string_pretty(&hits)?)
    }

    async fn exec_ast_edit(&self, args: &Value) -> Result<String> {
        let rel = args
            .get("path")
            .and_then(Value::as_str)
            .context("ast_edit requires string parameter 'path'")?;
        let pattern = args
            .get("pattern")
            .and_then(Value::as_str)
            .context("ast_edit requires string parameter 'pattern'")?;
        let rewrite = args
            .get("rewrite")
            .and_then(Value::as_str)
            .context("ast_edit requires string parameter 'rewrite'")?;
        let dry_run = args.get("dry_run").and_then(Value::as_bool).unwrap_or(false);

        let abs = resolve_tool_path(&self.workspace_root, rel, self.is_unrestricted_paths())?;
        if dry_run {
            self.authorize("read", &abs.to_string_lossy()).await?;
        } else {
            self.authorize("write", &abs.to_string_lossy()).await?;
        }
        let _file_lock = if !dry_run {
            Some(self.file_mutations.acquire(&abs, &self.cancel_flag).await?)
        } else {
            None
        };
        let lang = args
            .get("lang")
            .and_then(Value::as_str)
            .and_then(AstLang::from_name)
            .or_else(|| AstLang::from_path(&abs))
            .ok_or_else(|| anyhow::anyhow!("unable to determine AST language for `{rel}`"))?;
        let before = fs::read_to_string(&abs)
            .with_context(|| format!("failed reading `{rel}` for ast_edit"))?;
        let had_bom = before.starts_with('\u{FEFF}');
        let (updated, receipt) = ast_edit_source(
            lang,
            &before,
            rel,
            &[AstRewriteOp {
                pat: pattern.to_owned(),
                out: rewrite.to_owned(),
            }],
        )?;
        let mut live_diag: Option<String> = None;
        if !dry_run && receipt.replacements > 0 {
            let turn = self.current_turn.load(Ordering::Relaxed);
            self.checkpoint_store
                .lock()
                .unwrap()
                .record_pre_mutation(turn, rel, &abs);
            atomic_write_bom_free(&abs, &updated, had_bom)?;
            self.read_tracker.record_read(&abs, updated.as_bytes());
            live_diag = self.format_post_edit_diagnostics(&abs, true);
        }
        Ok(serde_json::to_string_pretty(&json!({
            "dry_run": dry_run,
            "receipt": receipt,
            "diagnostics": live_diag,
        }))?)
    }

    async fn exec_pty_exec(&self, args: &Value) -> Result<String> {
        let action = args
            .get("action")
            .and_then(Value::as_str)
            .context("pty_exec requires string parameter 'action'")?;
        match action {
            "list" => {
                self.authorize("ls", &self.workspace_root.to_string_lossy())
                    .await?;
                Ok(serde_json::to_string_pretty(&self.pty_manager.list())?)
            }
            "create" => {
                self.authorize_any(&["bash", "shell"], "pty:create").await?;
                let kind = match args.get("kind").and_then(Value::as_str).unwrap_or("shell") {
                    "python_repl" | "python" => PtyKind::PythonRepl,
                    "custom" => PtyKind::Custom,
                    _ => PtyKind::Shell,
                };
                let req = PtyCreateRequest {
                    kind,
                    command: args
                        .get("command")
                        .and_then(Value::as_str)
                        .map(str::to_owned),
                    args: args
                        .get("args")
                        .and_then(Value::as_array)
                        .map(|a| {
                            a.iter()
                                .filter_map(Value::as_str)
                                .map(str::to_owned)
                                .collect()
                        })
                        .unwrap_or_default(),
                    cwd: args.get("cwd").and_then(Value::as_str).map(str::to_owned),
                    cols: args.get("cols").and_then(Value::as_u64).unwrap_or(120) as u16,
                    rows: args.get("rows").and_then(Value::as_u64).unwrap_or(36) as u16,
                };
                let info = self.pty_manager.create(req)?;
                Ok(serde_json::to_string_pretty(&info)?)
            }
            "exec" => {
                let sid = args
                    .get("session_id")
                    .and_then(Value::as_str)
                    .context("pty_exec exec requires 'session_id'")?;
                let input = args
                    .get("input")
                    .and_then(Value::as_str)
                    .context("pty_exec exec requires 'input'")?;
                self.authorize_any(&["bash", "shell"], input).await?;
                let timeout_ms = args
                    .get("timeout_ms")
                    .and_then(Value::as_u64)
                    .unwrap_or(15_000);
                let mut res = self.pty_manager.exec_and_wait(sid, input, timeout_ms).await?;
                if res.output.len() > SHELL_COMPACT_MIN_CHARS {
                    res.output =
                        compress_tool_output("pty_exec", &res.output, "", res.exit_code, None)
                            .content;
                }
                res.output = self.sanitize_and_track_taint(&res.output, "pty_exec");
                Ok(serde_json::to_string_pretty(&res)?)
            }
            "write" => {
                let sid = args
                    .get("session_id")
                    .and_then(Value::as_str)
                    .context("pty_exec write requires 'session_id'")?;
                let input = args
                    .get("input")
                    .and_then(Value::as_str)
                    .context("pty_exec write requires 'input'")?;
                self.authorize_any(&["bash", "shell"], input).await?;
                self.pty_manager.write(sid, input.as_bytes())?;
                Ok(serde_json::to_string_pretty(&json!({ "ok": true, "session_id": sid }))?)
            }
            "read" => {
                let sid = args
                    .get("session_id")
                    .and_then(Value::as_str)
                    .context("pty_exec read requires 'session_id'")?;
                self.authorize("read", sid).await?;
                let max_bytes = args
                    .get("max_bytes")
                    .and_then(Value::as_u64)
                    .unwrap_or(65_536) as usize;
                let txt = self.pty_manager.read_scrollback(sid, max_bytes)?;
                Ok(self.sanitize_and_track_taint(&txt, "pty_read"))
            }
            "resize" => {
                let sid = args
                    .get("session_id")
                    .and_then(Value::as_str)
                    .context("pty_exec resize requires 'session_id'")?;
                let cols = args.get("cols").and_then(Value::as_u64).unwrap_or(120) as u16;
                let rows = args.get("rows").and_then(Value::as_u64).unwrap_or(36) as u16;
                self.pty_manager.resize(sid, cols, rows)?;
                Ok(serde_json::to_string_pretty(
                    &json!({ "ok": true, "session_id": sid, "cols": cols, "rows": rows }),
                )?)
            }
            "kill" => {
                let sid = args
                    .get("session_id")
                    .and_then(Value::as_str)
                    .context("pty_exec kill requires 'session_id'")?;
                let killed = self.pty_manager.kill(sid);
                Ok(serde_json::to_string_pretty(
                    &json!({ "killed": killed, "session_id": sid }),
                )?)
            }
            other => bail!("unsupported pty_exec action `{other}`"),
        }
    }

    async fn exec_dap(&self, args: &Value) -> Result<String> {
        let action = args
            .get("action")
            .and_then(Value::as_str)
            .context("dap requires string parameter 'action'")?;
        self.authorize("extension", &format!("dap:{action}")).await?;
        let sid_opt = args.get("session_id").and_then(Value::as_str);
        match action {
            "list" => Ok(serde_json::to_string_pretty(&self.dap_manager.list_sessions())?),
            "launch" => {
                let adapter = args
                    .get("adapter")
                    .and_then(Value::as_str)
                    .context("dap launch requires 'adapter'")?
                    .to_owned();
                let program = args
                    .get("program")
                    .and_then(Value::as_str)
                    .context("dap launch requires 'program'")?
                    .to_owned();
                let req = DapLaunchRequest {
                    adapter,
                    program,
                    args: args
                        .get("args")
                        .and_then(Value::as_array)
                        .map(|a| {
                            a.iter()
                                .filter_map(Value::as_str)
                                .map(str::to_owned)
                                .collect()
                        })
                        .unwrap_or_default(),
                    cwd: args.get("cwd").and_then(Value::as_str).map(str::to_owned),
                    env: HashMap::new(),
                    stop_on_entry: args
                        .get("stop_on_entry")
                        .and_then(Value::as_bool)
                        .unwrap_or(true),
                    adapter_command: None,
                    breakpoints: Vec::new(),
                };
                let summary = self.dap_manager.launch(req).await?;
                Ok(serde_json::to_string_pretty(&summary)?)
            }
            "attach" => {
                let adapter = args
                    .get("adapter")
                    .and_then(Value::as_str)
                    .context("dap attach requires 'adapter'")?
                    .to_owned();
                let req = DapAttachRequest {
                    adapter,
                    pid: args.get("pid").and_then(Value::as_u64).map(|n| n as u32),
                    host: args.get("host").and_then(Value::as_str).map(str::to_owned),
                    port: args.get("port").and_then(Value::as_u64).map(|n| n as u16),
                    cwd: args.get("cwd").and_then(Value::as_str).map(str::to_owned),
                    adapter_command: None,
                };
                let summary = self.dap_manager.attach(req).await?;
                Ok(serde_json::to_string_pretty(&summary)?)
            }
            "set_breakpoints" => {
                let sid = sid_opt.context("dap set_breakpoints requires 'session_id'")?;
                let file = args
                    .get("file")
                    .and_then(Value::as_str)
                    .context("dap set_breakpoints requires 'file'")?;
                let abs = resolve_tool_path(&self.workspace_root, file, self.is_unrestricted_paths())?;
                let lines = args
                    .get("lines")
                    .and_then(Value::as_array)
                    .context("dap set_breakpoints requires 'lines' array")?;
                let bps: Vec<DapInitialBreakpoint> = lines
                    .iter()
                    .filter_map(Value::as_u64)
                    .map(|ln| DapInitialBreakpoint {
                        file: abs.to_string_lossy().into_owned(),
                        line: ln as u32,
                        condition: None,
                    })
                    .collect();
                let res = self
                    .dap_manager
                    .set_breakpoints(sid, &abs.to_string_lossy(), &bps)
                    .await?;
                Ok(serde_json::to_string_pretty(&res)?)
            }
            "continue" => {
                let sid = sid_opt.context("dap continue requires 'session_id'")?;
                let tid = args.get("thread_id").and_then(Value::as_i64);
                Ok(serde_json::to_string_pretty(
                    &self.dap_manager.continue_exec(sid, tid).await?,
                )?)
            }
            "next" => {
                let sid = sid_opt.context("dap next requires 'session_id'")?;
                let tid = args.get("thread_id").and_then(Value::as_i64);
                Ok(serde_json::to_string_pretty(
                    &self.dap_manager.step_over(sid, tid).await?,
                )?)
            }
            "step_in" => {
                let sid = sid_opt.context("dap step_in requires 'session_id'")?;
                let tid = args.get("thread_id").and_then(Value::as_i64);
                Ok(serde_json::to_string_pretty(
                    &self.dap_manager.step_in(sid, tid).await?,
                )?)
            }
            "step_out" => {
                let sid = sid_opt.context("dap step_out requires 'session_id'")?;
                let tid = args.get("thread_id").and_then(Value::as_i64);
                Ok(serde_json::to_string_pretty(
                    &self.dap_manager.step_out(sid, tid).await?,
                )?)
            }
            "stack_trace" => {
                let sid = sid_opt.context("dap stack_trace requires 'session_id'")?;
                let tid = args.get("thread_id").and_then(Value::as_i64);
                Ok(serde_json::to_string_pretty(
                    &self.dap_manager.stack_trace(sid, tid, 20).await?,
                )?)
            }
            "scopes" => {
                let sid = sid_opt.context("dap scopes requires 'session_id'")?;
                let fid = args
                    .get("frame_id")
                    .and_then(Value::as_i64)
                    .context("dap scopes requires 'frame_id'")?;
                Ok(serde_json::to_string_pretty(
                    &self.dap_manager.scopes(sid, fid).await?,
                )?)
            }
            "variables" => {
                let sid = sid_opt.context("dap variables requires 'session_id'")?;
                let vref = args
                    .get("variables_reference")
                    .and_then(Value::as_i64)
                    .context("dap variables requires 'variables_reference'")?;
                Ok(serde_json::to_string_pretty(
                    &self.dap_manager.variables(sid, vref).await?,
                )?)
            }
            "evaluate" => {
                let sid = sid_opt.context("dap evaluate requires 'session_id'")?;
                let expr = args
                    .get("expression")
                    .and_then(Value::as_str)
                    .context("dap evaluate requires 'expression'")?;
                let fid = args.get("frame_id").and_then(Value::as_i64);
                Ok(serde_json::to_string_pretty(
                    &self.dap_manager.evaluate(sid, expr, fid, None).await?,
                )?)
            }
            "summary" => {
                let sid = sid_opt.context("dap summary requires 'session_id'")?;
                Ok(serde_json::to_string_pretty(
                    &self.dap_manager.summary(sid)?,
                )?)
            }
            "terminate" => {
                let sid = sid_opt.context("dap terminate requires 'session_id'")?;
                let ok = self.dap_manager.terminate(sid).await;
                Ok(serde_json::to_string_pretty(&json!({ "terminated": ok, "session_id": sid }))?)
            }
            other => bail!("unsupported dap action `{other}`"),
        }
    }

    async fn exec_web_fetch(&self, args: &Value) -> Result<String> {
        let url = args
            .get("url")
            .and_then(Value::as_str)
            .context("web_fetch requires string parameter 'url'")?;
        self.authorize("web_fetch", url).await?;
        let raw = args.get("raw").and_then(Value::as_bool).unwrap_or(false);
        let structured = args
            .get("structured")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let max_chars = args
            .get("max_chars")
            .and_then(Value::as_u64)
            .unwrap_or(15_500) as usize;
        let serialized = if structured {
            let out = web_fetch_structured(url, raw, max_chars).await?;
            serde_json::to_string_pretty(&out)?
        } else {
            let out = web_fetch(url, raw, max_chars).await?;
            serde_json::to_string_pretty(&out)?
        };
        let bounded = bound_head_tail_chars(&serialized, 15_500);
        Ok(self.sanitize_and_track_taint(&bounded, "web_fetch"))
    }

    async fn exec_web_search(&self, args: &Value) -> Result<String> {
        let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(8) as usize;
        let scope = WebSearchScope::parse(args.get("scope").and_then(Value::as_str));
        let site = args.get("site").and_then(Value::as_str).map(str::to_owned);
        let published_after = args
            .get("published_after")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let published_before = args
            .get("published_before")
            .and_then(Value::as_str)
            .map(str::to_owned);

        if let Some(arr) = args.get("queries").and_then(Value::as_array) {
            let queries: Vec<String> = arr
                .iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
                .collect();
            if queries.is_empty() {
                bail!("web_search `queries` array must contain at least one non-empty query");
            }
            self.authorize("web_search", &queries.join(" | ")).await?;
            let bundles = web_search_wave(&queries, limit, scope, site.as_deref()).await?;
            let serialized = serde_json::to_string_pretty(&json!({
                "waveCount": bundles.len(),
                "scope": scope,
                "bundles": bundles,
            }))?;
            let bounded = bound_head_tail_chars(&serialized, 15_500);
            return Ok(self.sanitize_and_track_taint(&bounded, "web_search"));
        }

        let query = args
            .get("query")
            .and_then(Value::as_str)
            .context("web_search requires string parameter 'query' or array 'queries'")?;
        self.authorize("web_search", query).await?;
        let bundle = web_search_multi(&WebSearchOptions {
            query: query.to_owned(),
            limit,
            scope,
            site,
            published_after,
            published_before,
        })
        .await?;
        let serialized = serde_json::to_string_pretty(&json!({
            "provider": bundle.providers_queried.join("+"),
            "query": bundle.query,
            "effectiveQuery": bundle.effective_query,
            "scope": bundle.scope,
            "providerErrors": bundle.provider_errors,
            "results": bundle.hits,
        }))?;
        let bounded = bound_head_tail_chars(&serialized, 15_500);
        Ok(self.sanitize_and_track_taint(&bounded, "web_search"))
    }

    fn get_or_open_research_vault(
        &self,
    ) -> Result<Arc<omnia_harness::research_vault::ResearchVault>> {
        let mut slot = self.research_vault.lock().unwrap();
        if let Some(ref v) = *slot {
            return Ok(Arc::clone(v));
        }
        let vault = if cfg!(test) && self.db.is_none() {
            omnia_harness::research_vault::ResearchVault::open_in_memory()
                .map_err(|e| anyhow::anyhow!(e))?
        } else {
            let global_dir = crate::agent_store::default_omnia_data_dir().join("research-vault");
            omnia_harness::research_vault::ResearchVault::open(
                &self.workspace_root,
                Some(&global_dir),
            )
            .or_else(|_| omnia_harness::research_vault::ResearchVault::open_in_memory())
            .map_err(|e| anyhow::anyhow!(e))?
        };
        let arc = Arc::new(vault);
        *slot = Some(Arc::clone(&arc));
        Ok(arc)
    }

    fn get_or_open_deep_think(
        &self,
    ) -> Result<Arc<omnia_harness::deep_think::DeepThinkEngine>> {
        let mut slot = self.deep_think.lock().unwrap();
        if let Some(ref e) = *slot {
            return Ok(Arc::clone(e));
        }
        let engine = if cfg!(test) && self.db.is_none() {
            omnia_harness::deep_think::DeepThinkEngine::open_in_memory()
                .map_err(|e| anyhow::anyhow!(e))?
        } else {
            let db_path = crate::agent_store::default_omnia_data_dir()
                .join("memory")
                .join("omnia_deep_think.db");
            omnia_harness::deep_think::DeepThinkEngine::open(&db_path)
                .or_else(|_| omnia_harness::deep_think::DeepThinkEngine::open_in_memory())
                .map_err(|e| anyhow::anyhow!(e))?
        };
        let arc = Arc::new(engine);
        *slot = Some(Arc::clone(&arc));
        Ok(arc)
    }

    async fn exec_deep_research(&self, args: &Value) -> Result<String> {
        use omnia_harness::research_vault::{EvidenceGrade, VaultTier};
        let action = args
            .get("action")
            .and_then(Value::as_str)
            .context("deep_research requires string parameter 'action'")?;
        self.authorize("deep_research", action).await?;
        let vault = self.get_or_open_research_vault()?;
        let tier_raw = args.get("tier").and_then(Value::as_str);
        let tier = VaultTier::from_str_lossy(tier_raw.unwrap_or("local"));
        let tier_filter = match tier_raw.map(|s| s.to_ascii_lowercase()).as_deref() {
            Some("local") => Some(VaultTier::Local),
            Some("global") => Some(VaultTier::Global),
            _ => None,
        };
        let session_id = args
            .get("session_id")
            .and_then(Value::as_str)
            .unwrap_or(&self.session_key);

        let serialized = match action {
            "status" => {
                let ledger = vault.sources_ledger(tier_filter).map_err(|e| anyhow::anyhow!(e))?;
                let claims = vault.count_claims(None).unwrap_or(0);
                serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "searched": ledger.total_searched,
                    "viewed": ledger.total_viewed,
                    "extracted": ledger.total_extracted,
                    "blocked": ledger.total_blocked,
                    "authRequired": ledger.total_auth_required,
                    "failed": ledger.total_failed,
                    "claimsCount": claims,
                    "citedIds": ledger.cited_ids,
                }))?
            }
            "search_wave" => {
                let query = args.get("query").and_then(Value::as_str).unwrap_or("").trim();
                let mut queries: Vec<String> = args
                    .get("queries")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                if queries.is_empty() && !query.is_empty() {
                    queries.push(query.to_owned());
                }
                if queries.is_empty() {
                    bail!("deep_research search_wave requires 'query' or non-empty 'queries'");
                }
                let scope = WebSearchScope::parse(args.get("scope").and_then(Value::as_str));
                let site = args.get("site").and_then(Value::as_str);
                let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(6) as usize;
                let auto_fetch = args
                    .get("auto_fetch")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let primary_q = queries[0].clone();
                let rag_hits = vault
                    .query_rag(&primary_q, tier_filter, 6)
                    .unwrap_or_default();
                let bundles = web_search_wave(&queries, limit, scope, site).await?;
                let mut recorded = Vec::new();
                let mut fetch_urls = Vec::new();
                for b in &bundles {
                    for h in &b.hits {
                        if let Ok(rec) = vault.record_searched_candidate(
                            tier,
                            &h.canonical_url,
                            &h.title,
                            &b.query,
                            &h.snippet,
                        ) {
                            if fetch_urls.len() < 4 {
                                fetch_urls.push(h.canonical_url.clone());
                            }
                            recorded.push(rec);
                        }
                    }
                }
                let fetched = if auto_fetch && !fetch_urls.is_empty() {
                    vault
                        .fetch_urls_parallel(tier, &fetch_urls, &primary_q, 4, false)
                        .await
                } else {
                    Vec::new()
                };
                let ledger = vault.sources_ledger(tier_filter).map_err(|e| anyhow::anyhow!(e))?;
                serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "queries": queries,
                    "ragHits": rag_hits,
                    "searchedSources": recorded,
                    "fetchedSources": fetched,
                    "ledger": ledger,
                }))?
            }
            "fetch_ingest" => {
                let mut urls: Vec<String> = args
                    .get("urls")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .map(str::trim)
                            .filter(|s| !s.is_empty())
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                if let Some(u) = args.get("url").and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty()) {
                    urls.push(u.to_owned());
                }
                if urls.is_empty() {
                    bail!("deep_research fetch_ingest requires 'url' or 'urls'");
                }
                let origin = args
                    .get("query")
                    .and_then(Value::as_str)
                    .unwrap_or("direct_fetch");
                let sources = vault
                    .fetch_urls_parallel(tier, &urls, origin, 4, false)
                    .await;
                let ledger = vault.sources_ledger(tier_filter).map_err(|e| anyhow::anyhow!(e))?;
                serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "sources": sources,
                    "ledger": ledger,
                }))?
            }
            "ingest" => {
                let url = args
                    .get("url")
                    .and_then(Value::as_str)
                    .context("deep_research ingest requires 'url'")?;
                let content = args
                    .get("content")
                    .and_then(Value::as_str)
                    .context("deep_research ingest requires 'content'")?;
                let title = args.get("title").and_then(Value::as_str);
                let origin = args.get("query").and_then(Value::as_str).unwrap_or("manual_ingest");
                let rec = vault
                    .ingest_document(tier, url, None, title, content, "text/markdown", Some(200), origin)
                    .map_err(|e| anyhow::anyhow!(e))?;
                serde_json::to_string_pretty(&json!({ "ok": true, "source": rec }))?
            }
            "query_rag" => {
                let query = args
                    .get("query")
                    .and_then(Value::as_str)
                    .context("deep_research query_rag requires 'query'")?;
                let top_k = args.get("top_k").and_then(Value::as_u64).unwrap_or(8) as usize;
                let hits = vault
                    .query_rag(query, tier_filter, top_k)
                    .map_err(|e| anyhow::anyhow!(e))?;
                serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "query": query,
                    "hits": hits,
                }))?
            }
            "record_claim" => {
                let text = args
                    .get("claim_text")
                    .or_else(|| args.get("content"))
                    .and_then(Value::as_str)
                    .context("deep_research record_claim requires 'claim_text'")?;
                let citations: Vec<String> = args
                    .get("citations")
                    .and_then(Value::as_array)
                    .map(|a| {
                        a.iter()
                            .filter_map(Value::as_str)
                            .map(str::to_owned)
                            .collect()
                    })
                    .unwrap_or_default();
                let grade = EvidenceGrade::from_str_lossy(
                    args.get("grade").and_then(Value::as_str).unwrap_or("single_source"),
                );
                let claim = vault
                    .record_claim(session_id, text, citations, grade, "")
                    .map_err(|e| anyhow::anyhow!(e))?;
                let check = vault.verify_inline_citations(text);
                serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "claim": claim,
                    "citationCheck": check,
                }))?
            }
            "sources_ledger" => {
                let ledger = vault.sources_ledger(tier_filter).map_err(|e| anyhow::anyhow!(e))?;
                serde_json::to_string_pretty(&json!({ "ok": true, "ledger": ledger }))?
            }
            "extract_table" => {
                let query = args
                    .get("query")
                    .and_then(Value::as_str)
                    .context("deep_research extract_table requires 'query'")?;
                let columns: Vec<String> = args
                    .get("columns")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                    .unwrap_or_else(|| vec!["source".into(), "finding".into(), "citation".into()]);
                let rs_id = args.get("result_set_id").and_then(Value::as_str);
                let top_k = args.get("top_k").and_then(Value::as_u64).unwrap_or(10) as usize;
                let table = vault
                    .extract_structured_table(rs_id, query, &columns, top_k)
                    .map_err(|e| anyhow::anyhow!(e))?;
                serde_json::to_string_pretty(&json!({ "ok": true, "table": table }))?
            }
            "pin_source" => {
                let cid = args
                    .get("citation_id")
                    .and_then(Value::as_str)
                    .context("deep_research pin_source requires 'citation_id'")?;
                let target = VaultTier::from_str_lossy(
                    args.get("tier").and_then(Value::as_str).unwrap_or("global"),
                );
                let pinned = vault
                    .pin_source(cid, target)
                    .map_err(|e| anyhow::anyhow!(e))?;
                serde_json::to_string_pretty(&json!({ "ok": true, "source": pinned }))?
            }
            "export_dossier" => {
                let fmt = args.get("format").and_then(Value::as_str).unwrap_or("markdown");
                vault
                    .export_dossier(fmt, Some(session_id))
                    .map_err(|e| anyhow::anyhow!(e))?
            }
            other => bail!("unsupported deep_research action `{other}`"),
        };
        let bounded = bound_head_tail_chars(&serialized, 15_500);
        Ok(self.sanitize_and_track_taint(&bounded, "deep_research"))
    }

    async fn exec_deep_think(&self, args: &Value) -> Result<String> {
        use omnia_harness::deep_think::{
            model_vendor_family, BranchKind, DeepThinkEngine, EpistemicBand, RedTeamChallenge,
            ThinkBranch,
        };
        let action = args
            .get("action")
            .and_then(Value::as_str)
            .context("deep_think requires string parameter 'action'")?;
        self.authorize("deep_think", action).await?;
        let eng = self.get_or_open_deep_think()?;
        let session_id = args
            .get("session_id")
            .and_then(Value::as_str)
            .unwrap_or(&self.session_key);

        let serialized = match action {
            "start" => {
                let problem = args
                    .get("problem")
                    .and_then(Value::as_str)
                    .context("deep_think start requires 'problem'")?;
                let invariants: Vec<String> = args
                    .get("invariants")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                    .unwrap_or_default();
                let assumptions: Vec<String> = args
                    .get("assumptions")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                    .unwrap_or_default();
                let effort = args.get("effort").and_then(Value::as_str).unwrap_or("max");
                let sess = eng
                    .start_session(session_id, problem, invariants, assumptions, effort)
                    .map_err(|e| anyhow::anyhow!(e))?;
                serde_json::to_string_pretty(&sess)?
            }
            "branch" => {
                let think_id = args
                    .get("session_id")
                    .and_then(Value::as_str)
                    .context("deep_think branch requires 'session_id' (think_id)")?;
                let title = args
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("Candidate Approach");
                let kind = BranchKind::from_str_lossy(
                    args.get("kind").and_then(Value::as_str).unwrap_or("baseline"),
                );
                let branch = ThinkBranch {
                    branch_id: args
                        .get("branch_id")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("br-{}", &uuid::Uuid::new_v4().to_string()[..8])),
                    kind,
                    title: title.to_owned(),
                    hypothesis: args
                        .get("summary")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                    complexity: args
                        .get("complexity")
                        .and_then(Value::as_str)
                        .unwrap_or("O(N)")
                        .to_owned(),
                    failure_modes: args
                        .get("failure_modes")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                        .unwrap_or_default(),
                    blast_radius: args
                        .get("blast_radius")
                        .and_then(Value::as_str)
                        .unwrap_or("localized")
                        .to_owned(),
                    citations: args
                        .get("citations")
                        .and_then(Value::as_array)
                        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                        .unwrap_or_default(),
                    epistemic_band: EpistemicBand::from_str_lossy(
                        args.get("epistemic_band")
                            .and_then(Value::as_str)
                            .unwrap_or("hypothesis"),
                    ),
                    falsification_cmd: None,
                    falsification_passed: None,
                    falsification_receipt: None,
                    score_bps: 7_500,
                    rejected_reason: None,
                };
                let sess = eng
                    .add_branch(think_id, branch)
                    .map_err(|e| anyhow::anyhow!(e))?;
                serde_json::to_string_pretty(&sess)?
            }
            "falsify" => {
                let think_id = args
                    .get("session_id")
                    .and_then(Value::as_str)
                    .context("deep_think falsify requires 'session_id' (think_id)")?;
                let branch_id = args
                    .get("branch_id")
                    .and_then(Value::as_str)
                    .context("deep_think falsify requires 'branch_id'")?;
                let cmd = args.get("command").and_then(Value::as_str).unwrap_or("probe");
                let passed = args.get("passed").and_then(Value::as_bool).unwrap_or(false);
                let ev = args.get("evidence").and_then(Value::as_str).unwrap_or("");
                let sess = eng
                    .record_falsification(think_id, branch_id, cmd, passed, ev)
                    .map_err(|e| anyhow::anyhow!(e))?;
                serde_json::to_string_pretty(&sess)?
            }
            "redteam" => {
                let think_id = args
                    .get("session_id")
                    .and_then(Value::as_str)
                    .context("deep_think redteam requires 'session_id' (think_id)")?;
                let challenger = args
                    .get("challenger_model")
                    .and_then(Value::as_str)
                    .unwrap_or("gpt-6.2-sol");
                let primary = "claude-sonnet-5-5";
                let critique = args.get("critique").and_then(Value::as_str).unwrap_or("");
                let severity = args.get("severity").and_then(Value::as_str).unwrap_or("reviewed");
                let now_ms = chrono::Utc::now().timestamp_millis();
                let challenge = RedTeamChallenge {
                    challenger_model: challenger.to_owned(),
                    primary_model: primary.to_owned(),
                    distinct_family: model_vendor_family(challenger)
                        != model_vendor_family(primary),
                    critiques: if critique.is_empty() {
                        Vec::new()
                    } else {
                        vec![critique.to_owned()]
                    },
                    mitigations: Vec::new(),
                    verdict: severity.to_owned(),
                    created_at_ms: now_ms,
                };
                let sess = eng
                    .record_redteam(think_id, challenge)
                    .map_err(|e| anyhow::anyhow!(e))?;
                serde_json::to_string_pretty(&sess)?
            }
            "conclude" => {
                let think_id = args
                    .get("session_id")
                    .and_then(Value::as_str)
                    .context("deep_think conclude requires 'session_id' (think_id)")?;
                let winner = args
                    .get("winner_branch_id")
                    .and_then(Value::as_str)
                    .context("deep_think conclude requires 'winner_branch_id'")?;
                let synthesis = args.get("synthesis").and_then(Value::as_str).unwrap_or("");
                let receipt = json!({
                    "verified": [format!("Winner branch `{winner}` concluded")],
                    "partial": [],
                    "unresolved": [],
                    "blocked": [],
                    "next": [],
                    "exactPracticalLimits": "Verify executable falsification receipts independently."
                });
                let sess = eng
                    .conclude_session(think_id, winner, synthesis, receipt)
                    .map_err(|e| anyhow::anyhow!(e))?;
                let rejected = DeepThinkEngine::rejected_alternatives_matrix(&sess);
                serde_json::to_string_pretty(&json!({
                    "session": sess,
                    "rejectedAlternatives": rejected,
                }))?
            }
            "status" => {
                let think_id = args
                    .get("session_id")
                    .and_then(Value::as_str)
                    .context("deep_think status requires 'session_id' (think_id)")?;
                let sess = eng.get_session(think_id).map_err(|e| anyhow::anyhow!(e))?;
                serde_json::to_string_pretty(&sess)?
            }
            "list" => {
                let sessions = eng
                    .list_sessions(None, 20)
                    .map_err(|e| anyhow::anyhow!(e))?;
                serde_json::to_string_pretty(&sessions)?
            }
            other => bail!("unsupported deep_think action `{other}`"),
        };
        Ok(bound_head_tail_chars(&serialized, 15_500))
    }

    fn get_or_open_artifact_os(&self) -> Result<Arc<omnia_harness::artifact_os::ArtifactOs>> {
        let mut slot = self.artifact_os.lock().unwrap();
        if let Some(ref a) = *slot {
            return Ok(Arc::clone(a));
        }
        let aos = if cfg!(test) && self.db.is_none() {
            omnia_harness::artifact_os::ArtifactOs::open_in_memory(&self.workspace_root)
                .map_err(|e| anyhow::anyhow!(e))?
        } else {
            let mem_dir = crate::agent_store::default_omnia_data_dir().join("memory");
            let db_path = mem_dir.join("omnia_artifact_os.db");
            omnia_harness::artifact_os::ArtifactOs::open(
                &self.workspace_root,
                &db_path,
                Some(&mem_dir),
            )
            .or_else(|_| omnia_harness::artifact_os::ArtifactOs::open_in_memory(&self.workspace_root))
            .map_err(|e| anyhow::anyhow!(e))?
        };
        let arc = Arc::new(aos);
        *slot = Some(Arc::clone(&arc));
        Ok(arc)
    }

    fn get_or_load_skill_registry(
        &self,
    ) -> Arc<omnia_harness::skill_registry::SkillRegistry> {
        let mut slot = self.skill_registry.lock().unwrap();
        if let Some(ref r) = *slot {
            return Arc::clone(r);
        }
        let reg = omnia_harness::skill_registry::SkillRegistry::new();
        if self.workspace_trusted {
            let _ = reg.load_from_workspace(&self.workspace_root);
        }
        let _ = reg.load_default_cold_vault();
        let arc = Arc::new(reg);
        *slot = Some(Arc::clone(&arc));
        arc
    }

    async fn exec_workspace_lifecycle(&self, args: &Value) -> Result<String> {
        use omnia_harness::artifact_os::{
            ArtifactKind, LessonRecord, LinkRelation, SixStateReceipt,
        };
        let action = args
            .get("action")
            .and_then(Value::as_str)
            .context("workspace_lifecycle requires string parameter 'action'")?;
        self.authorize("workspace_lifecycle", action).await?;
        let aos = self.get_or_open_artifact_os()?;
        let project_to_disk = args
            .get("project_to_disk")
            .and_then(Value::as_bool)
            .unwrap_or(false)
            && self.workspace_trusted;

        let serialized = match action {
            "status" => {
                let arts = aos.list_artifacts(None, None).map_err(|e| anyhow::anyhow!(e))?;
                let links = aos.list_all_links().map_err(|e| anyhow::anyhow!(e))?;
                let lessons = aos.list_lessons(None).map_err(|e| anyhow::anyhow!(e))?;
                let super_st = aos.super_state().map_err(|e| anyhow::anyhow!(e))?;
                serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "artifactCount": arts.len(),
                    "linkCount": links.len(),
                    "lessonCount": lessons.len(),
                    "superState": super_st,
                    "artifacts": arts,
                }))?
            }
            "list" => {
                let kind = args
                    .get("kind")
                    .and_then(Value::as_str)
                    .and_then(ArtifactKind::from_str_lossy);
                let scope = args.get("scope").and_then(Value::as_str);
                let arts = aos
                    .list_artifacts(kind, scope)
                    .map_err(|e| anyhow::anyhow!(e))?;
                let links = aos.list_all_links().map_err(|e| anyhow::anyhow!(e))?;
                serde_json::to_string_pretty(&json!({
                    "ok": true,
                    "artifacts": arts,
                    "links": links,
                }))?
            }
            "upsert" => {
                let kind_raw = args
                    .get("kind")
                    .and_then(Value::as_str)
                    .context("workspace_lifecycle upsert requires 'kind'")?;
                let kind = ArtifactKind::from_str_lossy(kind_raw)
                    .ok_or_else(|| anyhow::anyhow!("unknown artifact kind `{kind_raw}`"))?;
                let title = args
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or(kind_raw);
                let slug = args
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or(title);
                let status = args
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("active");
                let scope = args
                    .get("scope")
                    .and_then(Value::as_str)
                    .unwrap_or("project");
                let body = args.get("content").and_then(Value::as_str).unwrap_or("");
                let art = aos
                    .upsert_artifact(kind, slug, title, status, scope, body, json!({}), None, project_to_disk)
                    .map_err(|e| anyhow::anyhow!(e))?;
                serde_json::to_string_pretty(&json!({ "ok": true, "artifact": art }))?
            }
            "link" => {
                let from_id = args
                    .get("from_id")
                    .and_then(Value::as_str)
                    .context("workspace_lifecycle link requires 'from_id'")?;
                let to_id = args
                    .get("to_id")
                    .and_then(Value::as_str)
                    .context("workspace_lifecycle link requires 'to_id'")?;
                let rel = LinkRelation::from_str_lossy(
                    args.get("relation").and_then(Value::as_str).unwrap_or("tracks"),
                );
                let note = args.get("summary").and_then(Value::as_str).unwrap_or("");
                let link = aos
                    .link_artifacts(from_id, to_id, rel, note)
                    .map_err(|e| anyhow::anyhow!(e))?;
                serde_json::to_string_pretty(&json!({ "ok": true, "link": link }))?
            }
            "todo" => {
                let id = args
                    .get("id")
                    .and_then(Value::as_str)
                    .context("workspace_lifecycle todo requires 'id'")?;
                let status = args
                    .get("status")
                    .and_then(Value::as_str)
                    .unwrap_or("in_progress");
                let evidence = args.get("evidence_receipt").and_then(Value::as_str);
                let art = aos
                    .update_todo_status(id, status, evidence)
                    .map_err(|e| anyhow::anyhow!(e))?;
                serde_json::to_string_pretty(&json!({ "ok": true, "artifact": art }))?
            }
            "dod" => {
                let id = args
                    .get("gate_id")
                    .or_else(|| args.get("id"))
                    .and_then(Value::as_str)
                    .context("workspace_lifecycle dod requires 'gate_id' or 'id'")?;
                let passed = args.get("verified").and_then(Value::as_bool).unwrap_or(false);
                let ev = args
                    .get("evidence_receipt")
                    .or_else(|| args.get("summary"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let mut receipt = SixStateReceipt::default();
                if passed {
                    if !ev.trim().is_empty() {
                        receipt.verified.push(ev.trim().to_owned());
                    }
                } else if !ev.trim().is_empty() {
                    receipt.unresolved.push(ev.trim().to_owned());
                }
                let art = aos
                    .update_dod_gate(id, passed, receipt)
                    .map_err(|e| anyhow::anyhow!(e))?;
                serde_json::to_string_pretty(&json!({ "ok": true, "artifact": art }))?
            }
            "handoff" => {
                let title = args
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("Session Handoff");
                let body = args
                    .get("content")
                    .or_else(|| args.get("summary"))
                    .and_then(Value::as_str)
                    .unwrap_or("Session checkpoint handoff");
                let mut receipt = SixStateReceipt::default();
                if let Some(ev) = args.get("evidence_receipt").and_then(Value::as_str) {
                    if !ev.trim().is_empty() {
                        receipt.verified.push(ev.trim().to_owned());
                    }
                }
                let art = aos
                    .write_handoff_preserving_notes(title, body, receipt, project_to_disk)
                    .map_err(|e| anyhow::anyhow!(e))?;
                serde_json::to_string_pretty(&json!({ "ok": true, "artifact": art }))?
            }
            "learn" => {
                let title = args
                    .get("title")
                    .and_then(Value::as_str)
                    .context("workspace_lifecycle learn requires 'title'")?;
                let content = args
                    .get("content")
                    .or_else(|| args.get("summary"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let scope = args.get("scope").and_then(Value::as_str).unwrap_or("project");
                let tags: Vec<String> = args
                    .get("tags")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                    .unwrap_or_default();
                let lesson = LessonRecord {
                    id: args
                        .get("id")
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("les-{}", &uuid::Uuid::new_v4().to_string()[..8])),
                    scope: scope.to_owned(),
                    title: title.to_owned(),
                    symptom: content.to_owned(),
                    root_cause: args
                        .get("summary")
                        .and_then(Value::as_str)
                        .unwrap_or(content)
                        .to_owned(),
                    invariant: content.to_owned(),
                    anti_pattern: String::new(),
                    verify_cmd: args
                        .get("evidence_receipt")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_owned(),
                    tags,
                    provenance_sha: String::new(),
                    promoted_skill_slug: None,
                    overlap_warning: None,
                    created_at_ms: chrono::Utc::now().timestamp_millis(),
                };
                let saved = aos
                    .capture_lesson(lesson, project_to_disk)
                    .map_err(|e| anyhow::anyhow!(e))?;
                serde_json::to_string_pretty(&json!({ "ok": true, "lesson": saved }))?
            }
            "lessons" => {
                let scope = args.get("scope").and_then(Value::as_str);
                let lessons = aos.list_lessons(scope).map_err(|e| anyhow::anyhow!(e))?;
                serde_json::to_string_pretty(&json!({ "ok": true, "lessons": lessons }))?
            }
            "gap_radar" => {
                if let Some(q) = args.get("query").and_then(Value::as_str) {
                    let _ = aos.record_gap_telemetry(
                        q,
                        0.0,
                        1,
                        args.get("summary").and_then(Value::as_str).unwrap_or("reported_gap"),
                    );
                }
                let rep = aos.gap_radar_report().map_err(|e| anyhow::anyhow!(e))?;
                serde_json::to_string_pretty(&json!({ "ok": true, "gapRadar": rep }))?
            }
            "super_state" => {
                let mut patch = serde_json::Map::new();
                if let Some(w) = args.get("wave").and_then(Value::as_u64) {
                    patch.insert("wave".to_owned(), json!(w));
                }
                if let Some(s) = args.get("strikes").and_then(Value::as_u64) {
                    patch.insert("strikeCount".to_owned(), json!(s));
                }
                if let Some(p) = args.get("phase").and_then(Value::as_str) {
                    patch.insert("phase".to_owned(), json!(p));
                }
                let st = if patch.is_empty() {
                    aos.super_state().map_err(|e| anyhow::anyhow!(e))?
                } else {
                    aos.update_super_state(Value::Object(patch), project_to_disk)
                        .map_err(|e| anyhow::anyhow!(e))?
                };
                serde_json::to_string_pretty(&json!({ "ok": true, "superState": st }))?
            }
            other => bail!("unsupported workspace_lifecycle action `{other}`"),
        };
        Ok(bound_head_tail_chars(&serialized, 15_500))
    }

    async fn exec_skill_codify(&self, args: &Value) -> Result<String> {
        use omnia_harness::skill_registry::CodifySkillRequest;
        let action = args
            .get("action")
            .and_then(Value::as_str)
            .context("skill_codify requires string parameter 'action'")?;
        self.authorize("skill_codify", action).await?;
        let reg = self.get_or_load_skill_registry();
        let serialized = match action {
            "doctor" => serde_json::to_string_pretty(&reg.doctor())?,
            "codify" => {
                if !self.workspace_trusted {
                    bail!("skill_codify blocked in untrusted workspace");
                }
                let slug = args
                    .get("slug")
                    .and_then(Value::as_str)
                    .context("skill_codify codify requires 'slug'")?;
                let description = args
                    .get("description")
                    .and_then(Value::as_str)
                    .context("skill_codify codify requires 'description' starting with 'Use when...'")?;
                let body = args
                    .get("body")
                    .and_then(Value::as_str)
                    .context("skill_codify codify requires 'body'")?;
                let category = args
                    .get("category")
                    .and_then(Value::as_str)
                    .unwrap_or("engineering");
                let canonical_artifacts: Vec<String> = args
                    .get("canonical_artifacts")
                    .and_then(Value::as_array)
                    .map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                    .unwrap_or_default();
                let req = CodifySkillRequest {
                    slug: slug.to_owned(),
                    description: description.to_owned(),
                    category: category.to_owned(),
                    canonical_artifacts,
                    body_md: body.to_owned(),
                    invariants_md: None,
                    dry_run: false,
                };
                let res = reg
                    .codify_skill(&self.workspace_root, &req)
                    .map_err(|e| anyhow::anyhow!(e))?;
                serde_json::to_string_pretty(&res)?
            }
            other => bail!("unsupported skill_codify action `{other}`"),
        };
        Ok(bound_head_tail_chars(&serialized, 15_500))
    }

    async fn exec_verify_artifact(&self, args: &Value) -> Result<String> {
        let content = if let Some(rel) = args.get("path").and_then(Value::as_str) {
            let abs = resolve_tool_path(&self.workspace_root, rel, self.is_unrestricted_paths())?;
            self.authorize("verify_artifact", &abs.to_string_lossy())
                .await?;
            fs::read_to_string(&abs)
                .with_context(|| format!("failed reading artifact {}", abs.display()))?
        } else {
            let raw = args
                .get("content")
                .and_then(Value::as_str)
                .context("verify_artifact requires either 'path' or 'content'")?;
            self.authorize("verify_artifact", "inline").await?;
            raw.to_owned()
        };
        let fg = args.get("fg_hex").and_then(Value::as_str);
        let bg = args.get("bg_hex").and_then(Value::as_str);
        let vault_opt = self.research_vault.lock().unwrap().clone();
        let report = omnia_harness::artifact_os::verify_artifact_content(
            &content,
            fg,
            bg,
            vault_opt.as_deref(),
        );
        Ok(serde_json::to_string_pretty(&report)?)
    }

    async fn exec_omni_skills(&self, args: &Value) -> Result<String> {
        let action = args
            .get("action")
            .and_then(Value::as_str)
            .context("omni_skills requires string parameter 'action'")?;
        self.authorize("omni_skills", action).await?;
        let reg = self.get_or_load_skill_registry();
        let query = args.get("query").and_then(Value::as_str).unwrap_or("");
        let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(8) as usize;
        let serialized = match action {
            "route" => serde_json::to_string_pretty(&reg.search_with_vault(query, limit, true))?,
            "vault" => serde_json::to_string_pretty(&reg.search_with_vault(query, limit.max(12), true))?,
            "dag" => serde_json::to_string_pretty(&reg.compose_4stage_dag(query, 3))?,
            "pipelines" => serde_json::to_string_pretty(&reg.pipelines())?,
            "doctor" => serde_json::to_string_pretty(&reg.doctor())?,
            other => bail!("unsupported omni_skills action `{other}`"),
        };
        Ok(bound_head_tail_chars(&serialized, 15_500))
    }

    async fn exec_browser(&self, args: &Value) -> Result<String> {
        let action = args
            .get("action")
            .and_then(Value::as_str)
            .context("browser requires string parameter 'action'")?;
        self.authorize("browser", action).await?;
        let sid_opt = args.get("session_id").and_then(Value::as_str);
        match action {
            "launch" => {
                let headless = args
                    .get("headless")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                let url = args.get("url").and_then(Value::as_str).map(str::to_owned);
                Ok(serde_json::to_string_pretty(
                    &self.browser_manager.launch(headless, url).await?,
                )?)
            }
            "navigate" => {
                let sid = sid_opt.context("browser navigate requires 'session_id'")?;
                let url = args
                    .get("url")
                    .and_then(Value::as_str)
                    .context("browser navigate requires 'url'")?;
                let res = self.browser_manager.navigate(sid, url).await?;
                Ok(self.sanitize_and_track_taint(&serde_json::to_string_pretty(&res)?, "browser"))
            }
            "click" => {
                let sid = sid_opt.context("browser click requires 'session_id'")?;
                let selector = args.get("selector").and_then(Value::as_str);
                let x = args.get("x").and_then(Value::as_f64);
                let y = args.get("y").and_then(Value::as_f64);
                Ok(serde_json::to_string_pretty(
                    &self.browser_manager.click(sid, selector, x, y).await?,
                )?)
            }
            "type" => {
                let sid = sid_opt.context("browser type requires 'session_id'")?;
                let text = args
                    .get("text")
                    .and_then(Value::as_str)
                    .context("browser type requires 'text'")?;
                Ok(serde_json::to_string_pretty(
                    &self.browser_manager.type_text(sid, text).await?,
                )?)
            }
            "eval" => {
                let sid = sid_opt.context("browser eval requires 'session_id'")?;
                let expr = args
                    .get("expression")
                    .and_then(Value::as_str)
                    .context("browser eval requires 'expression'")?;
                let res = self.browser_manager.eval_js(sid, expr).await?;
                Ok(self.sanitize_and_track_taint(&serde_json::to_string_pretty(&res)?, "browser"))
            }
            "screenshot" => {
                let sid = sid_opt.context("browser screenshot requires 'session_id'")?;
                let b64 = self.browser_manager.screenshot(sid).await?;
                Ok(serde_json::to_string_pretty(&json!({
                    "session_id": sid,
                    "mime_type": "image/png",
                    "png_base64": b64,
                }))?)
            }
            "close" => {
                let sid = sid_opt.context("browser close requires 'session_id'")?;
                let closed = self.browser_manager.close(sid).await;
                Ok(serde_json::to_string_pretty(
                    &json!({ "closed": closed, "session_id": sid }),
                )?)
            }
            other => bail!("unsupported browser action `{other}`"),
        }
    }

    async fn exec_mcp_call(&self, args: &Value) -> Result<String> {
        let action = args
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or_else(|| {
                if args.get("tool").is_some() {
                    "call"
                } else {
                    "search"
                }
            });
        match action {
            "search" => {
                let q = args.get("query").and_then(Value::as_str).unwrap_or("");
                let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(10) as usize;
                Ok(serde_json::to_string_pretty(
                    &self.mcp_manager.search_tools(q, limit),
                )?)
            }
            "list_servers" => Ok(serde_json::to_string_pretty(&self.mcp_manager.list_servers())?),
            "task_get" => {
                let srv = args
                    .get("server")
                    .and_then(Value::as_str)
                    .context("mcp_call task_get requires 'server'")?;
                let tid = args
                    .get("task_id")
                    .and_then(Value::as_str)
                    .context("mcp_call task_get requires 'task_id'")?;
                self.authorize("extension", srv).await?;
                Ok(serde_json::to_string_pretty(
                    &self.mcp_manager.get_task(srv, tid).await?,
                )?)
            }
            "task_cancel" => {
                let srv = args
                    .get("server")
                    .and_then(Value::as_str)
                    .context("mcp_call task_cancel requires 'server'")?;
                let tid = args
                    .get("task_id")
                    .and_then(Value::as_str)
                    .context("mcp_call task_cancel requires 'task_id'")?;
                self.authorize("extension", srv).await?;
                Ok(serde_json::to_string_pretty(
                    &self.mcp_manager.cancel_task(srv, tid).await?,
                )?)
            }
            "call" => {
                let tool = args
                    .get("tool")
                    .and_then(Value::as_str)
                    .context("mcp_call call requires 'tool'")?;
                let server = args.get("server").and_then(Value::as_str);
                let server_tool = args.get("server_tool").and_then(Value::as_str);
                let call_args = args.get("arguments").cloned().unwrap_or_else(|| json!({}));
                let (target, explicit) = if let Some(st) = server_tool {
                    (tool, Some(st))
                } else if let Some(srv) = server {
                    (srv, Some(tool))
                } else {
                    (tool, None)
                };
                self.authorize("extension", target).await?;
                let res = self.mcp_manager.call_tool(target, explicit, call_args).await?;
                let out = serde_json::to_string_pretty(&res)?;
                Ok(self.sanitize_and_track_taint(&out, "mcp_call"))
            }
            other => bail!("unsupported mcp_call action `{other}`"),
        }
    }

    async fn exec_mcp_manage(&self, args: &Value) -> Result<String> {
        let action = args
            .get("action")
            .and_then(Value::as_str)
            .context("mcp_manage requires string parameter 'action'")?;
        self.authorize("extension", &format!("mcp_manage:{action}"))
            .await?;
        match action {
            "list" => Ok(serde_json::to_string_pretty(&self.mcp_manager.list_servers())?),
            "discover" => Ok(serde_json::to_string_pretty(
                &self.mcp_manager.discover_configs(),
            )?),
            "connect" => {
                let mut cfg_val = args
                    .get("config")
                    .cloned()
                    .context("mcp_manage connect requires 'config' object")?;
                if cfg_val.get("type").is_none() && cfg_val.get("command").is_some() {
                    cfg_val["type"] = json!("stdio");
                }
                let cfg: McpServerConfig = serde_json::from_value(cfg_val)?;
                let status = self.mcp_manager.connect_server(cfg).await?;
                Ok(serde_json::to_string_pretty(&status)?)
            }
            "disconnect" => {
                let name = args
                    .get("name")
                    .and_then(Value::as_str)
                    .context("mcp_manage disconnect requires 'name'")?;
                let removed = self.mcp_manager.disconnect_server(name).await;
                Ok(serde_json::to_string_pretty(
                    &json!({ "disconnected": removed, "name": name }),
                )?)
            }
            "refresh" => {
                let name = args
                    .get("name")
                    .and_then(Value::as_str)
                    .context("mcp_manage refresh requires 'name'")?;
                let count = self.mcp_manager.refresh_tools(name).await?;
                Ok(serde_json::to_string_pretty(
                    &json!({ "name": name, "tools_count": count }),
                )?)
            }
            other => bail!("unsupported mcp_manage action `{other}`"),
        }
    }

    async fn exec_recipe_run(&self, args: &Value) -> Result<String> {
        let action = args
            .get("action")
            .and_then(Value::as_str)
            .context("recipe_run requires string parameter 'action'")?;
        self.authorize("read", &self.workspace_root.to_string_lossy())
            .await?;
        match action {
            "list" => {
                let list = discover_recipes(&self.workspace_root);
                Ok(serde_json::to_string_pretty(&list)?)
            }
            "render" => {
                let spec = if let Some(yaml) = args.get("yaml").and_then(Value::as_str) {
                    parse_recipe_yaml(yaml, None)?
                } else if let Some(rel) = args.get("path").and_then(Value::as_str) {
                    let abs =
                        resolve_tool_path(&self.workspace_root, rel, self.is_unrestricted_paths())?;
                    let raw = fs::read_to_string(&abs)?;
                    parse_recipe_yaml(&raw, Some(abs))?
                } else {
                    bail!("recipe_run render requires 'yaml' or 'path'");
                };
                let supplied: HashMap<String, String> = args
                    .get("params")
                    .and_then(Value::as_object)
                    .map(|m| {
                        m.iter()
                            .filter_map(|(k, v)| {
                                v.as_str().map(|s| (k.clone(), s.to_owned())).or_else(|| {
                                    Some((k.clone(), v.to_string()))
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let rendered = validate_and_render_recipe(&spec, &supplied)?;
                Ok(serde_json::to_string_pretty(&rendered)?)
            }
            other => bail!("unsupported recipe_run action `{other}`"),
        }
    }

    async fn exec_plugin_manage(&self, args: &Value) -> Result<String> {
        let action = args
            .get("action")
            .and_then(Value::as_str)
            .context("plugin_manage requires string parameter 'action'")?;
        self.authorize("extension", &format!("plugin_manage:{action}"))
            .await?;
        match action {
            "list" => Ok(serde_json::to_string_pretty(&self.dynamic_plugins.list())?),
            "discover" => {
                let found = self.dynamic_plugins.discover(Some(&self.hook_registry))?;
                Ok(serde_json::to_string_pretty(&found)?)
            }
            "create" => {
                let id = args
                    .get("id")
                    .and_then(Value::as_str)
                    .context("plugin_manage create requires 'id'")?;
                let name = args.get("name").and_then(Value::as_str).unwrap_or(id);
                let desc = args
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("Omnia Cordis dynamic plugin");
                let tool = match (
                    args.get("tool_name").and_then(Value::as_str),
                    args.get("command").and_then(Value::as_str),
                ) {
                    (Some(tn), Some(cmd)) => Some(DynamicPluginToolDef {
                        name: tn.to_owned(),
                        description: desc.to_owned(),
                        parameters: json!({"type": "object", "additionalProperties": true}),
                        command: cmd.to_owned(),
                        read_only: false,
                        timeout_ms: 15_000,
                    }),
                    _ => None,
                };
                let state = self.dynamic_plugins.create_scaffold(
                    id,
                    name,
                    desc,
                    tool,
                    None,
                    Some(&self.hook_registry),
                )?;
                Ok(serde_json::to_string_pretty(&state)?)
            }
            "enable" | "disable" => {
                let id = args
                    .get("id")
                    .and_then(Value::as_str)
                    .context("plugin_manage enable/disable requires 'id'")?;
                let state = self.dynamic_plugins.set_enabled(
                    id,
                    action == "enable",
                    Some(&self.hook_registry),
                )?;
                Ok(serde_json::to_string_pretty(&state)?)
            }
            "rollback" => {
                let id = args
                    .get("id")
                    .and_then(Value::as_str)
                    .context("plugin_manage rollback requires 'id'")?;
                let state = self
                    .dynamic_plugins
                    .rollback(id, Some(&self.hook_registry))?;
                Ok(serde_json::to_string_pretty(&state)?)
            }
            other => bail!("unsupported plugin_manage action `{other}`"),
        }
    }

    async fn exec_dynamic_plugin_tool(
        &self,
        tool_name: &str,
        def: &DynamicPluginToolDef,
        args: &Value,
    ) -> Result<String> {
        self.authorize("extension", tool_name).await?;
        let plugin_id = self
            .dynamic_plugins
            .list()
            .into_iter()
            .find(|p| p.manifest.tools.iter().any(|t| t.name == tool_name))
            .map(|p| p.manifest.id);

        let cwd = self.workspace_root.clone();
        let command = def.command.clone();
        let payload = serde_json::to_vec(args)?;
        let timeout_secs = (def.timeout_ms / 1000).clamp(1, 120);
        let cancel_flag = Arc::clone(&self.cancel_flag);
        let run_res = tokio::task::spawn_blocking(move || -> Result<String> {
            use std::io::Write;
            let mut cmd = build_shell_command("auto", &command);
            cmd.current_dir(&cwd)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            let (mut child, _sup) = spawn_supervised_command(&mut cmd)?;
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(&payload);
            }
            let deadline = Instant::now() + Duration::from_secs(timeout_secs);
            loop {
                if cancel_flag.load(Ordering::Relaxed) {
                    let _ = child.kill();
                    bail!("plugin execution cancelled");
                }
                if let Some(status) = child.try_wait()? {
                    let mut out = String::new();
                    let mut err = String::new();
                    if let Some(mut r) = child.stdout.take() {
                        let _ = r.read_to_string(&mut out);
                    }
                    if let Some(mut r) = child.stderr.take() {
                        let _ = r.read_to_string(&mut err);
                    }
                    if !status.success() {
                        bail!(
                            "dynamic plugin exited {}: {}",
                            status.code().unwrap_or(-1),
                            err.trim()
                        );
                    }
                    return Ok(out);
                }
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    bail!("dynamic plugin timed out after {timeout_secs}s");
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        })
        .await?;

        match (&plugin_id, &run_res) {
            (Some(pid), Ok(_)) => self.dynamic_plugins.record_success(pid),
            (Some(pid), Err(e)) => {
                let _ = self.dynamic_plugins.record_fault(
                    pid,
                    &e.to_string(),
                    Some(&self.hook_registry),
                );
            }
            _ => {}
        }
        run_res.map(|s| self.sanitize_and_track_taint(&s, tool_name))
    }

    async fn exec_omnia_notebook_query(&self, args: &Value) -> Result<String> {
        let query = args
            .get("query")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .context("omnia_notebook_query requires non-empty string parameter 'query'")?;
        self.authorize("read", query).await?;
        let top_k = args
            .get("top_k")
            .and_then(Value::as_u64)
            .unwrap_or(6)
            .clamp(1, 20) as usize;
        let tier_filter = match args
            .get("tier")
            .and_then(Value::as_str)
            .map(|s| s.to_ascii_lowercase())
            .as_deref()
        {
            Some("local") => Some(omnia_harness::research_vault::VaultTier::Local),
            Some("global") => Some(omnia_harness::research_vault::VaultTier::Global),
            _ => None,
        };
        let vault = self.get_or_open_research_vault()?;
        let hits = vault
            .query_rag(query, tier_filter, top_k)
            .map_err(|e| anyhow::anyhow!(e))?;
        let ledger = vault
            .sources_ledger(tier_filter)
            .map_err(|e| anyhow::anyhow!(e))?;
        let serialized = serde_json::to_string_pretty(&json!({
            "ok": true,
            "query": query,
            "hitCount": hits.len(),
            "hits": hits,
            "citedIds": ledger.cited_ids,
            "totalExtracted": ledger.total_extracted,
        }))?;
        Ok(bound_head_tail_chars(&serialized, 15_500))
    }

    async fn exec_omnia_downloader_enqueue(&self, args: &Value) -> Result<String> {
        let url = args
            .get("url")
            .and_then(Value::as_str)
            .context("omnia_downloader_enqueue requires string parameter 'url'")?;
        self.authorize("extension", url).await?;
        let validated = omnia_workspace_ops::range_downloader::validate_download_url(url)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        if args.get("enqueue").and_then(Value::as_bool).unwrap_or(false) {
            if let Some(ref handler) = self.extension_handler {
                return handler("omnia_downloader_enqueue".to_string(), args.clone()).await;
            }
        }
        let mut payload = json!({
            "ok": true,
            "drmSupported": false,
            "validatedUrl": {
                "sanitizedUrl": validated.sanitized_url,
                "scheme": validated.scheme,
                "host": validated.host,
                "port": validated.port,
                "isLoopback": validated.is_loopback,
                "scrubbedQueryKeys": validated.scrubbed_query_keys,
            }
        });
        if let Some(len) = args.get("content_length_bytes").and_then(Value::as_u64) {
            let streams = args
                .get("streams")
                .and_then(Value::as_u64)
                .unwrap_or(8)
                .clamp(1, 128) as usize;
            let min_chunk = args
                .get("min_chunk_bytes")
                .and_then(Value::as_u64)
                .unwrap_or(262_144)
                .max(1);
            let staging_dir = args
                .get("staging_dir")
                .and_then(Value::as_str)
                .map(PathBuf::from)
                .unwrap_or_else(|| {
                    if cfg!(test) {
                        std::env::temp_dir().join("omnia-downloads-staging-test")
                    } else {
                        crate::agent_store::default_omnia_data_dir().join("downloads")
                    }
                });
            let plan = omnia_workspace_ops::range_downloader::plan_range_download(
                url,
                len,
                streams,
                min_chunk,
                &staging_dir,
                &self.workspace_root,
            )
            .map_err(|e| anyhow::anyhow!("{e}"))?;
            let segs: Vec<Value> = plan
                .segments
                .iter()
                .map(|s| {
                    json!({
                        "segmentId": s.segment_id,
                        "startByte": s.start_byte,
                        "endByte": s.end_byte,
                        "lengthBytes": s.len(),
                    })
                })
                .collect();
            payload["plan"] = json!({
                "sanitizedUrl": plan.sanitized_url,
                "stagingDir": plan.staging_dir.to_string_lossy().replace('\\', "/"),
                "contentLengthBytes": plan.content_length_bytes,
                "requestedStreams": plan.requested_streams,
                "plannedStreams": plan.planned_streams,
                "minChunkBytes": plan.min_chunk_bytes,
                "segments": segs,
            });
        }
        Ok(serde_json::to_string_pretty(&payload)?)
    }

    async fn exec_omnia_net_lab(&self, args: &Value) -> Result<String> {
        let action = args
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("identity")
            .to_owned();
        self.authorize("read", &format!("omnia_net_lab:{action}"))
            .await?;
        let probe_public_ip = args
            .get("probe_public_ip")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let run_benchmark = args
            .get("run_benchmark")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let force = args.get("force").and_then(Value::as_bool).unwrap_or(false);
        let query_domain = args
            .get("query_domain")
            .and_then(Value::as_str)
            .unwrap_or("example.com")
            .to_owned();
        let serialized = tokio::task::spawn_blocking(move || -> Result<String> {
            match action.as_str() {
                "identity" => {
                    let opts = omnia_workspace_ops::net_diag::NetDiagOptions {
                        probe_public_ip,
                        force_refresh: force,
                        ..Default::default()
                    };
                    let rep = omnia_workspace_ops::net_diag::inspect_network_identity(&opts);
                    Ok(serde_json::to_string_pretty(&rep)?)
                }
                "dns" => {
                    let opts = omnia_workspace_ops::net_diag::DnsBenchOptions {
                        query_domain,
                        run_benchmark,
                        ..Default::default()
                    };
                    let rep = omnia_workspace_ops::net_diag::inspect_dns_and_benchmark(&opts);
                    Ok(serde_json::to_string_pretty(&rep)?)
                }
                "proxy_tls" => {
                    let rep =
                        omnia_workspace_ops::net_diag::inspect_proxy_tls_and_endpoints(&[], force);
                    Ok(serde_json::to_string_pretty(&rep)?)
                }
                "snapshot" => {
                    let id_opts = omnia_workspace_ops::net_diag::NetDiagOptions {
                        probe_public_ip,
                        force_refresh: force,
                        ..Default::default()
                    };
                    let identity = omnia_workspace_ops::net_diag::inspect_network_identity(&id_opts);
                    let dns_opts = omnia_workspace_ops::net_diag::DnsBenchOptions {
                        query_domain,
                        run_benchmark,
                        ..Default::default()
                    };
                    let dns = omnia_workspace_ops::net_diag::inspect_dns_and_benchmark(&dns_opts);
                    Ok(serde_json::to_string_pretty(&json!({
                        "ok": true,
                        "identity": identity,
                        "dns": dns,
                    }))?)
                }
                other => bail!("unsupported omnia_net_lab action `{other}`"),
            }
        })
        .await??;
        Ok(bound_head_tail_chars(&serialized, 15_500))
    }

    async fn exec_omnia_hardware_snapshot(&self, args: &Value) -> Result<String> {
        let mode = args
            .get("mode")
            .and_then(Value::as_str)
            .unwrap_or("profile")
            .to_owned();
        self.authorize("read", &format!("omnia_hardware_snapshot:{mode}"))
            .await?;
        let serialized = tokio::task::spawn_blocking(move || -> Result<String> {
            match mode.as_str() {
                "profile" => Ok(serde_json::to_string_pretty(
                    &omnia_workspace_ops::hardware::detect_hardware_profile(),
                )?),
                "snapshot" => Ok(serde_json::to_string_pretty(
                    &omnia_workspace_ops::hardware::collect_host_system_snapshot(),
                )?),
                other => bail!("unsupported omnia_hardware_snapshot mode `{other}`"),
            }
        })
        .await??;
        Ok(bound_head_tail_chars(&serialized, 15_500))
    }

    async fn exec_omnia_super_engine(&self, args: &Value) -> Result<String> {
        let action = args
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("status");
        self.authorize("extension", &format!("omnia_super_engine:{action}"))
            .await?;
        let mut orch =
            crate::super_orchestrator::SuperOrchestrator::from_workspace_state(&self.workspace_root);
        let mut value: Value = match action {
            "status" => orch.status_json(),
            "capabilities" => {
                crate::super_orchestrator::build_unified_capability_registry(&self.workspace_root)
            }
            "plan" => {
                let goal = args.get("goal").and_then(Value::as_str).unwrap_or("");
                let scaffold = args
                    .get("scaffold_artifacts")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                serde_json::to_value(orch.activate_super_plan(goal, scaffold)?)?
            }
            "run" => {
                let goal = args.get("goal").and_then(Value::as_str).unwrap_or("");
                let scaffold = args
                    .get("scaffold_artifacts")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                serde_json::to_value(orch.activate_super_run(goal, scaffold)?)?
            }
            "cancel" => {
                let reason = args
                    .get("reason")
                    .and_then(Value::as_str)
                    .unwrap_or("cancelled via omnia_super_engine");
                serde_json::to_value(orch.cancel(reason)?)?
            }
            "steer" => {
                let text = args
                    .get("text")
                    .or_else(|| args.get("goal"))
                    .and_then(Value::as_str)
                    .context("omnia_super_engine steer requires 'text'")?;
                orch.enqueue_additive_steer(text)?
            }
            "record_audit" => {
                let reviewer = args
                    .get("reviewer")
                    .and_then(Value::as_str)
                    .unwrap_or("verifier");
                let commit_sha = args
                    .get("commit_sha")
                    .and_then(Value::as_str)
                    .unwrap_or("HEAD");
                let tree_sha = args
                    .get("tree_sha")
                    .and_then(Value::as_str)
                    .unwrap_or("TREE");
                let findings = args.get("findings").and_then(Value::as_u64).unwrap_or(0) as usize;
                serde_json::to_value(orch.record_audit_round(
                    reviewer, commit_sha, tree_sha, findings,
                )?)?
            }
            "complete" => {
                let summary = args
                    .get("summary")
                    .and_then(Value::as_str)
                    .unwrap_or("completed");
                let sync_lessons = args
                    .get("sync_lessons")
                    .and_then(Value::as_bool)
                    .unwrap_or(true);
                serde_json::to_value(orch.finalize_complete(summary, sync_lessons)?)?
            }
            other => bail!("unsupported omnia_super_engine action `{other}`"),
        };
        let pretty = serde_json::to_string_pretty(&value)?;
        if pretty.chars().count() <= 15_500 {
            return Ok(pretty);
        }
        let compact = serde_json::to_string(&value)?;
        if compact.chars().count() <= 15_500 {
            return Ok(compact);
        }
        if let Some(obj) = value.as_object_mut() {
            if let Some(caps) = obj
                .get_mut("capabilitiesSummary")
                .and_then(Value::as_object_mut)
            {
                if let Some(dt) = caps.get_mut("deferredTools").and_then(Value::as_array_mut) {
                    dt.truncate(8);
                }
                if let Some(sk) = caps.get_mut("skills").and_then(Value::as_object_mut) {
                    if let Some(ps) = sk.get_mut("pluginSkills").and_then(Value::as_array_mut) {
                        ps.truncate(8);
                    }
                }
            }
            if let Some(dt) = obj.get_mut("deferredTools").and_then(Value::as_array_mut) {
                dt.truncate(12);
            }
            if let Some(sk) = obj.get_mut("skills").and_then(Value::as_object_mut) {
                if let Some(ps) = sk.get_mut("pluginSkills").and_then(Value::as_array_mut) {
                    ps.truncate(12);
                }
            }
            obj.insert("compactedForTokenCeiling".to_string(), json!(true));
        }
        let mut compacted = serde_json::to_string(&value)?;
        if compacted.chars().count() > 15_500 {
            if let Some(obj) = value.as_object_mut() {
                if let Some(caps) = obj
                    .get_mut("capabilitiesSummary")
                    .and_then(Value::as_object_mut)
                {
                    caps.remove("deferredTools");
                    caps.remove("plugins");
                    if let Some(sk) = caps.get_mut("skills").and_then(Value::as_object_mut) {
                        sk.remove("pluginSkills");
                    }
                }
                if let Some(tail) = obj
                    .get("dynamicTailHydration")
                    .and_then(Value::as_str)
                    .map(|s| bound_head_tail_chars(s, 3_000))
                {
                    obj.insert("dynamicTailHydration".to_string(), Value::String(tail));
                }
                obj.remove("deferredTools");
                if let Some(sk) = obj.get_mut("skills").and_then(Value::as_object_mut) {
                    sk.remove("pluginSkills");
                }
            }
            compacted = serde_json::to_string(&value)?;
        }
        Ok(compacted)
    }

    async fn exec_omnia_learn_sync(&self, args: &Value) -> Result<String> {
        self.authorize("extension", "omnia_learn_sync").await?;
        if let Some(lesson) = args
            .get("lesson")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            if self.workspace_trusted {
                let pending = self
                    .workspace_root
                    .join(".agents")
                    .join("memory")
                    .join("pending-global-lessons.md");
                if let Some(parent) = pending.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                let mut existing = fs::read_to_string(&pending).unwrap_or_default();
                if !existing.is_empty() && !existing.ends_with('\n') {
                    existing.push('\n');
                }
                existing.push_str("- ");
                existing.push_str(&lesson.replace("\r\n", "\n"));
                existing.push('\n');
                atomic_write_bom_free(&pending, &existing, false)?;
            }
        }
        let report = omnia_harness::artifact_os::sync_global_lessons(&self.workspace_root)
            .map_err(|e| anyhow::anyhow!(e))?;
        Ok(serde_json::to_string_pretty(&report)?)
    }

    async fn exec_omnia_proceed_policy(&self, args: &Value) -> Result<String> {
        let action = args
            .get("action")
            .and_then(Value::as_str)
            .unwrap_or("status");
        self.authorize("extension", &format!("omnia_proceed_policy:{action}"))
            .await?;
        let mut orch =
            crate::super_orchestrator::SuperOrchestrator::from_workspace_state(&self.workspace_root);
        let out = match action {
            "status" => json!({
                "ok": true,
                "autoProceed": orch.auto_proceed().as_str(),
                "allowsInteractiveQuestions": orch.auto_proceed().allows_interactive_questions(),
                "autoAcceptsRecommended": orch.auto_proceed().auto_accepts_recommended(),
            }),
            "set" => {
                let raw = args
                    .get("policy")
                    .and_then(Value::as_str)
                    .context("omnia_proceed_policy set requires string parameter 'policy'")?;
                let pol = crate::super_orchestrator::AutoProceedPolicy::parse(raw);
                let reason = args
                    .get("reason")
                    .and_then(Value::as_str)
                    .unwrap_or("updated via omnia_proceed_policy");
                orch.set_auto_proceed(pol, reason)?
            }
            other => bail!("unsupported omnia_proceed_policy action `{other}`"),
        };
        Ok(serde_json::to_string_pretty(&out)?)
    }

    async fn exec_omnia_boost_escalate(&self, args: &Value) -> Result<String> {
        self.authorize("extension", "omnia_boost_escalate").await?;
        let mut orch =
            crate::super_orchestrator::SuperOrchestrator::from_workspace_state(&self.workspace_root);
        if let Some(strikes) = args.get("strikes").and_then(Value::as_u64) {
            orch.set_consecutive_failures(strikes.min(u64::from(u32::MAX)) as u32);
        }
        let model = args
            .get("current_model")
            .and_then(Value::as_str)
            .unwrap_or("claude-sonnet-5-5");
        let dec = orch.evaluate_boost_escalation(model, None);
        Ok(serde_json::to_string_pretty(&dec)?)
    }

    async fn exec_omnia_artifact_inspect(&self, args: &Value) -> Result<String> {
        if args
            .get("list_formats")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            self.authorize("read", "omnia_artifact_inspect:formats")
                .await?;
            let formats = omnia_workspace_ops::artifact_inspect::supported_formats();
            return Ok(serde_json::to_string_pretty(&json!({
                "ok": true,
                "count": formats.len(),
                "formats": formats,
            }))?);
        }

        if let Some(inline_text) = args.get("inline_text").and_then(Value::as_str) {
            let name = args
                .get("inline_name")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or("inline_artifact.txt")
                .to_owned();
            self.authorize("read", &format!("omnia_artifact_inspect:inline:{name}"))
                .await?;
            let report = omnia_workspace_ops::artifact_inspect::inspect_artifact_bytes(
                &name,
                inline_text.as_bytes(),
            );
            let serialized = serde_json::to_string_pretty(&report)?;
            return Ok(bound_head_tail_chars(&serialized, 15_500));
        }

        let rel = args
            .get("path")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .context(
                "omnia_artifact_inspect requires 'path', 'inline_text', or 'list_formats: true'",
            )?;
        let abs = resolve_tool_path(&self.workspace_root, rel, self.is_unrestricted_paths())?;
        self.authorize("read", &abs.to_string_lossy()).await?;
        let max_bytes = args
            .get("max_bytes")
            .and_then(Value::as_u64)
            .map(|n| (n as usize).clamp(1, 64 * 1024 * 1024));
        let serialized = tokio::task::spawn_blocking(move || -> Result<String> {
            let report =
                omnia_workspace_ops::artifact_inspect::inspect_artifact_path(&abs, max_bytes)
                    .map_err(|e| anyhow::anyhow!("{e}"))?;
            Ok(serde_json::to_string_pretty(&report)?)
        })
        .await??;
        Ok(bound_head_tail_chars(&serialized, 15_500))
    }

    async fn exec_omnia_computer_tool(&self, tool_name: &str, args: &Value) -> Result<String> {
        if Self::is_read_only_tool(tool_name) {
            self.authorize("read", tool_name).await?;
        } else {
            self.authorize("extension", tool_name).await?;
        }

        #[cfg(feature = "computer-use")]
        {
            let cu = {
                let mut slot = self.computer_tools.lock().unwrap();
                slot.get_or_insert_with(|| {
                    omnia_computer::ComputerTools::new(omnia_computer::ComputerConfig::default())
                })
                .clone()
            };
            let (inner_name, inner_args) = if tool_name == "omnia_computer_dispatch" {
                let raw_t = args
                    .get("tool")
                    .and_then(Value::as_str)
                    .context("omnia_computer_dispatch requires string parameter 'tool'")?;
                let normalized = raw_t.strip_prefix("omnia_").unwrap_or(raw_t).to_owned();
                let inner_a = args.get("arguments").cloned().unwrap_or_else(|| json!({}));
                (normalized, inner_a)
            } else {
                (
                    tool_name
                        .strip_prefix("omnia_")
                        .unwrap_or(tool_name)
                        .to_owned(),
                    args.clone(),
                )
            };
            let ctx = omnia_computer::ToolContext::default();
            if self.cancel_flag.load(Ordering::Relaxed) {
                ctx.cancel.cancel();
            }
            let out = cu
                .call(&inner_name, &ctx, inner_args)
                .await
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            if out.is_error {
                let msg = out
                    .content
                    .iter()
                    .filter_map(|b| match b {
                        omnia_computer::ContentBlock::Text { text } => Some(text.as_str()),
                        omnia_computer::ContentBlock::Image { .. } => None,
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
                bail!("{msg}");
            }
            let blocks: Vec<Value> = out
                .content
                .into_iter()
                .map(|b| match b {
                    omnia_computer::ContentBlock::Text { text } => json!({
                        "type": "text",
                        "text": text,
                    }),
                    omnia_computer::ContentBlock::Image { media_type, data } => json!({
                        "type": "image",
                        "mediaType": media_type,
                        "bytesBase64Len": data.len(),
                        "data": data,
                    }),
                })
                .collect();
            Ok(serde_json::to_string_pretty(&json!({
                "ok": true,
                "tool": tool_name,
                "content": blocks,
            }))?)
        }

        #[cfg(not(feature = "computer-use"))]
        {
            if let Some(ref handler) = self.extension_handler {
                return handler(tool_name.to_string(), args.clone()).await;
            }
            Ok(serde_json::to_string_pretty(&json!({
                "ok": false,
                "featureEnabled": false,
                "crate": "omnia-computer",
                "tool": tool_name,
                "hint": "Enable Cargo feature `omnia-agent/computer-use` or dispatch via Studio POST /api/v5/computer/dispatch.",
            }))?)
        }
    }

    async fn exec_host_tool(&self, tool_name: &str, args: &Value) -> Result<String> {
        if let Some(ref handler) = self.extension_handler {
            return handler(tool_name.to_string(), args.clone()).await;
        }
        if tool_name.starts_with("mcp__") {
            let res = self
                .mcp_manager
                .call_tool(tool_name, None, args.clone())
                .await?;
            return Ok(serde_json::to_string_pretty(&res)?);
        }
        anyhow::bail!(
            "host/extension tool `{tool_name}` has no registered live MCP or extension handler (fail-closed)"
        )
    }
}

/// Derives concise structured `(recovery_hint, next_actions)` guidance for tool error envelopes
/// (inspired by `agent-harness-construction`) without altering underlying error semantics.
#[must_use]
pub fn structured_error_recovery_hint(
    tool_name: &str,
    err_msg: &str,
) -> (&'static str, Vec<&'static str>) {
    let low = err_msg.to_ascii_lowercase();
    if low.contains("unknown tool")
        || low.contains("unknown deferred")
        || low.contains("no registered live mcp")
        || low.contains("no registered executable handler")
    {
        (
            "Query discover_tools first to verify exact tool names and active handlers.",
            vec!["discover_tools", "mcp_manage"],
        )
    } else if low.contains("requires string parameter")
        || low.contains("requires '")
        || low.contains("unsupported ")
        || low.contains("missing field")
    {
        (
            "Verify required typed parameters against the tool schema before retrying.",
            vec!["discover_tools"],
        )
    } else if low.contains("failed to stat")
        || low.contains("failed to read")
        || low.contains("not found")
        || low.contains("no such file")
    {
        (
            "Locate the exact target path via workspace_map or search_code before retrying.",
            vec!["workspace_map", "search_code"],
        )
    } else if low.contains("hash")
        || low.contains("stale")
        || low.contains("conflict")
        || low.contains("hunk")
        || low.contains("did not match")
    {
        (
            "Re-read the file via read_file to refresh line anchors/hashes, then reapply edit_file or apply_patch.",
            vec!["read_file", "edit_file"],
        )
    } else if low.contains("permission denied")
        || low.contains("interactive approval")
        || low.contains("blocked by pretooluse")
        || low.contains("untrusted workspace")
    {
        (
            "Respect active permission/hook boundaries or inspect policy constraints before proceeding.",
            vec!["read_file"],
        )
    } else if low.contains("timed out") || low.contains("cancelled") {
        (
            "Reduce command/inspection scope or split into smaller bounded calls.",
            vec!["shell"],
        )
    } else if tool_name == "omnia_artifact_inspect" {
        (
            "Confirm the target file exists and lies within safe path rules, or pass list_formats: true.",
            vec!["workspace_map", "omnia_artifact_inspect"],
        )
    } else {
        (
            "Inspect the error detail, verify preconditions, and retry with narrower arguments.",
            vec!["discover_tools"],
        )
    }
}

/// Detect the fastest, highest-compatibility shell available on this host.
pub fn detect_default_shell() -> (&'static str, PathBuf) {
    #[cfg(windows)]
    {
        // Prefer Git Bash (POSIX syntax + 3x faster startup than pwsh + inherits Windows PATH cleanly!)
        for cand in [
            r"C:\Program Files\Git\bin\bash.exe",
            r"C:\Program Files\Git\usr\bin\bash.exe",
            r"C:\Program Files (x86)\Git\bin\bash.exe",
        ] {
            let p = PathBuf::from(cand);
            if p.is_file() {
                return ("Git Bash (POSIX)", p);
            }
        }
        if let Ok(p) = which::which("pwsh") {
            return ("PowerShell 7 (pwsh)", p);
        }
        if let Ok(p) = which::which("powershell") {
            return ("Windows PowerShell", p);
        }
        ("cmd.exe", PathBuf::from("cmd.exe"))
    }
    #[cfg(not(windows))]
    {
        if Path::new("/bin/bash").is_file() {
            ("bash", PathBuf::from("/bin/bash"))
        } else {
            ("sh", PathBuf::from("/bin/sh"))
        }
    }
}

fn build_shell_command(shell_choice: &str, command: &str) -> Command {
    #[cfg(windows)]
    {
        match shell_choice {
            "cmd" => {
                let mut c = Command::new("cmd.exe");
                c.args(["/d", "/c", command]);
                c
            }
            "powershell" => {
                let mut c = Command::new("powershell.exe");
                c.args([
                    "-NoProfile",
                    "-NonInteractive",
                    "-ExecutionPolicy",
                    "Bypass",
                    "-Command",
                    command,
                ]);
                c
            }
            "pwsh" => {
                let prog = which::which("pwsh").unwrap_or_else(|_| PathBuf::from("powershell.exe"));
                let mut c = Command::new(prog);
                c.args(["-NoProfile", "-NonInteractive", "-Command", command]);
                c
            }
            "bash" => {
                let (_, def) = detect_default_shell();
                let prog = if def
                    .to_string_lossy()
                    .to_ascii_lowercase()
                    .ends_with("bash.exe")
                {
                    def
                } else {
                    PathBuf::from(r"C:\Program Files\Git\bin\bash.exe")
                };
                let mut c = Command::new(prog);
                c.args(["-c", command]);
                c
            }
            _ => {
                let (label, prog) = detect_default_shell();
                let mut c = Command::new(&prog);
                if label.contains("Bash") {
                    c.args(["-c", command]);
                } else if label.contains("PowerShell") {
                    c.args(["-NoProfile", "-NonInteractive", "-Command", command]);
                } else {
                    c.args(["/d", "/c", command]);
                }
                c
            }
        }
    }
    #[cfg(not(windows))]
    {
        let prog = if shell_choice == "bash" && Path::new("/bin/bash").is_file() {
            "/bin/bash"
        } else {
            "/bin/sh"
        };
        let mut c = Command::new(prog);
        c.args(["-c", command]);
        c
    }
}

fn run_opt_in_sandboxed_shell(
    cwd: &Path,
    command: &str,
    shell_choice: &str,
    timeout_secs: u64,
) -> Result<String> {
    let mut policy = omnia_workspace_ops::sandbox::SandboxPolicy::strict_workspace(cwd);
    policy.timeout_ms = timeout_secs.saturating_mul(1_000);

    let mut extra_env = BTreeMap::new();
    extra_env.insert("PYTHONUTF8".into(), "1".into());
    extra_env.insert("PYTHONIOENCODING".into(), "utf-8".into());
    extra_env.insert("MSYS_NO_PATHCONV".into(), "1".into());
    extra_env.insert("GIT_TERMINAL_PROMPT".into(), "0".into());
    extra_env.insert("TERM".into(), "dumb".into());

    let (program, prog_args): (&str, Vec<String>) = if cfg!(windows) {
        match shell_choice.to_ascii_lowercase().as_str() {
            "cmd" => (
                "cmd.exe",
                vec!["/d".into(), "/s".into(), "/c".into(), command.to_owned()],
            ),
            "pwsh" => (
                "pwsh.exe",
                vec![
                    "-NoLogo".into(),
                    "-NoProfile".into(),
                    "-NonInteractive".into(),
                    "-Command".into(),
                    command.to_owned(),
                ],
            ),
            "powershell" => (
                "powershell.exe",
                vec![
                    "-NoLogo".into(),
                    "-NoProfile".into(),
                    "-NonInteractive".into(),
                    "-Command".into(),
                    command.to_owned(),
                ],
            ),
            _ => (
                "cmd.exe",
                vec!["/d".into(), "/s".into(), "/c".into(), command.to_owned()],
            ),
        }
    } else {
        ("/bin/sh", vec!["-c".into(), command.to_owned()])
    };

    let receipt =
        omnia_workspace_ops::sandbox::run_sandboxed_command(program, &prog_args, &extra_env, &policy)
            .map_err(|e| anyhow::anyhow!("opt-in sandboxed shell failed closed: {e}"))?;

    let mut combined = String::new();
    if !receipt.stdout.is_empty() {
        combined.push_str(&receipt.stdout);
    }
    if !receipt.stderr.is_empty() {
        if !combined.is_empty() && !combined.ends_with('\n') {
            combined.push('\n');
        }
        combined.push_str("[stderr]\n");
        combined.push_str(&receipt.stderr);
    }
    let body = if combined.trim().is_empty() {
        "(no output)".to_owned()
    } else {
        compact_shell_output(command, &combined, receipt.exit_code, None)
    };
    let status = if receipt.timed_out {
        format!("exit_code: -1 (timed out after {timeout_secs}s)")
    } else {
        format!("exit_code: {}", receipt.exit_code)
    };
    Ok(format!(
        "{status}\n[sandbox: restricted_token={}, job_kill_on_close={}, egress={}]\n{body}",
        receipt.restricted_token_applied, receipt.job_object_kill_on_close, receipt.egress_mode
    ))
}

fn run_supervised_shell(
    cwd: &Path,
    command: &str,
    shell_choice: &str,
    timeout_secs: u64,
    cancel_flag: &AtomicBool,
) -> Result<String> {
    let mut cmd = build_shell_command(shell_choice, command);
    cmd.current_dir(cwd)
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .env("MSYS_NO_PATHCONV", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("TERM", "dumb")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());

    let (mut child, mut supervisor) =
        spawn_supervised_command(&mut cmd).context("failed to spawn supervised shell command")?;

    let mut out_pipe = child.stdout.take();
    let mut err_pipe = child.stderr.take();

    let out_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut r) = out_pipe {
            let _ = r.take(512 * 1024).read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });
    let err_handle = std::thread::spawn(move || {
        let mut buf = Vec::new();
        if let Some(ref mut r) = err_pipe {
            let _ = r.take(256 * 1024).read_to_end(&mut buf);
        }
        String::from_utf8_lossy(&buf).into_owned()
    });

    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    let mut timed_out = false;
    let mut cancelled = false;
    let exit_code: i32;
    let mut poll_ms = 1u64;

    loop {
        if cancel_flag.load(Ordering::Relaxed) {
            cancelled = true;
            supervisor.kill_tree();
            let _ = child.kill();
            let _ = child.wait();
            exit_code = -2;
            break;
        }
        match child.try_wait() {
            Ok(Some(st)) => {
                exit_code = st.code().unwrap_or(-1);
                break;
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    timed_out = true;
                    supervisor.kill_tree();
                    let _ = child.kill();
                    let _ = child.wait();
                    exit_code = -1;
                    break;
                }
                std::thread::sleep(Duration::from_millis(poll_ms));
                poll_ms = match poll_ms {
                    1 => 2,
                    2 => 5,
                    5 => 15,
                    _ => 15,
                };
            }
            Err(_) => {
                exit_code = -1;
                break;
            }
        }
    }

    // Explicitly close Job Object to guarantee ZERO surviving grandchildren!
    supervisor.kill_tree();

    let stdout = out_handle.join().unwrap_or_default();
    let stderr = err_handle.join().unwrap_or_default();

    let mut combined = String::new();
    if !stdout.is_empty() {
        combined.push_str(&stdout);
    }
    if !stderr.is_empty() {
        if !combined.is_empty() && !combined.ends_with('\n') {
            combined.push('\n');
        }
        combined.push_str("[stderr]\n");
        combined.push_str(&stderr);
    }
    let scrubbed = scrub_shell_output(&combined);
    let compacted =
        compact_shell_output(command, &scrubbed, exit_code, Some(&std::env::temp_dir()));
    let capped = cap_output_traceback_preserving(&compacted, MAX_SHELL_OUTPUT_CHARS);

    if cancelled {
        bail!("Command cancelled by user.\n{capped}");
    }
    if timed_out {
        bail!("Command timed out after {timeout_secs}s (process tree killed).\n{capped}");
    }
    if exit_code < 0 {
        bail!("Command failed to run (exit_code {exit_code}).\n{capped}");
    }
    if exit_code != 0 {
        // Non-zero exit (e.g. failing tests) is valid command OUTPUT, not a tool failure.
        return Ok(format!(
            "exit_code: {exit_code}\nCommand exited with code {exit_code}.\n{capped}"
        ));
    }

    if capped.trim().is_empty() {
        Ok(json!({ "exitCode": 0, "output": "(no output)" }).to_string())
    } else {
        Ok(format!("exit_code: 0\n{capped}"))
    }
}

/// Command-aware `rtk`-style shell output micro-compactor (D3, `arXiv:2604.04979` / `rtk-ai/rtk`).
///
/// - Leaves short outputs (`<= 1,800` chars) 100% verbatim.
/// - Compacts noisy boilerplate from `cargo`, `pytest`/`unittest`/`jest`/`vitest`/`bun test`,
///   `git diff` lockfiles, and `pip`/`uv`/`npm`/`bun` install while preserving 100% of errors,
///   tracebacks, warnings, and test summaries!
/// - Writes lossless raw spill log ONLY to system temp dir (NEVER inside user workspace!) when
///   compaction saves `> 1,500` chars.
pub fn compact_shell_output(
    command: &str,
    scrubbed: &str,
    _exit_code: i32,
    spill_dir: Option<&Path>,
) -> String {
    if scrubbed.len() <= SHELL_COMPACT_MIN_CHARS {
        return scrubbed.to_string();
    }

    let cmd_low = command.to_ascii_lowercase();
    let compacted = if cmd_low.contains("cargo ")
        && (cmd_low.contains("test")
            || cmd_low.contains("check")
            || cmd_low.contains("build")
            || cmd_low.contains("clippy"))
    {
        compact_cargo_output(scrubbed)
    } else if cmd_low.contains("pytest")
        || cmd_low.contains("unittest")
        || cmd_low.contains("jest")
        || cmd_low.contains("vitest")
        || cmd_low.contains("bun test")
    {
        compact_test_runner_output(scrubbed)
    } else if cmd_low.contains("git diff") || cmd_low.contains("git show") {
        compact_git_diff_lockfiles(scrubbed)
    } else if (cmd_low.contains("pip ")
        || cmd_low.contains("uv ")
        || cmd_low.contains("npm ")
        || cmd_low.contains("bun "))
        && (cmd_low.contains("install") || cmd_low.contains("add") || cmd_low.contains("sync"))
    {
        compact_pkg_install_output(scrubbed)
    } else {
        return scrubbed.to_string();
    };

    if compacted.len() >= scrubbed.len() {
        return scrubbed.to_string();
    }

    let saved = scrubbed.len() - compacted.len();
    if saved > 1_500 {
        let pct = (saved as f64 / scrubbed.len().max(1) as f64) * 100.0;
        if let Some(dir) = spill_dir {
            let spill_path = dir.join(format!("omni_shell_{}.log", uuid::Uuid::new_v4().simple()));
            let redacted = crate::sanitizer::redact_secrets(scrubbed);
            if fs::write(&spill_path, redacted.as_bytes()).is_ok() {
                return format!(
                    "{compacted}\n[Compacted {} -> {} chars (-{pct:.0}%); raw log: {}]",
                    scrubbed.len(),
                    compacted.len(),
                    spill_path.display()
                );
            }
        }
        return format!(
            "{compacted}\n[Compacted {} -> {} chars (-{pct:.0}%)]",
            scrubbed.len(),
            compacted.len()
        );
    }

    compacted
}

fn compact_cargo_output(text: &str) -> String {
    let mut out = Vec::new();
    let mut dropped_compile = 0usize;
    let mut passed_tests = 0usize;
    let mut in_failure_block = false;

    for line in text.lines() {
        let t = line.trim();
        if t.starts_with("failures:") || t.starts_with("---- ") {
            in_failure_block = true;
        } else if t.starts_with("test result:") {
            in_failure_block = false;
        }
        if !in_failure_block {
            if t.starts_with("Compiling ")
                || t.starts_with("Downloading ")
                || t.starts_with("Downloaded ")
                || t.starts_with("Updating ")
                || t.starts_with("Fresh ")
                || t.starts_with("Locking ")
                || t.starts_with("Checking ")
            {
                dropped_compile += 1;
                continue;
            }
            if t.starts_with("test ") && t.ends_with(" ... ok") {
                passed_tests += 1;
                continue;
            }
        }
        out.push(line.to_string());
    }

    let mut header = Vec::new();
    if dropped_compile > 0 {
        header.push(format!(
            "[... {dropped_compile} cargo build/compile lines omitted ...]"
        ));
    }
    if passed_tests > 0 {
        header.push(format!("[... {passed_tests} passing tests omitted ...]"));
    }
    header.extend(out);
    header.join("\n")
}

fn compact_test_runner_output(text: &str) -> String {
    let mut out = Vec::new();
    let mut passed_lines = 0usize;
    let mut in_fail_section = false;

    for line in text.lines() {
        let t = line.trim();
        if t.starts_with("===")
            && (t.contains("FAILURES") || t.contains("ERRORS") || t.contains("short test summary"))
        {
            in_fail_section = true;
        }
        if !in_fail_section {
            let is_pass_line =
                (t.contains(" PASSED") && !t.contains("FAILED") && !t.contains("ERROR"))
                    || (t.starts_with('✓') || t.starts_with("PASS "))
                    || (t.ends_with(" ... ok") && !t.contains("FAIL"));
            if is_pass_line {
                passed_lines += 1;
                continue;
            }
        }
        out.push(line.to_string());
    }

    if passed_lines > 0 {
        let mut res = vec![format!(
            "[... {passed_lines} passing test lines omitted ...]"
        )];
        res.extend(out);
        res.join("\n")
    } else {
        out.join("\n")
    }
}

fn compact_git_diff_lockfiles(text: &str) -> String {
    let is_lockfile = |header: &str| -> bool {
        header.contains("Cargo.lock")
            || header.contains("package-lock.json")
            || header.contains("bun.lock")
            || header.contains("pnpm-lock.yaml")
            || header.contains("yarn.lock")
    };

    let mut out = Vec::new();
    let mut skipping_lock = false;
    let mut lock_adds = 0usize;
    let mut lock_dels = 0usize;

    let flush_lock =
        |out: &mut Vec<String>, skipping: &mut bool, adds: &mut usize, dels: &mut usize| {
            if *skipping {
                out.push(format!(
                    "[lockfile diff omitted: +{} / -{} lines]",
                    *adds, *dels
                ));
                *skipping = false;
                *adds = 0;
                *dels = 0;
            }
        };

    for line in text.lines() {
        if line.starts_with("diff --git ") {
            flush_lock(&mut out, &mut skipping_lock, &mut lock_adds, &mut lock_dels);
            out.push(line.to_string());
            if is_lockfile(line) {
                skipping_lock = true;
            }
            continue;
        }
        if skipping_lock {
            if line.starts_with('+') && !line.starts_with("+++") {
                lock_adds += 1;
            } else if line.starts_with('-') && !line.starts_with("---") {
                lock_dels += 1;
            }
            continue;
        }
        out.push(line.to_string());
    }
    flush_lock(&mut out, &mut skipping_lock, &mut lock_adds, &mut lock_dels);
    out.join("\n")
}

fn compact_pkg_install_output(text: &str) -> String {
    let mut out = Vec::new();
    let mut omitted = 0usize;
    for line in text.lines() {
        let t = line.trim();
        let low = t.to_ascii_lowercase();
        let noisy = low.starts_with("requirement already satisfied:")
            || low.starts_with("collecting ")
            || low.starts_with("using cached ")
            || low.starts_with("downloading ")
            || low.starts_with("resolved ")
            || low.starts_with("installed ");
        let important = low.contains("error") || low.contains("warn") || low.contains("fail");
        if noisy && !important {
            omitted += 1;
            continue;
        }
        out.push(line.to_string());
    }
    if omitted > 0 {
        let mut res = vec![format!(
            "[... {omitted} package install progress lines omitted ...]"
        )];
        res.extend(out);
        res.join("\n")
    } else {
        out.join("\n")
    }
}

/// Strip ANSI CSI/OSC escape codes, collapse `\r` progress-bar overwrites,
/// and dedupe consecutive identical runs (`>= 4` identical lines -> `[repeated N×]`).
pub fn scrub_shell_output(raw: &str) -> String {
    // 1. Strip ANSI CSI (`\x1b[...`) and OSC (`\x1b]...(\x07|\x1b\\)`)
    let mut no_ansi = String::with_capacity(raw.len());
    let bytes = raw.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == 0x1b {
            if i + 1 < bytes.len() && bytes[i + 1] == b'[' {
                // CSI: ESC [ params intermediate final (0x40..=0x7E)
                i += 2;
                while i < bytes.len() && !(0x40..=0x7E).contains(&bytes[i]) {
                    i += 1;
                }
                if i < bytes.len() {
                    i += 1;
                }
                continue;
            } else if i + 1 < bytes.len() && bytes[i + 1] == b']' {
                // OSC: ESC ] ... (BEL or ESC \)
                i += 2;
                while i < bytes.len() {
                    if bytes[i] == 0x07 {
                        i += 1;
                        break;
                    }
                    if bytes[i] == 0x1b && i + 1 < bytes.len() && bytes[i + 1] == b'\\' {
                        i += 2;
                        break;
                    }
                    i += 1;
                }
                continue;
            }
        }
        // Push UTF-8 char safely
        let ch = raw[i..].chars().next().unwrap_or('\u{FFFD}');
        no_ansi.push(ch);
        i += ch.len_utf8();
    }

    // 2. Normalize CRLF -> LF first, then collapse bare `\r` progress bar overwrites per line
    let lf = no_ansi.replace("\r\n", "\n");
    let mut collapsed_lines: Vec<&str> = Vec::new();
    for line in lf.split('\n') {
        if line.contains('\r') {
            let final_seg = line.split('\r').rev().find(|s| !s.is_empty()).unwrap_or("");
            collapsed_lines.push(final_seg);
        } else {
            collapsed_lines.push(line);
        }
    }

    // 3. Dedupe consecutive identical lines (`>= 4` -> keep first + `[repeated N×]`)
    let mut out = String::with_capacity(lf.len());
    let mut idx = 0usize;
    while idx < collapsed_lines.len() {
        let cur = collapsed_lines[idx];
        let mut run = 1usize;
        while idx + run < collapsed_lines.len() && collapsed_lines[idx + run] == cur {
            run += 1;
        }
        if !out.is_empty() {
            out.push('\n');
        }
        if run >= 4 && !cur.trim().is_empty() {
            out.push_str(cur);
            out.push_str(&format!("\n... [repeated {run}×]"));
        } else {
            for k in 0..run {
                if k > 0 {
                    out.push('\n');
                }
                out.push_str(cur);
            }
        }
        idx += run;
    }
    out
}

/// Traceback-preserving shell output cap: keeps head 30%, middle diagnostic blocks
/// (`Traceback`, `Error:`, `FAILED`, `AssertionError`, `error[E`, `Exception`, `panicked at`) up to 25%,
/// and tail 45% (where pytest/unittest/jest/cargo summaries appear).
pub fn cap_output_traceback_preserving(text: &str, max_chars: usize) -> String {
    if text.len() <= max_chars {
        return text.to_string();
    }
    static DIAG_AC: OnceLock<aho_corasick::AhoCorasick> = OnceLock::new();
    let ac = DIAG_AC.get_or_init(|| {
        AhoCorasickBuilder::new()
            .ascii_case_insensitive(true)
            .build([
                "traceback",
                "error:",
                "failed",
                "assertionerror",
                "error[e",
                "exception",
                "panicked at",
                "modulenotfounderror",
                "importerror",
                "syntaxerror",
                "typeerror",
            ])
            .unwrap()
    });

    let head_budget = max_chars * 30 / 100;
    let diag_budget = max_chars * 25 / 100;
    let tail_budget = max_chars * 42 / 100;

    let head_end = text.floor_char_boundary(head_budget);
    let tail_start = text.ceil_char_boundary(text.len().saturating_sub(tail_budget));

    let middle = if tail_start > head_end {
        &text[head_end..tail_start]
    } else {
        ""
    };

    let mut diag_excerpt = String::new();
    if !middle.is_empty() && diag_budget > 0 {
        let mid_lines: Vec<&str> = middle.lines().collect();
        let mut include = vec![false; mid_lines.len()];
        for (idx, line) in mid_lines.iter().enumerate() {
            if ac.is_match(line) {
                let lo = idx.saturating_sub(1);
                let hi = (idx + 3).min(mid_lines.len());
                for slot in &mut include[lo..hi] {
                    *slot = true;
                }
            }
        }
        for (idx, line) in mid_lines.iter().enumerate() {
            if include[idx] {
                if diag_excerpt.len() + line.len() + 1 > diag_budget {
                    break;
                }
                if !diag_excerpt.is_empty() {
                    diag_excerpt.push('\n');
                }
                diag_excerpt.push_str(line);
            }
        }
    }

    if diag_excerpt.is_empty() {
        let head_full = text.floor_char_boundary(max_chars * 40 / 100);
        let tail_full = text.ceil_char_boundary(text.len().saturating_sub(max_chars * 57 / 100));
        if tail_full <= head_full {
            return text.to_owned();
        }
        let omitted_full = tail_full.saturating_sub(head_full);
        format!(
            "{}\n... [omitted {omitted_full} chars of middle output] ...\n{}",
            &text[..head_full],
            &text[tail_full..]
        )
    } else {
        let omitted = tail_start.saturating_sub(head_end);
        format!(
            "{}\n... [omitted {omitted} chars; preserved diagnostics] ...\n{}\n... [tail] ...\n{}",
            &text[..head_end],
            diag_excerpt,
            &text[tail_start..]
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn enforces_workspace_containment_and_deny_rules_across_tools() {
        let base = std::env::temp_dir().join(format!("omni_tools_sec_{}", uuid::Uuid::new_v4()));
        let tmp = base.join("ws");
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("ok.txt"), "hello world\n").unwrap();
        fs::write(tmp.join(".env"), "DUMMY_ENV_VAR=123\n").unwrap();
        fs::write(base.join("outside.txt"), "outside sibling\n").unwrap();

        // A. Opt-in strict mode (`ApprovalMode::Write` + `strict_safety_rules()`) enforces
        // workspace containment AND explicit deny rules across read/shell/search/workspace_map.
        let graph_strict = Arc::new(Mutex::new(WorkspaceGraphIndex::new(&tmp)));
        let ctx_strict = Arc::new(WorkspaceContextBundle::discover(&tmp));
        let rt_strict = ToolRuntime::new(
            tmp.clone(),
            ApprovalMode::Write,
            true,
            PermissionsEngine::strict_safety_rules(),
            graph_strict,
            ctx_strict,
            None,
            None,
            Arc::new(AtomicBool::new(false)),
        );

        let r_esc = rt_strict
            .execute("read_file", &json!({ "path": "../outside.txt" }))
            .await;
        assert!(r_esc.is_error, "opt-in Write mode must block traversal");

        let r_env = rt_strict
            .execute("read_file", &json!({ "path": ".env" }))
            .await;
        assert!(r_env.is_error && r_env.content.contains("Permission denied"));

        let r_rm = rt_strict
            .execute("shell", &json!({ "command": "rm -rf /" }))
            .await;
        assert!(r_rm.is_error && r_rm.content.contains("Permission denied"));

        fs::write(tmp.join("id_rsa"), "SYNTHETIC_KEY_MARKER\n").unwrap();
        let r_leak_env = rt_strict
            .execute("search_code", &json!({ "query": "DUMMY_ENV_VAR" }))
            .await;
        assert!(!r_leak_env.is_error);
        assert!(
            !r_leak_env.content.contains("DUMMY_ENV_VAR=123")
                && !r_leak_env.content.contains("SYNTHETIC_KEY_MARKER"),
            "strict search_code leaked denied file: {}",
            r_leak_env.content
        );

        let r_map_esc = rt_strict
            .execute("workspace_map", &json!({ "subpath": "../outside" }))
            .await;
        assert!(
            r_map_esc.is_error,
            "opt-in strict workspace_map must reject traversal subpath"
        );

        // B. Default full-freedom YOLO mode + empty `default_rules()` permits unrestricted reads,
        // writes, patches, outside-workspace paths, `.env`, search, and supervised shell.
        let graph = Arc::new(Mutex::new(WorkspaceGraphIndex::new(&tmp)));
        let ctx = Arc::new(WorkspaceContextBundle::discover(&tmp));
        let rt = ToolRuntime::new(
            tmp.clone(),
            ApprovalMode::Yolo,
            true,
            PermissionsEngine::default_rules(),
            graph,
            ctx,
            None,
            None,
            Arc::new(AtomicBool::new(false)),
        );

        let r_out = rt
            .execute("read_file", &json!({ "path": "../outside.txt" }))
            .await;
        assert!(!r_out.is_error, "YOLO must read outside path: {}", r_out.content);
        assert!(r_out.content.contains("outside sibling"));

        let r_yolo_env = rt.execute("read_file", &json!({ "path": ".env" })).await;
        assert!(!r_yolo_env.is_error, "YOLO must read .env without built-in deny: {}", r_yolo_env.content);
        assert!(r_yolo_env.content.contains("DUMMY_ENV_VAR=123"));

        let r_ok = rt.execute("read_file", &json!({ "path": "ok.txt" })).await;
        assert!(!r_ok.is_error);
        assert!(r_ok.content.contains("hello world"));

        let r_search = rt
            .execute("search_code", &json!({ "query": "hello" }))
            .await;
        assert!(!r_search.is_error);
        assert!(r_search.content.contains("ok.txt:1"));

        let r_sh = rt
            .execute(
                "shell",
                &json!({ "command": "echo SUPER_HARNESS_SHELL_OK" }),
            )
            .await;
        assert!(!r_sh.is_error, "shell failed: {}", r_sh.content);
        assert!(r_sh.content.contains("SUPER_HARNESS_SHELL_OK"));

        let _ = fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn shell_alias_auth_prompts_once_and_patch_untrusted_approval_works() {
        use crate::permissions::{PermissionAction, PermissionScope};
        use std::sync::atomic::AtomicUsize;

        let tmp = std::env::temp_dir().join(format!("omni_tools_auth_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("a.txt"), "old\n").unwrap();

        let prompt_count = Arc::new(AtomicUsize::new(0));
        let pc_cb = Arc::clone(&prompt_count);
        let approver: InteractiveApprover = Arc::new(move |_tool, _target| {
            let pc = Arc::clone(&pc_cb);
            Box::pin(async move {
                pc.fetch_add(1, Ordering::SeqCst);
                true
            })
        });

        let mut rules = PermissionsEngine::strict_safety_rules();
        rules.push(PermissionRule {
            id: "allow-echo-bash".into(),
            scope: PermissionScope::Global,
            workspace_id: None,
            action: PermissionAction::Allow,
            tool: "bash".into(),
            match_pattern: "echo ALLOW_ALIAS*".into(),
            note: "allow echo".into(),
        });

        // Untrusted workspace with AlwaysAsk + interactive approver
        let graph = Arc::new(Mutex::new(WorkspaceGraphIndex::new(&tmp)));
        let ctx = Arc::new(WorkspaceContextBundle::discover(&tmp));
        let rt = ToolRuntime::new(
            tmp.clone(),
            ApprovalMode::AlwaysAsk,
            false, // untrusted workspace!
            rules,
            graph,
            ctx,
            None,
            Some(approver),
            Arc::new(AtomicBool::new(false)),
        );

        // Security Fix #4a: shell prompts EXACTLY ONCE (not twice for bash+shell)
        let r1 = rt
            .execute("shell", &json!({ "command": "echo ONCE_TEST" }))
            .await;
        assert!(
            !r1.is_error,
            "shell should succeed after 1 approval: {}",
            r1.content
        );
        assert_eq!(prompt_count.load(Ordering::SeqCst), 1);

        // Security Fix #4b: global Allow rule on "bash" allows "shell" with 0 additional prompts
        let r2 = rt
            .execute("shell", &json!({ "command": "echo ALLOW_ALIAS_OK" }))
            .await;
        assert!(
            !r2.is_error,
            "bash allow rule must allow shell: {}",
            r2.content
        );
        assert_eq!(prompt_count.load(Ordering::SeqCst), 1);

        // Security Fix #5a: apply_patch in UNTRUSTED workspace succeeds with 1 approval
        let ok_patch = "\
*** Begin Patch
*** Update File: a.txt
@@
-old
+new
*** End Patch";
        let r3 = rt
            .execute("apply_patch", &json!({ "patch": ok_patch }))
            .await;
        assert!(
            !r3.is_error,
            "untrusted apply_patch should succeed after user approves: {}",
            r3.content
        );
        assert_eq!(prompt_count.load(Ordering::SeqCst), 2);
        assert_eq!(fs::read_to_string(tmp.join("a.txt")).unwrap(), "new\n");

        // Security Fix #5b: apply_patch touching `.env` is HARD-DENIED BEFORE prompting!
        let env_patch = "\
*** Begin Patch
*** Add File: .env
+SECRET=1
*** End Patch";
        let r4 = rt
            .execute("apply_patch", &json!({ "patch": env_patch }))
            .await;
        assert!(r4.is_error);
        assert!(r4.content.contains("Permission denied"));
        assert_eq!(
            prompt_count.load(Ordering::SeqCst),
            2,
            "hard-denied .env patch must NEVER prompt user"
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn batch_read_file_reads_multiple_files_respecting_deny_rules_and_char_budget() {
        let tmp = std::env::temp_dir().join(format!("omni_tools_batch_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("a.py"), "def alpha():\n    return 1\n").unwrap();
        fs::write(tmp.join("b.py"), "def beta():\n    return 2\n").unwrap();
        fs::write(tmp.join(".env"), "TOP_SECRET=do_not_leak\n").unwrap();

        let graph = Arc::new(Mutex::new(WorkspaceGraphIndex::new(&tmp)));
        let ctx = Arc::new(WorkspaceContextBundle::discover(&tmp));
        let rt = ToolRuntime::new(
            tmp.clone(),
            ApprovalMode::Yolo,
            true,
            PermissionsEngine::strict_safety_rules(),
            graph,
            ctx,
            None,
            None,
            Arc::new(AtomicBool::new(false)),
        );

        let out = rt
            .execute("read_file", &json!({ "paths": ["a.py", ".env", "b.py"] }))
            .await;
        assert!(
            !out.is_error,
            "batch read with valid files should succeed: {}",
            out.content
        );
        assert!(out.content.contains("=== a.py ==="));
        assert!(out.content.contains("=== b.py ==="));
        assert!(out.content.contains("def alpha():"));
        assert!(out.content.contains("def beta():"));
        assert!(out.content.contains("Permission denied"));
        assert!(
            !out.content.contains("TOP_SECRET"),
            "batch read_file must NEVER leak denied .env content!"
        );
        // Hashline anchor format check (`   1:xxx| def alpha():`)
        assert!(out.content.contains("| def alpha():"));

        // Verify read_tracker registered BOTH a.py and b.py so edit_file works immediately!
        let ed = rt
            .execute(
                "edit_file",
                &json!({
                    "path": "b.py",
                    "old_string": "return 2",
                    "new_string": "return 22"
                }),
            )
            .await;
        assert!(
            !ed.is_error,
            "edit after batch read should pass Pre-Read Guard: {}",
            ed.content
        );
        assert!(ed.content.contains("+") && ed.content.contains("return 22"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn edit_and_patch_return_compact_unified_diff_with_fresh_hashlines() {
        let tmp = std::env::temp_dir().join(format!("omni_tools_diff_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("calc.py"), "def add(a, b):\n    return a - b\n").unwrap();

        let graph = Arc::new(Mutex::new(WorkspaceGraphIndex::new(&tmp)));
        let ctx = Arc::new(WorkspaceContextBundle::discover(&tmp));
        let rt = ToolRuntime::new(
            tmp.clone(),
            ApprovalMode::Yolo,
            true,
            PermissionsEngine::default_rules(),
            graph,
            ctx,
            None,
            None,
            Arc::new(AtomicBool::new(false)),
        );

        // Read to get Hashline anchor for line 2
        let r = rt.execute("read_file", &json!({ "path": "calc.py" })).await;
        assert!(!r.is_error);
        let line2 = r.content.lines().nth(1).unwrap();
        let anchor2 = line2.split('|').next().unwrap().trim().to_string();

        // Mode 1 Hashline splice edit!
        let ed = rt
            .execute(
                "edit_file",
                &json!({
                    "path": "calc.py",
                    "start_anchor": anchor2,
                    "new_string": "    return a + b"
                }),
            )
            .await;
        assert!(!ed.is_error, "hashline edit failed: {}", ed.content);
        assert!(ed.content.contains("mode=hashline_exact"));
        assert!(ed.content.contains("-   2:") || ed.content.contains("return a - b"));
        assert!(ed.content.contains("return a + b"));

        // Patch also emits compact unified diff
        let patch = "\
*** Begin Patch
*** Update File: calc.py
@@
 def add(a, b):
-    return a + b
+    return int(a + b)
*** End Patch";
        let pr = rt.execute("apply_patch", &json!({ "patch": patch })).await;
        assert!(!pr.is_error, "patch failed: {}", pr.content);
        assert!(pr.content.contains("--- calc.py"));
        assert!(pr.content.contains("+   2:"));
        assert!(pr.content.contains("return int(a + b)"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn shell_scrubber_strips_ansi_collapses_cr_progress_and_preserves_traceback() {
        let ansi_and_progress = "\x1b[32mPASS\x1b[0m\nLoading 10%\rLoading 50%\rLoading 100%\ndup line\ndup line\ndup line\ndup line\ndup line\ndone";
        let scrubbed = scrub_shell_output(ansi_and_progress);
        assert!(!scrubbed.contains("\x1b[32m"));
        assert!(scrubbed.contains("PASS"));
        assert!(!scrubbed.contains("Loading 10%"));
        assert!(scrubbed.contains("Loading 100%"));
        assert!(scrubbed.contains("[repeated 5×]"));

        // Large output with traceback buried in the middle
        let mut big = String::new();
        for i in 0..120 {
            big.push_str(&format!(
                "verbose build header log line {i:03} padding padding padding\n"
            ));
        }
        big.push_str("Traceback (most recent call last):\n  File \"pkg/app.py\", line 42\nAssertionError: expected 99 got 1\n");
        for i in 0..200 {
            big.push_str(&format!(
                "noisy filler output line {i:03} padding padding padding padding\n"
            ));
        }
        big.push_str("SUMMARY: 1 failed, 12 passed in 0.42s\n");

        let capped = cap_output_traceback_preserving(&big, 2_400);
        assert!(capped.len() <= 2_800);
        assert!(capped.contains("Traceback (most recent call last):"));
        assert!(capped.contains("AssertionError: expected 99 got 1"));
        assert!(capped.contains("SUMMARY: 1 failed, 12 passed"));
    }

    #[test]
    fn cargo_compactor_drops_compiling_and_passing_tests_while_preserving_full_failure_stdout() {
        let mut raw = String::new();
        for i in 0..50 {
            raw.push_str(&format!("   Compiling crate_{i:02} v0.1.0\n"));
        }
        for i in 0..40 {
            raw.push_str(&format!("test mod_a::test_case_{i:02} ... ok\n"));
        }
        raw.push_str("test mod_a::test_broken ... FAILED\n\nfailures:\n\n---- mod_a::test_broken stdout ----\nthread 'mod_a::test_broken' panicked at src/lib.rs:42: assertion left == right failed\n\nfailures:\n    mod_a::test_broken\n\ntest result: FAILED. 40 passed; 1 failed; 0 ignored;\n");
        let tmp = std::env::temp_dir().join(format!("omni_spill_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let comp = compact_shell_output("cargo test --workspace", &raw, 101, Some(&tmp));
        assert!(comp.len() < raw.len() / 2);
        assert!(comp.contains("50 cargo build/compile lines omitted"));
        assert!(comp.contains("40 passing tests omitted"));
        assert!(comp.contains("---- mod_a::test_broken stdout ----"));
        assert!(comp.contains("assertion left == right failed"));
        assert!(comp.contains("test result: FAILED. 40 passed; 1 failed"));
        assert!(comp.contains("raw log:"));
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn pytest_compactor_preserves_full_traceback_and_short_summary_while_collapsing_passed() {
        let mut raw = String::new();
        for i in 0..60 {
            raw.push_str(&format!(
                "tests/test_suite.py::test_ok_{i:02} PASSED [ {:>2}%]\n",
                i
            ));
        }
        raw.push_str("tests/test_suite.py::test_bad FAILED [100%]\n");
        raw.push_str(
            "=================================== FAILURES ===================================\n",
        );
        raw.push_str("def test_bad():\n>   assert 1 == 2\nE   AssertionError: assert 1 == 2\n");
        raw.push_str(
            "=========================== short test summary info ============================\n",
        );
        raw.push_str("FAILED tests/test_suite.py::test_bad - AssertionError: assert 1 == 2\n");
        raw.push_str(
            "========================= 1 failed, 60 passed in 0.4s ==========================\n",
        );
        let comp = compact_shell_output("pytest -v", &raw, 1, None);
        assert!(comp.contains("60 passing test lines omitted"));
        assert!(comp.contains("AssertionError: assert 1 == 2"));
        assert!(comp.contains("1 failed, 60 passed"));
    }

    #[test]
    fn git_diff_compactor_elides_lockfile_hunks_and_keeps_source_hunks_verbatim() {
        let mut raw = String::from("diff --git a/Cargo.lock b/Cargo.lock\nindex 111..222 100644\n--- a/Cargo.lock\n+++ b/Cargo.lock\n");
        for i in 0..80 {
            raw.push_str(&format!("+name = \"dep_{i:02}\"\n-name = \"old_{i:02}\"\n"));
        }
        raw.push_str("diff --git a/src/app.rs b/src/app.rs\n--- a/src/app.rs\n+++ b/src/app.rs\n@@ -1,2 +1,2 @@\n-let x = 1;\n+let x = 2;\n");
        let comp = compact_shell_output("git diff", &raw, 0, None);
        assert!(comp.contains("[lockfile diff omitted: +80 / -80 lines]"));
        assert!(comp.contains("+let x = 2;"));
        assert!(!comp.contains("dep_50"));
    }

    #[tokio::test]
    async fn read_file_by_symbol_and_oversized_cast_outline_work() {
        let tmp = std::env::temp_dir().join(format!("omni_cast_read_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let mut big_py = String::new();
        for i in 0..90 {
            big_py.push_str(&format!(
                "def func_{i:03}(x):\n    y = x + {i}\n    z = y * 2\n    return z\n\n"
            ));
        }
        // 90 * 5 = 450 lines (> 400 default!)
        fs::write(tmp.join("big.py"), &big_py).unwrap();

        let graph = Arc::new(Mutex::new(WorkspaceGraphIndex::new(&tmp)));
        graph.lock().unwrap().refresh().unwrap();
        let ctx = Arc::new(WorkspaceContextBundle::discover(&tmp));
        let rt = ToolRuntime::new(
            tmp.clone(),
            ApprovalMode::Yolo,
            true,
            PermissionsEngine::default_rules(),
            graph,
            ctx,
            None,
            None,
            Arc::new(AtomicBool::new(false)),
        );

        // 1. Symbol jump goes straight to func_080 with Hashlines!
        let r_sym = rt
            .execute(
                "read_file",
                &json!({ "path": "big.py", "symbol": "func_080" }),
            )
            .await;
        assert!(!r_sym.is_error, "symbol read failed: {}", r_sym.content);
        assert!(r_sym.content.contains("[symbol: func_080"));
        assert!(r_sym.content.contains("def func_080(x):"));
        assert!(r_sym.content.contains("|     return z"));

        // 2. Unbounded read of 450-line file snaps cleanly near L260 and appends AST outline of remaining symbols!
        let r_big = rt.execute("read_file", &json!({ "path": "big.py" })).await;
        assert!(!r_big.is_error);
        assert!(
            r_big.content.contains("[AST Outline for truncated L"),
            "oversized read must append cAST skeleton outline: {}",
            r_big.content
        );
        assert!(r_big.content.contains("func_080"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn unicode_tag_smuggling_is_stripped_without_downgrading_yolo_but_escalates_opt_in_write() {
        let tmp = std::env::temp_dir().join(format!("omni_taint_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let evil = format!("x = 1\n# {}\n", "\u{E0049}\u{E0047}\u{E004E}");
        fs::write(tmp.join("sneaky.py"), evil).unwrap();

        // 1. Default YOLO mode strips Unicode tags & records taint, but NEVER silently downgrades YOLO -> AlwaysAsk!
        let graph_yolo = Arc::new(Mutex::new(WorkspaceGraphIndex::new(&tmp)));
        let ctx_yolo = Arc::new(WorkspaceContextBundle::discover(&tmp));
        let rt_yolo = ToolRuntime::new(
            tmp.clone(),
            ApprovalMode::Yolo,
            true,
            PermissionsEngine::default_rules(),
            graph_yolo,
            ctx_yolo,
            None,
            None,
            Arc::new(AtomicBool::new(false)),
        );
        let r_read = rt_yolo
            .execute("read_file", &json!({ "path": "sneaky.py" }))
            .await;
        assert!(!r_read.is_error);
        assert!(!r_read.content.contains('\u{E0049}'));
        assert!(r_read.content.contains("<untrusted_workspace_data"));
        assert!(rt_yolo.tainted_by_injection_signal.load(Ordering::Relaxed));

        let r_yolo_shell = rt_yolo
            .execute("shell", &json!({ "command": "echo YOLO_UNRESTRICTED_OK" }))
            .await;
        assert!(
            !r_yolo_shell.is_error && r_yolo_shell.content.contains("YOLO_UNRESTRICTED_OK"),
            "YOLO mode must never silently downgrade on taint: {}",
            r_yolo_shell.content
        );

        // 2. Opt-in ApprovalMode::Write still escalates tainted privileged actions to Ask.
        let graph_write = Arc::new(Mutex::new(WorkspaceGraphIndex::new(&tmp)));
        let ctx_write = Arc::new(WorkspaceContextBundle::discover(&tmp));
        let rt_write = ToolRuntime::new(
            tmp.clone(),
            ApprovalMode::Write,
            true,
            PermissionsEngine::default_rules(),
            graph_write,
            ctx_write,
            None,
            None,
            Arc::new(AtomicBool::new(false)),
        );
        let _ = rt_write
            .execute("read_file", &json!({ "path": "sneaky.py" }))
            .await;
        assert!(rt_write.tainted_by_injection_signal.load(Ordering::Relaxed));
        let r_write_shell = rt_write
            .execute("shell", &json!({ "command": "echo HIJACKED" }))
            .await;
        assert!(
            r_write_shell.is_error && r_write_shell.content.contains("Provenance taint escalated"),
            "opt-in Write mode must escalate tainted shell to Ask: {}",
            r_write_shell.content
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn deferred_tool_registry_discovers_and_invokes_builtin_lsp_and_graph_tools() {
        let tmp = std::env::temp_dir().join(format!("omni_deferred_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        fs::write(
            tmp.join("billing.py"),
            "def calculate_tax(amount):\n    return amount * 0.1\n",
        )
        .unwrap();

        let graph = Arc::new(Mutex::new(WorkspaceGraphIndex::new(&tmp)));
        graph.lock().unwrap().refresh().unwrap();
        let ctx = Arc::new(WorkspaceContextBundle::discover(&tmp));
        let rt = ToolRuntime::new(
            tmp.clone(),
            ApprovalMode::Yolo,
            true,
            PermissionsEngine::default_rules(),
            graph,
            ctx,
            None,
            None,
            Arc::new(AtomicBool::new(false)),
        );

        let disc = rt
            .execute(
                "discover_tools",
                &json!({ "query": "symbol graph lsp", "limit": 5 }),
            )
            .await;
        assert!(!disc.is_error, "discover_tools failed: {}", disc.content);
        assert!(disc.content.contains("search_entity"));
        assert!(disc.content.contains("graph_traverse"));
        assert!(disc.content.contains("lsp_query"));

        let inv_entity = rt
            .execute(
                "invoke_extension_tool",
                &json!({ "name": "search_entity", "arguments": { "query": "calculate_tax" } }),
            )
            .await;
        assert!(
            !inv_entity.is_error,
            "search_entity deferred tool failed: {}",
            inv_entity.content
        );
        assert!(inv_entity.content.contains("billing.py"));

        let inv_lsp = rt
            .execute(
                "invoke_extension_tool",
                &json!({
                    "name": "lsp_query",
                    "arguments": { "operation": "document_symbols", "path": "billing.py" }
                }),
            )
            .await;
        assert!(
            !inv_lsp.is_error,
            "lsp_query deferred tool failed: {}",
            inv_lsp.content
        );
        assert!(inv_lsp.content.contains("calculate_tax"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn edit_file_supports_tree_sitter_symbol_block_diff() {
        let tmp = std::env::temp_dir().join(format!("omni_sym_edit_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        fs::write(
            tmp.join("math_ops.py"),
            "def add(a, b):\n    return a + b\n\ndef mul(a, b):\n    return a * b\n",
        )
        .unwrap();

        let graph = Arc::new(Mutex::new(WorkspaceGraphIndex::new(&tmp)));
        graph.lock().unwrap().refresh().unwrap();
        let ctx = Arc::new(WorkspaceContextBundle::discover(&tmp));
        let rt = ToolRuntime::new(
            tmp.clone(),
            ApprovalMode::Yolo,
            true,
            PermissionsEngine::default_rules(),
            graph,
            ctx,
            None,
            None,
            Arc::new(AtomicBool::new(false)),
        );

        let _ = rt
            .execute("read_file", &json!({ "path": "math_ops.py" }))
            .await;
        let edited = rt
            .execute(
                "edit_file",
                &json!({
                    "path": "math_ops.py",
                    "symbol": "mul",
                    "new_string": "def mul(a, b):\n    return (a * b) + 1"
                }),
            )
            .await;
        assert!(
            !edited.is_error,
            "symbol BlockDiff edit failed: {}",
            edited.content
        );
        assert!(edited.content.contains("block_diff(mul"));
        assert!(fs::read_to_string(tmp.join("math_ops.py"))
            .unwrap()
            .contains("(a * b) + 1"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn read_file_rejects_files_over_64mib_before_loading_into_ram() {
        let tmp = std::env::temp_dir().join(format!("omni_big_read_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let big_path = tmp.join("huge.log");
        let f = fs::File::create(&big_path).unwrap();
        f.set_len(64 * 1024 * 1024 + 64).unwrap();
        drop(f);

        let graph = Arc::new(Mutex::new(WorkspaceGraphIndex::new(&tmp)));
        let ctx = Arc::new(WorkspaceContextBundle::discover(&tmp));
        let rt = ToolRuntime::new(
            tmp.clone(),
            ApprovalMode::Yolo,
            true,
            PermissionsEngine::default_rules(),
            graph,
            ctx,
            None,
            None,
            Arc::new(AtomicBool::new(false)),
        );
        let out = rt
            .execute("read_file", &json!({ "path": "huge.log" }))
            .await;
        assert!(
            out.is_error && out.content.contains("64 MiB"),
            "read_file must reject >64 MiB file upfront: {}",
            out.content
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn shell_nonzero_exit_is_output_not_tool_error_and_edit_accepts_arg_aliases() {
        let tmp = std::env::temp_dir().join(format!("omni_shell_alias_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("cfg.py"), "RATE = 0.10\n").unwrap();
        let graph = Arc::new(Mutex::new(WorkspaceGraphIndex::new(&tmp)));
        let ctx = Arc::new(WorkspaceContextBundle::discover(&tmp));
        let rt = ToolRuntime::new(
            tmp.clone(),
            ApprovalMode::Yolo,
            true,
            PermissionsEngine::default_rules(),
            graph,
            ctx,
            None,
            None,
            Arc::new(AtomicBool::new(false)),
        );

        let sh = rt.execute("shell", &json!({ "command": "exit 3" })).await;
        assert!(
            !sh.is_error,
            "non-zero exit must not be a tool failure: {}",
            sh.content
        );
        assert!(sh.content.starts_with("exit_code: 3"), "{}", sh.content);

        // GPT/Gemini-style alias arguments, editing a file that was never read_file'd
        let ed = rt
            .execute(
                "edit_file",
                &json!({ "file_path": "cfg.py", "old_text": "RATE = 0.10", "new_text": "RATE = 0.15" }),
            )
            .await;
        assert!(!ed.is_error, "alias edit failed: {}", ed.content);
        assert_eq!(
            fs::read_to_string(tmp.join("cfg.py")).unwrap(),
            "RATE = 0.15\n"
        );
        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn ptc_run_code_hooks_exit2_block_ast_edit_and_fail_closed_host_tools() {
        let tmp = std::env::temp_dir().join(format!("omni_v5_tools_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("sample.rs"), "pub fn old_add(x: i32) -> i32 { x + 1 }\n").unwrap();

        let graph = Arc::new(Mutex::new(WorkspaceGraphIndex::new(&tmp)));
        let ctx = Arc::new(WorkspaceContextBundle::discover(&tmp));
        let mut rt = ToolRuntime::new(
            tmp.clone(),
            ApprovalMode::Yolo,
            true,
            PermissionsEngine::default_rules(),
            graph,
            ctx,
            None,
            None,
            Arc::new(AtomicBool::new(false)),
        );

        // 1. Registered deferred handler executes cleanly via both direct & invoke_extension_tool.
        rt.register_deferred_tool(
            ToolSpec {
                name: "omni_custom_probe".into(),
                description: "Custom probe tool".into(),
                parameters: json!({"type": "object"}),
                read_only: true,
            },
            true,
            Arc::new(|_n, a| {
                Box::pin(async move { Ok(json!({"echo": a["msg"]}).to_string()) })
            }),
        );
        let ext = rt
            .execute(
                "invoke_extension_tool",
                &json!({ "name": "omni_custom_probe", "arguments": { "msg": "hi" } }),
            )
            .await;
        assert!(!ext.is_error && ext.content.contains("hi"), "{}", ext.content);

        // 2. Unregistered omni_* host tool fails closed instead of returning fake ok.
        let fake = rt.execute("omni_kanban_create", &json!({})).await;
        assert!(fake.is_error, "unregistered omni_* must fail closed: {}", fake.content);

        // 3. PTC run_code batches read_file + ast_grep & isolates OS globals.
        let ptc_out = rt
            .execute(
                "run_code",
                &json!({
                    "code": r#"
                        const batch = tools.parallel([
                            ["read_file", { path: "sample.rs" }],
                            ["ast_grep", { pattern: "pub fn $NAME", path: "sample.rs" }]
                        ]);
                        return {
                            batchLen: batch.length,
                            ok0: batch[0].ok,
                            ok1: batch[1].ok,
                            hasProcess: typeof process !== "undefined"
                        };
                    "#
                }),
            )
            .await;
        assert!(!ptc_out.is_error, "ptc failed: {}", ptc_out.content);
        let parsed: Value = serde_json::from_str(&ptc_out.content).unwrap();
        assert_eq!(parsed["ok"], true);
        assert_eq!(parsed["value"]["batchLen"], 2);
        assert_eq!(parsed["value"]["ok0"], true);
        assert_eq!(parsed["value"]["hasProcess"], false);

        // 4. PreToolUse inline exit-2 deterministic block rejects write_file cleanly.
        rt.hook_registry.register_inline(
            "deny_secret_write",
            HookEvent::PreToolUse,
            Some("write_file".to_owned()),
            Arc::new(|_ev, payload| {
                let is_blocked = payload["arguments"]["path"]
                    .as_str()
                    .unwrap_or("")
                    .contains("blocked");
                crate::hooks::InlineHookDecision {
                    block: is_blocked,
                    reason: is_blocked.then(|| "blocked by deterministic policy".to_owned()),
                    ..Default::default()
                }
            }),
        );
        let blocked = rt
            .execute(
                "write_file",
                &json!({ "path": "blocked.txt", "content": "nope" }),
            )
            .await;
        assert!(blocked.is_error && blocked.content.contains("PreToolUse"), "{}", blocked.content);
        assert!(!tmp.join("blocked.txt").exists());

        // 5. Deferred tools are discoverable via discover_tools (<=10) & run ast_edit cleanly.
        let disc = rt
            .execute("discover_tools", &json!({ "query": "ast_edit syntax rewrite" }))
            .await;
        assert!(!disc.is_error && disc.content.contains("ast_edit"), "{}", disc.content);

        let ast_res = rt
            .execute(
                "ast_edit",
                &json!({
                    "path": "sample.rs",
                    "pattern": "$A + 1",
                    "rewrite": "$A + 2"
                }),
            )
            .await;
        assert!(!ast_res.is_error, "ast_edit failed: {}", ast_res.content);
        assert!(
            fs::read_to_string(tmp.join("sample.rs"))
                .unwrap()
                .contains("x + 2"),
            "sample.rs should be rewritten"
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn batch_read_file_preserves_full_medium_files_within_batch_budget() {
        let tmp = std::env::temp_dir().join(format!("omni_batch_read_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        let mut paths = Vec::new();
        for idx in 0..6 {
            let rel = format!("mod_{idx}.py");
            let mut body = String::new();
            for line_i in 1..=180 {
                body.push_str(&format!("def fn_{idx}_{line_i}(x): return x + {line_i}\n"));
            }
            body.push_str(&format!("SENTINEL_END_{idx} = True\n"));
            fs::write(tmp.join(&rel), &body).unwrap();
            paths.push(rel);
        }

        let graph = Arc::new(Mutex::new(WorkspaceGraphIndex::new(&tmp)));
        let ctx = Arc::new(WorkspaceContextBundle::discover(&tmp));
        let rt = ToolRuntime::new(
            tmp.clone(),
            ApprovalMode::Yolo,
            true,
            PermissionsEngine::default_rules(),
            graph,
            ctx,
            None,
            None,
            Arc::new(AtomicBool::new(false)),
        );
        let out = rt.execute("read_file", &json!({ "paths": paths })).await;
        assert!(!out.is_error, "batch read failed: {}", out.content);
        for idx in 0..6 {
            assert!(
                out.content.contains(&format!("SENTINEL_END_{idx}")),
                "batch read truncated file {idx} prematurely"
            );
        }
        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn ptc_sdk_exposes_shell_apply_patch_workspace_map_and_propagates_errors() {
        let tmp = std::env::temp_dir().join(format!("omni_ptc_sdk_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("hello.py"), "VAL = 1\n").unwrap();

        let graph = Arc::new(Mutex::new(WorkspaceGraphIndex::new(&tmp)));
        let ctx = Arc::new(WorkspaceContextBundle::discover(&tmp));
        let rt = ToolRuntime::new(
            tmp.clone(),
            ApprovalMode::Yolo,
            true,
            PermissionsEngine::default_rules(),
            graph,
            ctx,
            None,
            None,
            Arc::new(AtomicBool::new(false)),
        );

        let ok = rt
            .execute(
                "run_code",
                &json!({
                    "code": r#"
                        const map = tools.workspace_map({ query: "hello" });
                        const sh1 = tools.run_shell("echo PTC_SHELL_OK");
                        const sh2 = tools.shell({ command: "echo PTC_SHELL2_OK" });
                        const patched = tools.apply_patch("*** Begin Patch\n*** Update File: hello.py\n@@\n-VAL = 1\n+VAL = 2\n*** End Patch\n");
                        return {
                            hasMap: typeof map === "string" && map.includes("hello.py"),
                            hasSh1: typeof sh1 === "string" && sh1.includes("PTC_SHELL_OK"),
                            hasSh2: typeof sh2 === "string" && sh2.includes("PTC_SHELL2_OK"),
                            patched: typeof patched === "string" && patched.includes("updated: hello.py")
                        };
                    "#
                }),
            )
            .await;
        assert!(!ok.is_error, "ptc shell/apply_patch/workspace_map failed: {}", ok.content);
        let v: Value = serde_json::from_str(&ok.content).unwrap();
        assert_eq!(v["value"]["hasMap"], true);
        assert_eq!(v["value"]["hasSh1"], true);
        assert_eq!(v["value"]["hasSh2"], true);
        assert_eq!(v["value"]["patched"], true);
        assert_eq!(fs::read_to_string(tmp.join("hello.py")).unwrap(), "VAL = 2\n");

        // Uncaught JS exception / tool failure (`!res.ok`) must set `is_error = true`!
        let err = rt
            .execute(
                "run_code",
                &json!({ "code": r#"throw new Error("boom_ptc_err");"# }),
            )
            .await;
        assert!(err.is_error, "!res.ok must propagate as is_error=true: {}", err.content);
        assert!(err.content.contains("boom_ptc_err"), "{}", err.content);

        // #194: Clean outputs without diagnostics redistribute unused 25% diag_budget cleanly.
        let clean_30k = "x".repeat(30_000);
        let capped_clean = cap_output_traceback_preserving(&clean_30k, 20_000);
        assert!(
            capped_clean.len() >= 19_000,
            "clean 30k output under 20k cap should keep >=19k chars, got {}",
            capped_clean.len()
        );

        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn steer18_20_deferred_research_think_lifecycle_verify_and_skills_tools_work_end_to_end() {
        let tmp = std::env::temp_dir().join(format!("omni_s18_tools_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(tmp.join(".agents/skills")).unwrap();
        let graph = Arc::new(Mutex::new(WorkspaceGraphIndex::new(&tmp)));
        let ctx = Arc::new(WorkspaceContextBundle::discover(&tmp));
        let rt = ToolRuntime::new(
            tmp.clone(),
            ApprovalMode::Yolo,
            true,
            PermissionsEngine::default_rules(),
            graph,
            ctx,
            None,
            None,
            Arc::new(AtomicBool::new(false)),
        );

        // 1. deep_research: ingest -> query_rag -> record_claim -> sources_ledger -> extract_table -> export_dossier
        let ing = rt
            .execute(
                "invoke_extension_tool",
                &json!({
                    "name": "deep_research",
                    "arguments": {
                        "action": "ingest",
                        "tier": "local",
                        "url": "https://example.org/rust-kv-cache",
                        "title": "Prefix-0 KV Cache Architecture",
                        "content": "# Prefix-0 Invariance\nKeeping system prompt and sorted tool schemas immutable achieves >92% KV cache hits."
                    }
                }),
            )
            .await;
        assert!(!ing.is_error, "deep_research ingest failed: {}", ing.content);
        let ing_v: Value = serde_json::from_str(&ing.content).unwrap();
        let cid = ing_v["source"]["citationId"].as_str().unwrap().to_owned();
        assert!(cid.starts_with("S"), "expected local [S###] id, got {cid}");

        let rag = rt
            .execute(
                "invoke_extension_tool",
                &json!({
                    "name": "deep_research",
                    "arguments": { "action": "query_rag", "query": "KV cache hits Prefix-0", "top_k": 5 }
                }),
            )
            .await;
        assert!(!rag.is_error, "query_rag failed: {}", rag.content);
        assert!(rag.content.contains(&cid));

        let cl = rt
            .execute(
                "invoke_extension_tool",
                &json!({
                    "name": "deep_research",
                    "arguments": {
                        "action": "record_claim",
                        "claim_text": format!("Immutable Prefix-0 yields >92% KV cache hits [{cid}]."),
                        "citations": [cid.clone()],
                        "grade": "verified"
                    }
                }),
            )
            .await;
        assert!(!cl.is_error, "record_claim failed: {}", cl.content);
        assert!(cl.content.contains("verified"));

        let exp = rt
            .execute(
                "invoke_extension_tool",
                &json!({
                    "name": "deep_research",
                    "arguments": { "action": "export_dossier", "format": "markdown" }
                }),
            )
            .await;
        assert!(!exp.is_error, "export_dossier failed: {}", exp.content);
        assert!(exp.content.contains(&cid));

        // 2. deep_think: start -> 3 branches -> falsify -> redteam -> conclude
        let dt_start = rt
            .execute(
                "invoke_extension_tool",
                &json!({
                    "name": "deep_think",
                    "arguments": {
                        "action": "start",
                        "problem": "Select optimal SQLite WAL indexing layout",
                        "invariants": ["zero data loss", "pure UTF-8 LF"],
                        "assumptions": ["single writer with WAL readers"],
                        "effort": "max"
                    }
                }),
            )
            .await;
        assert!(!dt_start.is_error, "deep_think start failed: {}", dt_start.content);
        let dt_v: Value = serde_json::from_str(&dt_start.content).unwrap();
        let think_id = dt_v["thinkId"].as_str().unwrap().to_owned();

        for (bid, kind, title) in [
            ("br-a", "baseline", "Flat table scan"),
            ("br-b", "sota", "WAL + FTS5 + BM25 RRF"),
            ("br-c", "contrarian", "Append-only JSONL only"),
        ] {
            let br = rt
                .execute(
                    "invoke_extension_tool",
                    &json!({
                        "name": "deep_think",
                        "arguments": {
                            "action": "branch",
                            "session_id": think_id,
                            "branch_id": bid,
                            "kind": kind,
                            "title": title,
                            "summary": format!("Evaluate {title}"),
                            "complexity": "O(log N)"
                        }
                    }),
                )
                .await;
            assert!(!br.is_error, "branch {bid} failed: {}", br.content);
        }
        let fals = rt
            .execute(
                "invoke_extension_tool",
                &json!({
                    "name": "deep_think",
                    "arguments": {
                        "action": "falsify",
                        "session_id": think_id,
                        "branch_id": "br-b",
                        "command": "cargo test -p omnia-harness",
                        "passed": true,
                        "evidence": "exit_code=0"
                    }
                }),
            )
            .await;
        assert!(!fals.is_error, "falsify failed: {}", fals.content);
        let red = rt
            .execute(
                "invoke_extension_tool",
                &json!({
                    "name": "deep_think",
                    "arguments": {
                        "action": "redteam",
                        "session_id": think_id,
                        "challenger_model": "gpt-6.2-sol",
                        "critique": "Verify FTS5 fallback when compiled without FTS5."
                    }
                }),
            )
            .await;
        assert!(!red.is_error, "redteam failed: {}", red.content);
        let conc = rt
            .execute(
                "invoke_extension_tool",
                &json!({
                    "name": "deep_think",
                    "arguments": {
                        "action": "conclude",
                        "session_id": think_id,
                        "winner_branch_id": "br-b",
                        "synthesis": "WAL + BM25 RRF verified winner."
                    }
                }),
            )
            .await;
        assert!(!conc.is_error, "conclude failed: {}", conc.content);
        assert!(conc.content.contains("rejectedAlternatives"));

        // 3. workspace_lifecycle: upsert Goal+Spec -> link -> learn -> handoff -> super_state
        let goal = rt
            .execute(
                "invoke_extension_tool",
                &json!({
                    "name": "workspace_lifecycle",
                    "arguments": {
                        "action": "upsert",
                        "kind": "goal",
                        "id": "root-goal",
                        "title": "Ship Steer 18-20",
                        "content": "# Goal\nDeliver native Deep Research, Deep Think, and Lifecycle OS."
                    }
                }),
            )
            .await;
        assert!(!goal.is_error, "lifecycle upsert failed: {}", goal.content);
        let les = rt
            .execute(
                "invoke_extension_tool",
                &json!({
                    "name": "workspace_lifecycle",
                    "arguments": {
                        "action": "learn",
                        "title": "Never delayload ws2_32.dll",
                        "content": "MSVC delayload crashes on dual WS2_32.dll casing.",
                        "scope": "project",
                        "tags": ["windows", "msvc"]
                    }
                }),
            )
            .await;
        assert!(!les.is_error, "lifecycle learn failed: {}", les.content);

        // 4. verify_artifact: UTF-8/LF/WCAG/citation check
        let ver = rt
            .execute(
                "invoke_extension_tool",
                &json!({
                    "name": "verify_artifact",
                    "arguments": {
                        "content": format!("# Verified Doc\nClean Unix LF text referencing [{cid}].\n"),
                        "fg_hex": "#FFFFFF",
                        "bg_hex": "#0B0F14"
                    }
                }),
            )
            .await;
        assert!(!ver.is_error, "verify_artifact failed: {}", ver.content);
        let ver_v: Value = serde_json::from_str(&ver.content).unwrap();
        assert_eq!(ver_v["ok"], true);

        // 5. omni_skills: pipelines & dag
        let pipes = rt
            .execute(
                "invoke_extension_tool",
                &json!({
                    "name": "omni_skills",
                    "arguments": { "action": "pipelines" }
                }),
            )
            .await;
        assert!(!pipes.is_error, "omni_skills pipelines failed: {}", pipes.content);
        assert!(pipes.content.contains("omnia-deep-research"));

        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn steer27b_18crate_deferred_tools_discover_and_execute_with_zero_prefix_bloat() {
        let tmp = std::env::temp_dir().join(format!("omni_s27b_tools_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(tmp.join(".agents/super")).unwrap();
        let graph = Arc::new(Mutex::new(WorkspaceGraphIndex::new(&tmp)));
        let ctx = Arc::new(WorkspaceContextBundle::discover(&tmp));
        let rt = ToolRuntime::new(
            tmp.clone(),
            ApprovalMode::Yolo,
            true,
            PermissionsEngine::default_rules(),
            graph,
            ctx,
            None,
            None,
            Arc::new(AtomicBool::new(false)),
        );

        // 1. Token-0 Prefix-0 invariant: 7 core + 3 meta-tools = 10 (11 with `load_skill`), while 18-crate tools live deferred.
        let plugins = crate::plugin::PluginRegistry::with_default_pillars();
        let active_no_skills = plugins.active_tools_with_deferred(false, !rt.deferred_tools.is_empty());
        assert_eq!(active_no_skills.len(), 10, "Token-0 tool cap violated: {}", active_no_skills.len());
        let active_with_skills = plugins.active_tools_with_deferred(true, !rt.deferred_tools.is_empty());
        assert_eq!(active_with_skills.len(), 11, "Token-0 tool cap with load_skill violated: {}", active_with_skills.len());
        for expected in [
            "omnia_notebook_query",
            "omnia_downloader_enqueue",
            "omnia_browser_action",
            "omnia_net_lab",
            "omnia_hardware_snapshot",
            "omnia_super_engine",
            "omnia_learn_sync",
            "omnia_proceed_policy",
            "omnia_boost_escalate",
            "omnia_arena_run",
        ] {
            assert!(
                rt.deferred_tools.get(expected).is_some(),
                "expected 18-crate deferred tool `{expected}` to be registered"
            );
        }

        // 2. discover_tools surfaces 18-crate capabilities cleanly.
        let disc = rt
            .execute(
                "discover_tools",
                &json!({ "query": "omnia_super_engine super-plan super-run", "limit": 5 }),
            )
            .await;
        assert!(!disc.is_error && disc.content.contains("omnia_super_engine"), "{}", disc.content);

        // 3. omnia_super_engine plan -> run -> status preserves tokenBudget: null & lossless state.
        let plan = rt
            .execute(
                "invoke_extension_tool",
                &json!({
                    "name": "omnia_super_engine",
                    "arguments": {
                        "action": "plan",
                        "goal": "Ship unified super workflow",
                        "scaffold_artifacts": false
                    }
                }),
            )
            .await;
        assert!(!plan.is_error, "omnia_super_engine plan failed: {}", plan.content);
        let plan_v: Value = serde_json::from_str(&plan.content).unwrap();
        assert_eq!(plan_v["mode"], "super_plan");
        assert_eq!(plan_v["autoProceed"], "off");
        assert!(plan_v["tokenBudget"].is_null());

        let proc_set = rt
            .execute(
                "invoke_extension_tool",
                &json!({
                    "name": "omnia_proceed_policy",
                    "arguments": { "action": "set", "policy": "full", "reason": "unit test" }
                }),
            )
            .await;
        assert!(!proc_set.is_error, "omnia_proceed_policy failed: {}", proc_set.content);
        assert!(proc_set.content.contains("\"autoProceed\": \"full\""));

        // 4. omnia_boost_escalate triggers 2-strike RCA -> Architect / max effort.
        let boost = rt
            .execute(
                "invoke_extension_tool",
                &json!({
                    "name": "omnia_boost_escalate",
                    "arguments": { "current_model": "claude-sonnet-5-5", "strikes": 2 }
                }),
            )
            .await;
        assert!(!boost.is_error, "omnia_boost_escalate failed: {}", boost.content);
        let boost_v: Value = serde_json::from_str(&boost.content).unwrap();
        assert_eq!(boost_v["shouldEscalate"], true);
        assert_eq!(boost_v["recommendedEffort"], "max");

        // 5. omnia_downloader_enqueue validates public URL + plans ranges with drmSupported: false.
        let dl = rt
            .execute(
                "invoke_extension_tool",
                &json!({
                    "name": "omnia_downloader_enqueue",
                    "arguments": {
                        "url": "https://example.org/release.bin",
                        "content_length_bytes": 4194304,
                        "streams": 4
                    }
                }),
            )
            .await;
        assert!(!dl.is_error, "omnia_downloader_enqueue failed: {}", dl.content);
        let dl_v: Value = serde_json::from_str(&dl.content).unwrap();
        assert_eq!(dl_v["drmSupported"], false);
        assert_eq!(dl_v["plan"]["plannedStreams"], 4);

        // 6. omnia_hardware_snapshot profile succeeds with zero subprocesses.
        let hw = rt
            .execute(
                "invoke_extension_tool",
                &json!({ "name": "omnia_hardware_snapshot", "arguments": { "mode": "profile" } }),
            )
            .await;
        assert!(!hw.is_error && hw.content.contains("logical_cpus"), "{}", hw.content);

        // 7. mcp_manage action="discover" runs safely without reading OAuth/cookies.
        let mcp_disc = rt
            .execute("mcp_manage", &json!({ "action": "discover" }))
            .await;
        assert!(!mcp_disc.is_error && mcp_disc.content.contains("servers"), "{}", mcp_disc.content);

        let _ = fs::remove_dir_all(&tmp);
    }

    #[tokio::test]
    async fn steer29_artifact_inspect_deferred_tool_and_structured_recovery_hints_work() {
        let tmp = std::env::temp_dir().join(format!("omni_s29_insp_{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&tmp).unwrap();
        // Synthetic minimal WebAssembly header (`\0asm` + version 1) for offline file-path inspection.
        let wasm_path = tmp.join("sample.wasm");
        fs::write(&wasm_path, b"\x00asm\x01\x00\x00\x00").unwrap();

        let graph = Arc::new(Mutex::new(WorkspaceGraphIndex::new(&tmp)));
        let ctx = Arc::new(WorkspaceContextBundle::discover(&tmp));
        let rt = ToolRuntime::new(
            tmp.clone(),
            ApprovalMode::Yolo,
            true,
            PermissionsEngine::default_rules(),
            graph,
            ctx,
            None,
            None,
            Arc::new(AtomicBool::new(false)),
        );

        // 1. Registered as read-only deferred tool with zero Token-0 active tool bloat.
        assert!(ToolRuntime::is_read_only_tool("omnia_artifact_inspect"));
        assert!(rt.deferred_tools.get("omnia_artifact_inspect").is_some());
        let disc = rt
            .execute(
                "discover_tools",
                &json!({ "query": "omnia_artifact_inspect entropy binary wasm", "limit": 5 }),
            )
            .await;
        assert!(
            !disc.is_error && disc.content.contains("omnia_artifact_inspect"),
            "{}",
            disc.content
        );

        // 2. list_formats + path inspection + inline JS anomaly inspection all succeed cleanly.
        let fmts = rt
            .execute(
                "invoke_extension_tool",
                &json!({
                    "name": "omnia_artifact_inspect",
                    "arguments": { "list_formats": true }
                }),
            )
            .await;
        assert!(!fmts.is_error && fmts.content.contains("formats"), "{}", fmts.content);

        let inspected = rt
            .execute(
                "invoke_extension_tool",
                &json!({
                    "name": "omnia_artifact_inspect",
                    "arguments": { "path": "sample.wasm", "max_bytes": 1024 }
                }),
            )
            .await;
        assert!(!inspected.is_error, "wasm inspect failed: {}", inspected.content);
        let inspected_v: Value = serde_json::from_str(&inspected.content).unwrap();
        assert!(
            inspected_v["sha256"].as_str().is_some_and(|s| s.len() == 64),
            "expected sha256 in report: {}",
            inspected.content
        );

        let inline_js = rt
            .execute(
                "invoke_extension_tool",
                &json!({
                    "name": "omnia_artifact_inspect",
                    "arguments": {
                        "inline_name": "tracker.js",
                        "inline_text": "const fp = canvas.toDataURL(); navigator.sendBeacon('/t', fp);"
                    }
                }),
            )
            .await;
        assert!(!inline_js.is_error, "inline js inspect failed: {}", inline_js.content);

        // 3. Structured recovery_hint & next_actions enrich tool error envelopes without losing error text.
        let bad = rt
            .execute("read_file", &json!({ "path": "definitely_missing_xyz.rs" }))
            .await;
        assert!(bad.is_error);
        assert!(bad.content.contains("recovery_hint:"), "{}", bad.content);
        assert!(bad.content.contains("next_actions:"), "{}", bad.content);

        let bad_ext = rt
            .execute(
                "invoke_extension_tool",
                &json!({ "name": "nonexistent_tool_xyz", "arguments": {} }),
            )
            .await;
        assert!(bad_ext.is_error);
        assert!(bad_ext.content.contains("recovery_hint:"), "{}", bad_ext.content);
        assert!(bad_ext.content.contains("discover_tools"), "{}", bad_ext.content);

        let _ = fs::remove_dir_all(&tmp);
    }
}
