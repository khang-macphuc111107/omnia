//! Tri-Target Cross-Discovery Bridge (`Omnia` <-> `agy-fast` <-> `Antigravity`) and
//! Pure-Rust 7-Gate Deterministic Phase-3 Verifier Suite (`#659`, Omnia v5.5.0).
//!
//! Privacy, ToS, and Safety Guarantees:
//! - `0` unsafe blocks (`#![deny(unsafe_code)]` compliant in crate root).
//! - `0` subprocess spawns and `0` outbound network calls.
//! - NEVER reads OAuth files, cookies, `.pb`, `accounts.json`, `state.vscdb`, or env secret values.
//! - Redacts personal home paths to `<HOME>/...` or relative labels (`0` user paths leaked).
//! - Enforces pre-syscall path guards rejecting UNC `\\`, Win32 devices `\\.\`, `CON`/`NUL`,
//!   ADS `:`, `.env`/`.pem`/`.key` secrets, `~/.gemini`/OAuth/`state.vscdb`, and reparse points.

use crate::os_desktop_probe::audit_design_tokens_str;
use crate::path_guard::is_reparse_point_metadata;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Maximum text files walked by [`run_deterministic_verifiers`] in a single directory invocation.
pub const MAX_VERIFY_FILES: usize = 250;
/// Maximum file size scanned per file by [`run_deterministic_verifiers`] (`2 MiB`).
pub const MAX_VERIFY_FILE_BYTES: usize = 2 * 1024 * 1024;
/// Progressive-disclosure ceiling for `SKILL.md` files (`32 KiB`).
pub const VERIFIER_SKILLS_MAX_BYTES: usize = 32 * 1024;
/// Progressive-disclosure ceiling for `AGENTS.md` and `GEMINI.md` files (`24 KiB`).
pub const VERIFIER_RULES_MAX_BYTES: usize = 24 * 1024;

const MAX_FINDINGS_RETURNED: usize = 200;

const OMNIA_V5_MCP_TOOLS: &[&str] = &[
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
];

const SLASH_BRIDGE_SKILLS: &[&str] = &[
    "super-plan",
    "super-run",
    "auto-proceed",
    "user-standing-profile",
];

const ALL_VERIFIER_CHECKS: &[&str] = &[
    "preservation",
    "contrast",
    "tokens",
    "secrets",
    "skill-doctor",
    "slop",
    "hygiene",
];

// ============================================================================
// Part 1: Live Tri-Target Cross-Discovery & Parity Probe
// ============================================================================

/// Read-only capability status of the local Omnia workspace and runtime installation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OmniaPillarStatus {
    pub workspace_skills_count: usize,
    pub mcp_tools: Vec<String>,
    pub mcp_tools_count: usize,
    pub staged_binaries_present: BTreeMap<String, bool>,
    pub user_profile_present: bool,
    pub user_profile_always_on: bool,
    pub max_concurrent_swarm: u32,
    pub tri_target_default: bool,
    pub global_lessons_count: usize,
}

/// Non-secret boolean/limit summary extracted from `agy-fast`'s `guard-config.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgyFastShieldSummary {
    pub stop_hook_shield_enabled: bool,
    pub max_stop_continuations: u32,
    pub pause_cooldown: bool,
    pub auto_proceed_policy: String,
}

/// Read-only capability status of the installed `agy-fast` plugin (public metadata only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgyFastPillarStatus {
    pub installed: bool,
    pub plugin_dir_label: String,
    pub version: Option<String>,
    pub hooks_count: usize,
    pub mcp_lazy_mode: bool,
    pub mcp_tools_parity_count: usize,
    pub binary_present: bool,
    pub shield: AgyFastShieldSummary,
    pub omni_vault_present: bool,
    pub omni_vault_skills_count: usize,
}

/// Read-only capability status of global Antigravity configuration (non-secret metadata only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AntigravityPillarStatus {
    pub agy_cli_on_path: bool,
    pub global_mcp_servers: Vec<String>,
    pub plugins_total: usize,
    pub plugins_enabled: usize,
    pub plugins_disabled: usize,
    pub disabled_plugin_names: Vec<String>,
    pub disabled_plugins_notice: String,
    pub global_skills_count: usize,
    pub slash_skills_present: Vec<String>,
    pub slash_skills_missing: Vec<String>,
}

/// One row of the 12-capability 3x3 cross-parity matrix (`Omnia` | `agy-fast` | `Antigravity`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParityCapabilityRow {
    pub capability: String,
    pub omnia: bool,
    pub agy_fast: bool,
    pub antigravity: bool,
    pub notes: String,
}

/// Unified cross-target parity report across Omnia, `agy-fast`, and Antigravity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TriTargetBridgeReport {
    pub status: String,
    pub omnia: OmniaPillarStatus,
    pub agy_fast: AgyFastPillarStatus,
    pub antigravity: AntigravityPillarStatus,
    pub parity_matrix: Vec<ParityCapabilityRow>,
    pub parity_score: u32,
    pub gaps: Vec<String>,
    pub recommendations: Vec<String>,
}

/// Probes live tri-target cross-discovery and capability parity using the host's default home dir.
#[must_use]
pub fn probe_tri_target_bridge(workspace: &Path) -> TriTargetBridgeReport {
    probe_tri_target_bridge_with_home(workspace, None)
}

/// Probes tri-target cross-discovery and capability parity using `home_override` when supplied
/// (hermetic unit tests) or `<USERPROFILE>`/`<HOME>` otherwise. Never reads OAuth/cookies/`.pb`.
#[must_use]
pub fn probe_tri_target_bridge_with_home(
    workspace: &Path,
    home_override: Option<&Path>,
) -> TriTargetBridgeReport {
    let hermetic_home = home_override.is_some();
    let home = resolve_safe_home(home_override);
    let workspace_safe = is_safe_existing_dir(workspace);

    let omnia = probe_omnia_pillar(workspace, workspace_safe, home.as_deref(), hermetic_home);
    let agy_fast = probe_agy_fast_pillar(home.as_deref());
    let antigravity = probe_antigravity_pillar(home.as_deref());

    let (parity_matrix, parity_score, gaps, recommendations) =
        build_parity_matrix_and_gaps(&omnia, &agy_fast, &antigravity, home.as_deref());

    TriTargetBridgeReport {
        status: "ok".to_string(),
        omnia,
        agy_fast,
        antigravity,
        parity_matrix,
        parity_score,
        gaps,
        recommendations,
    }
}

fn resolve_safe_home(home_override: Option<&Path>) -> Option<PathBuf> {
    if let Some(h) = home_override {
        return is_safe_existing_dir(h).then(|| h.to_path_buf());
    }
    for var in ["USERPROFILE", "HOME"] {
        if let Ok(val) = env::var(var) {
            let trimmed = val.trim();
            if !trimmed.is_empty() {
                let p = PathBuf::from(trimmed);
                if is_safe_existing_dir(&p) {
                    return Some(p);
                }
            }
        }
    }
    None
}

fn is_safe_existing_dir(path: &Path) -> bool {
    let raw = path.to_string_lossy();
    if is_forbidden_bridge_prefix(&raw) {
        return false;
    }
    match fs::symlink_metadata(path) {
        Ok(meta) => !is_reparse_point_metadata(&meta) && meta.is_dir(),
        Err(_) => false,
    }
}

fn read_non_secret_json(path: &Path) -> Option<Value> {
    let raw = path.to_string_lossy();
    if is_forbidden_bridge_config_path(&raw).is_some() {
        return None;
    }
    let meta = fs::symlink_metadata(path).ok()?;
    if is_reparse_point_metadata(&meta) || !meta.is_file() || meta.len() > MAX_VERIFY_FILE_BYTES as u64
    {
        return None;
    }
    let file = File::open(path).ok()?;
    let mut buf = Vec::with_capacity((meta.len() as usize).min(MAX_VERIFY_FILE_BYTES));
    file.take(MAX_VERIFY_FILE_BYTES as u64 + 1)
        .read_to_end(&mut buf)
        .ok()?;
    if buf.len() > MAX_VERIFY_FILE_BYTES {
        return None;
    }
    serde_json::from_slice::<Value>(&buf).ok()
}

fn read_non_secret_text_capped(path: &Path) -> Option<String> {
    let raw = path.to_string_lossy();
    if is_forbidden_bridge_config_path(&raw).is_some() {
        return None;
    }
    let meta = fs::symlink_metadata(path).ok()?;
    if is_reparse_point_metadata(&meta) || !meta.is_file() || meta.len() > MAX_VERIFY_FILE_BYTES as u64
    {
        return None;
    }
    let file = File::open(path).ok()?;
    let mut buf = Vec::with_capacity((meta.len() as usize).min(MAX_VERIFY_FILE_BYTES));
    file.take(MAX_VERIFY_FILE_BYTES as u64 + 1)
        .read_to_end(&mut buf)
        .ok()?;
    if buf.len() > MAX_VERIFY_FILE_BYTES {
        return None;
    }
    String::from_utf8(buf).ok()
}

fn count_skill_subdirs(dir: &Path) -> usize {
    if !is_safe_existing_dir(dir) {
        return 0;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut count = 0usize;
    for ent in entries.flatten() {
        let p = ent.path();
        if let Some(name) = p.file_name().and_then(|n| n.to_str()) {
            if name.starts_with('.') {
                continue;
            }
        }
        if let Ok(meta) = fs::symlink_metadata(&p) {
            if !is_reparse_point_metadata(&meta) && meta.is_dir() && p.join("SKILL.md").is_file() {
                count += 1;
            }
        }
    }
    count
}

fn probe_omnia_pillar(
    workspace: &Path,
    workspace_safe: bool,
    home: Option<&Path>,
    hermetic_home: bool,
) -> OmniaPillarStatus {
    let workspace_skills_count = if workspace_safe {
        count_skill_subdirs(&workspace.join(".agents").join("skills"))
    } else {
        0
    };

    let mcp_tools: Vec<String> = OMNIA_V5_MCP_TOOLS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    let mcp_tools_count = mcp_tools.len();

    let mut staged_binaries_present = BTreeMap::new();
    let mut bin_search_dirs: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = env::current_exe() {
        if let Some(parent) = exe.parent() {
            bin_search_dirs.push(parent.to_path_buf());
        }
    }
    if workspace_safe {
        bin_search_dirs.push(workspace.join("target").join("release"));
    }
    if !hermetic_home {
        if let Ok(td) = env::var("CARGO_TARGET_DIR") {
            let trimmed = td.trim();
            if !trimmed.is_empty() && !is_forbidden_bridge_prefix(trimmed) {
                bin_search_dirs.push(PathBuf::from(trimmed).join("release"));
            }
        }
        #[cfg(windows)]
        {
            bin_search_dirs.push(PathBuf::from(r"D:\OmniaData\build\omnia-rust-native-release"));
        }
    }

    for bin_name in [
        "omnia.exe",
        "omnia-studio.exe",
        "omnia-runtime.exe",
        "omnia-native.exe",
    ] {
        let alt_unix = bin_name.strip_suffix(".exe").unwrap_or(bin_name);
        let found = bin_search_dirs.iter().any(|dir| {
            dir.join(bin_name).is_file() || (!cfg!(windows) && dir.join(alt_unix).is_file())
        });
        staged_binaries_present.insert(bin_name.to_string(), found);
    }

    let (user_profile_present, user_profile_always_on, max_concurrent_swarm, tri_target_default) =
        if let Some(h) = home {
            let prof_path = h.join(".omnia").join("user_profile.json");
            if let Some(val) = read_non_secret_json(&prof_path) {
                let always_on = val.get("alwaysOn").and_then(Value::as_bool).unwrap_or(false);
                let max_swarm = val
                    .get("maxConcurrentSwarm")
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(32);
                let tri_flag = val
                    .get("triTargetDefault")
                    .and_then(Value::as_bool)
                    .unwrap_or_else(|| {
                        val.get("triTargetSync")
                            .and_then(Value::as_array)
                            .is_some_and(|arr| {
                                let names: BTreeSet<&str> =
                                    arr.iter().filter_map(Value::as_str).collect();
                                names.contains("omnia")
                                    && names.contains("agy")
                                    && names.contains("agy-fast")
                            })
                    });
                (true, always_on, max_swarm, tri_flag)
            } else {
                (false, false, 0, false)
            }
        } else {
            (false, false, 0, false)
        };

    let mut global_lessons_count = 0usize;
    let mut lessons_candidates = Vec::new();
    if let Some(h) = home {
        lessons_candidates.push(h.join(".omnia").join("memory").join("global_lessons.md"));
        lessons_candidates.push(
            h.join(".gemini")
                .join("config")
                .join("skills")
                .join("global-lessons")
                .join("references")
                .join("lessons.md"),
        );
    }
    if !hermetic_home {
        #[cfg(windows)]
        {
            lessons_candidates.push(PathBuf::from(r"D:\OmniaData\memory\global_lessons.md"));
        }
    }
    for cand in lessons_candidates {
        if let Some(txt) = read_non_secret_text_capped(&cand) {
            let cnt = txt
                .lines()
                .map(str::trim_start)
                .filter(|l| l.starts_with("- ") || l.starts_with("* "))
                .count();
            if cnt > 0 {
                global_lessons_count = cnt;
                break;
            }
        }
    }

    OmniaPillarStatus {
        workspace_skills_count,
        mcp_tools,
        mcp_tools_count,
        staged_binaries_present,
        user_profile_present,
        user_profile_always_on,
        max_concurrent_swarm,
        tri_target_default,
        global_lessons_count,
    }
}

fn probe_agy_fast_pillar(home: Option<&Path>) -> AgyFastPillarStatus {
    let default_shield = AgyFastShieldSummary {
        stop_hook_shield_enabled: false,
        max_stop_continuations: 0,
        pause_cooldown: false,
        auto_proceed_policy: "unknown".to_string(),
    };
    let Some(h) = home else {
        return AgyFastPillarStatus {
            installed: false,
            plugin_dir_label: "<HOME>/.gemini/config/plugins/agy-fast".to_string(),
            version: None,
            hooks_count: 0,
            mcp_lazy_mode: false,
            mcp_tools_parity_count: 0,
            binary_present: false,
            shield: default_shield,
            omni_vault_present: false,
            omni_vault_skills_count: 0,
        };
    };

    let plugin_dir = h
        .join(".gemini")
        .join("config")
        .join("plugins")
        .join("agy-fast");
    let installed = is_safe_existing_dir(&plugin_dir);
    if !installed {
        return AgyFastPillarStatus {
            installed: false,
            plugin_dir_label: "<HOME>/.gemini/config/plugins/agy-fast".to_string(),
            version: None,
            hooks_count: 0,
            mcp_lazy_mode: false,
            mcp_tools_parity_count: 0,
            binary_present: false,
            shield: default_shield,
            omni_vault_present: false,
            omni_vault_skills_count: 0,
        };
    }

    let plugin_json = read_non_secret_json(&plugin_dir.join("plugin.json"));
    let version = plugin_json
        .as_ref()
        .and_then(|v| v.get("version"))
        .and_then(Value::as_str)
        .map(str::to_string);

    let hooks_count = read_non_secret_json(&plugin_dir.join("hooks.json"))
        .map(|v| count_hook_events(&v))
        .unwrap_or(0);

    let mcp_lazy_mode = read_non_secret_json(&plugin_dir.join("mcp_config.json"))
        .and_then(|v| v.get("mcpServers").and_then(Value::as_object).cloned())
        .is_some_and(|servers| !servers.is_empty());

    let bin_name = if cfg!(windows) {
        "agy-fast.exe"
    } else {
        "agy-fast"
    };
    let binary_present = plugin_dir.join("bin").join(bin_name).is_file();

    let shield = read_non_secret_json(&plugin_dir.join("guard-config.json"))
        .map(|v| parse_shield_summary(&v))
        .unwrap_or(default_shield);

    let vault_dir = plugin_dir.join("omni-vault");
    let omni_vault_present = is_safe_existing_dir(&vault_dir);
    let omni_vault_skills_count = if omni_vault_present {
        count_omni_vault_skills(&vault_dir)
    } else {
        0
    };

    let mcp_tools_parity_count = if mcp_lazy_mode || binary_present || version.is_some() {
        11
    } else {
        0
    };

    AgyFastPillarStatus {
        installed: true,
        plugin_dir_label: "<HOME>/.gemini/config/plugins/agy-fast".to_string(),
        version,
        hooks_count,
        mcp_lazy_mode,
        mcp_tools_parity_count,
        binary_present,
        shield,
        omni_vault_present,
        omni_vault_skills_count,
    }
}

fn count_hook_events(val: &Value) -> usize {
    let Some(obj) = val.as_object() else {
        return 0;
    };
    if let Some(inner) = obj
        .get("agy-fast-suite")
        .or_else(|| obj.get("hooks"))
        .and_then(Value::as_object)
    {
        return inner.len();
    }
    obj.len()
}

fn parse_shield_summary(val: &Value) -> AgyFastShieldSummary {
    let anti_ban = val.get("antiBan").and_then(Value::as_object);
    let root_enabled = val.get("enabled").and_then(Value::as_bool).unwrap_or(true);
    let stop_hook_shield_enabled = val
        .get("stopHookShieldEnabled")
        .and_then(Value::as_bool)
        .or_else(|| {
            anti_ban
                .and_then(|ab| ab.get("blockZeroProgressStopLoop"))
                .and_then(Value::as_bool)
                .map(|b| root_enabled && b)
        })
        .unwrap_or(false);

    let max_stop_continuations = val
        .get("maxStopContinuations")
        .and_then(Value::as_u64)
        .or_else(|| {
            anti_ban
                .and_then(|ab| ab.get("maxStopHookContinuations"))
                .and_then(Value::as_u64)
        })
        .and_then(|n| u32::try_from(n).ok())
        .unwrap_or(0);

    let pause_cooldown = val
        .get("pauseCooldown")
        .and_then(Value::as_bool)
        .or_else(|| {
            anti_ban
                .and_then(|ab| ab.get("pauseCooldown"))
                .and_then(Value::as_bool)
        })
        .unwrap_or(false);

    let auto_proceed_policy = val
        .get("autoProceedPolicy")
        .and_then(Value::as_str)
        .or_else(|| {
            anti_ban
                .and_then(|ab| ab.get("autoProceedPolicy"))
                .and_then(Value::as_str)
        })
        .unwrap_or("unknown")
        .to_string();

    AgyFastShieldSummary {
        stop_hook_shield_enabled,
        max_stop_continuations,
        pause_cooldown,
        auto_proceed_policy,
    }
}

fn count_omni_vault_skills(vault_dir: &Path) -> usize {
    if let Some(idx) = read_non_secret_json(&vault_dir.join("SKILL_INDEX.json")) {
        if let Some(arr) = idx.as_array() {
            return arr.len();
        }
        if let Some(obj) = idx.as_object() {
            for key in ["skills", "entries", "catalog", "items"] {
                if let Some(arr) = obj.get(key).and_then(Value::as_array) {
                    return arr.len();
                }
            }
            if let Some(cnt) = obj.get("total").or_else(|| obj.get("count")).and_then(Value::as_u64) {
                return cnt as usize;
            }
        }
    }
    count_skill_subdirs(&vault_dir.join("skills"))
}

fn probe_antigravity_pillar(home: Option<&Path>) -> AntigravityPillarStatus {
    let agy_cli_on_path = is_tool_on_path("agy");
    let Some(h) = home else {
        return AntigravityPillarStatus {
            agy_cli_on_path,
            global_mcp_servers: Vec::new(),
            plugins_total: 0,
            plugins_enabled: 0,
            plugins_disabled: 0,
            disabled_plugin_names: Vec::new(),
            disabled_plugins_notice: "Home directory unavailable.".to_string(),
            global_skills_count: 0,
            slash_skills_present: Vec::new(),
            slash_skills_missing: SLASH_BRIDGE_SKILLS.iter().map(|s| (*s).to_string()).collect(),
        };
    };

    let cfg_dir = h.join(".gemini").join("config");

    // Extract ONLY mcpServers key names (never read env/headers/secret tokens!).
    let mut global_mcp_servers = Vec::new();
    if let Some(mcp_val) = read_non_secret_json(&cfg_dir.join("mcp_config.json")) {
        if let Some(servers) = mcp_val.get("mcpServers").and_then(Value::as_object) {
            for name in servers.keys() {
                global_mcp_servers.push(name.clone());
            }
        }
    }
    global_mcp_servers.sort();

    // Parse plugin enablement ONLY from config.json `plugins` + plugin dir `.disabled` markers.
    let cfg_plugins = read_non_secret_json(&cfg_dir.join("config.json"))
        .and_then(|v| v.get("plugins").and_then(Value::as_object).cloned())
        .unwrap_or_default();

    let mut plugins_total = 0usize;
    let mut disabled_plugin_names = Vec::new();
    let plugins_dir = cfg_dir.join("plugins");
    if is_safe_existing_dir(&plugins_dir) {
        if let Ok(entries) = fs::read_dir(&plugins_dir) {
            let mut dirs: Vec<PathBuf> = entries
                .flatten()
                .map(|e| e.path())
                .filter(|p| is_safe_existing_dir(p))
                .collect();
            dirs.sort();
            for p in dirs {
                let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                if name.starts_with('.') {
                    continue;
                }
                plugins_total += 1;
                let disabled_in_cfg = cfg_plugins
                    .get(name)
                    .and_then(Value::as_object)
                    .and_then(|o| o.get("enabled"))
                    .and_then(Value::as_bool)
                    == Some(false);
                let disabled_marker = p.join(".disabled").exists();
                let disabled_in_manifest = read_non_secret_json(&p.join("plugin.json"))
                    .and_then(|v| v.get("enabled").and_then(Value::as_bool))
                    == Some(false);
                if disabled_in_cfg || disabled_marker || disabled_in_manifest {
                    disabled_plugin_names.push(name.to_string());
                }
            }
        }
    }
    disabled_plugin_names.sort();
    let plugins_disabled = disabled_plugin_names.len();
    let plugins_enabled = plugins_total.saturating_sub(plugins_disabled);
    let disabled_plugins_notice = if disabled_plugin_names.is_empty() {
        if plugins_total == 0 {
            "No installed plugins detected under <HOME>/.gemini/config/plugins.".to_string()
        } else {
            format!("All {plugins_total} installed Antigravity plugins active.")
        }
    } else {
        format!(
            "{} of {} plugin(s) disabled ({}); enable in Plugins Manager if needed.",
            plugins_disabled,
            plugins_total,
            disabled_plugin_names.join(", ")
        )
    };

    let global_skills_dir = cfg_dir.join("skills");
    let global_skills_count = count_skill_subdirs(&global_skills_dir);

    let mut slash_skills_present = Vec::new();
    let mut slash_skills_missing = Vec::new();
    for slug in SLASH_BRIDGE_SKILLS {
        if is_safe_existing_dir(&global_skills_dir.join(slug))
            && global_skills_dir.join(slug).join("SKILL.md").is_file()
        {
            slash_skills_present.push((*slug).to_string());
        } else {
            slash_skills_missing.push((*slug).to_string());
        }
    }

    AntigravityPillarStatus {
        agy_cli_on_path,
        global_mcp_servers,
        plugins_total,
        plugins_enabled,
        plugins_disabled,
        disabled_plugin_names,
        disabled_plugins_notice,
        global_skills_count,
        slash_skills_present,
        slash_skills_missing,
    }
}

fn is_tool_on_path(tool: &str) -> bool {
    let Some(path_os) = env::var_os("PATH") else {
        return false;
    };
    #[cfg(windows)]
    let exts = [".exe", ".cmd", ".bat", ".com"];
    for dir in env::split_paths(&path_os) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        #[cfg(windows)]
        {
            for ext in exts {
                let p = dir.join(format!("{tool}{ext}"));
                if let Ok(meta) = fs::metadata(&p) {
                    if meta.is_file() && meta.len() > 0 {
                        return true;
                    }
                }
            }
        }
        #[cfg(not(windows))]
        {
            let p = dir.join(tool);
            if let Ok(meta) = fs::metadata(&p) {
                if meta.is_file() && meta.len() > 0 {
                    return true;
                }
            }
        }
    }
    false
}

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
    home.is_some_and(|h| {
        let dir = h.join(".gemini").join("config").join("skills").join(slug);
        is_safe_existing_dir(&dir) && dir.join("SKILL.md").is_file()
    })
}

fn build_parity_matrix_and_gaps(
    omnia: &OmniaPillarStatus,
    agy_fast: &AgyFastPillarStatus,
    antigravity: &AntigravityPillarStatus,
    home: Option<&Path>,
) -> (Vec<ParityCapabilityRow>, u32, Vec<String>, Vec<String>) {
    let af_ver = parse_minor_version(agy_fast.version.as_deref());
    let af_ge_26 = agy_fast.installed && (af_ver.0 > 0 || af_ver.1 >= 26);
    let af_ge_27 = agy_fast.installed && (af_ver.0 > 0 || af_ver.1 >= 27);
    let af_ge_28 = agy_fast.installed && (af_ver.0 > 0 || af_ver.1 >= 28);

    let agy_has_omnia_mcp = antigravity
        .global_mcp_servers
        .iter()
        .any(|s| s == "omnia");
    let agy_has_super_slash = antigravity
        .slash_skills_present
        .iter()
        .any(|s| s == "super-plan")
        && antigravity
            .slash_skills_present
            .iter()
            .any(|s| s == "super-run");
    let agy_has_dna = antigravity
        .slash_skills_present
        .iter()
        .any(|s| s == "user-standing-profile");

    let mut rows = Vec::with_capacity(12);
    let mut push_row = |cap: &str, o: bool, af: bool, ag: bool, notes: String| {
        rows.push(ParityCapabilityRow {
            capability: cap.to_string(),
            omnia: o,
            agy_fast: af,
            antigravity: ag,
            notes,
        });
    };

    push_row(
        "super_plan_run",
        omnia.workspace_skills_count > 0 || omnia.user_profile_present,
        agy_fast.installed && agy_fast.hooks_count > 0,
        agy_has_super_slash,
        "Interactive /super-plan and continuous /super-run across CLI/TUI/WebUI/slash-skills."
            .to_string(),
    );
    push_row(
        "standing_user_dna",
        omnia.user_profile_present && omnia.user_profile_always_on,
        af_ge_26 && omnia.user_profile_present,
        agy_has_dna,
        "Shared <HOME>/.omnia/user_profile.json + always-on user-standing-profile DNA."
            .to_string(),
    );
    push_row(
        "calc_engine",
        omnia.mcp_tools.iter().any(|t| t == "omnia_calc"),
        af_ge_27,
        agy_has_omnia_mcp || af_ge_27,
        "Deterministic pure-Rust scientific/unit/bitwise/VRAM/KV-cache evaluator.".to_string(),
    );
    push_row(
        "static_artifact_inspector",
        omnia.mcp_tools.iter().any(|t| t == "omnia_artifact_inspect"),
        af_ge_26,
        agy_has_omnia_mcp || has_global_skill(home, "sota-binary-and-supplychain-inspector"),
        "PE/ELF/Mach-O/WASM/GGUF/Safetensors/ZIP/SQLite static entropy & anomaly scanner."
            .to_string(),
    );
    push_row(
        "omni_search_4way_rrf",
        omnia.mcp_tools.iter().any(|t| t == "omnia_omni_search"),
        af_ge_28 || agy_fast.omni_vault_present,
        agy_has_omnia_mcp || has_global_skill(home, "omni-search-memory-os"),
        "4-Way RRF fusion across Code, Memory, Graphify, and Skills/RAG.".to_string(),
    );
    push_row(
        "ebbinghaus_memory_decay",
        true,
        af_ge_27,
        agy_has_omnia_mcp || has_global_skill(home, "omni-search-memory-os"),
        "14-day Ebbinghaus half-life freshness scoring (floor 0.35).".to_string(),
    );
    push_row(
        "os_desktop_probe",
        omnia.mcp_tools.iter().any(|t| t == "omnia_os_probe"),
        af_ge_28,
        agy_has_omnia_mcp || has_global_skill(home, "omni-search-memory-os"),
        "Lawful read-only OS/Browser/UIA/ConPTY/DPI readiness probe (zero OAuth/CAPTCHA bypass)."
            .to_string(),
    );
    push_row(
        "wcag_design_auditor",
        omnia.mcp_tools.iter().any(|t| t == "omnia_design_audit"),
        af_ge_28,
        agy_has_omnia_mcp || has_global_skill(home, "design-systems-ui-craft"),
        "Exact WCAG 2.2 AA/AAA relative luminance, contrast ratio, CDN & backdrop-filter audit."
            .to_string(),
    );
    push_row(
        "deterministic_7_verifiers",
        true,
        agy_fast.installed,
        agy_has_omnia_mcp || has_global_skill(home, "omni-deterministic-verifiers"),
        "All 7 Phase-3 verifiers: preservation, contrast, tokens, secrets, skill-doctor, slop, hygiene."
            .to_string(),
    );
    push_row(
        "mcp_server_bridge",
        omnia.mcp_tools_count >= 15,
        agy_fast.mcp_lazy_mode && agy_fast.mcp_tools_parity_count >= 11,
        agy_has_omnia_mcp && antigravity.plugins_enabled > 0,
        format!(
            "Omnia({} tools) + agy-fast({} tools, lazy={}) bridged into global Antigravity.",
            omnia.mcp_tools_count, agy_fast.mcp_tools_parity_count, agy_fast.mcp_lazy_mode
        ),
    );
    push_row(
        "three_host_learn_sync",
        omnia.global_lessons_count > 0,
        agy_fast.installed && omnia.global_lessons_count > 0,
        has_global_skill(home, "global-lessons") || omnia.global_lessons_count > 0,
        "Atomic global lesson mirror across Omnia, Antigravity global-lessons, and Codex."
            .to_string(),
    );
    push_row(
        "stop_hook_shield_and_quota",
        omnia.max_concurrent_swarm > 0,
        agy_fast.hooks_count >= 6 && agy_fast.shield.stop_hook_shield_enabled,
        agy_fast.installed && agy_fast.hooks_count >= 6,
        "Zero-spam Stop-Hook Shield, 2-Pool quota runway guard, and 32-concurrent swarm cap."
            .to_string(),
    );

    let total_cells = rows.len() * 3;
    let supported_cells: usize = rows
        .iter()
        .map(|r| usize::from(r.omnia) + usize::from(r.agy_fast) + usize::from(r.antigravity))
        .sum();
    let parity_score = (supported_cells * 100 + (total_cells / 2))
        .checked_div(total_cells)
        .map_or(0, |pct| pct.min(100) as u32);

    let mut gaps = Vec::new();
    let mut recommendations = Vec::new();
    for r in &rows {
        if !r.omnia {
            gaps.push(format!("omnia missing parity on `{}`", r.capability));
        }
        if !r.agy_fast {
            gaps.push(format!("agy-fast missing parity on `{}`", r.capability));
        }
        if !r.antigravity {
            gaps.push(format!("antigravity missing parity on `{}`", r.capability));
        }
    }
    if !antigravity.slash_skills_missing.is_empty() {
        gaps.push(format!(
            "Missing global Antigravity slash-skills: {}",
            antigravity.slash_skills_missing.join(", ")
        ));
    }
    if !agy_fast.installed {
        recommendations.push(
            "Install `agy-fast` under <HOME>/.gemini/config/plugins/agy-fast for hooks, shield, and 11 lazy MCP tools.".to_string(),
        );
    } else if !af_ge_28 {
        recommendations.push(
            "Upgrade `agy-fast` plugin to v0.28.0+ to unlock native os-probe, design-audit, and omni-search parity.".to_string(),
        );
    }
    if !agy_has_omnia_mcp {
        recommendations.push(
            "Register `omnia` (`--mcp`) in <HOME>/.gemini/config/mcp_config.json so Antigravity can call all 15 Omnia MCP tools.".to_string(),
        );
    }
    if !omnia.user_profile_present {
        recommendations.push(
            "Run `omnia profile status` or `POST /api/v5/super/profile` to persist <HOME>/.omnia/user_profile.json.".to_string(),
        );
    }
    if !antigravity.disabled_plugin_names.is_empty() {
        recommendations.push(antigravity.disabled_plugins_notice.clone());
    }
    if recommendations.is_empty() {
        recommendations.push(
            "Tri-target bridge parity healthy across Omnia, agy-fast, and Antigravity.".to_string(),
        );
    }

    (rows, parity_score, gaps, recommendations)
}

// ============================================================================
// Part 2: All 7 Native Deterministic Verifiers
// ============================================================================

/// Result summary for a single Phase-3 deterministic verifier gate.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifierCheckResult {
    pub check: String,
    pub passed: bool,
    pub count: usize,
    pub summary: String,
}

/// Actionable per-file finding emitted by [`run_deterministic_verifiers`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifierFinding {
    pub check: String,
    pub severity: String,
    pub file: String,
    pub line: Option<usize>,
    pub message: String,
}

/// Complete report across up to 7 deterministic Phase-3 verification gates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeterministicVerifyReport {
    pub status: String,
    pub target_label: String,
    pub files_scanned: usize,
    pub passed: bool,
    pub total_checks: usize,
    pub passed_checks: usize,
    pub failed_checks: usize,
    pub results: Vec<VerifierCheckResult>,
    pub findings: Vec<VerifierFinding>,
}

/// Executes any subset (or all 7 when `checks` is empty or contains `"all"`) of Omnia's
/// pure-Rust Phase-3 deterministic verifiers on a file or directory target.
pub fn run_deterministic_verifiers(
    target: &Path,
    checks: &[String],
) -> Result<DeterministicVerifyReport, String> {
    let raw = target.to_string_lossy();
    if let Some(reason) = is_forbidden_verify_path(&raw) {
        return Err(format!("forbidden_path: {reason}"));
    }

    let meta = fs::symlink_metadata(target)
        .map_err(|e| format!("Cannot stat '{}': {e}", redact_target_label(target)))?;
    if is_reparse_point_metadata(&meta) {
        return Err(format!(
            "forbidden_path: Reparse point / symlink refused for security: '{}'",
            redact_target_label(target)
        ));
    }

    if let Ok(canon) = fs::canonicalize(target) {
        let canon_s = canon.to_string_lossy();
        if let Some(reason) = is_forbidden_verify_path(&canon_s) {
            return Err(format!("forbidden_path: {reason}"));
        }
    }

    let selected_checks = resolve_selected_checks(checks)?;
    let files = collect_target_files(target, &meta)?;
    let target_label = redact_target_label(target);

    let mut check_counts: BTreeMap<&'static str, usize> =
        selected_checks.iter().map(|c| (*c, 0usize)).collect();
    let mut findings: Vec<VerifierFinding> = Vec::new();
    let mut files_scanned = 0usize;

    for file_path in &files {
        let Ok(f_meta) = fs::symlink_metadata(file_path) else {
            continue;
        };
        if is_reparse_point_metadata(&f_meta) || !f_meta.is_file() {
            continue;
        }
        if f_meta.len() > MAX_VERIFY_FILE_BYTES as u64 {
            continue;
        }
        let Ok(file) = File::open(file_path) else {
            continue;
        };
        let mut bytes = Vec::with_capacity((f_meta.len() as usize).min(MAX_VERIFY_FILE_BYTES));
        if file
            .take(MAX_VERIFY_FILE_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .is_err()
        {
            continue;
        }
        if bytes.len() > MAX_VERIFY_FILE_BYTES {
            continue;
        }

        files_scanned += 1;
        let file_label = relative_or_redacted_file_label(target, file_path);
        let text_opt = std::str::from_utf8(&bytes).ok();

        for &chk in &selected_checks {
            let mut local_findings = Vec::new();
            match chk {
                "preservation" => {
                    check_preservation(file_path, &file_label, &bytes, text_opt, &mut local_findings);
                }
                "contrast" => {
                    if let Some(txt) = text_opt {
                        check_contrast(file_path, &file_label, txt, &mut local_findings);
                    }
                }
                "tokens" => {
                    check_tokens(file_path, &file_label, bytes.len(), &mut local_findings);
                }
                "secrets" => {
                    if let Some(txt) = text_opt {
                        check_secrets(&file_label, txt, &mut local_findings);
                    }
                }
                "skill-doctor" => {
                    if is_skill_md_path(file_path) {
                        if let Some(txt) = text_opt {
                            check_skill_doctor(file_path, &file_label, txt, &mut local_findings);
                        } else {
                            local_findings.push(VerifierFinding {
                                check: "skill-doctor".to_string(),
                                severity: "error".to_string(),
                                file: file_label.clone(),
                                line: None,
                                message: "SKILL.md is not valid UTF-8.".to_string(),
                            });
                        }
                    }
                }
                "slop" => {
                    if let Some(txt) = text_opt {
                        check_slop(file_path, &file_label, txt, &mut local_findings);
                    }
                }
                "hygiene" => {
                    if let Some(txt) = text_opt {
                        check_hygiene(&file_label, txt, &mut local_findings);
                    }
                }
                _ => {}
            }

            if !local_findings.is_empty() {
                *check_counts.entry(chk).or_insert(0) += local_findings.len();
                for f in local_findings {
                    if findings.len() < MAX_FINDINGS_RETURNED {
                        findings.push(f);
                    }
                }
            }
        }
    }

    let mut results = Vec::with_capacity(selected_checks.len());
    let mut passed_checks = 0usize;
    let mut failed_checks = 0usize;
    for chk in selected_checks {
        let count = *check_counts.get(chk).unwrap_or(&0);
        let ok = count == 0;
        if ok {
            passed_checks += 1;
        } else {
            failed_checks += 1;
        }
        let summary = if ok {
            format!("PASS across {files_scanned} file(s)")
        } else {
            format!("FAIL: {count} issue(s) detected across {files_scanned} file(s)")
        };
        results.push(VerifierCheckResult {
            check: chk.to_string(),
            passed: ok,
            count,
            summary,
        });
    }

    let total_checks = results.len();
    let passed = failed_checks == 0;
    let status = if passed { "ok" } else { "fail" }.to_string();

    Ok(DeterministicVerifyReport {
        status,
        target_label,
        files_scanned,
        passed,
        total_checks,
        passed_checks,
        failed_checks,
        results,
        findings,
    })
}

fn resolve_selected_checks(checks: &[String]) -> Result<Vec<&'static str>, String> {
    if checks.is_empty() {
        return Ok(ALL_VERIFIER_CHECKS.to_vec());
    }
    let mut selected = Vec::new();
    for raw in checks {
        let norm = raw.trim().to_ascii_lowercase();
        if norm.is_empty() {
            continue;
        }
        if norm == "all" {
            return Ok(ALL_VERIFIER_CHECKS.to_vec());
        }
        let mapped: &'static str = match norm.as_str() {
            "preservation" => "preservation",
            "contrast" => "contrast",
            "tokens" => "tokens",
            "secrets" => "secrets",
            "skill-doctor" | "skill_doctor" | "skilldoctor" => "skill-doctor",
            "slop" => "slop",
            "hygiene" => "hygiene",
            other => {
                return Err(format!(
                    "Unknown verifier check '{other}'. Supported: preservation, contrast, tokens, secrets, skill-doctor, slop, hygiene, all."
                ));
            }
        };
        if !selected.contains(&mapped) {
            selected.push(mapped);
        }
    }
    if selected.is_empty() {
        Ok(ALL_VERIFIER_CHECKS.to_vec())
    } else {
        Ok(selected)
    }
}

fn collect_target_files(target: &Path, meta: &fs::Metadata) -> Result<Vec<PathBuf>, String> {
    if meta.is_file() {
        return Ok(vec![target.to_path_buf()]);
    }
    if !meta.is_dir() {
        return Err(format!(
            "Target is neither a regular file nor directory: '{}'",
            redact_target_label(target)
        ));
    }

    let mut out = Vec::new();
    let mut stack = vec![target.to_path_buf()];

    while let Some(dir) = stack.pop() {
        if out.len() >= MAX_VERIFY_FILES {
            break;
        }
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut children: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
        children.sort();
        // Push subdirs in reverse order after iterating files so DFS order stays lexical.
        let mut subdirs = Vec::new();
        for p in children {
            if out.len() >= MAX_VERIFY_FILES {
                break;
            }
            let Some(name) = p.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let raw_s = p.to_string_lossy();
            if is_forbidden_verify_path(&raw_s).is_some() {
                continue;
            }
            let Ok(child_meta) = fs::symlink_metadata(&p) else {
                continue;
            };
            if is_reparse_point_metadata(&child_meta) {
                continue;
            }
            if child_meta.is_dir() {
                if !should_skip_dir(name) {
                    subdirs.push(p);
                }
            } else if child_meta.is_file() && !is_binary_extension(&p) {
                out.push(p);
            }
        }
        for sub in subdirs.into_iter().rev() {
            stack.push(sub);
        }
    }
    Ok(out)
}

fn should_skip_dir(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        ".git" | "target" | "node_modules" | "__pycache__" | "build" | "dist" | ".next" | ".turbo" | ".venv"
    )
}

fn is_binary_extension(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return false;
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "exe" | "dll" | "pdb" | "lib" | "rlib" | "obj" | "o" | "a" | "so" | "dylib" | "wasm"
            | "png" | "jpg" | "jpeg" | "gif" | "webp" | "ico" | "bmp" | "cur" | "woff" | "woff2"
            | "ttf" | "otf" | "eot" | "zip" | "gz" | "tar" | "7z" | "sqlite" | "sqlite3" | "db"
            | "bin" | "srix" | "pb" | "pyc" | "pyo" | "pdf" | "gguf" | "safetensors"
    )
}

fn check_preservation(
    path: &Path,
    file_label: &str,
    bytes: &[u8],
    text_opt: Option<&str>,
    out: &mut Vec<VerifierFinding>,
) {
    if let Some(fname) = path.file_name().and_then(|n| n.to_str()) {
        if fname.ends_with(' ') {
            out.push(VerifierFinding {
                check: "preservation".to_string(),
                severity: "error".to_string(),
                file: file_label.to_string(),
                line: None,
                message: "Filename ends with trailing space.".to_string(),
            });
        }
    }
    if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        out.push(VerifierFinding {
            check: "preservation".to_string(),
            severity: "error".to_string(),
            file: file_label.to_string(),
            line: Some(1),
            message: "UTF-8 BOM (0xEFBBBF) detected; files must be UTF-8 without BOM.".to_string(),
        });
    }
    if bytes.windows(2).any(|w| w == b"\r\n") || bytes.contains(&b'\r') {
        out.push(VerifierFinding {
            check: "preservation".to_string(),
            severity: "error".to_string(),
            file: file_label.to_string(),
            line: None,
            message: "CR/CRLF line endings detected; Unix LF (`\\n`) required.".to_string(),
        });
    }
    let bad_ctrl = bytes
        .iter()
        .copied()
        .find(|&b| (b < 0x20 && !matches!(b, b'\n' | b'\r' | b'\t')) || b == 0x7F);
    if let Some(ctrl_byte) = bad_ctrl {
        out.push(VerifierFinding {
            check: "preservation".to_string(),
            severity: "error".to_string(),
            file: file_label.to_string(),
            line: None,
            message: format!("Disallowed control byte 0x{ctrl_byte:02x} detected."),
        });
    }
    if text_opt.is_none() {
        out.push(VerifierFinding {
            check: "preservation".to_string(),
            severity: "error".to_string(),
            file: file_label.to_string(),
            line: None,
            message: "File is not valid UTF-8 text.".to_string(),
        });
    } else if !bytes.is_empty() && !bytes.ends_with(b"\n") {
        out.push(VerifierFinding {
            check: "preservation".to_string(),
            severity: "error".to_string(),
            file: file_label.to_string(),
            line: None,
            message: "Missing trailing LF newline at end of file.".to_string(),
        });
    }
}

fn check_contrast(
    path: &Path,
    file_label: &str,
    text: &str,
    out: &mut Vec<VerifierFinding>,
) {
    let is_token_file = path
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "css" | "json"));
    if !is_token_file {
        return;
    }
    let report = audit_design_tokens_str(file_label, text);
    if report.contrast_pairs.is_empty() || report.fail_count == 0 {
        return;
    }
    for pair in report.contrast_pairs.iter().filter(|p| p.wcag_grade == "FAIL") {
        out.push(VerifierFinding {
            check: "contrast".to_string(),
            severity: "error".to_string(),
            file: file_label.to_string(),
            line: None,
            message: format!(
                "WCAG contrast FAIL ({:.2}:1 < 3.0): {} ({}) on {} ({}) [scope={}].",
                pair.contrast_ratio,
                pair.foreground_token,
                pair.foreground_hex,
                pair.background_token,
                pair.background_hex,
                pair.scope
            ),
        });
    }
}

fn check_tokens(
    path: &Path,
    file_label: &str,
    byte_len: usize,
    out: &mut Vec<VerifierFinding>,
) {
    let fname = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_uppercase();
    if fname == "SKILL.MD" && byte_len > VERIFIER_SKILLS_MAX_BYTES {
        out.push(VerifierFinding {
            check: "tokens".to_string(),
            severity: "error".to_string(),
            file: file_label.to_string(),
            line: None,
            message: format!(
                "SKILL.md size {byte_len} bytes exceeds {VERIFIER_SKILLS_MAX_BYTES} byte progressive-disclosure ceiling."
            ),
        });
    } else if (fname == "AGENTS.MD" || fname == "GEMINI.MD") && byte_len > VERIFIER_RULES_MAX_BYTES {
        out.push(VerifierFinding {
            check: "tokens".to_string(),
            severity: "error".to_string(),
            file: file_label.to_string(),
            line: None,
            message: format!(
                "{fname} size {byte_len} bytes exceeds {VERIFIER_RULES_MAX_BYTES} byte prompt-budget ceiling."
            ),
        });
    }
}

fn check_secrets(file_label: &str, text: &str, out: &mut Vec<VerifierFinding>) {
    let pem_marker = concat!("-----BEGIN ", "PRIVATE KEY-----");
    let pem_rsa = concat!("-----BEGIN RSA ", "PRIVATE KEY-----");
    let pem_ec = concat!("-----BEGIN EC ", "PRIVATE KEY-----");
    let pem_ssh = concat!("-----BEGIN OPENSSH ", "PRIVATE KEY-----");

    for (idx, line) in text.lines().enumerate() {
        let line_no = idx + 1;
        if line.contains(pem_marker)
            || line.contains(pem_rsa)
            || line.contains(pem_ec)
            || line.contains(pem_ssh)
        {
            if !has_synthetic_marker(line) {
                out.push(VerifierFinding {
                    check: "secrets".to_string(),
                    severity: "error".to_string(),
                    file: file_label.to_string(),
                    line: Some(line_no),
                    message: "Unredacted private key PEM header detected.".to_string(),
                });
            }
            continue;
        }

        if let Some(rule) = scan_line_for_live_secret_rule(line) {
            out.push(VerifierFinding {
                check: "secrets".to_string(),
                severity: "error".to_string(),
                file: file_label.to_string(),
                line: Some(line_no),
                message: format!("Potential leaked credential matching rule `{rule}`."),
            });
        }
    }
}

fn scan_line_for_live_secret_rule(line: &str) -> Option<&'static str> {
    if has_synthetic_marker(line) {
        return None;
    }

    if let Some(tok) = find_prefixed_token(line, "AIza", 20, true, is_url_token_char) {
        if !has_synthetic_marker(tok) {
            return Some("google_api_key");
        }
    }
    if let Some(tok) = find_prefixed_token(line, "AKIA", 16, true, |b| {
        b.is_ascii_uppercase() || b.is_ascii_digit()
    }) {
        if !has_synthetic_marker(tok) {
            return Some("aws_access_key");
        }
    }
    for prefix in ["ghp_", "gho_", "ghu_", "ghs_", "ghr_", "github_pat_"] {
        if let Some(tok) = find_prefixed_token(line, prefix, 20, true, |b| {
            b.is_ascii_alphanumeric() || b == b'_'
        }) {
            if !has_synthetic_marker(tok) {
                return Some("github_pat");
            }
        }
    }
    if let Some(tok) = find_prefixed_token(line, "sk-", 16, true, is_url_token_char) {
        if !has_synthetic_marker(tok) && !tok.starts_with("sk-...") {
            return Some("openai_sk_token");
        }
    }

    // Unredacted `Bearer <token>` scan
    let lower = line.to_ascii_lowercase();
    let mut start = 0usize;
    while let Some(rel) = lower[start..].find("bearer ") {
        let pos = start + rel;
        let boundary_ok =
            pos == 0 || !lower.as_bytes()[pos - 1].is_ascii_alphanumeric();
        let after = line[pos + 7..].trim_start();
        let tok_end = after
            .find(|c: char| {
                c.is_whitespace() || matches!(c, '"' | '\'' | '`' | ',' | ';' | ')' | ']' | '\\')
            })
            .unwrap_or(after.len());
        let tok = &after[..tok_end];
        if boundary_ok
            && tok.len() >= 12
            && !is_placeholder_bearer_tok(tok)
            && !has_synthetic_marker(tok)
            && tok.bytes().any(|b| b.is_ascii_digit() || matches!(b, b'.' | b'_' | b'-' | b'+' | b'='))
        {
            return Some("bearer_token");
        }
        start = pos + 7;
    }
    None
}

fn is_url_token_char(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'-'
}

fn find_prefixed_token<'a, F>(
    line: &'a str,
    prefix: &str,
    min_suffix_len: usize,
    require_boundary: bool,
    is_body: F,
) -> Option<&'a str>
where
    F: Fn(u8) -> bool,
{
    let bytes = line.as_bytes();
    let mut pos = 0usize;
    while let Some(rel) = line[pos..].find(prefix) {
        let idx = pos + rel;
        let boundary_ok = !require_boundary
            || idx == 0
            || !(bytes[idx - 1].is_ascii_alphanumeric() || bytes[idx - 1] == b'_');
        let body_start = idx + prefix.len();
        let mut end = body_start;
        while end < bytes.len() && is_body(bytes[end]) {
            end += 1;
        }
        if boundary_ok && (end - body_start) >= min_suffix_len {
            return Some(&line[idx..end]);
        }
        pos = idx + prefix.len();
    }
    None
}

fn is_placeholder_bearer_tok(tok: &str) -> bool {
    let low = tok.to_ascii_lowercase();
    low.starts_with('<')
        || low.starts_with('{')
        || low.starts_with('[')
        || low.contains("***")
        || low.contains("...")
        || matches!(
            low.as_str(),
            "token" | "key" | "secret" | "your_token" | "your-token" | "redacted"
        )
}

fn has_synthetic_marker(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    ["dummy", "fake", "fixture", "example", "synthetic", "redacted", "[redacted"]
        .iter()
        .any(|m| lower.contains(m))
}

fn is_skill_md_path(path: &Path) -> bool {
    path.file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| n.eq_ignore_ascii_case("SKILL.md"))
}

fn check_skill_doctor(
    path: &Path,
    file_label: &str,
    text: &str,
    out: &mut Vec<VerifierFinding>,
) {
    let norm = text.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let Some(rest) = norm.strip_prefix("---\n") else {
        out.push(VerifierFinding {
            check: "skill-doctor".to_string(),
            severity: "error".to_string(),
            file: file_label.to_string(),
            line: Some(1),
            message: "SKILL.md missing opening YAML frontmatter `---`.".to_string(),
        });
        return;
    };
    let Some((fm, body)) = rest
        .split_once("\n---\n")
        .or_else(|| rest.strip_suffix("\n---").map(|f| (f, "")))
    else {
        out.push(VerifierFinding {
            check: "skill-doctor".to_string(),
            severity: "error".to_string(),
            file: file_label.to_string(),
            line: Some(1),
            message: "SKILL.md missing closing YAML frontmatter `---`.".to_string(),
        });
        return;
    };

    let name = extract_yaml_scalar(fm, "name");
    let desc = extract_yaml_scalar(fm, "description");
    if name.is_empty() || desc.is_empty() {
        out.push(VerifierFinding {
            check: "skill-doctor".to_string(),
            severity: "error".to_string(),
            file: file_label.to_string(),
            line: Some(1),
            message: "SKILL.md frontmatter missing required `name:` or `description:`.".to_string(),
        });
    } else if let Some(dir_name) = path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
    {
        if !dir_name.is_empty() && dir_name != "." && name != dir_name {
            out.push(VerifierFinding {
                check: "skill-doctor".to_string(),
                severity: "error".to_string(),
                file: file_label.to_string(),
                line: Some(1),
                message: format!("Frontmatter name `{name}` != directory slug `{dir_name}`."),
            });
        }
    }

    if desc.len() > 1024 {
        out.push(VerifierFinding {
            check: "skill-doctor".to_string(),
            severity: "error".to_string(),
            file: file_label.to_string(),
            line: Some(1),
            message: format!("Skill description length {} exceeds 1024 chars.", desc.len()),
        });
    }
    if desc.contains('<') || desc.contains('>') {
        out.push(VerifierFinding {
            check: "skill-doctor".to_string(),
            severity: "error".to_string(),
            file: file_label.to_string(),
            line: Some(1),
            message: "Skill description contains disallowed `<` or `>` angle brackets.".to_string(),
        });
    }
    let todo_tag = concat!("[", "TODO:");
    if fm.contains(todo_tag) || body.contains(todo_tag) {
        out.push(VerifierFinding {
            check: "skill-doctor".to_string(),
            severity: "error".to_string(),
            file: file_label.to_string(),
            line: None,
            message: "Unfinished `[TODO:...]` scaffold marker detected in SKILL.md.".to_string(),
        });
    }
}

fn extract_yaml_scalar(fm: &str, key: &str) -> String {
    let prefix = format!("{key}:");
    let mut collecting = false;
    let mut parts = Vec::new();
    for line in fm.lines() {
        if let Some(after) = line.strip_prefix(&prefix) {
            let trimmed = after.trim();
            collecting = true;
            if !matches!(trimmed, "" | ">" | ">-" | "|" | "|-") {
                parts.push(trimmed.trim_matches(|c| c == '"' || c == '\'').to_string());
            }
        } else if collecting && (line.starts_with(' ') || line.starts_with('\t')) {
            parts.push(line.trim().to_string());
        } else {
            collecting = false;
        }
    }
    parts.join(" ").trim().to_string()
}

fn check_slop(path: &Path, file_label: &str, text: &str, out: &mut Vec<VerifierFinding>) {
    if is_test_source_file(path) {
        return;
    }
    let markers: &[(&str, &str)] = &[
        (concat!("// ... rest ", "unchanged"), "placeholder_rest_unchanged"),
        (concat!("/* ... rest ", "unchanged */"), "placeholder_rest_unchanged"),
        (concat!("# ... rest ", "unchanged"), "placeholder_rest_unchanged"),
        (concat!("TODO: ", "implement"), "unfinished_todo_implement"),
        (concat!("FIXME: ", "implement"), "unfinished_fixme_implement"),
        (concat!("todo", "!()"), "unfinished_rust_todo_macro"),
        (concat!("unimplemented", "!()"), "unfinished_rust_unimplemented_macro"),
    ];

    let mut in_cfg_test = false;
    for (idx, line) in text.lines().enumerate() {
        if line.trim().starts_with("#[cfg(test)]") {
            in_cfg_test = true;
        }
        if in_cfg_test {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        for (pat, kind) in markers {
            if lower.contains(&pat.to_ascii_lowercase()) {
                out.push(VerifierFinding {
                    check: "slop".to_string(),
                    severity: "error".to_string(),
                    file: file_label.to_string(),
                    line: Some(idx + 1),
                    message: format!("Placeholder / unfinished implementation marker (`{kind}`)."),
                });
                break;
            }
        }
    }
}

fn is_test_source_file(path: &Path) -> bool {
    let s = path.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
    let name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    s.contains("/tests/")
        || name.starts_with("test_")
        || name.contains("_test.")
        || name.contains(".test.")
        || name.contains("_tests.")
}

fn check_hygiene(file_label: &str, text: &str, out: &mut Vec<VerifierFinding>) {
    let current_users: Vec<String> = ["USERNAME", "USER"]
        .iter()
        .filter_map(|k| env::var(k).ok())
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| s.len() >= 3)
        .collect();

    for (idx, line) in text.lines().enumerate() {
        let no_cr = line.strip_suffix('\r').unwrap_or(line);
        if no_cr.ends_with(' ') || no_cr.ends_with('\t') {
            out.push(VerifierFinding {
                check: "hygiene".to_string(),
                severity: "error".to_string(),
                file: file_label.to_string(),
                line: Some(idx + 1),
                message: "Trailing whitespace at end of line.".to_string(),
            });
        }
        if contains_hardcoded_personal_home(no_cr, &current_users) {
            out.push(VerifierFinding {
                check: "hygiene".to_string(),
                severity: "error".to_string(),
                file: file_label.to_string(),
                line: Some(idx + 1),
                message: "Hardcoded personal home directory path detected (use `<HOME>` or env lookup).".to_string(),
            });
        }
    }
}

fn contains_hardcoded_personal_home(line: &str, current_users: &[String]) -> bool {
    let lower = line.replace('\\', "/").to_ascii_lowercase();
    let mut start = 0usize;
    while let Some(rel) = lower[start..].find("users/") {
        let pos = start + rel;
        let prefix_ok = pos == 0
            || matches!(
                lower.as_bytes()[pos - 1],
                b'/' | b':' | b' ' | b'"' | b'\'' | b'`' | b'('
            );
        if prefix_ok {
            let after = &lower[pos + "users/".len()..];
            let seg_len = after
                .find(['/', '"', '\'', ' ', '\t', ')', '`', ';'])
                .unwrap_or(after.len());
            let seg = &after[..seg_len];
            if !seg.is_empty()
                && !is_generic_placeholder_user(seg)
                && (current_users.iter().any(|u| u == seg) || seg.len() >= 4)
            {
                return true;
            }
        }
        start = pos + "users/".len();
    }
    false
}

fn is_generic_placeholder_user(seg: &str) -> bool {
    let s = seg.trim_matches(|c| matches!(c, '<' | '>' | '{' | '}' | '[' | ']' | '%'));
    matches!(
        s,
        "user" | "username" | "demo" | "test" | "example" | "sample" | "dummy" | "public"
            | "default" | "admin" | "alice" | "bob" | "runneradmin" | "home" | "you" | "..."
    ) || s.contains("dummy")
        || s.contains("example")
        || s.contains("placeholder")
}

// ============================================================================
// Shared Security Path Guards & Safe Label Helpers
// ============================================================================

fn is_forbidden_bridge_prefix(raw: &str) -> bool {
    if raw.trim().is_empty() || raw.contains('\0') {
        return true;
    }
    let lower = raw.to_ascii_lowercase();
    lower.starts_with(r"\\.\")
        || lower.starts_with(r"//./")
        || lower.starts_with(r"\\?\unc\")
        || lower.starts_with(r"//?/unc/")
        || (lower.starts_with(r"\\") && !lower.starts_with(r"\\?\"))
        || lower.starts_with(r"//")
}

fn is_forbidden_verify_path(raw: &str) -> Option<&'static str> {
    if let Some(reason) = is_forbidden_bridge_config_path(raw) {
        return Some(reason);
    }
    let slash_norm = raw.to_ascii_lowercase().replace('\\', "/");
    if slash_norm.starts_with("~/.gemini")
        || slash_norm.contains("/.gemini/")
        || slash_norm.ends_with("/.gemini")
    {
        return Some(
            "Sensitive credential, OAuth, accounts, cookie, or Antigravity state path blocked.",
        );
    }
    None
}

fn is_forbidden_bridge_config_path(raw: &str) -> Option<&'static str> {
    if raw.trim().is_empty() {
        return Some("Path must not be empty.");
    }
    if raw.contains('\0') {
        return Some("NUL byte rejected in path.");
    }
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with(r"\\.\") || lower.starts_with(r"//./") {
        return Some("Windows device paths (`\\\\.\\`) are forbidden.");
    }
    if lower.starts_with(r"\\?\unc\")
        || lower.starts_with(r"//?/unc/")
        || (lower.starts_with(r"\\") && !lower.starts_with(r"\\?\"))
        || lower.starts_with(r"//")
    {
        return Some("UNC network paths (`\\\\server\\share`) are forbidden.");
    }

    let after_drive = if lower.as_bytes().get(1) == Some(&b':')
        && lower.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
    {
        &lower[2..]
    } else if let Some(rest) = lower.strip_prefix(r"\\?\") {
        if rest.as_bytes().get(1) == Some(&b':') {
            &rest[2..]
        } else {
            return Some("Verbatim non-drive prefix forbidden.");
        }
    } else {
        lower.as_str()
    };
    if after_drive.contains(':') {
        return Some("Windows Alternate Data Stream (':') rejected.");
    }

    let slash_norm = lower.replace('\\', "/");
    if (slash_norm.contains("/antigravity/")
        && (slash_norm.ends_with(".pb") || slash_norm.contains("oauth")))
        || slash_norm.contains("oauth_creds")
        || slash_norm.contains("credentials.json")
        || slash_norm.ends_with("/accounts.json")
        || slash_norm == "accounts.json"
        || (slash_norm.contains("/user data/")
            && (slash_norm.contains("cookies") || slash_norm.contains("login data")))
        || slash_norm.ends_with("/state.vscdb")
    {
        return Some(
            "Sensitive credential, OAuth, accounts, cookie, or Antigravity state path blocked.",
        );
    }

    for seg in after_drive.split(['\\', '/']).filter(|s| !s.is_empty()) {
        let stem = seg.split('.').next().unwrap_or(seg);
        if matches!(
            stem,
            "con" | "prn" | "aux" | "nul" | "com1" | "com2" | "com3" | "com4" | "com5"
                | "com6" | "com7" | "com8" | "com9" | "lpt1" | "lpt2" | "lpt3" | "lpt4"
                | "lpt5" | "lpt6" | "lpt7" | "lpt8" | "lpt9"
        ) {
            return Some("Reserved Windows device filename rejected.");
        }
        if seg == ".env"
            || seg.starts_with(".env.")
            || seg.ends_with(".pem")
            || seg.ends_with(".key")
            || seg.ends_with(".p12")
            || seg.ends_with(".pfx")
            || seg.ends_with(".kdbx")
            || seg.ends_with(".ovpn")
            || seg == "id_rsa"
            || seg == "id_ed25519"
        {
            return Some("Sensitive secret, certificate, or `.env`/`.pem`/`.key` file blocked.");
        }
    }

    None
}

fn redact_target_label(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    if let Some(pos) = s.to_ascii_lowercase().find("/users/") {
        let rest = &s[pos + "/users/".len()..];
        let tail = rest.find('/').map_or("", |i| &rest[i..]);
        return format!("<HOME>{tail}");
    }
    if let Some(pos) = s.to_ascii_lowercase().find("/home/") {
        let rest = &s[pos + "/home/".len()..];
        let tail = rest.find('/').map_or("", |i| &rest[i..]);
        return format!("<HOME>{tail}");
    }
    s
}

fn relative_or_redacted_file_label(root: &Path, file: &Path) -> String {
    if root == file {
        return file
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("target")
            .to_string();
    }
    if let Ok(rel) = file.strip_prefix(root) {
        return rel.to_string_lossy().replace('\\', "/");
    }
    redact_target_label(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static BRIDGE_TEST_SEQ: AtomicU64 = AtomicU64::new(1);

    struct TempDirGuard(PathBuf);
    impl Drop for TempDirGuard {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn make_temp_dir(label: &str) -> TempDirGuard {
        let seq = BRIDGE_TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "omnia_tri_bridge_test_{}_{}_{}",
            label,
            std::process::id(),
            seq
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        TempDirGuard(dir)
    }

    fn seed_full_tri_target_fixture(ws: &Path, home: &Path) {
        for slug in [
            "omni-search-memory-os",
            "design-systems-ui-craft",
            "omni-deterministic-verifiers",
            "sota-binary-and-supplychain-inspector",
        ] {
            let sd = ws.join(".agents").join("skills").join(slug);
            fs::create_dir_all(&sd).expect("ws skill dir");
            fs::write(
                sd.join("SKILL.md"),
                format!("---\nname: {slug}\ndescription: Test skill\n---\n\n# {slug}\n"),
            )
            .expect("ws skill md");
        }

        let omnia_mem = home.join(".omnia").join("memory");
        fs::create_dir_all(&omnia_mem).expect("omnia mem");
        fs::write(
            home.join(".omnia").join("user_profile.json"),
            r#"{"alwaysOn":true,"maxConcurrentSwarm":32,"triTargetSync":["omnia","agy","agy-fast"]}"#,
        )
        .expect("user profile");
        fs::write(omnia_mem.join("global_lessons.md"), "- Lesson one\n- Lesson two\n")
            .expect("lessons");

        let gem_cfg = home.join(".gemini").join("config");
        let af_dir = gem_cfg.join("plugins").join("agy-fast");
        fs::create_dir_all(af_dir.join("bin")).expect("af bin");
        fs::create_dir_all(af_dir.join("omni-vault")).expect("af vault");
        fs::write(af_dir.join("plugin.json"), r#"{"name":"agy-fast","version":"0.28.0"}"#)
            .expect("plugin json");
        fs::write(
            af_dir.join("hooks.json"),
            r#"{"agy-fast-suite":{"SessionStart":[],"PreInvocation":[],"PreToolUse":[],"PostToolUse":[],"PostInvocation":[],"Stop":[]}}"#,
        )
        .expect("hooks json");
        fs::write(
            af_dir.join("mcp_config.json"),
            r#"{"mcpServers":{"fast":{"command":"agy-fast","args":["--mcp"]}}}"#,
        )
        .expect("af mcp");
        fs::write(
            af_dir.join("guard-config.json"),
            r#"{"enabled":true,"pauseCooldown":true,"antiBan":{"blockZeroProgressStopLoop":true,"maxStopHookContinuations":6,"autoProceedPolicy":"recommended_only"}}"#,
        )
        .expect("guard cfg");
        fs::write(
            af_dir.join("omni-vault").join("SKILL_INDEX.json"),
            r#"{"skills":[{"slug":"a"},{"slug":"b"},{"slug":"c"}]}"#,
        )
        .expect("vault index");
        let af_bin = if cfg!(windows) { "agy-fast.exe" } else { "agy-fast" };
        fs::write(af_dir.join("bin").join(af_bin), b"MZ").expect("af bin stub");

        let disabled_plug = gem_cfg.join("plugins").join("figma");
        fs::create_dir_all(&disabled_plug).expect("figma plugin");
        fs::write(disabled_plug.join("plugin.json"), r#"{"name":"figma"}"#).expect("figma json");

        fs::write(
            gem_cfg.join("mcp_config.json"),
            r#"{"mcpServers":{"omnia":{"command":"omnia","args":["--mcp"]}}}"#,
        )
        .expect("global mcp");
        fs::write(
            gem_cfg.join("config.json"),
            r#"{"plugins":{"agy-fast":{"enabled":true},"figma":{"enabled":false}}}"#,
        )
        .expect("config json");

        for slug in [
            "super-plan",
            "super-run",
            "auto-proceed",
            "user-standing-profile",
            "omni-deterministic-verifiers",
            "omni-search-memory-os",
            "design-systems-ui-craft",
            "sota-binary-and-supplychain-inspector",
            "global-lessons",
        ] {
            let gsd = gem_cfg.join("skills").join(slug);
            fs::create_dir_all(&gsd).expect("global skill");
            fs::write(
                gsd.join("SKILL.md"),
                format!("---\nname: {slug}\ndescription: Mirror skill\n---\n\n# {slug}\n"),
            )
            .expect("global skill md");
        }
    }

    #[test]
    fn probe_tri_target_bridge_reads_all_three_pillars_hermetically() {
        let ws = make_temp_dir("ws");
        let home = make_temp_dir("home");
        seed_full_tri_target_fixture(&ws.0, &home.0);

        let report = probe_tri_target_bridge_with_home(&ws.0, Some(&home.0));
        assert_eq!(report.status, "ok");
        assert_eq!(report.omnia.workspace_skills_count, 4);
        assert_eq!(report.omnia.mcp_tools_count, 15);
        assert!(report.omnia.user_profile_present);
        assert!(report.omnia.user_profile_always_on);
        assert_eq!(report.omnia.max_concurrent_swarm, 32);
        assert!(report.omnia.tri_target_default);
        assert_eq!(report.omnia.global_lessons_count, 2);

        assert!(report.agy_fast.installed);
        assert_eq!(report.agy_fast.version.as_deref(), Some("0.28.0"));
        assert_eq!(report.agy_fast.hooks_count, 6);
        assert!(report.agy_fast.mcp_lazy_mode);
        assert_eq!(report.agy_fast.mcp_tools_parity_count, 11);
        assert!(report.agy_fast.binary_present);
        assert!(report.agy_fast.shield.stop_hook_shield_enabled);
        assert_eq!(report.agy_fast.shield.max_stop_continuations, 6);
        assert!(report.agy_fast.shield.pause_cooldown);
        assert_eq!(report.agy_fast.shield.auto_proceed_policy, "recommended_only");
        assert!(report.agy_fast.omni_vault_present);
        assert_eq!(report.agy_fast.omni_vault_skills_count, 3);

        assert_eq!(report.antigravity.global_mcp_servers, vec!["omnia".to_string()]);
        assert_eq!(report.antigravity.plugins_total, 2);
        assert_eq!(report.antigravity.plugins_enabled, 1);
        assert_eq!(report.antigravity.plugins_disabled, 1);
        assert_eq!(report.antigravity.disabled_plugin_names, vec!["figma".to_string()]);
        assert_eq!(report.antigravity.global_skills_count, 9);
        assert!(report.antigravity.slash_skills_missing.is_empty());

        assert_eq!(report.parity_matrix.len(), 12);
        assert_eq!(report.parity_score, 100);
        assert!(report.gaps.is_empty());
    }

    #[test]
    fn probe_tri_target_bridge_detects_missing_home_and_v027_gaps_honestly() {
        let ws = make_temp_dir("empty_ws");
        let home = make_temp_dir("partial_home");
        let gem_cfg = home.0.join(".gemini").join("config");
        let af_dir = gem_cfg.join("plugins").join("agy-fast");
        fs::create_dir_all(&af_dir).expect("af");
        fs::write(af_dir.join("plugin.json"), r#"{"version":"0.27.0"}"#).expect("v027");

        let report = probe_tri_target_bridge_with_home(&ws.0, Some(&home.0));
        assert!(report.parity_score < 100);
        assert!(!report.gaps.is_empty());
        assert!(report
            .recommendations
            .iter()
            .any(|r| r.contains("0.28.0") || r.contains("mcp_config.json")));
    }

    #[test]
    fn probe_tri_target_bridge_never_reads_oauth_or_leaks_user_home() {
        let ws = make_temp_dir("sec_ws");
        let home = make_temp_dir("sec_home");
        seed_full_tri_target_fixture(&ws.0, &home.0);
        let af_dir = home.0.join(".gemini").join("config").join("plugins").join("agy-fast");
        fs::write(af_dir.join("accounts.json"), r#"{"secret":"should_not_appear"}"#).expect("acc");
        fs::write(
            home.0.join(".gemini").join("config").join("mcp_config.json"),
            r#"{"mcpServers":{"omnia":{"command":"omnia","env":{"API_KEY":"should_not_leak"}}}}"#,
        )
        .expect("mcp with env");

        let report = probe_tri_target_bridge_with_home(&ws.0, Some(&home.0));
        let json = serde_json::to_string(&report).expect("serialize");
        assert!(!json.contains("should_not_appear"));
        assert!(!json.contains("should_not_leak"));
        assert_eq!(report.agy_fast.plugin_dir_label, "<HOME>/.gemini/config/plugins/agy-fast");
    }

    #[test]
    fn verifiers_all_seven_pass_on_clean_skill_and_design_pack() {
        let root = make_temp_dir("clean_pack");
        let skill_dir = root.0.join("clean-skill");
        fs::create_dir_all(&skill_dir).expect("skill dir");
        fs::write(
            skill_dir.join("SKILL.md"),
            "---\nname: clean-skill\ndescription: Valid skill description\n---\n\n# Clean\n",
        )
        .expect("skill md");
        fs::write(
            root.0.join("tokens.css"),
            ":root {\n  --bg-canvas: #0E0F11;\n  --fg-primary: #F2F5FA;\n}\n@media (prefers-reduced-motion: reduce) {}\n:focus-visible { outline: 2px solid #F2A93B; }\n",
        )
        .expect("css");
        fs::write(
            root.0.join("lib.rs"),
            "pub fn ok_helper() -> u32 {\n    42\n}\n",
        )
        .expect("rs");

        let report = run_deterministic_verifiers(&root.0, &[]).expect("verify all");
        assert_eq!(report.status, "ok");
        assert!(report.passed);
        assert_eq!(report.total_checks, 7);
        assert_eq!(report.passed_checks, 7);
        assert_eq!(report.failed_checks, 0);
        assert_eq!(report.files_scanned, 3);
        assert!(report.findings.is_empty());
    }

    #[test]
    fn verifier_preservation_catches_bom_crlf_and_control_bytes() {
        let root = make_temp_dir("pres_fail");
        let bad = root.0.join("bad.txt");
        let mut content = vec![0xEFu8, 0xBB, 0xBF];
        content.extend_from_slice(b"hello\x0b\r\nworld");
        fs::write(&bad, content).expect("write bad");

        let report =
            run_deterministic_verifiers(&bad, &["preservation".to_string()]).expect("run pres");
        assert!(!report.passed);
        assert_eq!(report.failed_checks, 1);
        assert!(report.findings.len() >= 3);
    }

    #[test]
    fn verifier_contrast_delegates_and_catches_wcag_failures() {
        let root = make_temp_dir("contrast_fail");
        let css = root.0.join("bad.css");
        fs::write(&css, ":root {\n  --bg-panel: #FFFFFF;\n  --text-faint: #AAAAAA;\n}\n")
            .expect("write css");

        let report = run_deterministic_verifiers(&css, &["contrast".to_string()]).expect("contrast");
        assert!(!report.passed);
        assert_eq!(report.failed_checks, 1);
        assert_eq!(report.findings[0].check, "contrast");
    }

    #[test]
    fn verifier_tokens_catches_oversized_skill_and_rules_files() {
        let root = make_temp_dir("tokens_fail");
        let skill_dir = root.0.join("huge-skill");
        fs::create_dir_all(&skill_dir).expect("dir");
        let big_skill = format!(
            "---\nname: huge-skill\ndescription: Ok\n---\n{}\n",
            "x".repeat(VERIFIER_SKILLS_MAX_BYTES + 128)
        );
        fs::write(skill_dir.join("SKILL.md"), big_skill).expect("big skill");
        let big_agents = format!("{}\n", "y".repeat(VERIFIER_RULES_MAX_BYTES + 128));
        fs::write(root.0.join("AGENTS.md"), big_agents).expect("big agents");

        let report = run_deterministic_verifiers(&root.0, &["tokens".to_string()]).expect("tokens");
        assert!(!report.passed);
        assert_eq!(report.results[0].count, 2);
    }

    #[test]
    fn verifier_secrets_catches_live_patterns_and_allows_synthetic_dummies() {
        let root = make_temp_dir("secrets_test");
        let live_prefix = concat!("AIza", "SyA1234567890abcdefghijKLMNOP");
        let dummy_prefix = concat!("AIza", "SyDummyFixture00000000000000");
        let file = root.0.join("sample.txt");
        fs::write(
            &file,
            format!("safe_dummy={dummy_prefix}\nreal_key={live_prefix}\n"),
        )
        .expect("write sample");

        let report = run_deterministic_verifiers(&file, &["secrets".to_string()]).expect("secrets");
        assert!(!report.passed);
        assert_eq!(report.findings.len(), 1);
        assert_eq!(report.findings[0].line, Some(2));
        assert!(!report.findings[0].message.contains(live_prefix));
    }

    #[test]
    fn verifier_skill_doctor_catches_slug_mismatch_brackets_and_todo() {
        let root = make_temp_dir("skill_doc_fail");
        let dir = root.0.join("real-slug");
        fs::create_dir_all(&dir).expect("dir");
        let todo = concat!("[", "TODO: fill]");
        fs::write(
            dir.join("SKILL.md"),
            format!("---\nname: wrong-slug\ndescription: Bad <tag>\n---\n{todo}\n"),
        )
        .expect("skill");

        let report =
            run_deterministic_verifiers(&dir, &["skill-doctor".to_string()]).expect("skill-doc");
        assert!(!report.passed);
        assert!(report.results[0].count >= 3);
    }

    #[test]
    fn verifier_slop_catches_unfinished_markers_in_non_test_code() {
        let root = make_temp_dir("slop_fail");
        let src = root.0.join("engine.rs");
        let line1 = concat!("// ... rest ", "unchanged");
        let line2 = concat!("fn wip() { ", "todo", "!(); }");
        fs::write(&src, format!("{line1}\n{line2}\n")).expect("write rs");

        let report = run_deterministic_verifiers(&src, &["slop".to_string()]).expect("slop");
        assert!(!report.passed);
        assert_eq!(report.findings.len(), 2);
    }

    #[test]
    fn verifier_slop_ignores_unit_test_files_and_cfg_test_blocks() {
        let root = make_temp_dir("slop_tests_ok");
        let unit = root.0.join("widget_test.rs");
        let todo_call = concat!("todo", "!()");
        fs::write(&unit, format!("fn fixture() {{ let _ = stringify!({todo_call}); }}\n"))
            .expect("write test");

        let report = run_deterministic_verifiers(&unit, &["slop".to_string()]).expect("slop");
        assert!(report.passed);
    }

    #[test]
    fn verifier_hygiene_catches_trailing_ws_and_personal_home_paths() {
        let root = make_temp_dir("hyg_fail");
        let doc = root.0.join("notes.md");
        let fake_personal_user = concat!("alice", "_dev");
        fs::write(
            &doc,
            format!(
                "clean line\ntrailing   \npath=C:\\Users\\{fake_personal_user}\\docs\nok_demo=C:\\Users\\demo\\docs\n"
            ),
        )
        .expect("write notes");

        let report = run_deterministic_verifiers(&doc, &["hygiene".to_string()]).expect("hygiene");
        assert!(!report.passed);
        assert_eq!(report.findings.len(), 2);
        assert_eq!(report.findings[0].line, Some(2));
        assert_eq!(report.findings[1].line, Some(3));
    }

    #[test]
    fn verifiers_reject_forbidden_unc_device_oauth_and_reserved_paths() {
        let blocked = [
            "",
            r"\\server\share\repo",
            r"\\?\UNC\server\share\repo",
            r"\\.\PhysicalDrive0",
            "CON",
            "NUL.txt",
            r"C:\safe\file.txt:ads",
            r"C:\safe\.env",
            r"C:\safe\secret.key",
            r"C:\safe\cert.pem",
            r"C:\Users\demo\.gemini\oauth_creds.json",
            r"C:\Users\demo\.gemini\accounts.json",
            r"C:\Users\demo\state.vscdb",
        ];
        for p in blocked {
            let res = run_deterministic_verifiers(Path::new(p), &[]);
            assert!(
                res.is_err(),
                "expected forbidden_path error for `{p}`"
            );
            let err = res.expect_err("err");
            assert!(
                err.starts_with("forbidden_path:"),
                "expected `forbidden_path:` prefix for `{p}`, got `{err}`"
            );
        }
    }

    #[test]
    fn verifiers_reject_unknown_check_name_cleanly() {
        let root = make_temp_dir("bad_check");
        fs::write(root.0.join("a.txt"), "ok\n").expect("write");
        let err = run_deterministic_verifiers(&root.0, &["nonexistent".to_string()])
            .expect_err("unknown check");
        assert!(err.contains("Unknown verifier check"));
    }
}
