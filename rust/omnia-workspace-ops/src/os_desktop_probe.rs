//! Pure-Rust Read-Only OS/Desktop/Browser/Computer-Use Telemetry Probe and
//! Design System / WCAG 2.2 AA/AAA Token Auditor (`#618`, Omnia v5.4.0).
//!
//! Safety and privacy guarantees:
//! - `0` `unsafe` blocks (`#![deny(unsafe_code)]` compliant in crate root).
//! - `0` subprocess spawns and `0` outbound network calls.
//! - `0` screen capture, `0` keylogging, `0` browser profile / cookie / OAuth / `~/.gemini` reads.
//! - Redacts hostname and `CARGO_TARGET_DIR` / `PATH` user directories so personal paths never leak.
//! - Enforces pre-syscall guards against UNC `\\`, Win32 device prefixes `\\.\`, reserved DOS names
//!   (`CON`/`NUL`), `.env`/`.pem`/`.key` secrets, ADS `:`, symlinks/reparse points, and OAuth files.

use crate::path_guard::is_reparse_point_metadata;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::env;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Maximum file size read by [`audit_design_tokens_path`] (`4 MiB`).
pub const MAX_DESIGN_FILE_BYTES: usize = 4 * 1024 * 1024;
const MAX_CONTRAST_PAIRS_STORED: usize = 1024;
const MAX_EXTERNAL_CDN_URLS: usize = 32;

const SHELL_PROBE_TOOLS: &[&str] = &["pwsh", "git", "cargo", "rustc", "node", "python", "gh"];
const SAFETY_BOUNDARIES: &[&str] = &[
    "no_captcha_bypass",
    "no_oauth_read",
    "no_keylogging",
    "explicit_bounds_only",
];

// ============================================================================
// Part 1: OS, Desktop, Computer-Use & Browser Readiness Telemetry
// ============================================================================

/// Availability of a standard developer toolchain binary on `PATH` without leaking user paths.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShellToolCapability {
    pub tool: String,
    pub available: bool,
    pub exe_name: Option<String>,
}

/// System-wide installation presence of supported browser engines (system directories only).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserEngineStatus {
    pub id: String,
    pub name: String,
    pub installed: bool,
    pub scope: String,
}

/// Read-only desktop, UI Automation, ConPTY, WebView2, and DPI readiness posture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ComputerUseReadiness {
    pub uia_server_available: bool,
    pub webview2_runtime_present: bool,
    pub conpty_supported: bool,
    pub dpi_aware_manifest_present: bool,
    pub wayland_or_win32_backend: String,
    pub safety_boundaries: Vec<String>,
}

/// Build target isolation, sibling Omnia binary presence, and accessibility env hints.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryAndRuntimeHints {
    pub cargo_target_dir_configured: bool,
    pub cargo_target_dir_hint: String,
    pub omnia_native_exe_present: bool,
    pub omnia_studio_exe_present: bool,
    pub omnia_cli_exe_present: bool,
    pub active_theme_hint: String,
    pub reduced_motion_env_or_os: bool,
    pub high_contrast_hint: bool,
    pub target_layout_safe: bool,
}

/// Structured read-only OS, desktop, browser, and runtime readiness telemetry snapshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OsDesktopSnapshot {
    pub status: String,
    pub os_family: String,
    pub os_name: String,
    pub os_arch: String,
    pub hostname_redacted: String,
    pub cpu_logical_cores: usize,
    pub page_size_bytes: usize,
    pub cwd_drive_kind: String,
    pub workspace_valid: bool,
    pub workspace_is_reparse_point: bool,
    pub shell_capabilities: Vec<ShellToolCapability>,
    pub browser_engines_detected: Vec<BrowserEngineStatus>,
    pub computer_use_readiness: ComputerUseReadiness,
    pub memory_and_runtime_hints: MemoryAndRuntimeHints,
}

/// Collects a lawful, read-only OS, desktop, computer-use, and browser readiness snapshot.
#[must_use]
pub fn probe_os_desktop_snapshot(workspace: &Path) -> OsDesktopSnapshot {
    let raw_ws = workspace.to_string_lossy();
    let forbidden_reason = is_forbidden_probe_path(&raw_ws);
    let (workspace_valid, workspace_is_reparse_point, cwd_drive_kind) =
        if let Some(reason) = forbidden_reason {
            (false, false, reason.to_string())
        } else {
            inspect_workspace_drive_and_meta(workspace)
        };

    let cpu_logical_cores = std::thread::available_parallelism()
        .map(std::num::NonZeroUsize::get)
        .unwrap_or(1);

    let shell_capabilities = SHELL_PROBE_TOOLS
        .iter()
        .map(|tool| probe_shell_tool(tool))
        .collect();

    let browser_engines_detected = detect_system_browsers();

    let computer_use_readiness = ComputerUseReadiness {
        uia_server_available: detect_uia_available(),
        webview2_runtime_present: detect_webview2_runtime_present(),
        conpty_supported: detect_conpty_supported(),
        dpi_aware_manifest_present: detect_dpi_manifest_present(
            workspace,
            workspace_valid && !workspace_is_reparse_point,
        ),
        wayland_or_win32_backend: detect_display_backend(),
        safety_boundaries: SAFETY_BOUNDARIES
            .iter()
            .map(|s| (*s).to_string())
            .collect(),
    };

    let memory_and_runtime_hints = collect_memory_and_runtime_hints(workspace, workspace_valid);

    OsDesktopSnapshot {
        status: "ok".to_string(),
        os_family: env::consts::FAMILY.to_string(),
        os_name: env::consts::OS.to_string(),
        os_arch: env::consts::ARCH.to_string(),
        hostname_redacted: detect_redacted_hostname(),
        cpu_logical_cores,
        page_size_bytes: detect_page_size_bytes(),
        cwd_drive_kind,
        workspace_valid,
        workspace_is_reparse_point,
        shell_capabilities,
        browser_engines_detected,
        computer_use_readiness,
        memory_and_runtime_hints,
    }
}

fn inspect_workspace_drive_and_meta(workspace: &Path) -> (bool, bool, String) {
    let meta = match fs::symlink_metadata(workspace) {
        Ok(m) => m,
        Err(_) => return (false, false, classify_path_drive_kind(workspace)),
    };
    let is_reparse = is_reparse_point_metadata(&meta);
    if is_reparse {
        return (false, true, "reparse_point".to_string());
    }
    let valid = meta.is_dir();
    let drive_kind = classify_path_drive_kind(workspace);
    (valid, false, drive_kind)
}

fn classify_path_drive_kind(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "invalid".to_string();
    }
    if trimmed.starts_with(r"\\.\") || trimmed.starts_with(r"//./") {
        return "windows_device".to_string();
    }
    if trimmed.starts_with(r"\\?\UNC\")
        || trimmed.starts_with(r"//?/UNC/")
        || (trimmed.starts_with(r"\\") && !trimmed.starts_with(r"\\?\"))
        || trimmed.starts_with(r"//")
    {
        return "unc_network_share".to_string();
    }

    let stripped = if let Some(rest) = trimmed
        .strip_prefix(r"\\?\")
        .or_else(|| trimmed.strip_prefix(r"//?/"))
    {
        rest
    } else {
        trimmed
    };

    let bytes = stripped.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        let drive_upper = (bytes[0] as char).to_ascii_uppercase();
        let sys_drive = env::var("SystemDrive")
            .ok()
            .and_then(|d| d.trim().chars().next())
            .map(|c| c.to_ascii_uppercase())
            .unwrap_or('C');
        if drive_upper == sys_drive {
            return "system_drive".to_string();
        }
        return "secondary_local_drive".to_string();
    }

    if stripped.starts_with('/') {
        return "posix_filesystem".to_string();
    }
    "relative_path".to_string()
}

fn detect_redacted_hostname() -> String {
    let raw = env::var("COMPUTERNAME")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .or_else(|| env::var("HOSTNAME").ok().filter(|s| !s.trim().is_empty()))
        .or({
            #[cfg(not(windows))]
            {
                fs::read_to_string("/etc/hostname")
                    .ok()
                    .filter(|s| !s.trim().is_empty())
            }
            #[cfg(windows)]
            {
                None
            }
        });

    let Some(host) = raw else {
        return "redacted-unavailable".to_string();
    };
    let digest = Sha256::digest(host.trim().as_bytes());
    format!(
        "host-{:02x}{:02x}{:02x}{:02x}",
        digest[0], digest[1], digest[2], digest[3]
    )
}

fn detect_page_size_bytes() -> usize {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        return 16_384;
    }
    #[cfg(target_os = "linux")]
    {
        if let Ok(text) = fs::read_to_string("/proc/self/smaps") {
            for line in text.lines() {
                if let Some(rest) = line.strip_prefix("KernelPageSize:") {
                    if let Some(kb) = rest
                        .split_whitespace()
                        .next()
                        .and_then(|tok| tok.parse::<usize>().ok())
                    {
                        if kb > 0 {
                            return kb * 1024;
                        }
                    }
                }
            }
        }
    }
    4_096
}

fn probe_shell_tool(tool: &str) -> ShellToolCapability {
    let Some(path_os) = env::var_os("PATH") else {
        return ShellToolCapability {
            tool: tool.to_string(),
            available: false,
            exe_name: None,
        };
    };

    #[cfg(windows)]
    let exts: Vec<String> = {
        let raw_ext = env::var("PATHEXT")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| ".EXE;.CMD;.BAT;.COM".to_string());
        let mut list: Vec<String> = raw_ext
            .split(';')
            .map(str::trim)
            .filter(|s| s.starts_with('.'))
            .map(str::to_ascii_lowercase)
            .collect();
        if list.is_empty() {
            list = vec![".exe".into(), ".cmd".into(), ".bat".into(), ".com".into()];
        }
        list
    };

    for dir in env::split_paths(&path_os) {
        if dir.as_os_str().is_empty() {
            continue;
        }
        #[cfg(windows)]
        {
            for ext in &exts {
                let candidate_name = format!("{tool}{ext}");
                let candidate = dir.join(&candidate_name);
                if let Ok(meta) = fs::metadata(&candidate) {
                    if meta.is_file() && meta.len() > 0 {
                        return ShellToolCapability {
                            tool: tool.to_string(),
                            available: true,
                            exe_name: Some(candidate_name),
                        };
                    }
                }
            }
            if tool.contains('.') {
                let candidate = dir.join(tool);
                if let Ok(meta) = fs::metadata(&candidate) {
                    if meta.is_file() && meta.len() > 0 {
                        return ShellToolCapability {
                            tool: tool.to_string(),
                            available: true,
                            exe_name: Some(tool.to_string()),
                        };
                    }
                }
            }
        }
        #[cfg(not(windows))]
        {
            let candidate = dir.join(tool);
            if let Ok(meta) = fs::metadata(&candidate) {
                if meta.is_file() && meta.len() > 0 {
                    return ShellToolCapability {
                        tool: tool.to_string(),
                        available: true,
                        exe_name: Some(tool.to_string()),
                    };
                }
            }
        }
    }

    ShellToolCapability {
        tool: tool.to_string(),
        available: false,
        exe_name: None,
    }
}

fn system_program_roots() -> Vec<PathBuf> {
    let mut roots = Vec::new();
    #[cfg(windows)]
    {
        for (var, fallback) in [
            ("ProgramFiles(x86)", r"C:\Program Files (x86)"),
            ("ProgramFiles", r"C:\Program Files"),
        ] {
            let dir = env::var(var)
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| fallback.to_string());
            let pb = PathBuf::from(dir);
            if !roots.contains(&pb) {
                roots.push(pb);
            }
        }
    }
    #[cfg(not(windows))]
    {
        roots.push(PathBuf::from("/usr/bin"));
        roots.push(PathBuf::from("/usr/local/bin"));
        roots.push(PathBuf::from("/Applications"));
    }
    roots
}

#[cfg(windows)]
fn windows_system_root() -> PathBuf {
    let dir = env::var("SystemRoot")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| r"C:\Windows".to_string());
    PathBuf::from(dir)
}

fn detect_system_browsers() -> Vec<BrowserEngineStatus> {
    let roots = system_program_roots();
    #[cfg(windows)]
    {
        let specs: &[(&str, &str, &str)] = &[
            ("edge", "Microsoft Edge", r"Microsoft\Edge\Application\msedge.exe"),
            ("chrome", "Google Chrome", r"Google\Chrome\Application\chrome.exe"),
            ("firefox", "Mozilla Firefox", r"Mozilla Firefox\firefox.exe"),
            (
                "brave",
                "Brave Browser",
                r"BraveSoftware\Brave-Browser\Application\brave.exe",
            ),
            ("chromium", "Chromium", r"Chromium\Application\chrome.exe"),
        ];
        specs
            .iter()
            .map(|(id, name, rel)| {
                let installed = roots.iter().any(|r| {
                    let p = r.join(rel);
                    fs::metadata(&p)
                        .map(|m| m.is_file() && m.len() > 0)
                        .unwrap_or(false)
                });
                BrowserEngineStatus {
                    id: (*id).to_string(),
                    name: (*name).to_string(),
                    installed,
                    scope: "system_program_files".to_string(),
                }
            })
            .collect()
    }
    #[cfg(not(windows))]
    {
        let specs: &[(&str, &str, &[&str])] = &[
            (
                "edge",
                "Microsoft Edge",
                &[
                    "microsoft-edge",
                    "microsoft-edge-stable",
                    "Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
                ],
            ),
            (
                "chrome",
                "Google Chrome",
                &[
                    "google-chrome",
                    "google-chrome-stable",
                    "Google Chrome.app/Contents/MacOS/Google Chrome",
                ],
            ),
            (
                "firefox",
                "Mozilla Firefox",
                &["firefox", "Firefox.app/Contents/MacOS/firefox"],
            ),
            (
                "brave",
                "Brave Browser",
                &["brave-browser", "Brave Browser.app/Contents/MacOS/Brave Browser"],
            ),
            (
                "chromium",
                "Chromium",
                &["chromium", "chromium-browser", "Chromium.app/Contents/MacOS/Chromium"],
            ),
        ];
        specs
            .iter()
            .map(|(id, name, rels)| {
                let installed = roots.iter().any(|r| {
                    rels.iter().any(|rel| {
                        let p = r.join(rel);
                        fs::metadata(&p)
                            .map(|m| m.is_file() && m.len() > 0)
                            .unwrap_or(false)
                    })
                });
                BrowserEngineStatus {
                    id: (*id).to_string(),
                    name: (*name).to_string(),
                    installed,
                    scope: "system_path".to_string(),
                }
            })
            .collect()
    }
}

fn detect_uia_available() -> bool {
    #[cfg(windows)]
    {
        let dll = windows_system_root()
            .join("System32")
            .join("UIAutomationCore.dll");
        fs::metadata(&dll).map(|m| m.is_file()).unwrap_or(false)
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn detect_webview2_runtime_present() -> bool {
    #[cfg(windows)]
    {
        let contains_thorium = |p: &Path| {
            p.to_string_lossy()
                .to_ascii_lowercase()
                .contains("thorium")
        };
        for env_key in ["OMNIA_WEBVIEW2_RUNTIME", "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER"] {
            if let Ok(env_dir) = env::var(env_key) {
                let trimmed = env_dir.trim();
                if !trimmed.is_empty() && is_forbidden_probe_path(trimmed).is_none() {
                    let p = PathBuf::from(trimmed);
                    if !contains_thorium(&p) && p.join("msedgewebview2.exe").is_file() {
                        return true;
                    }
                }
            }
        }
        // Probe only system-level Program Files / System32 installs (never AppData user profiles).
        for root in system_program_roots() {
            let webview_app = root.join(r"Microsoft\EdgeWebView\Application");
            if let Ok(entries) = fs::read_dir(&webview_app) {
                for ent in entries.flatten() {
                    let ver_dir = ent.path();
                    if !contains_thorium(&ver_dir) && ver_dir.join("msedgewebview2.exe").is_file() {
                        return true;
                    }
                }
            }
        }
        let sys_wv = windows_system_root()
            .join(r"System32\Microsoft-Edge-WebView\msedgewebview2.exe");
        sys_wv.is_file()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

fn detect_conpty_supported() -> bool {
    #[cfg(windows)]
    {
        let sys32 = windows_system_root().join("System32");
        sys32.join("conhost.exe").is_file() || sys32.join("conpty.dll").is_file()
    }
    #[cfg(not(windows))]
    {
        Path::new("/dev/ptmx").exists()
    }
}

fn detect_dpi_manifest_present(workspace: &Path, workspace_valid: bool) -> bool {
    if workspace_valid && workspace.join("native").join("app.manifest").is_file() {
        return true;
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            if dir.join("omnia-native.exe.manifest").is_file() {
                return true;
            }
        }
    }
    false
}

fn detect_display_backend() -> String {
    #[cfg(windows)]
    {
        "win32_dwm_mica".to_string()
    }
    #[cfg(target_os = "macos")]
    {
        "cocoa_quartz".to_string()
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if env::var("WAYLAND_DISPLAY")
            .ok()
            .is_some_and(|v| !v.trim().is_empty())
        {
            "wayland".to_string()
        } else if env::var("DISPLAY")
            .ok()
            .is_some_and(|v| !v.trim().is_empty())
        {
            "x11".to_string()
        } else {
            "headless_tty".to_string()
        }
    }
}

fn collect_memory_and_runtime_hints(
    workspace: &Path,
    workspace_valid: bool,
) -> MemoryAndRuntimeHints {
    let raw_target = env::var("CARGO_TARGET_DIR")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());

    let (cargo_target_dir_configured, cargo_target_dir_hint, target_layout_safe, target_dir_pb) =
        match raw_target {
            None => (false, "unset".to_string(), true, None),
            Some(ref val) => {
                let p = PathBuf::from(val);
                let inside_ws = workspace_valid && is_path_inside_dir(&p, workspace);
                if inside_ws {
                    (
                        true,
                        "inside_workspace_warning".to_string(),
                        false,
                        Some(p),
                    )
                } else if !p.is_absolute() && !contains_personal_path_marker(val) && !val.contains("..") {
                    (true, format!("relative:{val}"), true, Some(p))
                } else {
                    (true, "external_configured".to_string(), true, Some(p))
                }
            }
        };

    let mut search_dirs: Vec<PathBuf> = Vec::new();
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            search_dirs.push(dir.to_path_buf());
        }
    }
    if let Some(ref td) = target_dir_pb {
        let td_raw = td.to_string_lossy();
        if is_forbidden_probe_path(&td_raw).is_none() {
            search_dirs.push(td.join("release"));
            search_dirs.push(td.join("debug"));
        }
    }
    #[cfg(windows)]
    {
        search_dirs.push(PathBuf::from(r"D:\OmniaData\build\omnia-rust-native-release"));
    }

    let exe_suffix = if cfg!(windows) { ".exe" } else { "" };
    let has_bin = |stem: &str| {
        let bin = format!("{stem}{exe_suffix}");
        search_dirs.iter().any(|dir| dir.join(&bin).is_file())
    };

    let active_theme_hint = env::var("OMNIA_THEME")
        .ok()
        .map(|s| {
            s.trim()
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .take(32)
                .collect::<String>()
                .to_ascii_lowercase()
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "obsidian".to_string());

    let reduced_motion_env_or_os = env_truthy("OMNIA_REDUCED_MOTION")
        || env_truthy("PREFERS_REDUCED_MOTION");
    let high_contrast_hint =
        env_truthy("OMNIA_HIGH_CONTRAST") || env_truthy("NO_COLOR");

    MemoryAndRuntimeHints {
        cargo_target_dir_configured,
        cargo_target_dir_hint,
        omnia_native_exe_present: has_bin("omnia-native"),
        omnia_studio_exe_present: has_bin("omnia-studio"),
        omnia_cli_exe_present: has_bin("omnia"),
        active_theme_hint,
        reduced_motion_env_or_os,
        high_contrast_hint,
        target_layout_safe,
    }
}

fn env_truthy(key: &str) -> bool {
    env::var(key)
        .ok()
        .is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
}

fn is_path_inside_dir(candidate: &Path, root: &Path) -> bool {
    let norm_cand = normalize_for_prefix(candidate);
    let norm_root = normalize_for_prefix(root);
    if norm_cand.is_empty() || norm_root.is_empty() {
        return false;
    }
    norm_cand == norm_root
        || norm_cand
            .strip_prefix(&norm_root)
            .is_some_and(|rest| rest.starts_with('/'))
}

fn normalize_for_prefix(p: &Path) -> String {
    let raw = fs::canonicalize(p)
        .unwrap_or_else(|_| p.to_path_buf())
        .to_string_lossy()
        .replace('\\', "/");
    let stripped = raw.strip_prefix("//?/").unwrap_or(&raw);
    stripped.trim_end_matches('/').to_ascii_lowercase()
}

fn contains_personal_path_marker(raw: &str) -> bool {
    let lower = raw.replace('\\', "/").to_ascii_lowercase();
    if lower.contains("/users/") || lower.contains("/home/") {
        return true;
    }
    for key in ["USERNAME", "USER"] {
        if let Ok(u) = env::var(key) {
            let trimmed = u.trim().to_ascii_lowercase();
            if trimmed.len() >= 3 && lower.contains(&trimmed) {
                return true;
            }
        }
    }
    false
}

// ============================================================================
// Part 2: Design System & WCAG 2.2 AA/AAA Token Auditor
// ============================================================================

/// Parsed color custom property / design token with WCAG 2.2 relative luminance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesignColorToken {
    pub scope: String,
    pub name: String,
    pub role: String,
    pub raw_value: String,
    pub hex: String,
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub alpha: f64,
    pub relative_luminance: f64,
}

/// Pairwise WCAG 2.2 contrast audit result between one foreground and one background token.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContrastPairResult {
    pub scope: String,
    pub foreground_token: String,
    pub background_token: String,
    pub foreground_hex: String,
    pub background_hex: String,
    pub contrast_ratio: f64,
    pub wcag_grade: String,
    pub passes_aa: bool,
    pub passes_aaa: bool,
    pub passes_aa_large_ui: bool,
}

/// Full WCAG 2.2 contrast, accessibility, and performance audit summary for CSS or JSON tokens.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesignAuditReport {
    pub status: String,
    pub source_name: String,
    pub input_format: String,
    pub tokens_parsed: usize,
    pub tokens: Vec<DesignColorToken>,
    pub contrast_pairs: Vec<ContrastPairResult>,
    pub aaa_count: usize,
    pub aa_count: usize,
    pub aa_large_ui_count: usize,
    pub fail_count: usize,
    pub worst_contrast_ratio: Option<f64>,
    pub backdrop_filter_count: usize,
    pub external_cdn_urls: Vec<String>,
    pub a11y_reduced_motion_supported: bool,
    pub a11y_focus_visible_supported: bool,
    pub design_score: u32,
    pub recommendations: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct RgbaColor {
    r: u8,
    g: u8,
    b: u8,
    a: f64,
}

impl RgbaColor {
    fn to_hex(self) -> String {
        if self.a >= 0.999 {
            format!("#{:02X}{:02X}{:02X}", self.r, self.g, self.b)
        } else {
            let a_byte = (self.a.clamp(0.0, 1.0) * 255.0).round() as u8;
            format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, a_byte)
        }
    }

    fn composite_over(self, bg: RgbaColor) -> (u8, u8, u8) {
        if self.a >= 0.999 {
            return (self.r, self.g, self.b);
        }
        let a = self.a.clamp(0.0, 1.0);
        let inv = 1.0 - a;
        let r = (a * f64::from(self.r) + inv * f64::from(bg.r))
            .round()
            .clamp(0.0, 255.0) as u8;
        let g = (a * f64::from(self.g) + inv * f64::from(bg.g))
            .round()
            .clamp(0.0, 255.0) as u8;
        let b = (a * f64::from(self.b) + inv * f64::from(bg.b))
            .round()
            .clamp(0.0, 255.0) as u8;
        (r, g, b)
    }
}

/// Computes exact WCAG 2.2 relative luminance (`0.0..=1.0`) using sRGB linearization (`0.04045`).
#[must_use]
pub fn srgb_relative_luminance(r: u8, g: u8, b: u8) -> f64 {
    fn linearize(channel: u8) -> f64 {
        let s = f64::from(channel) / 255.0;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    }
    0.2126 * linearize(r) + 0.7152 * linearize(g) + 0.0722 * linearize(b)
}

/// Computes exact WCAG 2.2 contrast ratio `(L1 + 0.05) / (L2 + 0.05)` (`1.0..=21.0`).
#[must_use]
pub fn wcag_contrast_ratio(lum_a: f64, lum_b: f64) -> f64 {
    let l1 = lum_a.max(lum_b).clamp(0.0, 1.0);
    let l2 = lum_a.min(lum_b).clamp(0.0, 1.0);
    (l1 + 0.05) / (l2 + 0.05)
}

/// Classifies a WCAG 2.2 contrast ratio into `AAA`, `AA`, `AA_LARGE_UI`, or `FAIL`.
#[must_use]
pub fn classify_wcag_grade(ratio: f64) -> &'static str {
    if ratio >= 7.0 {
        "AAA"
    } else if ratio >= 4.5 {
        "AA"
    } else if ratio >= 3.0 {
        "AA_LARGE_UI"
    } else {
        "FAIL"
    }
}

fn round3(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    (v * 1000.0).round() / 1000.0
}

/// Audits a CSS or JSON design token file from disk after running strict pre-syscall path guards.
pub fn audit_design_tokens_path(path: &Path) -> Result<DesignAuditReport, String> {
    let raw = path.to_string_lossy();
    if let Some(reason) = is_forbidden_design_path(&raw) {
        return Err(reason.to_string());
    }

    let meta = fs::symlink_metadata(path)
        .map_err(|e| format!("Cannot stat '{}': {e}", path.display()))?;
    if is_reparse_point_metadata(&meta) {
        return Err(format!(
            "Reparse point / symlink refused for security: '{}'",
            path.display()
        ));
    }
    if !meta.is_file() {
        return Err(format!("Path is not a regular file: '{}'", path.display()));
    }
    if meta.len() > MAX_DESIGN_FILE_BYTES as u64 {
        return Err(format!(
            "Design token file exceeds {} byte safety cap (actual {} bytes).",
            MAX_DESIGN_FILE_BYTES,
            meta.len()
        ));
    }

    if let Ok(canon) = fs::canonicalize(path) {
        let canon_str = canon.to_string_lossy();
        if let Some(reason) = is_forbidden_design_path(&canon_str) {
            return Err(reason.to_string());
        }
    }

    let file = File::open(path).map_err(|e| format!("Cannot open '{}': {e}", path.display()))?;
    let mut buf = Vec::with_capacity((meta.len() as usize).min(MAX_DESIGN_FILE_BYTES));
    file.take(MAX_DESIGN_FILE_BYTES as u64 + 1)
        .read_to_end(&mut buf)
        .map_err(|e| format!("Cannot read '{}': {e}", path.display()))?;
    if buf.len() > MAX_DESIGN_FILE_BYTES {
        return Err(format!(
            "Design token file exceeded {} byte read cap.",
            MAX_DESIGN_FILE_BYTES
        ));
    }

    let text = String::from_utf8(buf)
        .map_err(|_| "Design token file must be valid UTF-8 text.".to_string())?;
    let source_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("tokens")
        .to_string();
    Ok(audit_design_tokens_str(&source_name, &text))
}

/// Audits an in-memory CSS stylesheet or JSON design token payload for WCAG 2.2 & UI/UX quality.
#[must_use]
pub fn audit_design_tokens_str(name: &str, css_or_json: &str) -> DesignAuditReport {
    let trimmed = css_or_json.trim();
    let looks_json = name.to_ascii_lowercase().ends_with(".json")
        || trimmed.starts_with('{')
        || trimmed.starts_with('[');

    let (input_format, scoped_tokens, backdrop_filter_count, external_cdn_urls, a11y_reduced, a11y_focus) =
        if looks_json {
            if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
                let scoped = extract_json_scoped_tokens(&val);
                let cdns = scan_external_cdn_urls(trimmed);
                let lower = trimmed.to_ascii_lowercase();
                let reduced = lower.contains("prefers-reduced-motion")
                    || lower.contains("reducedmotion")
                    || lower.contains("reduced-motion");
                let focus = lower.contains(":focus-visible")
                    || lower.contains("focusvisible")
                    || lower.contains("focus-visible");
                ("json".to_string(), scoped, 0usize, cdns, reduced, focus)
            } else {
                audit_css_source(css_or_json)
            }
        } else {
            audit_css_source(css_or_json)
        };

    let (tokens, contrast_pairs, aaa_count, aa_count, aa_large_ui_count, fail_count, worst_ratio) =
        evaluate_scoped_tokens(&scoped_tokens);

    let mut recommendations = Vec::new();
    let mut score: i32 = if contrast_pairs.is_empty() { 65 } else { 100 };

    if contrast_pairs.is_empty() {
        recommendations.push(
            "No foreground/background token pairs found (--fg*/--text*/--ink*/--accent* vs --bg*/--surface*/--canvas*/--panel*).".to_string(),
        );
    }
    if fail_count > 0 {
        let penalty = (fail_count.min(10) as i32 * 15).min(45);
        score -= penalty;
        let sample_fails: Vec<String> = contrast_pairs
            .iter()
            .filter(|p| p.wcag_grade == "FAIL")
            .take(3)
            .map(|p| {
                format!(
                    "{} on {} ({:.2}:1)",
                    p.foreground_token, p.background_token, p.contrast_ratio
                )
            })
            .collect();
        recommendations.push(format!(
            "{} token pair(s) fail WCAG 3.0 minimum contrast (examples: {}).",
            fail_count,
            sample_fails.join(", ")
        ));
    }
    if aa_large_ui_count > 0 {
        let penalty = (aa_large_ui_count.min(10) as i32 * 4).min(20);
        score -= penalty;
        recommendations.push(format!(
            "{} pair(s) only reach AA_LARGE_UI (3.0..4.5); boost contrast >= 4.5 for body text.",
            aa_large_ui_count
        ));
    }
    if backdrop_filter_count > 0 {
        let penalty = (backdrop_filter_count.min(10) as i32 * 5).min(15);
        score -= penalty;
        recommendations.push(format!(
            "Detected {} backdrop-filter declaration(s); avoid blur compositing on low-VRAM / software WebView2.",
            backdrop_filter_count
        ));
    }
    if !external_cdn_urls.is_empty() {
        let penalty = (external_cdn_urls.len().min(10) as i32 * 5).min(15);
        score -= penalty;
        recommendations.push(format!(
            "Detected {} external CDN URL(s) ({}); bundle assets locally for strict offline CSP.",
            external_cdn_urls.len(),
            external_cdn_urls.first().map_or("", String::as_str)
        ));
    }
    if !a11y_reduced {
        score -= 10;
        recommendations.push(
            "Add `@media (prefers-reduced-motion: reduce)` handling for accessibility.".to_string(),
        );
    }
    if !a11y_focus {
        score -= 10;
        recommendations.push(
            "Add `:focus-visible` outlines for keyboard navigation accessibility.".to_string(),
        );
    }

    let design_score = score.clamp(0, 100) as u32;
    let status = if fail_count > 0 {
        "fail".to_string()
    } else if aa_large_ui_count > 0
        || backdrop_filter_count > 0
        || !external_cdn_urls.is_empty()
        || !a11y_reduced
        || !a11y_focus
        || contrast_pairs.is_empty()
    {
        "warning".to_string()
    } else {
        "ok".to_string()
    };

    DesignAuditReport {
        status,
        source_name: sanitize_source_name(name),
        input_format,
        tokens_parsed: tokens.len(),
        tokens,
        contrast_pairs,
        aaa_count,
        aa_count,
        aa_large_ui_count,
        fail_count,
        worst_contrast_ratio: worst_ratio.map(round3),
        backdrop_filter_count,
        external_cdn_urls,
        a11y_reduced_motion_supported: a11y_reduced,
        a11y_focus_visible_supported: a11y_focus,
        design_score,
        recommendations,
    }
}

fn sanitize_source_name(name: &str) -> String {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        "tokens".to_string()
    } else {
        Path::new(trimmed)
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("tokens")
            .to_string()
    }
}

fn is_forbidden_probe_path(raw: &str) -> Option<&'static str> {
    if raw.trim().is_empty() {
        return Some("invalid");
    }
    if raw.contains('\0') {
        return Some("forbidden_nul_byte");
    }
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with(r"\\.\") || lower.starts_with(r"//./") {
        return Some("windows_device");
    }
    if lower.starts_with(r"\\?\unc\")
        || lower.starts_with(r"//?/unc/")
        || (lower.starts_with(r"\\") && !lower.starts_with(r"\\?\"))
        || lower.starts_with(r"//")
    {
        return Some("unc_network_share");
    }
    is_forbidden_design_path(raw).map(|_| "forbidden_path_blocked")
}

fn is_forbidden_design_path(raw: &str) -> Option<&'static str> {
    if raw.trim().is_empty() {
        return Some("Path must not be empty.");
    }
    if raw.contains('\0') {
        return Some("NUL byte rejected in path.");
    }
    let lower = raw.to_ascii_lowercase();
    if lower.starts_with(r"\\?\unc\")
        || lower.starts_with(r"//?/unc/")
        || lower.starts_with(r"\\.\")
        || lower.starts_with(r"//./")
        || (lower.starts_with(r"\\") && !lower.starts_with(r"\\?\"))
        || lower.starts_with(r"//")
    {
        return Some("UNC network and Windows device prefixes are forbidden.");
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
    if slash_norm.starts_with("~/.gemini")
        || slash_norm.contains("/.gemini/")
        || slash_norm.ends_with("/.gemini")
        || (slash_norm.contains("/antigravity/")
            && (slash_norm.ends_with(".pb") || slash_norm.contains("oauth")))
        || slash_norm.contains("oauth_creds")
        || slash_norm.contains("credentials.json")
        || (slash_norm.contains("/user data/")
            && (slash_norm.contains("cookies") || slash_norm.contains("login data")))
        || slash_norm.ends_with("/state.vscdb")
    {
        return Some(
            "Sensitive credential, OAuth, cookie, or Antigravity state path blocked by policy.",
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

// ============================================================================
// CSS & JSON Scoped Extraction + Color Parsers
// ============================================================================

type ScopedRawTokens = BTreeMap<String, BTreeMap<String, String>>;

fn strip_css_comments(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let mut quote: Option<u8> = None;

    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            let ch_len = utf8_char_len(bytes, i);
            out.push_str(&input[i..i + ch_len]);
            if b == b'\\' && i + ch_len < bytes.len() {
                let next_len = utf8_char_len(bytes, i + ch_len);
                out.push_str(&input[i + ch_len..i + ch_len + next_len]);
                i += ch_len + next_len;
                continue;
            }
            if b == q {
                quote = None;
            }
            i += ch_len;
            continue;
        }

        if b == b'"' || b == b'\'' {
            quote = Some(b);
            out.push(b as char);
            i += 1;
            continue;
        }

        if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            i = if i + 1 < bytes.len() { i + 2 } else { bytes.len() };
            out.push(' ');
            continue;
        }

        let ch_len = utf8_char_len(bytes, i);
        out.push_str(&input[i..i + ch_len]);
        i += ch_len;
    }

    out
}

fn utf8_char_len(bytes: &[u8], idx: usize) -> usize {
    let b = bytes[idx];
    let width = if b < 0x80 {
        1
    } else if (b & 0xE0) == 0xC0 {
        2
    } else if (b & 0xF0) == 0xE0 {
        3
    } else {
        4
    };
    width.min(bytes.len().saturating_sub(idx)).max(1)
}

fn audit_css_source(
    css: &str,
) -> (
    String,
    ScopedRawTokens,
    usize,
    Vec<String>,
    bool,
    bool,
) {
    let stripped = strip_css_comments(css);
    let lower = stripped.to_ascii_lowercase();
    let a11y_reduced = lower.contains("prefers-reduced-motion");
    let a11y_focus = lower.contains(":focus-visible");
    let backdrop_filter_count = count_backdrop_filter(&stripped);
    let external_cdn_urls = scan_external_cdn_urls(&stripped);
    let scoped = parse_css_custom_properties(&stripped);
    (
        "css".to_string(),
        scoped,
        backdrop_filter_count,
        external_cdn_urls,
        a11y_reduced,
        a11y_focus,
    )
}

fn count_backdrop_filter(css: &str) -> usize {
    let lower = css.to_ascii_lowercase();
    let mut count = 0usize;
    for needle in ["-webkit-backdrop-filter", "backdrop-filter"] {
        let mut start = 0usize;
        while let Some(rel) = lower[start..].find(needle) {
            let pos = start + rel;
            let prev_ok = pos == 0
                || !matches!(
                    lower.as_bytes()[pos - 1],
                    b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_'
                );
            let after_pos = pos + needle.len();
            if prev_ok {
                let after = lower[after_pos..].trim_start();
                if let Some(after_colon) = after.strip_prefix(':') {
                    let val = after_colon
                        .split([';', '}'])
                        .next()
                        .unwrap_or("")
                        .trim();
                    if !val.is_empty() && !val.starts_with("none") {
                        count += 1;
                    }
                }
            }
            start = after_pos;
        }
    }
    count
}

fn scan_external_cdn_urls(text: &str) -> Vec<String> {
    const CDN_PATTERNS: &[&str] = &[
        "https://cdn.",
        "http://cdn.",
        "fonts.googleapis.com",
        "fonts.gstatic.com",
        "unpkg.com",
        "cdn.jsdelivr.net",
        "jsdelivr.net",
        "cdnjs.cloudflare.com",
        "esm.sh",
        "skypack.dev",
    ];
    let mut found = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() && found.len() < MAX_EXTERNAL_CDN_URLS {
        let rem = &text[i..];
        let scheme_pos = rem.find("https://").or_else(|| rem.find("http://"));
        let Some(rel) = scheme_pos else {
            break;
        };
        let url_start = i + rel;
        let tail = &text[url_start..];
        let url_len = tail
            .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ')' | '>' | ',' | ';'))
            .unwrap_or(tail.len());
        let candidate = &tail[..url_len];
        let cand_lower = candidate.to_ascii_lowercase();
        if CDN_PATTERNS.iter().any(|pat| cand_lower.contains(pat)) {
            let clean = sanitize_cdn_url(candidate);
            if !clean.is_empty() && !found.iter().any(|existing| existing == &clean) {
                found.push(clean);
            }
        }
        i = url_start + url_len.max(1);
    }
    found
}

fn sanitize_cdn_url(raw: &str) -> String {
    let Some((scheme, rest)) = raw.split_once("://") else {
        return String::new();
    };
    let (auth_and_path, _) = rest.split_once(['?', '#']).unwrap_or((rest, ""));
    let (authority, tail) = auth_and_path
        .find('/')
        .map_or((auth_and_path, ""), |idx| (&auth_and_path[..idx], &auth_and_path[idx..]));
    let clean_host = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    format!("{scheme}://{clean_host}{tail}")
}

fn parse_css_custom_properties(css: &str) -> ScopedRawTokens {
    let mut blocks: Vec<(String, BTreeMap<String, String>)> = Vec::new();
    let mut scope_stack: Vec<String> = Vec::new();
    let mut buf = String::new();
    let mut quote: Option<u8> = None;
    let bytes = css.as_bytes();
    let mut i = 0usize;

    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            let ch_len = utf8_char_len(bytes, i);
            buf.push_str(&css[i..i + ch_len]);
            if b == b'\\' && i + ch_len < bytes.len() {
                let next_len = utf8_char_len(bytes, i + ch_len);
                buf.push_str(&css[i + ch_len..i + ch_len + next_len]);
                i += ch_len + next_len;
                continue;
            }
            if b == q {
                quote = None;
            }
            i += ch_len;
            continue;
        }
        if b == b'"' || b == b'\'' {
            quote = Some(b);
            buf.push(b as char);
            i += 1;
            continue;
        }

        if b == b'{' {
            let sel = normalize_selector(&buf);
            scope_stack.push(sel);
            buf.clear();
            i += 1;
            continue;
        }
        if b == b'}' {
            let decl_text = std::mem::take(&mut buf);
            let scope = scope_stack
                .pop()
                .unwrap_or_else(|| "default".to_string());
            let mut props = BTreeMap::new();
            extract_declarations(&decl_text, &mut props);
            if !props.is_empty() {
                let full_scope = if scope_stack.is_empty() {
                    scope
                } else {
                    format!("{} {}", scope_stack.join(" "), scope)
                };
                blocks.push((full_scope, props));
            }
            i += 1;
            continue;
        }

        let ch_len = utf8_char_len(bytes, i);
        buf.push_str(&css[i..i + ch_len]);
        i += ch_len;
    }

    if !buf.trim().is_empty() {
        let mut props = BTreeMap::new();
        extract_declarations(&buf, &mut props);
        if !props.is_empty() {
            blocks.push(("default".to_string(), props));
        }
    }

    // Group into theme scopes when theme-specific selectors appear; otherwise merge cleanly.
    let has_theme_variants = blocks
        .iter()
        .any(|(sel, _)| extract_theme_label(sel).is_some());

    let mut grouped: ScopedRawTokens = BTreeMap::new();
    if !has_theme_variants {
        let entry = grouped.entry("default".to_string()).or_default();
        for (_, props) in blocks {
            for (k, v) in props {
                entry.insert(k, v);
            }
        }
        return grouped;
    }

    let mut base_defaults = BTreeMap::new();
    for (sel, props) in &blocks {
        if extract_theme_label(sel).is_none() || is_default_theme_selector(sel) {
            for (k, v) in props {
                base_defaults.insert(k.clone(), v.clone());
            }
        }
    }

    for (sel, props) in blocks {
        let theme_name = extract_theme_label(&sel).unwrap_or_else(|| "default".to_string());
        let entry = grouped
            .entry(theme_name)
            .or_insert_with(|| base_defaults.clone());
        for (k, v) in props {
            entry.insert(k, v);
        }
    }
    grouped
}

fn normalize_selector(raw: &str) -> String {
    raw.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_default_theme_selector(sel: &str) -> bool {
    let lower = sel.to_ascii_lowercase();
    lower == ":root" || lower == "html" || lower == ".omnia" || lower.contains(":root,")
}

fn extract_theme_label(sel: &str) -> Option<String> {
    let lower = sel.to_ascii_lowercase();
    if let Some(pos) = lower.find("data-theme") {
        let after = &lower[pos + "data-theme".len()..];
        let trimmed = after.trim_start_matches(['=', ' ', '"', '\'']);
        let name: String = trimmed
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
            .collect();
        if !name.is_empty() {
            return Some(format!("theme:{name}"));
        }
    }
    if lower.contains("prefers-color-scheme: light") || lower.contains("prefers-color-scheme:light")
    {
        return Some("theme:light".to_string());
    }
    if lower.contains("prefers-color-scheme: dark") || lower.contains("prefers-color-scheme:dark") {
        return Some("theme:dark".to_string());
    }
    for (needle, label) in [
        (".dark", "theme:dark"),
        (".light", "theme:light"),
        (".theme-dark", "theme:dark"),
        (".theme-light", "theme:light"),
    ] {
        if lower.contains(needle) {
            return Some(label.to_string());
        }
    }
    None
}

fn extract_declarations(block: &str, out: &mut BTreeMap<String, String>) {
    for stmt in block.split(';') {
        let trimmed = stmt.trim();
        if !trimmed.starts_with("--") {
            continue;
        }
        let Some((name, raw_val)) = trimmed.split_once(':') else {
            continue;
        };
        let prop_name = name.trim().to_string();
        let val = raw_val.trim();
        let val_clean = val
            .strip_suffix("!important")
            .or_else(|| val.strip_suffix("!IMPORTANT"))
            .unwrap_or(val)
            .trim();
        if !prop_name.is_empty() && !val_clean.is_empty() {
            out.insert(prop_name, val_clean.to_string());
        }
    }
}

fn extract_json_scoped_tokens(root: &Value) -> ScopedRawTokens {
    let mut grouped: ScopedRawTokens = BTreeMap::new();
    if let Some(obj) = root.as_object() {
        for group_key in ["themes", "modes"] {
            if let Some(Value::Object(themes_map)) = obj.get(group_key) {
                for (theme_name, theme_val) in themes_map {
                    let scope = format!("theme:{theme_name}");
                    let entry = grouped.entry(scope).or_default();
                    collect_json_tokens(theme_val, "", entry);
                }
            }
        }
        let default_entry = grouped.entry("default".to_string()).or_default();
        for (k, v) in obj {
            if k == "themes" || k == "modes" {
                continue;
            }
            collect_json_tokens(v, k, default_entry);
        }
        if default_entry.is_empty() && grouped.len() > 1 {
            grouped.remove("default");
        }
    }
    grouped
}

fn collect_json_tokens(val: &Value, prefix: &str, out: &mut BTreeMap<String, String>) {
    match val {
        Value::String(s) => {
            if !prefix.is_empty() {
                out.insert(prefix.to_string(), s.trim().to_string());
            }
        }
        Value::Object(map) => {
            if let Some(Value::String(v)) = map.get("$value").or_else(|| map.get("value")) {
                if !prefix.is_empty() {
                    out.insert(prefix.to_string(), v.trim().to_string());
                }
                return;
            }
            for (k, child) in map {
                if k.starts_with('$') {
                    continue;
                }
                let next = if prefix.is_empty() {
                    k.clone()
                } else {
                    format!("{prefix}.{k}")
                };
                collect_json_tokens(child, &next, out);
            }
        }
        _ => {}
    }
}

fn evaluate_scoped_tokens(
    scoped: &ScopedRawTokens,
) -> (
    Vec<DesignColorToken>,
    Vec<ContrastPairResult>,
    usize,
    usize,
    usize,
    usize,
    Option<f64>,
) {
    let mut all_tokens = Vec::new();
    let mut all_pairs = Vec::new();
    let mut aaa_count = 0usize;
    let mut aa_count = 0usize;
    let mut aa_large_ui_count = 0usize;
    let mut fail_count = 0usize;
    let mut worst_ratio: Option<f64> = None;

    for (scope, props) in scoped {
        let mut scope_fgs: Vec<(DesignColorToken, RgbaColor)> = Vec::new();
        let mut scope_bgs: Vec<(DesignColorToken, RgbaColor)> = Vec::new();

        for (name, raw_val) in props {
            let Some(rgba) = resolve_token_color(raw_val, props, 0) else {
                continue;
            };
            let role = classify_token_role(name, rgba.a);
            let lum = srgb_relative_luminance(rgba.r, rgba.g, rgba.b);
            let token = DesignColorToken {
                scope: scope.clone(),
                name: name.clone(),
                role: role.to_string(),
                raw_value: raw_val.clone(),
                hex: rgba.to_hex(),
                r: rgba.r,
                g: rgba.g,
                b: rgba.b,
                alpha: round3(rgba.a),
                relative_luminance: round3(lum),
            };
            if role == "foreground" {
                scope_fgs.push((token.clone(), rgba));
            } else if role == "background" {
                scope_bgs.push((token.clone(), rgba));
            }
            all_tokens.push(token);
        }

        for (fg_tok, fg_rgba) in &scope_fgs {
            for (bg_tok, bg_rgba) in &scope_bgs {
                let (cr, cg, cb) = fg_rgba.composite_over(*bg_rgba);
                let fg_lum = srgb_relative_luminance(cr, cg, cb);
                let bg_lum = srgb_relative_luminance(bg_rgba.r, bg_rgba.g, bg_rgba.b);
                let raw_ratio = wcag_contrast_ratio(fg_lum, bg_lum);
                let grade = classify_wcag_grade(raw_ratio);

                match grade {
                    "AAA" => aaa_count += 1,
                    "AA" => aa_count += 1,
                    "AA_LARGE_UI" => aa_large_ui_count += 1,
                    _ => fail_count += 1,
                }
                worst_ratio = Some(worst_ratio.map_or(raw_ratio, |w| w.min(raw_ratio)));

                if all_pairs.len() < MAX_CONTRAST_PAIRS_STORED {
                    all_pairs.push(ContrastPairResult {
                        scope: scope.clone(),
                        foreground_token: fg_tok.name.clone(),
                        background_token: bg_tok.name.clone(),
                        foreground_hex: fg_tok.hex.clone(),
                        background_hex: bg_tok.hex.clone(),
                        contrast_ratio: round3(raw_ratio),
                        wcag_grade: grade.to_string(),
                        passes_aa: raw_ratio >= 4.5,
                        passes_aaa: raw_ratio >= 7.0,
                        passes_aa_large_ui: raw_ratio >= 3.0,
                    });
                }
            }
        }
    }

    (
        all_tokens,
        all_pairs,
        aaa_count,
        aa_count,
        aa_large_ui_count,
        fail_count,
        worst_ratio,
    )
}

fn resolve_token_color(
    raw: &str,
    props: &BTreeMap<String, String>,
    depth: usize,
) -> Option<RgbaColor> {
    if depth > 8 {
        return None;
    }
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with("var(") && lower.ends_with(')') {
        let inner_raw = &trimmed[4..trimmed.len() - 1];
        let (var_name, fallback) = inner_raw
            .split_once(',')
            .map_or((inner_raw.trim(), None), |(a, b)| (a.trim(), Some(b.trim())));
        if let Some(target_val) = props.get(var_name) {
            if let Some(resolved) = resolve_token_color(target_val, props, depth + 1) {
                return Some(resolved);
            }
        }
        if let Some(fb) = fallback {
            return resolve_token_color(fb, props, depth + 1);
        }
        return None;
    }
    parse_css_color(trimmed)
}

fn classify_token_role(name: &str, alpha: f64) -> &'static str {
    let bare = name.trim().trim_start_matches("--").to_ascii_lowercase();
    let parts: Vec<&str> = bare.split(['.', '-', '_']).filter(|s| !s.is_empty()).collect();
    if parts.is_empty() {
        return "other";
    }
    let last = *parts.last().unwrap_or(&"");
    let has_tint_or_border_suffix = matches!(
        last,
        "dim" | "soft" | "line" | "glow" | "border" | "shadow" | "overlay" | "alpha"
    );
    if has_tint_or_border_suffix {
        return "other";
    }

    let is_bg = matches!(
        parts[0],
        "bg" | "background" | "surface" | "canvas" | "panel"
    ) || (parts.contains(&"bg") && !matches!(parts[0], "on" | "text" | "fg" | "ink"))
        || (parts.contains(&"surface") && !matches!(parts[0], "on"));

    if is_bg {
        if alpha < 0.95 {
            return "other";
        }
        return "background";
    }

    if parts[0] == "on" {
        return "other";
    }

    let is_fg = matches!(parts[0], "fg" | "foreground" | "text" | "ink" | "accent")
        || parts.contains(&"fg")
        || parts.contains(&"foreground")
        || parts.contains(&"ink")
        || (parts.contains(&"text") && last != "align" && last != "decoration")
        || (parts.contains(&"accent") && last != "bg");

    if is_fg {
        if alpha < 0.5 {
            return "other";
        }
        return "foreground";
    }

    "other"
}

fn parse_css_color(raw: &str) -> Option<RgbaColor> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(hex) = trimmed.strip_prefix('#') {
        return parse_hex_color(hex);
    }
    let lower = trimmed.to_ascii_lowercase();
    match lower.as_str() {
        "black" => return Some(RgbaColor { r: 0, g: 0, b: 0, a: 1.0 }),
        "white" => return Some(RgbaColor { r: 255, g: 255, b: 255, a: 1.0 }),
        "red" => return Some(RgbaColor { r: 255, g: 0, b: 0, a: 1.0 }),
        "green" => return Some(RgbaColor { r: 0, g: 128, b: 0, a: 1.0 }),
        "blue" => return Some(RgbaColor { r: 0, g: 0, b: 255, a: 1.0 }),
        "transparent" => return Some(RgbaColor { r: 0, g: 0, b: 0, a: 0.0 }),
        _ => {}
    }

    if let Some(args) = lower
        .strip_prefix("rgba(")
        .or_else(|| lower.strip_prefix("rgb("))
        .and_then(|s| s.strip_suffix(')'))
    {
        return parse_rgb_args(args);
    }

    if let Some(args) = lower
        .strip_prefix("hsla(")
        .or_else(|| lower.strip_prefix("hsl("))
        .and_then(|s| s.strip_suffix(')'))
    {
        return parse_hsl_args(args);
    }

    None
}

fn parse_hex_color(hex: &str) -> Option<RgbaColor> {
    let b = hex.as_bytes();
    let hex_val = |ch: u8| -> Option<u8> {
        match ch {
            b'0'..=b'9' => Some(ch - b'0'),
            b'a'..=b'f' => Some(ch - b'a' + 10),
            b'A'..=b'F' => Some(ch - b'A' + 10),
            _ => None,
        }
    };
    let pair = |hi: u8, lo: u8| -> Option<u8> { Some((hex_val(hi)? << 4) | hex_val(lo)?) };

    match b.len() {
        3 => Some(RgbaColor {
            r: hex_val(b[0])? * 17,
            g: hex_val(b[1])? * 17,
            b: hex_val(b[2])? * 17,
            a: 1.0,
        }),
        4 => Some(RgbaColor {
            r: hex_val(b[0])? * 17,
            g: hex_val(b[1])? * 17,
            b: hex_val(b[2])? * 17,
            a: f64::from(hex_val(b[3])? * 17) / 255.0,
        }),
        6 => Some(RgbaColor {
            r: pair(b[0], b[1])?,
            g: pair(b[2], b[3])?,
            b: pair(b[4], b[5])?,
            a: 1.0,
        }),
        8 => Some(RgbaColor {
            r: pair(b[0], b[1])?,
            g: pair(b[2], b[3])?,
            b: pair(b[4], b[5])?,
            a: f64::from(pair(b[6], b[7])?) / 255.0,
        }),
        _ => None,
    }
}

fn parse_rgb_args(args: &str) -> Option<RgbaColor> {
    let (channels_part, slash_alpha) = args
        .split_once('/')
        .map_or((args, None), |(c, a)| (c, Some(a.trim())));
    let parts: Vec<&str> = if channels_part.contains(',') {
        channels_part.split(',').map(str::trim).collect()
    } else {
        channels_part.split_whitespace().collect()
    };
    if parts.len() < 3 || parts.len() > 4 {
        return None;
    }

    let r = parse_rgb_channel(parts[0])?;
    let g = parse_rgb_channel(parts[1])?;
    let b = parse_rgb_channel(parts[2])?;
    let a = if let Some(sa) = slash_alpha {
        parse_alpha(sa)?
    } else if parts.len() == 4 {
        parse_alpha(parts[3])?
    } else {
        1.0
    };
    Some(RgbaColor { r, g, b, a })
}

fn parse_rgb_channel(tok: &str) -> Option<u8> {
    let t = tok.trim();
    if let Some(pct_str) = t.strip_suffix('%') {
        let pct = pct_str.trim().parse::<f64>().ok()?;
        if !pct.is_finite() {
            return None;
        }
        return Some((pct.clamp(0.0, 100.0) * 2.55).round() as u8);
    }
    let v = t.parse::<f64>().ok()?;
    if !v.is_finite() {
        return None;
    }
    Some(v.round().clamp(0.0, 255.0) as u8)
}

fn parse_hsl_args(args: &str) -> Option<RgbaColor> {
    let (channels_part, slash_alpha) = args
        .split_once('/')
        .map_or((args, None), |(c, a)| (c, Some(a.trim())));
    let parts: Vec<&str> = if channels_part.contains(',') {
        channels_part.split(',').map(str::trim).collect()
    } else {
        channels_part.split_whitespace().collect()
    };
    if parts.len() < 3 || parts.len() > 4 {
        return None;
    }

    let h = parse_hue_degrees(parts[0])?;
    let s = parse_percent(parts[1])? / 100.0;
    let l = parse_percent(parts[2])? / 100.0;
    let a = if let Some(sa) = slash_alpha {
        parse_alpha(sa)?
    } else if parts.len() == 4 {
        parse_alpha(parts[3])?
    } else {
        1.0
    };

    let (r, g, b) = hsl_to_srgb(h, s.clamp(0.0, 1.0), l.clamp(0.0, 1.0));
    Some(RgbaColor { r, g, b, a })
}

fn parse_hue_degrees(tok: &str) -> Option<f64> {
    let t = tok.trim();
    let deg = if let Some(s) = t.strip_suffix("deg") {
        s.trim().parse::<f64>().ok()?
    } else if let Some(s) = t.strip_suffix("turn") {
        s.trim().parse::<f64>().ok()? * 360.0
    } else if let Some(s) = t.strip_suffix("rad") {
        s.trim().parse::<f64>().ok()?.to_degrees()
    } else if let Some(s) = t.strip_suffix("grad") {
        s.trim().parse::<f64>().ok()? * 0.9
    } else {
        t.parse::<f64>().ok()?
    };
    if !deg.is_finite() {
        return None;
    }
    Some(deg.rem_euclid(360.0))
}

fn parse_percent(tok: &str) -> Option<f64> {
    let t = tok.trim();
    let num = t.strip_suffix('%').unwrap_or(t).trim().parse::<f64>().ok()?;
    if !num.is_finite() {
        return None;
    }
    Some(num.clamp(0.0, 100.0))
}

fn parse_alpha(tok: &str) -> Option<f64> {
    let t = tok.trim();
    if let Some(s) = t.strip_suffix('%') {
        let pct = s.trim().parse::<f64>().ok()?;
        return pct.is_finite().then(|| (pct / 100.0).clamp(0.0, 1.0));
    }
    let val = t.parse::<f64>().ok()?;
    val.is_finite().then(|| val.clamp(0.0, 1.0))
}

fn hsl_to_srgb(h: f64, s: f64, l: f64) -> (u8, u8, u8) {
    let channel = |n: f64| -> u8 {
        let k = (n + h / 30.0) % 12.0;
        let a = s * l.min(1.0 - l);
        let c = l - a * (-1.0_f64).max((k - 3.0).min(9.0 - k).min(1.0));
        (c * 255.0).round().clamp(0.0, 255.0) as u8
    };
    (channel(0.0), channel(8.0), channel(4.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_SEQ: AtomicU64 = AtomicU64::new(1);

    fn unique_temp_file(ext: &str) -> PathBuf {
        let n = TEST_SEQ.fetch_add(1, Ordering::Relaxed);
        std::env::temp_dir().join(format!(
            "omnia_os_design_test_{}_{}.{}",
            std::process::id(),
            n,
            ext
        ))
    }

    #[test]
    fn wcag_exact_luminance_and_black_white_contrast_is_21() {
        let lum_white = srgb_relative_luminance(255, 255, 255);
        let lum_black = srgb_relative_luminance(0, 0, 0);
        assert!((lum_white - 1.0).abs() < 1e-9);
        assert!(lum_black.abs() < 1e-9);

        let ratio = wcag_contrast_ratio(lum_white, lum_black);
        assert!((ratio - 21.0).abs() < 1e-6);
        assert_eq!(classify_wcag_grade(ratio), "AAA");
    }

    #[test]
    fn wcag_767676_on_ffffff_passes_aa_threshold() {
        let fg = srgb_relative_luminance(0x76, 0x76, 0x76);
        let bg = srgb_relative_luminance(0xFF, 0xFF, 0xFF);
        let ratio = wcag_contrast_ratio(fg, bg);
        assert!((4.5..4.6).contains(&ratio), "unexpected ratio {ratio}");
        assert_eq!(classify_wcag_grade(ratio), "AA");
    }

    #[test]
    fn wcag_aaaaaa_on_ffffff_fails_below_3() {
        let fg = srgb_relative_luminance(0xAA, 0xAA, 0xAA);
        let bg = srgb_relative_luminance(0xFF, 0xFF, 0xFF);
        let ratio = wcag_contrast_ratio(fg, bg);
        assert!(ratio < 3.0, "expected FAIL < 3.0, got {ratio}");
        assert_eq!(classify_wcag_grade(ratio), "FAIL");
    }

    #[test]
    fn wcag_aa_large_ui_band_classifies_between_3_and_4_5() {
        let css = r#"
            :root {
                --bg-canvas: #FFFFFF;
                --fg-large: #8A8A8A;
            }
            @media (prefers-reduced-motion: reduce) { * { transition: none; } }
            :focus-visible { outline: 2px solid #000; }
        "#;
        let report = audit_design_tokens_str("large.css", css);
        assert_eq!(report.aa_large_ui_count, 1);
        assert_eq!(report.fail_count, 0);
        assert_eq!(report.contrast_pairs[0].wcag_grade, "AA_LARGE_UI");
        assert!(report.contrast_pairs[0].passes_aa_large_ui);
        assert!(!report.contrast_pairs[0].passes_aa);
        assert_eq!(report.status, "warning");
    }

    #[test]
    fn css_parses_hex3_rgb_rgba_hsl_and_var_aliases() {
        let css = r#"
            :root {
                --bg-canvas: #FFF;
                --surface-panel: rgb(255 255 255);
                --fg-primary: #000;
                --text-hsl: hsl(240, 100%, 25%);
                --ink-alias: var(--fg-primary) !important;
                --accent-translucent: rgba(0, 0, 0, 0.90);
            }
            @media (prefers-reduced-motion: reduce) {}
            :focus-visible { outline: 2px solid var(--fg-primary); }
        "#;
        let report = audit_design_tokens_str("formats.css", css);
        assert_eq!(report.input_format, "css");
        assert_eq!(report.tokens_parsed, 6);
        assert_eq!(report.fail_count, 0);
        assert_eq!(report.contrast_pairs.len(), 8);
        assert_eq!(report.status, "ok");
        assert_eq!(report.design_score, 100);
    }

    #[test]
    fn css_comments_ignored_without_breaking_external_urls() {
        let css = r#"
            /* --fg-broken: #FFFFFF; backdrop-filter: blur(20px); */
            @import url("https://cdn.jsdelivr.net/npm/water.css@2/out/water.css");
            :root {
                --bg-main: #080A0F;
                --ink-main: #F2F5FA;
            }
            .card { backdrop-filter: none; }
        "#;
        let report = audit_design_tokens_str("comments.css", css);
        assert_eq!(report.backdrop_filter_count, 0);
        assert_eq!(report.external_cdn_urls.len(), 1);
        assert!(report.external_cdn_urls[0].contains("cdn.jsdelivr.net"));
        assert!(!report.tokens.iter().any(|t| t.name == "--fg-broken"));
    }

    #[test]
    fn css_multi_theme_blocks_do_not_cross_pair_light_and_dark() {
        let css = r#"
            :root[data-theme="obsidian"] {
                --bg-canvas: #080A0F;
                --ink-primary: #F2F5FA;
            }
            :root[data-theme="alabaster"] {
                --bg-canvas: #F6F5F0;
                --ink-primary: #11141C;
            }
            @media (prefers-reduced-motion: reduce) {}
            :focus-visible { outline: 2px solid currentColor; }
        "#;
        let report = audit_design_tokens_str("themes.css", css);
        assert_eq!(report.fail_count, 0);
        assert_eq!(report.aaa_count, 2);
        assert_eq!(report.contrast_pairs.len(), 2);
        assert_eq!(report.status, "ok");
    }

    #[test]
    fn json_design_tokens_flat_and_w3c_nested_audit_cleanly() {
        let json = r##"{
            "bg": { "canvas": { "$value": "#FFFFFF" } },
            "fg": { "primary": { "$value": "#111111" }, "faint": { "$value": "#AAAAAA" } },
            "a11y": { "prefers-reduced-motion": true, "focus-visible": true }
        }"##;
        let report = audit_design_tokens_str("tokens.json", json);
        assert_eq!(report.input_format, "json");
        assert_eq!(report.aaa_count, 1);
        assert_eq!(report.fail_count, 1);
        assert_eq!(report.status, "fail");
        assert!(report.a11y_reduced_motion_supported);
        assert!(report.a11y_focus_visible_supported);
        assert!(report.design_score < 100);
    }

    #[test]
    fn backdrop_filter_cdn_and_missing_a11y_reduce_score_and_add_recs() {
        let css = r#"
            @import url('https://fonts.googleapis.com/css2?family=Inter&display=swap');
            :root {
                --bg-panel: #FFFFFF;
                --text-muted: #AAAAAA;
            }
            .glass { backdrop-filter: blur(12px); -webkit-backdrop-filter: blur(12px); }
        "#;
        let report = audit_design_tokens_str("heavy.css", css);
        assert_eq!(report.fail_count, 1);
        assert_eq!(report.backdrop_filter_count, 2);
        assert_eq!(report.external_cdn_urls.len(), 1);
        assert!(!report.a11y_reduced_motion_supported);
        assert!(!report.a11y_focus_visible_supported);
        assert!(report.design_score <= 55);
        assert!(report.recommendations.len() >= 4);
    }

    #[test]
    fn audit_path_rejects_unc_devices_reserved_secrets_and_oauth() {
        let forbidden = [
            "",
            r"\\server\share\tokens.css",
            r"\\?\UNC\server\share\tokens.css",
            r"\\.\PhysicalDrive0",
            "CON",
            "NUL.css",
            r"C:\safe\dir\tokens.css:ads",
            r"C:\safe\dir\.env",
            r"C:\safe\dir\.env.local",
            r"C:\safe\dir\tls.pem",
            r"C:\safe\dir\private.key",
            r"C:\Users\demo\.gemini\oauth_creds.json",
            r"C:\Users\demo\AppData\Roaming\Antigravity\state.pb",
            r"C:\Users\demo\state.vscdb",
        ];
        for path_str in forbidden {
            assert!(
                audit_design_tokens_path(Path::new(path_str)).is_err(),
                "expected rejection for forbidden path `{path_str}`"
            );
        }
    }

    #[test]
    fn audit_path_reads_valid_temp_css_and_rejects_invalid_utf8() {
        let css_path = unique_temp_file("css");
        fs::write(
            &css_path,
            ":root { --bg: #0E0F11; --text-1: #EDEDEF; }\n@media (prefers-reduced-motion: reduce) {}\n:focus-visible { outline: 2px solid #F2A93B; }\n",
        )
        .expect("write temp css");
        let report = audit_design_tokens_path(&css_path).expect("valid temp css");
        let _ = fs::remove_file(&css_path);
        assert_eq!(report.status, "ok");
        assert_eq!(report.aaa_count, 1);
        assert_eq!(report.design_score, 100);

        let bin_path = unique_temp_file("css");
        fs::write(&bin_path, [0xFFu8, 0xFE, 0x00, 0x80]).expect("write invalid utf8");
        assert!(audit_design_tokens_path(&bin_path).is_err());
        let _ = fs::remove_file(&bin_path);
    }

    #[test]
    fn hsl_color4_and_negative_wrap_conversion_matches_srgb() {
        let css = r#"
            :root {
                --bg-surface: hsl(0 0% 100% / 1);
                --fg-blue: hsl(-120deg 100% 25%);
            }
            @media (prefers-reduced-motion: reduce) {}
            :focus-visible { outline: 1px solid #000; }
        "#;
        let report = audit_design_tokens_str("hsl4.css", css);
        assert_eq!(report.tokens.len(), 2);
        assert_eq!(report.contrast_pairs.len(), 1);
        assert!(report.contrast_pairs[0].passes_aaa);
    }

    #[test]
    fn probe_os_desktop_snapshot_reports_lawful_telemetry_without_leaks() {
        let tmp = std::env::temp_dir();
        let snap = probe_os_desktop_snapshot(&tmp);
        assert_eq!(snap.status, "ok");
        assert!(!snap.os_family.is_empty());
        assert!(!snap.os_arch.is_empty());
        assert!(snap.cpu_logical_cores >= 1);
        assert!(snap.page_size_bytes >= 4096);
        assert!(snap.workspace_valid);
        assert!(!snap.workspace_is_reparse_point);
        assert_eq!(snap.shell_capabilities.len(), 7);
        assert_eq!(snap.browser_engines_detected.len(), 5);
        assert_eq!(
            snap.computer_use_readiness.safety_boundaries,
            vec![
                "no_captcha_bypass",
                "no_oauth_read",
                "no_keylogging",
                "explicit_bounds_only"
            ]
        );
        let serialized = serde_json::to_string(&snap).expect("serialize snapshot");
        assert!(!serialized.contains(".gemini"));
        assert!(!serialized.contains("Login Data"));
        assert!(
            snap.hostname_redacted.starts_with("host-")
                || snap.hostname_redacted == "redacted-unavailable"
        );
    }

    #[test]
    fn probe_os_desktop_snapshot_blocks_forbidden_unc_and_device_paths() {
        let unc = probe_os_desktop_snapshot(Path::new(r"\\evil-server\share\repo"));
        assert!(!unc.workspace_valid);
        assert_eq!(unc.cwd_drive_kind, "unc_network_share");
        assert!(!unc.computer_use_readiness.dpi_aware_manifest_present);

        let dev = probe_os_desktop_snapshot(Path::new(r"\\.\PhysicalDrive0"));
        assert!(!dev.workspace_valid);
        assert_eq!(dev.cwd_drive_kind, "windows_device");
    }

    #[test]
    fn empty_tokens_input_reports_warning_gracefully_without_panics() {
        let report = audit_design_tokens_str("empty.css", "   /* empty */   ");
        assert_eq!(report.status, "warning");
        assert_eq!(report.tokens_parsed, 0);
        assert!(report.contrast_pairs.is_empty());
        assert!(report.worst_contrast_ratio.is_none());
        assert!(!report.recommendations.is_empty());
    }

    #[test]
    fn on_accent_tints_and_cdn_query_tokens_are_handled_safely() {
        let css = r#"
            @import url("https://cdn.example.com/lib.css?v=1&mode=test#frag");
            :root {
                --bg-canvas: #0E0F11;
                --accent: #F2A93B;
                --accent-dim: rgba(242, 169, 59, 0.14);
                --on-accent: #1B1203;
            }
            @media (prefers-reduced-motion: reduce) {}
            :focus-visible { outline: 2px solid var(--accent); }
        "#;
        let report = audit_design_tokens_str("safe.css", css);
        assert_eq!(report.contrast_pairs.len(), 1);
        assert_eq!(report.contrast_pairs[0].foreground_token, "--accent");
        assert!(report.contrast_pairs[0].passes_aaa);
        assert_eq!(
            report.external_cdn_urls,
            vec!["https://cdn.example.com/lib.css".to_string()]
        );
    }
}
