//! Pure-Rust (`#![forbid(unsafe_code)]`), zero-Playwright Chrome DevTools Protocol (CDP)
//! loopback automation for `omnia-notebook::remote`.
//!
//! Security & Reliability Invariants:
//! - Always launches Chromium with `--remote-debugging-port=0` (OS ephemeral port) and
//!   `--remote-debugging-address=127.0.0.1` (loopback-only; never exposes LAN 0.0.0.0).
//! - Discovers browsers via `Path::exists()` ONLY (Thorium, Google Chrome, Chromium, Edge, Brave) —
//!   NEVER spawns `chrome.exe --version`!
//! - **NEVER passes `--disable-features=IsolateOrigins,site-per-process`** (preserves Site Isolation!).
//! - Discovers the ephemeral port from child stderr (`DevTools listening on ws://127.0.0.1:<port>/...`).
//! - Correlates CDP WebSocket JSON-RPC frames strictly by numeric `id` (ignores out-of-band events).
//! - Requires BOTH `is_notebooklm_url(href)` AND non-empty `WIZ_global_data` (`SNlM0e`) before resolving.
//! - Strictly kills the spawned child browser process on [`Drop`] via [`CdpBrowserGuard`].
//! - Provides optional DBSC-resilient in-page `cdp_fetch_batchexecute`.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio_tungstenite::tungstenite::Message;

use crate::error::NotebookError;
use crate::remote::auth::{cookies_for_base, validate_required_cookies, CookieEntry};
use crate::remote::constants::{is_notebooklm_url, USER_AGENT};

/// Loopback-only CDP bind host.
pub const CDP_LOOPBACK_HOST: &str = "127.0.0.1";
/// Default timeout for discovering the ephemeral DevTools port from child stderr.
pub const CDP_PORT_DISCOVERY_TIMEOUT: Duration = Duration::from_secs(15);

/// Result of extracting authenticated session tokens over CDP.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CdpExtractedTokens {
    pub href: String,
    pub cookies: Vec<CookieEntry>,
    pub csrf_token: String,
    pub session_id: String,
    pub build_label: String,
}

/// Result of an in-page `fetch()` POST executed over CDP (`cdp_fetch_batchexecute`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CdpFetchResponse {
    pub status_code: u16,
    pub url: String,
    pub text: String,
}

/// Discover an installed Chromium-based browser (Thorium, Chrome, Chromium, Edge, Brave)
/// strictly via `Path::exists()` — NEVER spawns `chrome.exe --version`!
#[must_use]
pub fn discover_chromium_browser(explicit_override: Option<&Path>) -> Option<PathBuf> {
    if let Some(p) = explicit_override {
        if p.exists() && p.is_file() {
            return Some(p.to_path_buf());
        }
    }
    if let Ok(env_bin) = std::env::var("OMNIA_NOTEBOOKLM_BROWSER") {
        let p = PathBuf::from(env_bin.trim());
        if !env_bin.trim().is_empty() && p.exists() && p.is_file() {
            return Some(p);
        }
    }

    candidate_chromium_paths()
        .into_iter()
        .find(|candidate| candidate.exists() && candidate.is_file())
}

/// Candidate Chromium executable locations (Windows: Thorium, Chrome, Edge, Brave, Chromium;
/// macOS & Linux standard paths). Inspected solely with `Path::exists()`.
#[must_use]
pub fn candidate_chromium_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    #[cfg(windows)]
    {
        let local_app_data = std::env::var("LOCALAPPDATA").unwrap_or_default();
        let program_files =
            std::env::var("PROGRAMFILES").unwrap_or_else(|_| r"C:\Program Files".to_string());
        let program_files_x86 = std::env::var("PROGRAMFILES(X86)")
            .unwrap_or_else(|_| r"C:\Program Files (x86)".to_string());

        if !local_app_data.is_empty() {
            let lad = PathBuf::from(&local_app_data);
            paths.push(lad.join("Thorium").join("Application").join("thorium.exe"));
            paths.push(
                lad.join("Google")
                    .join("Chrome")
                    .join("Application")
                    .join("chrome.exe"),
            );
            paths.push(
                lad.join("Chromium")
                    .join("Application")
                    .join("chrome.exe"),
            );
            paths.push(
                lad.join("BraveSoftware")
                    .join("Brave-Browser")
                    .join("Application")
                    .join("brave.exe"),
            );
            paths.push(
                lad.join("Microsoft")
                    .join("Edge")
                    .join("Application")
                    .join("msedge.exe"),
            );
        }

        let pf = PathBuf::from(&program_files);
        let pf86 = PathBuf::from(&program_files_x86);
        paths.push(pf.join("Thorium").join("Application").join("thorium.exe"));
        paths.push(
            pf.join("Google")
                .join("Chrome")
                .join("Application")
                .join("chrome.exe"),
        );
        paths.push(
            pf86.join("Google")
                .join("Chrome")
                .join("Application")
                .join("chrome.exe"),
        );
        paths.push(
            pf.join("Microsoft")
                .join("Edge")
                .join("Application")
                .join("msedge.exe"),
        );
        paths.push(
            pf86.join("Microsoft")
                .join("Edge")
                .join("Application")
                .join("msedge.exe"),
        );
        paths.push(
            pf.join("BraveSoftware")
                .join("Brave-Browser")
                .join("Application")
                .join("brave.exe"),
        );
    }

    #[cfg(target_os = "macos")]
    {
        paths.push(PathBuf::from(
            "/Applications/Thorium.app/Contents/MacOS/Thorium",
        ));
        paths.push(PathBuf::from(
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
        ));
        paths.push(PathBuf::from(
            "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        ));
        paths.push(PathBuf::from(
            "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
        ));
        paths.push(PathBuf::from(
            "/Applications/Chromium.app/Contents/MacOS/Chromium",
        ));
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        for p in [
            "/usr/bin/thorium-browser",
            "/usr/bin/google-chrome",
            "/usr/bin/google-chrome-stable",
            "/usr/bin/chromium",
            "/usr/bin/chromium-browser",
            "/usr/bin/microsoft-edge",
            "/usr/bin/brave-browser",
        ] {
            paths.push(PathBuf::from(p));
        }
    }

    paths
}

/// Build safe Chromium launch flags for loopback ephemeral-port CDP.
///
/// Hard security invariants:
/// - Always includes `--remote-debugging-port=0` and `--remote-debugging-address=127.0.0.1`.
/// - **NEVER** includes `--disable-features=IsolateOrigins,site-per-process` or `--no-sandbox`!
#[must_use]
pub fn build_cdp_launch_args(user_data_dir: &Path, start_url: &str, headless: bool) -> Vec<String> {
    let mut args = vec![
        "--remote-debugging-port=0".to_string(),
        format!("--remote-debugging-address={CDP_LOOPBACK_HOST}"),
        format!("--user-data-dir={}", user_data_dir.display()),
        "--no-first-run".to_string(),
        "--no-default-browser-check".to_string(),
        "--disable-background-networking".to_string(),
        "--disable-sync".to_string(),
        format!("--user-agent={USER_AGENT}"),
    ];
    if headless {
        args.push("--headless=new".to_string());
    }
    args.push(start_url.to_string());
    args
}

/// Parse the OS-assigned ephemeral DevTools port from a Chromium stderr line
/// (`DevTools listening on ws://127.0.0.1:<port>/devtools/browser/...`).
#[must_use]
pub fn parse_devtools_port_line(line: &str) -> Option<u16> {
    let re = Regex::new(r"DevTools listening on ws://(?:127\.0\.0\.1|\[::1\]):(\d+)/").ok()?;
    let caps = re.captures(line)?;
    let port: u16 = caps.get(1)?.as_str().parse().ok()?;
    (port > 0).then_some(port)
}

/// RAII child-process guard that strictly kills the spawned Chromium browser on [`Drop`].
#[derive(Debug)]
pub struct CdpBrowserGuard {
    child: Child,
    port: u16,
    browser_path: PathBuf,
}

impl CdpBrowserGuard {
    #[must_use]
    pub fn port(&self) -> u16 {
        self.port
    }

    #[must_use]
    pub fn browser_path(&self) -> &Path {
        &self.browser_path
    }

    /// Explicitly terminate and reap the child Chromium process.
    pub async fn shutdown(mut self) {
        let _ = self.child.kill().await;
    }
}

impl Drop for CdpBrowserGuard {
    fn drop(&mut self) {
        // Strict fail-safe cleanup: ensure no orphaned browser holds the profile lock.
        let _ = self.child.start_kill();
    }
}

/// Launch a dedicated Chromium instance pinned to `127.0.0.1:0`, discovering the ephemeral port
/// from stderr within [`CDP_PORT_DISCOVERY_TIMEOUT`].
pub async fn launch_cdp_browser(
    user_data_dir: &Path,
    start_url: &str,
    headless: bool,
) -> Result<CdpBrowserGuard, NotebookError> {
    launch_cdp_browser_with_binary(None, user_data_dir, start_url, headless).await
}

/// Launch a dedicated Chromium instance with an optional explicit browser binary path.
pub async fn launch_cdp_browser_with_binary(
    browser_override: Option<&Path>,
    user_data_dir: &Path,
    start_url: &str,
    headless: bool,
) -> Result<CdpBrowserGuard, NotebookError> {
    let browser_path = discover_chromium_browser(browser_override).ok_or_else(|| {
        NotebookError::ProviderUnconfigured(
            "No Chromium-based browser (Thorium/Chrome/Edge/Brave) found on disk via Path::exists()"
                .to_string(),
        )
    })?;

    std::fs::create_dir_all(user_data_dir).map_err(|e| {
        NotebookError::Io(format!(
            "create_dir_all browser profile {}: {e}",
            user_data_dir.display()
        ))
    })?;

    let args = build_cdp_launch_args(user_data_dir, start_url, headless);
    let mut child = Command::new(&browser_path)
        .args(&args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| {
            NotebookError::Io(format!(
                "failed to spawn browser '{}': {e}",
                browser_path.display()
            ))
        })?;

    let Some(stderr) = child.stderr.take() else {
        let _ = child.start_kill();
        return Err(NotebookError::Io(
            "browser process did not expose stderr for CDP port discovery".to_string(),
        ));
    };

    let port_future = async {
        let mut reader = BufReader::new(stderr).lines();
        while let Ok(Some(line)) = reader.next_line().await {
            if let Some(port) = parse_devtools_port_line(&line) {
                return Ok(port);
            }
        }
        Err(NotebookError::Http(
            "browser exited before reporting DevTools listening port".to_string(),
        ))
    };

    match tokio::time::timeout(CDP_PORT_DISCOVERY_TIMEOUT, port_future).await {
        Ok(Ok(port)) => Ok(CdpBrowserGuard {
            child,
            port,
            browser_path,
        }),
        Ok(Err(e)) => {
            let _ = child.start_kill();
            Err(e)
        }
        Err(_) => {
            let _ = child.start_kill();
            Err(NotebookError::Http(format!(
                "timed out after {}s waiting for browser DevTools listening port",
                CDP_PORT_DISCOVERY_TIMEOUT.as_secs()
            )))
        }
    }
}

/// Discover a NotebookLM page's `webSocketDebuggerUrl` from loopback `http://127.0.0.1:<port>/json/list`.
pub async fn discover_page_ws_url(port: u16, timeout: Duration) -> Result<String, NotebookError> {
    let list_url = format!("http://{CDP_LOOPBACK_HOST}:{port}/json/list");
    let http = reqwest::Client::builder()
        .timeout(Duration::from_secs(3))
        .build()
        .map_err(|e| NotebookError::Http(e.to_string()))?;

    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if let Ok(resp) = http.get(&list_url).send().await {
            if resp.status().is_success() {
                if let Ok(targets) = resp.json::<Vec<Value>>().await {
                    // Prefer an active NotebookLM page target
                    if let Some(ws) = targets.iter().find_map(|t| {
                        let is_page = t.get("type").and_then(Value::as_str) == Some("page");
                        let url = t.get("url").and_then(Value::as_str).unwrap_or("");
                        let ws = t.get("webSocketDebuggerUrl").and_then(Value::as_str)?;
                        (is_page && is_notebooklm_url(url) && is_loopback_ws_url(ws))
                            .then(|| ws.to_string())
                    }) {
                        return Ok(ws);
                    }
                    // Fallback to first loopback page target
                    if let Some(ws) = targets.iter().find_map(|t| {
                        let is_page = t.get("type").and_then(Value::as_str) == Some("page");
                        let ws = t.get("webSocketDebuggerUrl").and_then(Value::as_str)?;
                        (is_page && is_loopback_ws_url(ws)).then(|| ws.to_string())
                    }) {
                        return Ok(ws);
                    }
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }

    Err(NotebookError::Http(format!(
        "could not discover loopback CDP page target on port {port}"
    )))
}

/// Strictly verify a WebSocket debugger URL targets `ws://127.0.0.1:<port>/...` or `ws://localhost:<port>/...`.
#[must_use]
pub fn is_loopback_ws_url(ws_url: &str) -> bool {
    let Ok(parsed) = url::Url::parse(ws_url.trim()) else {
        return false;
    };
    if parsed.scheme() != "ws" {
        return false;
    }
    matches!(parsed.host_str(), Some("127.0.0.1" | "localhost" | "[::1]"))
}

/// Pure-Rust correlated JSON-RPC WebSocket client over `tokio-tungstenite`.
pub struct CdpSession {
    ws: tokio_tungstenite::WebSocketStream<
        tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
    >,
    next_id: u64,
}

impl CdpSession {
    /// Connect to a strictly loopback CDP WebSocket URL.
    pub async fn connect(ws_url: &str) -> Result<Self, NotebookError> {
        if !is_loopback_ws_url(ws_url) {
            return Err(NotebookError::SecurityRejected {
                code: "CDP_NON_LOOPBACK_REJECTED",
                reason: format!("refusing non-loopback CDP WebSocket URL '{ws_url}'"),
            });
        }
        let (ws, _) = tokio_tungstenite::connect_async(ws_url)
            .await
            .map_err(|e| NotebookError::Http(format!("CDP WebSocket connect failed: {e}")))?;
        Ok(Self { ws, next_id: 1 })
    }

    /// Send one CDP command and await ONLY the correlated response with the exact matching `id`,
    /// ignoring unrelated async CDP events.
    pub async fn call(
        &mut self,
        method: &str,
        params: Value,
        timeout: Duration,
    ) -> Result<Value, NotebookError> {
        let req_id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let payload = json!({
            "id": req_id,
            "method": method,
            "params": params,
        })
        .to_string();

        self.ws
            .send(Message::Text(payload.into()))
            .await
            .map_err(|e| NotebookError::Http(format!("CDP send '{method}' failed: {e}")))?;

        let read_fut = async {
            while let Some(frame) = self.ws.next().await {
                let msg = frame
                    .map_err(|e| NotebookError::Http(format!("CDP recv '{method}' failed: {e}")))?;
                match msg {
                    Message::Text(txt) => {
                        let Ok(val) = serde_json::from_str::<Value>(txt.as_str()) else {
                            continue;
                        };
                        if val.get("id").and_then(Value::as_u64) != Some(req_id) {
                            continue;
                        }
                        if let Some(err) = val.get("error") {
                            return Err(NotebookError::Http(format!(
                                "CDP '{method}' error: {err}"
                            )));
                        }
                        return Ok(val.get("result").cloned().unwrap_or(Value::Null));
                    }
                    Message::Ping(data) => {
                        let _ = self.ws.send(Message::Pong(data)).await;
                    }
                    Message::Close(_) => {
                        return Err(NotebookError::Http(
                            "CDP WebSocket closed before response arrived".to_string(),
                        ));
                    }
                    _ => {}
                }
            }
            Err(NotebookError::Http(
                "CDP WebSocket stream ended unexpectedly".to_string(),
            ))
        };

        tokio::time::timeout(timeout, read_fut)
            .await
            .map_err(|_| NotebookError::Http(format!("CDP '{method}' timed out")))?
    }
}

/// Evaluate `window.WIZ_global_data` + `Storage.getCookies` over CDP until the page is
/// authenticated on a NotebookLM URL AND has a non-empty `SNlM0e` CSRF token.
pub async fn extract_tokens_over_cdp(
    ws_url: &str,
    base_url: &str,
    timeout: Duration,
) -> Result<CdpExtractedTokens, NotebookError> {
    let mut session = CdpSession::connect(ws_url).await?;
    let _ = session
        .call("Runtime.enable", json!({}), Duration::from_secs(5))
        .await;

    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        let eval_expr = r#"JSON.stringify({
            href: window.location.href || "",
            hasWiz: Boolean(window.WIZ_global_data && Object.keys(window.WIZ_global_data).length > 0),
            csrf: (window.WIZ_global_data && window.WIZ_global_data.SNlM0e) || "",
            sid: (window.WIZ_global_data && window.WIZ_global_data.FdrFJe) || "",
            bl: (window.WIZ_global_data && window.WIZ_global_data.cfb2h) || ""
        })"#;

        if let Ok(eval_res) = session
            .call(
                "Runtime.evaluate",
                json!({ "expression": eval_expr, "returnByValue": true }),
                Duration::from_secs(5),
            )
            .await
        {
            if let Some(raw_str) = eval_res
                .get("result")
                .and_then(|r| r.get("value"))
                .and_then(Value::as_str)
            {
                if let Ok(page_info) = serde_json::from_str::<Value>(raw_str) {
                    let href = page_info
                        .get("href")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    let has_wiz = page_info
                        .get("hasWiz")
                        .and_then(Value::as_bool)
                        .unwrap_or(false);
                    let csrf = page_info
                        .get("csrf")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim();
                    let sid = page_info
                        .get("sid")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim();
                    let bl = page_info
                        .get("bl")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .trim();

                    // HARD INVARIANT: require NotebookLM origin + non-empty WIZ_global_data + SNlM0e
                    if is_notebooklm_url(href) && has_wiz && !csrf.is_empty() {
                        let cookies_res = session
                            .call("Storage.getCookies", json!({}), Duration::from_secs(5))
                            .await?;
                        let raw_cookies = cookies_res
                            .get("cookies")
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default();
                        let parsed = parse_cdp_cookies(&raw_cookies);
                        let scoped = cookies_for_base(&parsed, base_url);
                        if validate_required_cookies(&scoped) {
                            return Ok(CdpExtractedTokens {
                                href: href.to_string(),
                                cookies: parsed,
                                csrf_token: csrf.to_string(),
                                session_id: sid.to_string(),
                                build_label: bl.to_string(),
                            });
                        }
                    }
                }
            }
        }
        tokio::time::sleep(Duration::from_millis(500)).await;
    }

    Err(NotebookError::PolicyBlocked {
        code: "CDP_AUTH_TIMEOUT",
        reason: "Timed out waiting for authenticated NotebookLM page with non-empty WIZ_global_data"
            .to_string(),
    })
}

fn parse_cdp_cookies(raw: &[Value]) -> Vec<CookieEntry> {
    let mut out = Vec::with_capacity(raw.len());
    for item in raw {
        let Some(obj) = item.as_object() else {
            continue;
        };
        let Some(name) = obj.get("name").and_then(Value::as_str).filter(|s| !s.is_empty()) else {
            continue;
        };
        let value = obj
            .get("value")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let domain = obj
            .get("domain")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        let path = obj
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or("/")
            .to_string();
        let expires = obj
            .get("expires")
            .and_then(Value::as_f64)
            .filter(|e| *e > 0.0)
            .map(|e| e as i64);
        let secure = obj.get("secure").and_then(Value::as_bool).unwrap_or(false);
        let http_only = obj
            .get("httpOnly")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        out.push(CookieEntry {
            name: name.to_string(),
            value,
            domain,
            path,
            expires,
            secure,
            http_only,
        });
    }
    out
}

/// DBSC-resilient in-page `batchexecute` POST executed via CDP `Runtime.evaluate(fetch(...))`
/// so Chromium attaches browser-bound session credentials automatically.
pub async fn cdp_fetch_batchexecute(
    ws_url: &str,
    url: &str,
    form_body: &str,
    timeout: Duration,
) -> Result<CdpFetchResponse, NotebookError> {
    let mut session = CdpSession::connect(ws_url).await?;
    let url_json = serde_json::to_string(url)?;
    let body_json = serde_json::to_string(form_body)?;
    let expression = format!(
        r#"(async () => {{
            const resp = await fetch({url_json}, {{
                method: "POST",
                credentials: "include",
                headers: {{
                    "Content-Type": "application/x-www-form-urlencoded;charset=UTF-8",
                    "X-Same-Domain": "1"
                }},
                body: {body_json}
            }});
            const text = await resp.text();
            return JSON.stringify({{ status: resp.status, url: resp.url, text }});
        }})()"#
    );

    let res = session
        .call(
            "Runtime.evaluate",
            json!({
                "expression": expression,
                "awaitPromise": true,
                "returnByValue": true
            }),
            timeout,
        )
        .await?;

    if let Some(exc) = res.get("exceptionDetails") {
        return Err(NotebookError::Http(format!(
            "CDP Runtime.evaluate exception during fetch: {exc}"
        )));
    }

    let raw = res
        .get("result")
        .and_then(|r| r.get("value"))
        .and_then(Value::as_str)
        .ok_or_else(|| NotebookError::Http("CDP fetch returned no string payload".to_string()))?;

    let payload: Value = serde_json::from_str(raw)?;
    let status = payload
        .get("status")
        .and_then(Value::as_u64)
        .and_then(|n| u16::try_from(n).ok())
        .ok_or_else(|| NotebookError::Http("CDP fetch missing HTTP status".to_string()))?;
    let final_url = payload
        .get("url")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let text = payload
        .get("text")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();

    Ok(CdpFetchResponse {
        status_code: status,
        url: final_url,
        text,
    })
}
