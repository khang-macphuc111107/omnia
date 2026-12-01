//! Win32 Native Windows 11 Desktop App Host (`omnia-desktop.exe` / `omnia-native --studio`).
//!
//! Launches a crisp, zero-flash Windows 11 native desktop window
//! (theme-synchronized DWM caption/text/border, Mica backdrop, WebView2
//! app-mode chrome) with automatic JobObject-managed `omnia-studio.exe` +
//! `omnia-runtime.exe` sidecars so closing the desktop window cleanly shuts down
//! any servers it started.

use std::cell::RefCell;
use std::net::{SocketAddr, TcpStream};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::rc::Rc;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use webview2_com::Microsoft::Web::WebView2::Win32::{
    CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2, ICoreWebView2Controller,
    ICoreWebView2Controller2, COREWEBVIEW2_COLOR,
};
use webview2_com::{
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    WebMessageReceivedEventHandler,
};
use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{E_POINTER, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMSBT_MAINWINDOW, DWMWCP_ROUND, DWMWA_BORDER_COLOR,
    DWMWA_CAPTION_COLOR, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_TEXT_COLOR,
    DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
};
use windows::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, FillRect, InvalidateRect, UpdateWindow, HBRUSH, HDC,
};
use windows::Win32::System::Com::{
    CoInitializeEx, CoTaskMemFree, CoUninitialize, COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetClientRect, GetMessageW,
    GetWindowLongPtrW, KillTimer, LoadCursorW, PostQuitMessage, RegisterClassExW,
    SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, ShowWindow, TranslateMessage,
    CREATESTRUCTW, GWLP_USERDATA, IDC_ARROW, MSG, SWP_NOACTIVATE, SWP_NOZORDER, SW_SHOW,
    WM_CREATE, WM_DESTROY, WM_DPICHANGED, WM_ERASEBKGND, WM_NCDESTROY, WM_SIZE, WM_TIMER,
    WNDCLASSEXW, WS_CLIPCHILDREN, WS_OVERLAPPEDWINDOW,
};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation,
    SetInformationJobObject, JOBOBJECT_EXTENDED_LIMIT_INFORMATION,
    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};

use crate::cli::CliError;
use crate::dpi::{
    ensure_per_monitor_v2_dpi_awareness, primary_work_area, scale_px, system_dpi,
    window_work_area,
};
use omnia_storage::StoreError;

const STUDIO_HOST_CLASS: &str = "OmniaNativeStudioMicaHost";
const SMOKE_EXIT_TIMER_ID: usize = 0x5150;
const DEFAULT_DESKTOP_URL: &str = "http://127.0.0.1:8787";
const DEFAULT_RUNTIME_ADDR: &str = "127.0.0.1:8790";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

// Win32 COLORREF (`0x00BBGGRR`) palette table matching §2.2 `--bg-rail`, `--ink-primary`, `--border-strong`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ThemePaletteColorref {
    pub bg_colorref: u32,
    pub text_colorref: u32,
    pub border_colorref: u32,
    pub dark_mode: i32,
    pub webview_r: u8,
    pub webview_g: u8,
    pub webview_b: u8,
}

impl ThemePaletteColorref {
    pub const OBSIDIAN: Self = Self {
        bg_colorref: 0x0012_0F0E,     // #0E0F12
        text_colorref: 0x00F9_F5F3,   // #F3F5F9
        border_colorref: 0x0045_352F, // #2F3545
        dark_mode: 1,
        webview_r: 0x0E,
        webview_g: 0x0F,
        webview_b: 0x12,
    };

    pub const TITANIUM: Self = Self {
        bg_colorref: 0x001C_1715,     // #15171C
        text_colorref: 0x00F9_F5F3,   // #F3F5F9
        border_colorref: 0x0050_4039, // #394050
        dark_mode: 1,
        webview_r: 0x15,
        webview_g: 0x17,
        webview_b: 0x1C,
    };

    pub const ALABASTER: Self = Self {
        bg_colorref: 0x00EA_F0F2,     // #F2F0EA
        text_colorref: 0x001C_1411,   // #11141C
        border_colorref: 0x00BC_C6CA, // #CAC6BC
        dark_mode: 0,
        webview_r: 0xF2,
        webview_g: 0xF0,
        webview_b: 0xEA,
    };

    pub const BLUEPRINT: Self = Self {
        bg_colorref: 0x001B_110B,     // #0B111B
        text_colorref: 0x00FF_F5ED,   // #EDF5FF
        border_colorref: 0x0060_402C, // #2C4060
        dark_mode: 1,
        webview_r: 0x0B,
        webview_g: 0x11,
        webview_b: 0x1B,
    };

    #[must_use]
    pub fn for_theme(theme: &str) -> Self {
        match theme.trim().to_ascii_lowercase().as_str() {
            "titanium" => Self::TITANIUM,
            "alabaster" | "light" => Self::ALABASTER,
            "blueprint" => Self::BLUEPRINT,
            _ => Self::OBSIDIAN,
        }
    }

    #[must_use]
    pub const fn webview_color(self) -> COREWEBVIEW2_COLOR {
        COREWEBVIEW2_COLOR {
            A: 255,
            R: self.webview_r,
            G: self.webview_g,
            B: self.webview_b,
        }
    }
}

fn parse_theme_sync_message(raw_json: &str) -> Option<String> {
    let val: serde_json::Value = serde_json::from_str(raw_json).ok()?;
    let obj = match val {
        serde_json::Value::Object(map) => serde_json::Value::Object(map),
        serde_json::Value::String(inner) => serde_json::from_str(&inner).ok()?,
        _ => return None,
    };
    if obj.get("type").and_then(|v| v.as_str()) != Some("omnia:theme-sync") {
        return None;
    }
    obj.get("theme")
        .and_then(|v| v.as_str())
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StudioHostOptions {
    pub url: String,
    pub session_db: Option<PathBuf>,
    pub smoke_exit_ms: Option<u64>,
    pub no_autostart: bool,
}

/// Parse `--studio` host arguments while keeping legacy `parse_session_db_args` untouched.
pub fn parse_studio_args(args: &[String]) -> Result<StudioHostOptions, CliError> {
    parse_host_args_inner(args, true)
}

fn parse_host_args_inner(
    args: &[String],
    require_studio_flag: bool,
) -> Result<StudioHostOptions, CliError> {
    let mut url: Option<String> = None;
    let mut session_db: Option<PathBuf> = None;
    let mut smoke_exit_ms: Option<u64> = None;
    let mut saw_studio = !require_studio_flag;
    let mut no_autostart = false;

    let mut i = 0usize;
    while i < args.len() {
        let arg = args[i].as_str();
        match arg {
            "--studio" => {
                saw_studio = true;
                i += 1;
            }
            "--no-autostart" => {
                no_autostart = true;
                i += 1;
            }
            "--url" => {
                let val = args
                    .get(i + 1)
                    .map(|s| s.trim())
                    .filter(|s| !s.is_empty())
                    .ok_or_else(|| CliError::new("invalid_cli_args", "Missing value for --url"))?;
                if !(val.starts_with("http://127.0.0.1:")
                    || val.starts_with("http://localhost:")
                    || val.starts_with("https://localhost:"))
                {
                    return Err(CliError::new(
                        "invalid_studio_url",
                        "Studio host --url must point to a local loopback URL",
                    ));
                }
                url = Some(val.to_string());
                i += 2;
            }
            "--session-db" => {
                let val = args.get(i + 1).ok_or_else(|| {
                    CliError::new("invalid_cli_args", "Missing path for --session-db")
                })?;
                let p = PathBuf::from(val);
                if !p.is_absolute() {
                    return Err(CliError::new(
                        "invalid_cli_args",
                        "--session-db path must be absolute",
                    ));
                }
                session_db = Some(p);
                i += 2;
            }
            "--smoke-exit-ms" => {
                let raw = args.get(i + 1).ok_or_else(|| {
                    CliError::new("invalid_cli_args", "Missing integer for --smoke-exit-ms")
                })?;
                let ms = raw.parse::<u64>().map_err(|_| {
                    CliError::new("invalid_cli_args", "Invalid --smoke-exit-ms integer")
                })?;
                smoke_exit_ms = Some(ms.clamp(50, 60_000));
                i += 2;
            }
            _ => {
                return Err(CliError::new(
                    "invalid_cli_args",
                    format!("Unknown --studio argument: {arg}"),
                ));
            }
        }
    }

    if !saw_studio {
        return Err(CliError::new("invalid_cli_args", "--studio flag required"));
    }

    let resolved_url = url
        .or_else(|| {
            std::env::var("OMNIA_STUDIO_URL")
                .ok()
                .filter(|s| !s.trim().is_empty())
        })
        .unwrap_or_else(|| DEFAULT_DESKTOP_URL.to_string());

    Ok(StudioHostOptions {
        url: resolved_url,
        session_db,
        smoke_exit_ms,
        no_autostart,
    })
}

fn contains_thorium(p: &Path) -> bool {
    p.to_string_lossy().to_ascii_lowercase().contains("thorium")
}

/// Probe non-Thorium WebView2 runtimes via env override, `LOCALAPPDATA`, `ProgramFiles`, and System32.
pub fn resolve_webview2_browser_folder() -> Option<PathBuf> {
    for env_key in ["OMNIA_WEBVIEW2_RUNTIME", "WEBVIEW2_BROWSER_EXECUTABLE_FOLDER"] {
        if let Ok(env_dir) = std::env::var(env_key) {
            let trimmed = env_dir.trim();
            if !trimmed.is_empty() {
                let p = PathBuf::from(trimmed);
                if !contains_thorium(&p) && p.join("msedgewebview2.exe").is_file() {
                    return Some(p);
                }
            }
        }
    }

    let mut candidates: Vec<PathBuf> = Vec::new();
    let mut dynamic_dirs: Vec<PathBuf> = Vec::new();

    if let Ok(local_app) = std::env::var("LOCALAPPDATA") {
        let edge_core = PathBuf::from(&local_app).join(r"Microsoft\EdgeCore");
        if let Ok(entries) = std::fs::read_dir(&edge_core) {
            for ent in entries.flatten() {
                dynamic_dirs.push(ent.path());
            }
        }
    }

    let pf_x86 = std::env::var("ProgramFiles(x86)")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files (x86)"));
    let pf_64 = std::env::var("ProgramFiles")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Program Files"));

    for root in [pf_x86, pf_64] {
        let webview_app = root.join(r"Microsoft\EdgeWebView\Application");
        if let Ok(entries) = std::fs::read_dir(&webview_app) {
            for ent in entries.flatten() {
                dynamic_dirs.push(ent.path());
            }
        }
    }

    dynamic_dirs.sort_by(|a, b| b.file_name().cmp(&a.file_name()));
    candidates.extend(dynamic_dirs);

    let system_root = std::env::var("SystemRoot")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    candidates.push(system_root.join(r"System32\Microsoft-Edge-WebView"));

    candidates
        .into_iter()
        .find(|dir| !contains_thorium(dir) && dir.join("msedgewebview2.exe").is_file())
}

/// Keep WebView2 user-data outside the `D:\Omnia` repository tree (`DOD-06`).
pub fn resolve_webview2_user_data_dir() -> PathBuf {
    let omnia_data = Path::new(r"D:\OmniaData");
    if omnia_data.is_dir() {
        omnia_data.join("tmp").join("omnia-webview2")
    } else {
        std::env::temp_dir().join("omnia-webview2")
    }
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn parse_loopback_port(url: &str) -> Option<u16> {
    let stripped = url
        .strip_prefix("http://127.0.0.1:")
        .or_else(|| url.strip_prefix("http://localhost:"))
        .or_else(|| url.strip_prefix("https://localhost:"))?;
    let port_str = stripped.split(['/', '?', '#']).next()?;
    port_str.parse::<u16>().ok()
}

fn is_port_listening(port: u16) -> bool {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    TcpStream::connect_timeout(&addr, Duration::from_millis(160)).is_ok()
}

fn find_sibling_binary(name: &str) -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let cand = dir.join(name);
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    let staged = Path::new(r"D:\OmniaData\build\omnia-rust-native-release").join(name);
    if staged.is_file() {
        return Some(staged);
    }
    let workspace_bin = Path::new(r"D:\OmniaData\build\omnia-rust-workspace\release").join(name);
    if workspace_bin.is_file() {
        return Some(workspace_bin);
    }
    None
}

fn resolve_default_workspace_dir() -> PathBuf {
    let omnia_repo = Path::new(r"D:\Omnia");
    if omnia_repo.join("Cargo.toml").is_file() {
        return omnia_repo.to_path_buf();
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}

struct ManagedSidecars {
    job: HANDLE,
    children: Vec<Child>,
}

impl ManagedSidecars {
    fn ensure_running(studio_url: &str) -> Self {
        // SAFETY: Create a Win32 JobObject configured with KILL_ON_JOB_CLOSE so
        // any managed sidecars exit cleanly the instant the desktop window closes.
        let job = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if !job.is_null() {
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            unsafe {
                let _ = SetInformationJobObject(
                    job,
                    JobObjectExtendedLimitInformation,
                    &raw const info as *const _,
                    core::mem::size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
                );
            }
        }

        let mut mgr = Self {
            job,
            children: Vec::new(),
        };

        let Some(studio_port) = parse_loopback_port(studio_url) else {
            return mgr;
        };

        let ws_dir = resolve_default_workspace_dir();

        // 1. Ensure omnia-runtime sidecar is listening on 8790 if available
        let runtime_port: u16 = DEFAULT_RUNTIME_ADDR
            .rsplit(':')
            .next()
            .and_then(|s| s.parse().ok())
            .unwrap_or(8790);
        if !is_port_listening(runtime_port) {
            if let Some(rt_exe) = find_sibling_binary("omnia-runtime.exe") {
                if let Ok(child) = Command::new(rt_exe)
                    .current_dir(&ws_dir)
                    .creation_flags(CREATE_NO_WINDOW)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                {
                    mgr.attach(child);
                }
            }
        }

        // 2. Ensure omnia-studio is listening on target studio_port
        if !is_port_listening(studio_port) {
            if let Some(studio_exe) = find_sibling_binary("omnia-studio.exe") {
                if let Ok(child) = Command::new(studio_exe)
                    .args([
                        "--port",
                        &studio_port.to_string(),
                        "--runtime-url",
                        &format!("http://{DEFAULT_RUNTIME_ADDR}"),
                    ])
                    .current_dir(&ws_dir)
                    .creation_flags(CREATE_NO_WINDOW)
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn()
                {
                    mgr.attach(child);
                    let deadline = Instant::now() + Duration::from_secs(8);
                    while Instant::now() < deadline {
                        if is_port_listening(studio_port) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(75));
                    }
                }
            }
        }

        mgr
    }

    fn attach(&mut self, child: Child) {
        if !self.job.is_null() {
            // SAFETY: Assign valid child process handle to our JobObject.
            unsafe {
                let _ = AssignProcessToJobObject(self.job, child.as_raw_handle() as HANDLE);
            }
        }
        self.children.push(child);
    }
}

impl Drop for ManagedSidecars {
    fn drop(&mut self) {
        for child in &mut self.children {
            let _ = child.kill();
            let _ = child.wait();
        }
        if !self.job.is_null() {
            // SAFETY: Close JobObject handle created by `CreateJobObjectW`.
            unsafe {
                let _ = CloseHandle(self.job);
            }
        }
    }
}

fn apply_dwm_theme(hwnd: HWND, palette: ThemePaletteColorref) {
    let dark_mode: i32 = palette.dark_mode;
    let caption_color: u32 = palette.bg_colorref;
    let text_color: u32 = palette.text_colorref;
    let border_color: u32 = palette.border_colorref;
    // SAFETY: Apply Windows 11 Dark/Light Mode and theme-synchronized DWM caption, text, and border.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &raw const dark_mode as *const _,
            core::mem::size_of::<i32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_CAPTION_COLOR,
            &raw const caption_color as *const _,
            core::mem::size_of::<u32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_TEXT_COLOR,
            &raw const text_color as *const _,
            core::mem::size_of::<u32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_BORDER_COLOR,
            &raw const border_color as *const _,
            core::mem::size_of::<u32>() as u32,
        );
    }
}

fn apply_runtime_theme_sync(hwnd: HWND, theme: &str) {
    let palette = ThemePaletteColorref::for_theme(theme);
    apply_dwm_theme(hwnd, palette);
    unsafe {
        let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut HostWindowState;
        if !ptr.is_null() {
            let new_brush = CreateSolidBrush(windows::Win32::Foundation::COLORREF(palette.bg_colorref));
            if !new_brush.is_invalid() {
                let old_brush = (*ptr).bg_brush;
                (*ptr).bg_brush = new_brush;
                if !old_brush.is_invalid() {
                    let _ = DeleteObject(old_brush.into());
                }
            }
            if let Some(ref ctrl) = *(*ptr).controller.borrow() {
                if let Ok(ctrl2) = ctrl.cast::<ICoreWebView2Controller2>() {
                    let _ = ctrl2.SetDefaultBackgroundColor(palette.webview_color());
                }
            }
        }
        let _ = InvalidateRect(Some(hwnd), None, true);
    }
}

fn configure_desktop_chrome(hwnd: HWND) {
    let backdrop_mica: i32 = DWMSBT_MAINWINDOW.0;
    let corners: i32 = DWMWCP_ROUND.0;
    apply_dwm_theme(hwnd, ThemePaletteColorref::OBSIDIAN);
    // SAFETY: Apply Windows 11 rounded corners and Mica backdrop.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &raw const corners as *const _,
            core::mem::size_of::<i32>() as u32,
        );
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_SYSTEMBACKDROP_TYPE,
            &raw const backdrop_mica as *const _,
            core::mem::size_of::<i32>() as u32,
        );
    }
}

struct HostWindowState {
    controller: Rc<RefCell<Option<ICoreWebView2Controller>>>,
    smoke_exit_ms: Option<u64>,
    bg_brush: HBRUSH,
}

unsafe extern "system" fn studio_wnd_proc(
    hwnd: HWND,
    umsg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if umsg == WM_CREATE {
        let cs = unsafe { &*(lparam.0 as *const CREATESTRUCTW) };
        let ptr = cs.lpCreateParams as *mut HostWindowState;
        if !ptr.is_null() {
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, ptr as isize);
                configure_desktop_chrome(hwnd);
                if let Some(ms) = (*ptr).smoke_exit_ms {
                    let _ = SetTimer(Some(hwnd), SMOKE_EXIT_TIMER_ID, ms as u32, None);
                }
            }
        }
        return LRESULT(0);
    }

    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut HostWindowState };
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, umsg, wparam, lparam) };
    }

    match umsg {
        WM_ERASEBKGND => {
            // Paint solid Graphite #0E0F11 before WebView2 finishes loading (zero white flash).
            unsafe {
                let mut rc = RECT::default();
                if GetClientRect(hwnd, &raw mut rc).is_ok() {
                    let hdc = HDC(wparam.0 as *mut _);
                    let _ = FillRect(hdc, &raw const rc, (*ptr).bg_brush);
                }
            }
            LRESULT(1)
        }
        WM_DPICHANGED => {
            if lparam.0 != 0 {
                unsafe {
                    let suggested = *(lparam.0 as *const RECT);
                    let wa = window_work_area(hwnd.0 as windows_sys::Win32::Foundation::HWND);
                    let w = (suggested.right - suggested.left).min(wa.width()).max(320);
                    let h = (suggested.bottom - suggested.top).min(wa.height()).max(240);
                    let x = suggested.left.max(wa.left).min(wa.right - w);
                    let y = suggested.top.max(wa.top).min(wa.bottom - h);
                    let _ = SetWindowPos(
                        hwnd,
                        None,
                        x,
                        y,
                        w,
                        h,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                    let mut rc = RECT::default();
                    if GetClientRect(hwnd, &raw mut rc).is_ok() {
                        if let Some(ref ctrl) = *(*ptr).controller.borrow() {
                            let _ = ctrl.SetBounds(rc);
                        }
                    }
                }
            }
            LRESULT(0)
        }
        WM_SIZE => {
            unsafe {
                let mut rc = RECT::default();
                if GetClientRect(hwnd, &raw mut rc).is_ok() {
                    if let Some(ref ctrl) = *(*ptr).controller.borrow() {
                        let _ = ctrl.SetBounds(rc);
                    }
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == SMOKE_EXIT_TIMER_ID {
                unsafe {
                    let _ = KillTimer(Some(hwnd), SMOKE_EXIT_TIMER_ID);
                    PostQuitMessage(0);
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe {
                PostQuitMessage(0);
            }
            LRESULT(0)
        }
        WM_NCDESTROY => {
            unsafe {
                SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                let boxed = Box::from_raw(ptr);
                if !boxed.bg_brush.is_invalid() {
                    let _ = DeleteObject(boxed.bg_brush.into());
                }
                drop(boxed);
                DefWindowProcW(hwnd, umsg, wparam, lparam)
            }
        }
        _ => unsafe { DefWindowProcW(hwnd, umsg, wparam, lparam) },
    }
}

struct ComUninitGuard;
impl Drop for ComUninitGuard {
    fn drop(&mut self) {
        unsafe {
            CoUninitialize();
        }
    }
}

/// Launch standalone Omnia Desktop App (`omnia-desktop.exe`) with zero required flags.
pub fn run_desktop_app(args: &[String]) -> Result<(), StoreError> {
    let opts = parse_host_args_inner(args, false)
        .map_err(|e| StoreError::new(e.code, e.message, false))?;
    run_studio_host_with_options(opts)
}

/// Launch the Win32 DWM Graphite desktop shell hosting Omnia Studio v5 via WebView2 (`omnia-native --studio`).
pub fn run_studio_host(args: &[String]) -> Result<(), StoreError> {
    let opts = parse_studio_args(args)
        .map_err(|e| StoreError::new(e.code, e.message, false))?;
    run_studio_host_with_options(opts)
}

fn run_studio_host_with_options(opts: StudioHostOptions) -> Result<(), StoreError> {
    let _managed_sidecars = if opts.smoke_exit_ms.is_none() && !opts.no_autostart {
        Some(ManagedSidecars::ensure_running(&opts.url))
    } else {
        None
    };

    ensure_per_monitor_v2_dpi_awareness();

    let com_hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let _com_guard = com_hr.is_ok().then_some(ComUninitGuard);

    let user_data_dir = resolve_webview2_user_data_dir();
    let _ = std::fs::create_dir_all(&user_data_dir);

    let cls_w = to_wide_null(STUDIO_HOST_CLASS);
    let title_w = to_wide_null("Omnia");
    let hmod = unsafe { GetModuleHandleW(None) }
        .map_err(|e| StoreError::new("win32_hmodule_failed", e.to_string(), false))?;
    let hinstance = HINSTANCE(hmod.0);
    let bg_brush = unsafe {
        CreateSolidBrush(windows::Win32::Foundation::COLORREF(
            ThemePaletteColorref::OBSIDIAN.bg_colorref,
        ))
    };

    let wc = WNDCLASSEXW {
        cbSize: core::mem::size_of::<WNDCLASSEXW>() as u32,
        lpfnWndProc: Some(studio_wnd_proc),
        hInstance: hinstance,
        hCursor: unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() },
        hbrBackground: bg_brush,
        lpszClassName: PCWSTR(cls_w.as_ptr()),
        ..Default::default()
    };
    let atom = unsafe { RegisterClassExW(&raw const wc) };
    if atom == 0 {
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() != Some(1410) {
            unsafe {
                let _ = DeleteObject(bg_brush.into());
            }
            return Err(StoreError::new(
                "win32_register_studio_failed",
                format!("Failed to register studio host class: {err}"),
                false,
            ));
        }
    }

    let controller_slot: Rc<RefCell<Option<ICoreWebView2Controller>>> =
        Rc::new(RefCell::new(None));
    let state_ptr = Box::into_raw(Box::new(HostWindowState {
        controller: Rc::clone(&controller_slot),
        smoke_exit_ms: opts.smoke_exit_ms,
        bg_brush,
    }));

    let dpi = system_dpi();
    let wa = primary_work_area();
    let target_w = scale_px(1440, dpi).min(wa.width()).max(640);
    let target_h = scale_px(900, dpi).min(wa.height()).max(480);
    let start_x = wa.left + (wa.width() - target_w) / 2;
    let start_y = wa.top + (wa.height() - target_h) / 2;

    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            PCWSTR(cls_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            start_x,
            start_y,
            target_w,
            target_h,
            None,
            None,
            Some(hinstance),
            Some(state_ptr.cast()),
        )
    }
    .map_err(|e| {
        unsafe {
            let boxed = Box::from_raw(state_ptr);
            if !boxed.bg_brush.is_invalid() {
                let _ = DeleteObject(boxed.bg_brush.into());
            }
        }
        StoreError::new("win32_create_studio_failed", e.to_string(), false)
    })?;

    // Show dark-painted native window immediately before WebView2 finishes hydrating
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = UpdateWindow(hwnd);
        let _ = SetForegroundWindow(hwnd);
    }

    let browser_dir = resolve_webview2_browser_folder();
    let browser_w = browser_dir
        .as_ref()
        .map(|p| to_wide_null(&p.to_string_lossy()));
    let user_data_w = to_wide_null(&user_data_dir.to_string_lossy());

    let env = {
        let (tx, rx) = mpsc::channel();
        let browser_ptr = browser_w
            .as_ref()
            .map(|v| PCWSTR(v.as_ptr()))
            .unwrap_or_else(PCWSTR::null);
        let ud_ptr = PCWSTR(user_data_w.as_ptr());

        CreateCoreWebView2EnvironmentCompletedHandler::wait_for_async_operation(
            Box::new(move |handler| unsafe {
                CreateCoreWebView2EnvironmentWithOptions(
                    browser_ptr,
                    ud_ptr,
                    None,
                    &handler,
                )
                .map_err(webview2_com::Error::WindowsError)
            }),
            Box::new(move |err_code, env| {
                err_code?;
                let _ = tx.send(env.ok_or_else(|| windows::core::Error::from(E_POINTER)));
                Ok(())
            }),
        )
        .map_err(|e| StoreError::new("webview2_env_failed", e.to_string(), false))?;

        rx.recv()
            .map_err(|e| StoreError::new("webview2_env_recv_failed", e.to_string(), false))?
            .map_err(|e| StoreError::new("webview2_env_hr_failed", e.to_string(), false))?
    };

    let controller: ICoreWebView2Controller = {
        let (tx, rx) = mpsc::channel();
        let env_clone = env.clone();
        CreateCoreWebView2ControllerCompletedHandler::wait_for_async_operation(
            Box::new(move |handler| unsafe {
                env_clone
                    .CreateCoreWebView2Controller(hwnd, &handler)
                    .map_err(webview2_com::Error::WindowsError)
            }),
            Box::new(move |err_code, ctrl| {
                err_code?;
                let _ = tx.send(ctrl.ok_or_else(|| windows::core::Error::from(E_POINTER)));
                Ok(())
            }),
        )
        .map_err(|e| StoreError::new("webview2_ctrl_failed", e.to_string(), false))?;

        rx.recv()
            .map_err(|e| StoreError::new("webview2_ctrl_recv_failed", e.to_string(), false))?
            .map_err(|e| StoreError::new("webview2_ctrl_hr_failed", e.to_string(), false))?
    };

    let url_w = to_wide_null(&opts.url);
    unsafe {
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &raw mut rc);
        let _ = controller.SetBounds(rc);
        let _ = controller.SetIsVisible(true);
        if let Ok(ctrl2) = controller.cast::<ICoreWebView2Controller2>() {
            let _ = ctrl2.SetDefaultBackgroundColor(ThemePaletteColorref::OBSIDIAN.webview_color());
        }
        let webview: ICoreWebView2 = controller
            .CoreWebView2()
            .map_err(|e| StoreError::new("webview2_core_failed", e.to_string(), false))?;
        let hwnd_raw = hwnd.0 as isize;
        let msg_handler = WebMessageReceivedEventHandler::create(Box::new(move |_sender, args| {
            if let Some(args) = args {
                let mut msg_ptr = PWSTR::null();
                if args.WebMessageAsJson(&raw mut msg_ptr).is_ok() && !msg_ptr.is_null() {
                    let raw_json = msg_ptr.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(msg_ptr.0.cast()));
                    if let Some(theme) = parse_theme_sync_message(&raw_json) {
                        apply_runtime_theme_sync(HWND(hwnd_raw as *mut _), &theme);
                    }
                }
            }
            Ok(())
        }));
        let mut msg_token = Default::default();
        let _ = webview.add_WebMessageReceived(&msg_handler, &raw mut msg_token);
        if let Ok(settings) = webview.Settings() {
            let _ = settings.SetIsStatusBarEnabled(false);
            let _ = settings.SetIsZoomControlEnabled(false);
        }
        let _ = webview.Navigate(PCWSTR(url_w.as_ptr()));
    }

    *controller_slot.borrow_mut() = Some(controller);

    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&raw mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&raw const msg);
            DispatchMessageW(&raw const msg);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn studio_args_require_loopback_url_and_support_smoke_exit() {
        let args = vec![
            "--studio".to_string(),
            "--url".to_string(),
            "http://127.0.0.1:18440".to_string(),
            "--smoke-exit-ms".to_string(),
            "250".to_string(),
        ];
        let parsed = parse_studio_args(&args).expect("parse valid --studio args");
        assert_eq!(parsed.url, "http://127.0.0.1:18440");
        assert_eq!(parsed.smoke_exit_ms, Some(250));

        let bad_url = vec![
            "--studio".to_string(),
            "--url".to_string(),
            "https://example.com".to_string(),
        ];
        assert!(parse_studio_args(&bad_url).is_err());
    }

    #[test]
    fn desktop_args_work_without_flags_and_default_to_8787() {
        let parsed = parse_host_args_inner(&[], false).expect("zero-arg desktop launch");
        assert!(parsed.url.starts_with("http://127.0.0.1:") || parsed.url.starts_with("http://localhost:"));
        assert_eq!(parse_loopback_port("http://127.0.0.1:8787/#/chat"), Some(8787));
    }

    #[test]
    fn webview2_user_data_stays_outside_omnia_repo() {
        let ud = resolve_webview2_user_data_dir();
        let norm = ud.to_string_lossy().to_ascii_lowercase();
        assert!(!norm.starts_with(r"d:\omnia\"));
    }

    #[test]
    fn thorium_paths_are_strictly_rejected() {
        assert!(contains_thorium(Path::new(r"C:\Apps\Thorium\Application")));
        assert!(!contains_thorium(Path::new(
            r"C:\Program Files (x86)\Microsoft\EdgeWebView\Application\130.0.0.0"
        )));
    }

    #[test]
    fn theme_palette_colorref_matches_spec_tokens_and_parses_web_messages() {
        let obsidian = ThemePaletteColorref::for_theme("obsidian");
        assert_eq!(obsidian.bg_colorref, 0x0012_0F0E);
        assert_eq!(obsidian.text_colorref, 0x00F9_F5F3);
        assert_eq!(obsidian.border_colorref, 0x0045_352F);
        assert_eq!(obsidian.dark_mode, 1);

        let titanium = ThemePaletteColorref::for_theme("titanium");
        assert_eq!(titanium.bg_colorref, 0x001C_1715);
        assert_eq!(titanium.text_colorref, 0x00F9_F5F3);
        assert_eq!(titanium.border_colorref, 0x0050_4039);
        assert_eq!(titanium.dark_mode, 1);

        let alabaster = ThemePaletteColorref::for_theme("alabaster");
        assert_eq!(alabaster.bg_colorref, 0x00EA_F0F2);
        assert_eq!(alabaster.text_colorref, 0x001C_1411);
        assert_eq!(alabaster.border_colorref, 0x00BC_C6CA);
        assert_eq!(alabaster.dark_mode, 0);

        let blueprint = ThemePaletteColorref::for_theme("blueprint");
        assert_eq!(blueprint.bg_colorref, 0x001B_110B);
        assert_eq!(blueprint.text_colorref, 0x00FF_F5ED);
        assert_eq!(blueprint.border_colorref, 0x0060_402C);
        assert_eq!(blueprint.dark_mode, 1);

        assert_eq!(ThemePaletteColorref::for_theme("unknown"), obsidian);
        assert_eq!(
            parse_theme_sync_message(r#"{"type":"omnia:theme-sync","theme":"alabaster"}"#).as_deref(),
            Some("alabaster")
        );
        assert_eq!(
            parse_theme_sync_message(r#""{\"type\":\"omnia:theme-sync\",\"theme\":\"blueprint\"}""#).as_deref(),
            Some("blueprint")
        );
        assert_eq!(parse_theme_sync_message(r#"{"type":"other","theme":"alabaster"}"#), None);
    }
}
