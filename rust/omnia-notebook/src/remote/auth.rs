//! Cookie handling, host-scoped `OSID` filtering, HTML page token extraction,
//! `RotateCookies` (`*SIDCC`-only 60s cooldown), `AuthRecoveryBudget` (900s / max 3 failures),
//! single-flight async refresh mutex, `AuthChallengeCircuitBreaker` + `VisibleHandoffManager`
//! integration (`MANUAL_VISIBLE_BROWSER_ONLY`), and **4-Lane Auth Replay Forensics**.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use omnia_core::now_epoch_ms;
use parking_lot::Mutex;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::sync::Mutex as AsyncMutex;
use url::Url;

use crate::error::NotebookError;
use crate::policy::{AuthChallengeCircuitBreaker, VisibleHandoffManager};
use crate::remote::constants::{
    is_enterprise_base_url, is_notebooklm_url, BATCHEXECUTE_PATH, PERSONAL_BASE_URL,
    REQUIRED_COOKIES, ROTATE_COOKIES_BODY, ROTATE_COOKIES_URL, RPC_LIST_NOTEBOOKS, USER_AGENT,
};
use crate::remote::crypto::{
    hex_encode, CredentialVault, EncryptedSecretPayload, ProfileMetadata,
};
use crate::remote::wire::{
    build_batchexecute_body, extract_rpc_result, parse_batchexecute_response,
};

/// Default `RotateCookies` rate-limit cooldown in seconds.
pub const ROTATE_COOKIES_COOLDOWN_SECS: u64 = 60;
/// Default `AuthRecoveryBudget` cooldown in seconds (15 minutes).
pub const AUTH_RECOVERY_COOLDOWN_SECS: u64 = 900;
/// Default `AuthRecoveryBudget` consecutive failure ceiling.
pub const AUTH_RECOVERY_MAX_FAILURES: u32 = 3;

/// Environment variable disabling `RotateCookies` calls when set to `"1"`.
pub const ENV_DISABLE_ROTATE_COOKIES: &str = "NOTEBOOKLM_DISABLE_ROTATE_COOKIES";
/// Environment variable supplying ephemeral raw cookie header (NEVER persisted to disk).
pub const ENV_NOTEBOOKLM_COOKIES: &str = "NOTEBOOKLM_COOKIES";
/// Environment variable supplying optional CSRF token when `NOTEBOOKLM_COOKIES` is active.
pub const ENV_NOTEBOOKLM_CSRF_TOKEN: &str = "NOTEBOOKLM_CSRF_TOKEN";
/// Environment variable supplying optional session ID when `NOTEBOOKLM_COOKIES` is active.
pub const ENV_NOTEBOOKLM_SESSION_ID: &str = "NOTEBOOKLM_SESSION_ID";

/// Structured HTTP cookie preserving host/domain scope and values containing `=`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CookieEntry {
    pub name: String,
    pub value: String,
    #[serde(default)]
    pub domain: String,
    #[serde(default = "default_cookie_path")]
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires: Option<i64>,
    #[serde(default)]
    pub secure: bool,
    #[serde(default)]
    pub http_only: bool,
}

fn default_cookie_path() -> String {
    "/".to_string()
}

/// Complete authentication session bundle (kept in memory; encrypted at rest unless `is_env_auth`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AuthBundle {
    pub profile: String,
    pub cookies: Vec<CookieEntry>,
    pub csrf_token: String,
    pub session_id: String,
    pub build_label: String,
    pub base_host: String,
    pub email: Option<String>,
    pub revision: Option<String>,
    pub extracted_at_ms: i64,
    /// When `true`, credentials originated from `NOTEBOOKLM_COOKIES` env var and MUST NEVER
    /// be written to disk on mutation.
    pub is_env_auth: bool,
}

impl AuthBundle {
    /// Compute the effective base URL (`https://<base_host>` or `PERSONAL_BASE_URL`).
    #[must_use]
    pub fn effective_base_url(&self) -> String {
        let host = self.base_host.trim();
        if host.is_empty() {
            return PERSONAL_BASE_URL.to_string();
        }
        if host.starts_with("http://") || host.starts_with("https://") {
            return host.trim_end_matches('/').to_string();
        }
        format!("https://{}", host.trim_end_matches('/'))
    }

    /// Returns `true` when all 5 required Google session cookies are present for `base_url`.
    #[must_use]
    pub fn has_required_cookies(&self, base_url: &str) -> bool {
        let scoped = cookies_for_base(&self.cookies, base_url);
        validate_required_cookies(&scoped)
    }

    /// Non-secret SHA-256 fingerprint of the current cookie state (used to reset recovery budgets).
    #[must_use]
    pub fn cookie_fingerprint(&self) -> String {
        let mut h = Sha256::new();
        let mut pairs: Vec<(&str, &str, &str)> = self
            .cookies
            .iter()
            .map(|c| (c.domain.as_str(), c.name.as_str(), c.value.as_str()))
            .collect();
        pairs.sort_unstable();
        for (d, n, v) in pairs {
            h.update(d.as_bytes());
            h.update(b":");
            h.update(n.as_bytes());
            h.update(b"=");
            h.update(v.as_bytes());
            h.update(b";");
        }
        hex_encode(&h.finalize())
    }
}

// =============================================================================
// Cookie Parsing, Host-Scoped OSID Filtering & Download Host Isolation
// =============================================================================

/// Parse a single HTTP `Set-Cookie` header line using `split_once('=')` so base64/padded
/// values containing `=` are NEVER truncated.
#[must_use]
pub fn parse_set_cookie_header(line: &str, default_domain: &str) -> Option<CookieEntry> {
    let mut parts = line.split(';');
    let first = parts.next()?.trim();
    let (raw_name, raw_val) = first.split_once('=')?;
    let name = raw_name.trim();
    if name.is_empty() {
        return None;
    }
    let value = raw_val.trim().to_string();
    let mut domain = default_domain.trim().to_ascii_lowercase();
    let mut path = "/".to_string();
    let mut secure = false;
    let mut http_only = false;

    for attr in parts {
        let trimmed = attr.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some((k, v)) = trimmed.split_once('=') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim();
            match key.as_str() {
                "domain" if !val.is_empty() => {
                    // RFC 6265: Domain attribute matches domain and its subdomains (leading dot form).
                    let low = val.to_ascii_lowercase();
                    domain = if low.starts_with('.') {
                        low
                    } else {
                        format!(".{low}")
                    };
                }
                "path" if !val.is_empty() => {
                    path = val.to_string();
                }
                _ => {}
            }
        } else {
            let flag = trimmed.to_ascii_lowercase();
            if flag == "secure" {
                secure = true;
            } else if flag == "httponly" {
                http_only = true;
            }
        }
    }

    Some(CookieEntry {
        name: name.to_string(),
        value,
        domain,
        path,
        expires: None,
        secure,
        http_only,
    })
}

/// Parse a `Cookie` header or newline/semicolon-delimited cookie string using `split_once('=')`.
#[must_use]
pub fn parse_cookie_string(raw: &str, default_domain: &str) -> Vec<CookieEntry> {
    let mut out = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        for pair in trimmed.split(';') {
            let p = pair.trim();
            if let Some((name, val)) = p.split_once('=') {
                let n = name.trim();
                if !n.is_empty() {
                    out.push(CookieEntry {
                        name: n.to_string(),
                        value: val.trim().to_string(),
                        domain: default_domain.to_string(),
                        path: "/".to_string(),
                        expires: None,
                        secure: true,
                        http_only: false,
                    });
                }
            }
        }
    }
    out
}

/// Parse cookies stored in JSON (either a Chrome-style list of objects or a flat name->value map).
#[must_use]
pub fn parse_cookies_json(val: &Value, default_domain: &str) -> Vec<CookieEntry> {
    if let Some(arr) = val.as_array() {
        let mut out = Vec::new();
        for item in arr {
            if let Some(obj) = item.as_object() {
                let name = obj
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim();
                let value = obj
                    .get("value")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                if name.is_empty() {
                    continue;
                }
                let domain = obj
                    .get("domain")
                    .and_then(Value::as_str)
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty())
                    .unwrap_or_else(|| default_domain.to_string());
                let path = obj
                    .get("path")
                    .and_then(Value::as_str)
                    .unwrap_or("/")
                    .to_string();
                let expires = obj.get("expires").and_then(Value::as_i64);
                let secure = obj.get("secure").and_then(Value::as_bool).unwrap_or(false);
                let http_only = obj
                    .get("httpOnly")
                    .or_else(|| obj.get("http_only"))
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
        }
        return out;
    }
    if let Some(map) = val.as_object() {
        return map
            .iter()
            .filter_map(|(k, v)| {
                let val_str = v.as_str()?.to_string();
                Some(CookieEntry {
                    name: k.clone(),
                    value: val_str,
                    domain: default_domain.to_string(),
                    path: "/".to_string(),
                    expires: None,
                    secure: true,
                    http_only: false,
                })
            })
            .collect();
    }
    Vec::new()
}

/// Returns `true` if a cookie with `cookie_domain` applies to `base_url` per RFC 6265 host rules.
///
/// - Leading `.` domain (e.g. `.google.com`) matches `google.com` and `*.google.com`
///   (and NEVER matches `googleusercontent.com`!).
/// - Host-only domain (e.g. `notebook.google.com`, `mail.google.com`) matches ONLY that exact host.
#[must_use]
pub fn cookie_applies_to_base(cookie_domain: &str, base_url: &str) -> bool {
    let domain = cookie_domain.trim().to_ascii_lowercase();
    if domain.is_empty() {
        return false;
    }
    let host = match Url::parse(base_url.trim()) {
        Ok(u) => match u.host_str() {
            Some(h) => h.to_ascii_lowercase(),
            None => return false,
        },
        Err(_) => {
            // Allow passing bare hostname (e.g., "notebook.google.com")
            let bare = base_url.trim().to_ascii_lowercase();
            if bare.is_empty() || bare.contains('/') {
                return false;
            }
            bare
        }
    };

    if let Some(bare_domain) = domain.strip_prefix('.') {
        host == bare_domain || host.ends_with(&domain)
    } else {
        host == domain
    }
}

/// Filter `cookies` to those applicable to `base_url`, resolving same-name collisions (such as
/// host-scoped `OSID`) by preferring the exact host match over wildcard parent domains.
#[must_use]
pub fn cookies_for_base(cookies: &[CookieEntry], base_url: &str) -> BTreeMap<String, String> {
    let target_host = Url::parse(base_url.trim())
        .ok()
        .and_then(|u| u.host_str().map(str::to_ascii_lowercase))
        .unwrap_or_else(|| base_url.trim().to_ascii_lowercase());

    let mut out: BTreeMap<String, String> = BTreeMap::new();
    let mut exact_locked: BTreeMap<String, bool> = BTreeMap::new();

    for c in cookies {
        if c.name.is_empty() || !cookie_applies_to_base(&c.domain, base_url) {
            continue;
        }
        let is_exact = c.domain.trim().eq_ignore_ascii_case(&target_host);
        if exact_locked.get(&c.name).copied().unwrap_or(false) && !is_exact {
            continue;
        }
        out.insert(c.name.clone(), c.value.clone());
        if is_exact {
            exact_locked.insert(c.name.clone(), true);
        }
    }
    out
}

/// Build cookies strictly scoped for an artifact download URL.
///
/// Security invariants:
/// 1. NEVER sends `.google.com` cookies to `.googleusercontent.com` hosts (strict RFC 6265 domain isolation).
/// 2. Always strips `OSID` and `__Secure-OSID` on non-NotebookLM download hosts (prevents ServiceLogin redirects).
#[must_use]
pub fn cookies_for_download_host(
    cookies: &[CookieEntry],
    download_url: &str,
) -> BTreeMap<String, String> {
    let Ok(parsed) = Url::parse(download_url.trim()) else {
        return BTreeMap::new();
    };
    let Some(host) = parsed.host_str().map(str::to_ascii_lowercase) else {
        return BTreeMap::new();
    };
    let is_googleusercontent =
        host == "googleusercontent.com" || host.ends_with(".googleusercontent.com");

    let mut filtered = Vec::new();
    for c in cookies {
        let dom = c.domain.trim().to_ascii_lowercase();
        // Hard wall: NEVER send `.google.com` cookies to `.googleusercontent.com`.
        if is_googleusercontent && (dom == ".google.com" || dom == "google.com") {
            continue;
        }
        if !cookie_applies_to_base(&dom, download_url) {
            continue;
        }
        // Strip NotebookLM host-scoped OSID cookies on media CDN downloads.
        if !is_notebooklm_url(download_url)
            && (c.name == "OSID" || c.name == "__Secure-OSID")
        {
            continue;
        }
        filtered.push(c.clone());
    }
    cookies_for_base(&filtered, download_url)
}

/// Serialize a cookie map into an HTTP `Cookie` header value.
#[must_use]
pub fn format_cookie_header(cookies: &BTreeMap<String, String>) -> String {
    cookies
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("; ")
}

/// Verify that all 5 core Google authentication cookies are present and non-empty.
#[must_use]
pub fn validate_required_cookies(cookies: &BTreeMap<String, String>) -> bool {
    REQUIRED_COOKIES
        .iter()
        .all(|name| cookies.get(*name).is_some_and(|v| !v.trim().is_empty()))
}

// =============================================================================
// HTML Page Token Extraction (Strict SNlM0e != FdrFJe!)
// =============================================================================

/// Tokens extracted from a NotebookLM HTML page (`WIZ_global_data`).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PageTokens {
    /// Strict `SNlM0e` CSRF token (NEVER falls back to `FdrFJe`).
    pub csrf_token: Option<String>,
    /// Session ID (`FdrFJe` or `f.sid=`).
    pub session_id: Option<String>,
    /// Frontend build label (`cfb2h`).
    pub build_label: Option<String>,
    /// `true` when the page contains the signed-out landing page marker (`landing-header-signin`).
    pub signed_out: bool,
}

/// Extract `SNlM0e` (CSRF), `FdrFJe` (`f.sid`), and `cfb2h` (`bl`) from NotebookLM HTML.
///
/// Security fix over upstream `m4yk3ldev`: NEVER falls back to `FdrFJe` when `SNlM0e` is absent!
#[must_use]
pub fn extract_page_tokens(html: &str) -> PageTokens {
    let signed_out = html.contains("landing-header-signin");

    let csrf_re = Regex::new(r#""SNlM0e"\s*:\s*"([^"]+)""#).ok();
    let sid_re = Regex::new(r#""FdrFJe"\s*:\s*"([^"]+)""#).ok();
    let fsid_re = Regex::new(r"f\.sid=(-?\d+)").ok();
    let bl_re = Regex::new(r#""cfb2h"\s*:\s*"([^"]+)""#).ok();

    let csrf_token = csrf_re
        .as_ref()
        .and_then(|re| re.captures(html))
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
        .filter(|s| !s.trim().is_empty());

    let session_id = sid_re
        .as_ref()
        .and_then(|re| re.captures(html))
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
        .or_else(|| {
            fsid_re
                .as_ref()
                .and_then(|re| re.captures(html))
                .and_then(|c| c.get(1))
                .map(|m| m.as_str().to_string())
        })
        .filter(|s| !s.trim().is_empty());

    let build_label = bl_re
        .as_ref()
        .and_then(|re| re.captures(html))
        .and_then(|c| c.get(1))
        .map(|m| m.as_str().to_string())
        .filter(|s| !s.trim().is_empty());

    PageTokens {
        csrf_token,
        session_id,
        build_label,
        signed_out,
    }
}

// =============================================================================
// RotateCookies (`*SIDCC`-only, 60s Cooldown) & AuthRecoveryBudget (900s, max 3)
// =============================================================================

/// Outcome of a best-effort `RotateCookies` call.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CookieRotationResult {
    pub attempted: bool,
    pub success: bool,
    pub status_code: Option<u16>,
    pub rotated_cookie_names: Vec<String>,
    pub skipped_reason: Option<String>,
    pub error: Option<String>,
}

/// Per-profile rate limiter enforcing the 60-second `RotateCookies` cooldown.
#[derive(Debug)]
pub struct CookieRotationLimiter {
    cooldown: Duration,
    last_attempt: Mutex<BTreeMap<String, Instant>>,
}

impl Default for CookieRotationLimiter {
    fn default() -> Self {
        Self::new(Duration::from_secs(ROTATE_COOKIES_COOLDOWN_SECS))
    }
}

impl CookieRotationLimiter {
    #[must_use]
    pub fn new(cooldown: Duration) -> Self {
        Self {
            cooldown,
            last_attempt: Mutex::new(BTreeMap::new()),
        }
    }

    pub fn try_claim(&self, key: &str, now: Instant) -> bool {
        let mut guard = self.last_attempt.lock();
        if let Some(prev) = guard.get(key) {
            if now.saturating_duration_since(*prev) < self.cooldown {
                return false;
            }
        }
        guard.insert(key.to_string(), now);
        true
    }
}

/// Perform a best-effort `RotateCookies` POST and merge ONLY `*SIDCC` cookies into `cookies`.
///
/// Never fails fatally — callers continue with homepage token verification.
pub async fn rotate_google_cookies(
    http: &reqwest::Client,
    cookies: &mut Vec<CookieEntry>,
    limiter: &CookieRotationLimiter,
    profile_key: &str,
    endpoint_override: Option<&str>,
    force: bool,
) -> CookieRotationResult {
    if std::env::var(ENV_DISABLE_ROTATE_COOKIES).ok().as_deref() == Some("1") {
        return CookieRotationResult {
            attempted: false,
            success: false,
            status_code: None,
            rotated_cookie_names: Vec::new(),
            skipped_reason: Some(format!("{ENV_DISABLE_ROTATE_COOKIES}=1")),
            error: None,
        };
    }
    if !force && !limiter.try_claim(profile_key, Instant::now()) {
        return CookieRotationResult {
            attempted: false,
            success: false,
            status_code: None,
            rotated_cookie_names: Vec::new(),
            skipped_reason: Some("cooldown_60s".to_string()),
            error: None,
        };
    }

    let url = endpoint_override.unwrap_or(ROTATE_COOKIES_URL);
    let cookie_map = cookies_for_base(cookies, "https://accounts.google.com");
    let cookie_hdr = format_cookie_header(&cookie_map);

    let req = http
        .post(url)
        .header("Content-Type", "application/json")
        .header("Origin", "https://accounts.google.com")
        .header("User-Agent", USER_AGENT)
        .header("Cookie", cookie_hdr)
        .body(ROTATE_COOKIES_BODY);

    match req.send().await {
        Ok(resp) => {
            let status = resp.status().as_u16();
            let mut rotated = Vec::new();
            for val in resp.headers().get_all(reqwest::header::SET_COOKIE) {
                if let Ok(line) = val.to_str() {
                    if let Some(parsed) = parse_set_cookie_header(line, ".google.com") {
                        // RotateCookies is strictly limited to *SIDCC session freshness cookies.
                        if parsed.name.ends_with("SIDCC") {
                            rotated.push(parsed.name.clone());
                            upsert_cookie(cookies, parsed);
                        }
                    }
                }
            }
            let ok = (200..300).contains(&status);
            CookieRotationResult {
                attempted: true,
                success: ok,
                status_code: Some(status),
                rotated_cookie_names: rotated,
                skipped_reason: None,
                error: if ok {
                    None
                } else {
                    Some(format!("RotateCookies returned HTTP {status}"))
                },
            }
        }
        Err(e) => CookieRotationResult {
            attempted: true,
            success: false,
            status_code: None,
            rotated_cookie_names: Vec::new(),
            skipped_reason: None,
            error: Some(e.to_string()),
        },
    }
}

/// Upsert a cookie entry by `(name, normalized domain)` preserving `=` in values.
pub fn upsert_cookie(cookies: &mut Vec<CookieEntry>, incoming: CookieEntry) {
    let norm_dom = incoming.domain.trim().to_ascii_lowercase();
    if let Some(existing) = cookies.iter_mut().find(|c| {
        c.name == incoming.name && c.domain.trim().eq_ignore_ascii_case(&norm_dom)
    }) {
        *existing = incoming;
    } else {
        cookies.push(incoming);
    }
}

/// Per-profile automatic auth-recovery budget (900s cooldown, max 3 consecutive failures,
/// auto-resets whenever the credential revision/fingerprint changes).
#[derive(Debug)]
pub struct AuthRecoveryBudget {
    cooldown: Duration,
    max_failures: u32,
    state: Mutex<BTreeMap<String, ProfileBudgetState>>,
}

#[derive(Debug, Clone)]
struct ProfileBudgetState {
    revision: String,
    last_attempt: Option<Instant>,
    failures: u32,
}

impl Default for AuthRecoveryBudget {
    fn default() -> Self {
        Self::new(
            Duration::from_secs(AUTH_RECOVERY_COOLDOWN_SECS),
            AUTH_RECOVERY_MAX_FAILURES,
        )
    }
}

impl AuthRecoveryBudget {
    #[must_use]
    pub fn new(cooldown: Duration, max_failures: u32) -> Self {
        Self {
            cooldown,
            max_failures,
            state: Mutex::new(BTreeMap::new()),
        }
    }

    /// Reserve an automatic recovery slot if under failure ceiling and outside cooldown window.
    pub fn try_reserve(&self, profile: &str, revision: &str, now: Instant) -> bool {
        let mut guard = self.state.lock();
        let entry = guard
            .entry(profile.to_string())
            .or_insert_with(|| ProfileBudgetState {
                revision: revision.to_string(),
                last_attempt: None,
                failures: 0,
            });
        if entry.revision != revision {
            entry.revision = revision.to_string();
            entry.last_attempt = None;
            entry.failures = 0;
        }
        if self.max_failures > 0 && entry.failures >= self.max_failures {
            return false;
        }
        if let Some(prev) = entry.last_attempt {
            if now.saturating_duration_since(prev) < self.cooldown {
                return false;
            }
        }
        entry.last_attempt = Some(now);
        true
    }

    /// Record whether an automatic recovery attempt succeeded (resets failures on success).
    pub fn record_outcome(&self, profile: &str, success: bool) {
        let mut guard = self.state.lock();
        if let Some(entry) = guard.get_mut(profile) {
            if success {
                entry.failures = 0;
            } else {
                entry.failures = entry.failures.saturating_add(1);
            }
        }
    }

    /// Inspect failure count for diagnostics/tests.
    #[must_use]
    pub fn failures_for(&self, profile: &str) -> u32 {
        self.state.lock().get(profile).map_or(0, |s| s.failures)
    }
}

// =============================================================================
// AuthManager (Single-Flight Refresh + Circuit Breaker + Env Isolation)
// =============================================================================

/// Unified auth state coordinator for `RemoteNotebookClient`.
#[derive(Debug)]
pub struct AuthManager {
    profile: String,
    vault: CredentialVault,
    state: Mutex<Option<AuthBundle>>,
    refresh_mutex: AsyncMutex<()>,
    rotation_limiter: CookieRotationLimiter,
    recovery_budget: AuthRecoveryBudget,
    circuit_breaker: Arc<AuthChallengeCircuitBreaker>,
    handoff_manager: Arc<VisibleHandoffManager>,
}

impl AuthManager {
    #[must_use]
    pub fn new(
        profile: impl Into<String>,
        vault: CredentialVault,
        circuit_breaker: Arc<AuthChallengeCircuitBreaker>,
        handoff_manager: Arc<VisibleHandoffManager>,
    ) -> Self {
        Self {
            profile: profile.into(),
            vault,
            state: Mutex::new(None),
            refresh_mutex: AsyncMutex::new(()),
            rotation_limiter: CookieRotationLimiter::default(),
            recovery_budget: AuthRecoveryBudget::default(),
            circuit_breaker,
            handoff_manager,
        }
    }

    #[must_use]
    pub fn profile(&self) -> &str {
        &self.profile
    }

    #[must_use]
    pub fn vault(&self) -> &CredentialVault {
        &self.vault
    }

    #[must_use]
    pub fn circuit_breaker(&self) -> &AuthChallengeCircuitBreaker {
        &self.circuit_breaker
    }

    #[must_use]
    pub fn handoff_manager(&self) -> &VisibleHandoffManager {
        &self.handoff_manager
    }

    #[must_use]
    pub fn recovery_budget(&self) -> &AuthRecoveryBudget {
        &self.recovery_budget
    }

    #[must_use]
    pub fn rotation_limiter(&self) -> &CookieRotationLimiter {
        &self.rotation_limiter
    }

    /// Load an [`AuthBundle`] from explicit override, `NOTEBOOKLM_COOKIES` env var (never saved to disk!),
    /// or the encrypted [`CredentialVault`].
    pub fn load_or_resolve(&self) -> Result<AuthBundle, NotebookError> {
        if let Some(existing) = self.state.lock().clone() {
            return Ok(existing);
        }

        // 1. Environment variable override (ephemeral — NEVER persisted to disk!)
        if let Ok(raw_cookies) = std::env::var(ENV_NOTEBOOKLM_COOKIES) {
            let trimmed = raw_cookies.trim();
            if !trimmed.is_empty() {
                let cookies = parse_cookie_string(trimmed, ".google.com");
                let bundle = AuthBundle {
                    profile: self.profile.clone(),
                    cookies,
                    csrf_token: std::env::var(ENV_NOTEBOOKLM_CSRF_TOKEN).unwrap_or_default(),
                    session_id: std::env::var(ENV_NOTEBOOKLM_SESSION_ID).unwrap_or_default(),
                    build_label: String::new(),
                    base_host: String::new(),
                    email: None,
                    revision: None,
                    extracted_at_ms: now_epoch_ms(),
                    is_env_auth: true,
                };
                *self.state.lock() = Some(bundle.clone());
                return Ok(bundle);
            }
        }

        // 2. Encrypted vault profile
        let loaded = self.vault.load_profile(&self.profile)?.ok_or_else(|| {
            NotebookError::PolicyBlocked {
                code: "AUTH_NOT_CONFIGURED",
                reason: format!(
                    "no encrypted NotebookLM credentials stored for profile '{}'; run interactive login",
                    self.profile
                ),
            }
        })?;

        let default_domain = loaded
            .meta
            .base_host
            .as_deref()
            .filter(|h| !h.is_empty())
            .unwrap_or(".google.com");
        let cookies = parse_cookies_json(&loaded.secrets.cookies, default_domain);
        let bundle = AuthBundle {
            profile: loaded.profile,
            cookies,
            csrf_token: loaded.secrets.csrf_token,
            session_id: loaded.secrets.session_id,
            build_label: loaded.meta.build_label.unwrap_or_default(),
            base_host: loaded.meta.base_host.unwrap_or_default(),
            email: loaded.meta.email,
            revision: Some(loaded.revision),
            extracted_at_ms: loaded.secrets.extracted_at_ms,
            is_env_auth: false,
        };
        *self.state.lock() = Some(bundle.clone());
        Ok(bundle)
    }

    /// Install an explicit in-memory bundle (e.g. after login or in isolated tests).
    pub fn set_bundle(&self, bundle: AuthBundle) {
        *self.state.lock() = Some(bundle);
    }

    /// Snapshot the active bundle if loaded.
    #[must_use]
    pub fn current_bundle(&self) -> Option<AuthBundle> {
        self.state.lock().clone()
    }

    /// Persist mutated tokens to the encrypted vault UNLESS `bundle.is_env_auth == true`!
    pub fn persist_if_allowed(&self, bundle: &mut AuthBundle) -> Result<(), NotebookError> {
        if bundle.is_env_auth {
            // HARD INVARIANT: env-var NOTEBOOKLM_COOKIES must NEVER be written to disk!
            return Ok(());
        }
        let secrets = EncryptedSecretPayload {
            cookies: serde_json::to_value(&bundle.cookies)?,
            csrf_token: bundle.csrf_token.clone(),
            session_id: bundle.session_id.clone(),
            extracted_at_ms: bundle.extracted_at_ms,
        };
        let meta = ProfileMetadata {
            profile: bundle.profile.clone(),
            email: bundle.email.clone(),
            build_label: (!bundle.build_label.is_empty()).then(|| bundle.build_label.clone()),
            base_host: (!bundle.base_host.is_empty()).then(|| bundle.base_host.clone()),
            browser_backend: Some("omnia-cdp".to_string()),
            last_validated: Some(chrono::Utc::now().to_rfc3339()),
            updated_at: chrono::Utc::now().to_rfc3339(),
        };
        let new_rev = self
            .vault
            .save_profile(&bundle.profile, &secrets, meta, bundle.revision.as_deref())?;
        bundle.revision = Some(new_rev);
        *self.state.lock() = Some(bundle.clone());
        Ok(())
    }

    /// Record a server-rotated `f.sid` from `af.httprm` (never writes env-auth to disk).
    pub fn record_session_id(&self, sid: &str) {
        let mut guard = self.state.lock();
        if let Some(bundle) = guard.as_mut() {
            if bundle.session_id != sid {
                bundle.session_id = sid.to_string();
                let mut cloned = bundle.clone();
                drop(guard);
                let _ = self.persist_if_allowed(&mut cloned);
            }
        }
    }

    /// Merge `Set-Cookie` headers from an RPC response (preserving `=`, never writing env-auth to disk).
    pub fn record_set_cookies(&self, lines: &[String], default_domain: &str) {
        if lines.is_empty() {
            return;
        }
        let mut guard = self.state.lock();
        if let Some(bundle) = guard.as_mut() {
            let mut changed = false;
            for line in lines {
                if let Some(entry) = parse_set_cookie_header(line, default_domain) {
                    upsert_cookie(&mut bundle.cookies, entry);
                    changed = true;
                }
            }
            if changed {
                let mut cloned = bundle.clone();
                drop(guard);
                let _ = self.persist_if_allowed(&mut cloned);
            }
        }
    }

    /// Reload credentials from encrypted vault if another process wrote a newer revision.
    pub fn reload_if_newer(&self) -> Result<bool, NotebookError> {
        let current_rev = self
            .state
            .lock()
            .as_ref()
            .and_then(|b| if b.is_env_auth { None } else { b.revision.clone() });
        if self.state.lock().as_ref().is_some_and(|b| b.is_env_auth) {
            return Ok(false);
        }
        let disk_rev = self.vault.read_revision(&self.profile)?;
        if disk_rev.is_some() && disk_rev != current_rev {
            *self.state.lock() = None;
            let _ = self.load_or_resolve()?;
            return Ok(true);
        }
        Ok(false)
    }

    /// Single-flight async homepage token refresh (with best-effort `RotateCookies` first).
    /// Trips `AuthChallengeCircuitBreaker` + creates `VisibleHandoffTicket` on login/CAPTCHA redirects!
    pub async fn refresh_page_tokens_single_flight(
        &self,
        http: &reqwest::Client,
        base_url: &str,
        rotate_endpoint_override: Option<&str>,
    ) -> Result<AuthBundle, NotebookError> {
        self.circuit_breaker.check_allowed()?;
        let _flight = self.refresh_mutex.lock().await;
        self.circuit_breaker.check_allowed()?;

        let mut bundle = self.load_or_resolve()?;
        let prev_csrf = bundle.csrf_token.clone();

        // Best-effort RotateCookies (*SIDCC only, 60s cooldown)
        let _ = rotate_google_cookies(
            http,
            &mut bundle.cookies,
            &self.rotation_limiter,
            &self.profile,
            rotate_endpoint_override,
            false,
        )
        .await;

        let cookie_map = cookies_for_base(&bundle.cookies, base_url);
        let cookie_hdr = format_cookie_header(&cookie_map);
        let page_url = format!("{}/", base_url.trim_end_matches('/'));

        let resp = http
            .get(&page_url)
            .header("User-Agent", USER_AGENT)
            .header(
                "Accept",
                "text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8",
            )
            .header("Accept-Language", "en-US,en;q=0.9")
            .header("Sec-Fetch-Dest", "document")
            .header("Sec-Fetch-Mode", "navigate")
            .header("Sec-Fetch-Site", "none")
            .header("Sec-Fetch-User", "?1")
            .header("Cookie", cookie_hdr)
            .send()
            .await
            .map_err(|e| NotebookError::Http(format!("homepage token refresh failed: {e}")))?;

        let final_url = resp.url().to_string();
        let status = resp.status().as_u16();

        // Collect Set-Cookie headers before reading body
        let set_cookies: Vec<String> = resp
            .headers()
            .get_all(reqwest::header::SET_COOKIE)
            .iter()
            .filter_map(|v| v.to_str().ok().map(str::to_string))
            .collect();

        // Detect interactive Google login / sorry / CAPTCHA gates -> fail closed, ZERO bypass!
        let lower_url = final_url.to_ascii_lowercase();
        if lower_url.contains("accounts.google.com")
            || lower_url.contains("/sorry/")
            || lower_url.contains("challenge")
        {
            return Err(self.circuit_breaker.trip(
                &self.handoff_manager,
                &final_url,
                "Google authentication or challenge redirect detected; manual visible-browser sign-in required",
            ));
        }

        if status == 429 {
            return Err(self.circuit_breaker.trip(
                &self.handoff_manager,
                &final_url,
                "HTTP 429 rate-limit/challenge on NotebookLM page; manual visible-browser verification required",
            ));
        }

        if status != 200 {
            return Err(NotebookError::Http(format!(
                "NotebookLM homepage returned HTTP {status}"
            )));
        }

        let html = resp
            .text()
            .await
            .map_err(|e| NotebookError::Http(format!("read NotebookLM homepage: {e}")))?;

        let tokens = extract_page_tokens(&html);
        if tokens.signed_out {
            return Err(self.circuit_breaker.trip(
                &self.handoff_manager,
                base_url,
                "Google session is signed out (landing-header-signin); manual visible-browser login required",
            ));
        }

        let Some(csrf) = tokens.csrf_token else {
            return Err(self.circuit_breaker.trip(
                &self.handoff_manager,
                base_url,
                "Could not extract SNlM0e CSRF token from NotebookLM page; manual visible-browser login required",
            ));
        };

        for line in &set_cookies {
            if let Some(c) = parse_set_cookie_header(line, ".google.com") {
                upsert_cookie(&mut bundle.cookies, c);
            }
        }
        bundle.csrf_token = csrf;
        if let Some(sid) = tokens.session_id {
            bundle.session_id = sid;
        }
        if let Some(bl) = tokens.build_label {
            bundle.build_label = bl;
        }
        bundle.extracted_at_ms = now_epoch_ms();

        *self.state.lock() = Some(bundle.clone());
        if bundle.csrf_token != prev_csrf || !set_cookies.is_empty() {
            let _ = self.persist_if_allowed(&mut bundle);
        }
        Ok(bundle)
    }
}

// =============================================================================
// 4-Lane Auth Replay Forensics (`run_auth_replay_forensics`)
// =============================================================================

/// Outcome of a single diagnostic lane in the 4-Lane Auth Replay Forensics matrix.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthReplayLaneResult {
    /// One of `"saved_http"`, `"post_rotate_http"`, `"fresh_cdp_http"`, `"inpage_cdp_fetch"`.
    pub name: String,
    pub attempted: bool,
    pub valid: bool,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notebook_count: Option<usize>,
    pub detail: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    pub latency_ms: u64,
}

/// Root-cause verdict distinguishing ordinary stale cookies from DBSC device binding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthReplayDiagnosis {
    HttpOk,
    CookieFreshness,
    StaleCookies,
    DbscDeviceBound,
    HttpFailedCdpSkipped,
    NotConfigured,
    AllFailed,
}

/// Structured report emitted by [`run_auth_replay_forensics`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthReplayForensicsReport {
    pub ok: bool,
    pub profile: String,
    pub diagnosis: AuthReplayDiagnosis,
    pub recommended_transport: String,
    pub recommendation: String,
    pub lanes: Vec<AuthReplayLaneResult>,
}

/// Optional endpoint overrides for deterministic loopback testing of 4-lane forensics.
#[derive(Debug, Clone, Default)]
pub struct AuthForensicsOptions {
    pub include_cdp: bool,
    pub timeout_secs: u64,
    pub base_url_override: Option<String>,
    pub rotate_url_override: Option<String>,
    pub home_override: Option<std::path::PathBuf>,
}

/// Pure classifier mapping the 4 forensics lanes to a deterministic root-cause diagnosis.
///
/// Key scientific invariant: `DbscDeviceBound` is ONLY diagnosed when `fresh_cdp_http` was
/// attempted and FAILED while `inpage_cdp_fetch` SUCCEEDED — preventing stale on-disk cookies
/// from being misclassified as Device-Bound Session Credentials (DBSC).
#[must_use]
pub fn classify_auth_replay_lanes(
    profile: &str,
    lanes: Vec<AuthReplayLaneResult>,
) -> AuthReplayForensicsReport {
    let find = |name: &str| lanes.iter().find(|l| l.name == name);
    let saved = find("saved_http");
    let rotated = find("post_rotate_http");
    let fresh = find("fresh_cdp_http");
    let inpage = find("inpage_cdp_fetch");

    if saved.is_some_and(|l| l.valid) {
        return AuthReplayForensicsReport {
            ok: true,
            profile: profile.to_string(),
            diagnosis: AuthReplayDiagnosis::HttpOk,
            recommended_transport: "http".to_string(),
            recommendation:
                "Saved credentials succeed over direct HTTP; no CDP transport fallback needed."
                    .to_string(),
            lanes,
        };
    }

    if rotated.is_some_and(|l| l.valid) {
        return AuthReplayForensicsReport {
            ok: true,
            profile: profile.to_string(),
            diagnosis: AuthReplayDiagnosis::CookieFreshness,
            recommended_transport: "http".to_string(),
            recommendation:
                "Saved HTTP replay failed until RotateCookies refreshed *SIDCC; keep RotateCookies enabled."
                    .to_string(),
            lanes,
        };
    }

    if fresh.is_some_and(|l| l.attempted && l.valid) {
        return AuthReplayForensicsReport {
            ok: false,
            profile: profile.to_string(),
            diagnosis: AuthReplayDiagnosis::StaleCookies,
            recommended_transport: "http".to_string(),
            recommendation:
                "Saved cookies were stale, NOT DBSC device-bound. Fresh CDP cookies worked over plain HTTP; re-save credentials."
                    .to_string(),
            lanes,
        };
    }

    if fresh.is_some_and(|l| l.attempted && !l.valid)
        && inpage.is_some_and(|l| l.attempted && l.valid)
    {
        return AuthReplayForensicsReport {
            ok: false,
            profile: profile.to_string(),
            diagnosis: AuthReplayDiagnosis::DbscDeviceBound,
            recommended_transport: "cdp".to_string(),
            recommendation:
                "Freshly extracted cookies failed over plain HTTP while in-page CDP fetch succeeded (DBSC device binding confirmed). Enable opt-in CDP RPC transport."
                    .to_string(),
            lanes,
        };
    }

    if inpage.is_none_or(|l| !l.attempted) {
        return AuthReplayForensicsReport {
            ok: false,
            profile: profile.to_string(),
            diagnosis: AuthReplayDiagnosis::HttpFailedCdpSkipped,
            recommended_transport: "http".to_string(),
            recommendation:
                "HTTP replay failed and CDP lanes were skipped/unavailable. Run visible browser login or re-run with include_cdp=true."
                    .to_string(),
            lanes,
        };
    }

    AuthReplayForensicsReport {
        ok: false,
        profile: profile.to_string(),
        diagnosis: AuthReplayDiagnosis::AllFailed,
        recommended_transport: "manual_login".to_string(),
        recommendation:
            "All 4 replay lanes failed. Complete interactive visible-browser login (MANUAL_VISIBLE_BROWSER_ONLY)."
                .to_string(),
        lanes,
    }
}

/// Run the 4-Lane Auth Replay Forensics diagnostic against saved profile credentials:
/// 1. `saved_http`: replay `wXbhsf` directly via `reqwest` with saved cookies (no recovery).
/// 2. `post_rotate_http`: POST `RotateCookies`, then replay `wXbhsf` via `reqwest`.
/// 3. `fresh_cdp_http`: extract live cookies/tokens from headless CDP profile, replay via `reqwest`.
/// 4. `inpage_cdp_fetch`: execute `wXbhsf` via in-page `fetch()` inside the same CDP session.
pub async fn run_auth_replay_forensics(
    vault: &CredentialVault,
    profile: &str,
    opts: &AuthForensicsOptions,
) -> AuthReplayForensicsReport {
    let loaded = match vault.load_profile(profile) {
        Ok(Some(p)) => p,
        Ok(None) => {
            return AuthReplayForensicsReport {
                ok: false,
                profile: profile.to_string(),
                diagnosis: AuthReplayDiagnosis::NotConfigured,
                recommended_transport: "manual_login".to_string(),
                recommendation: format!(
                    "No encrypted profile found for '{profile}'. Run interactive visible-browser login first."
                ),
                lanes: Vec::new(),
            };
        }
        Err(e) => {
            return AuthReplayForensicsReport {
                ok: false,
                profile: profile.to_string(),
                diagnosis: AuthReplayDiagnosis::AllFailed,
                recommended_transport: "manual_login".to_string(),
                recommendation: format!("Failed to decrypt profile '{profile}': {e}"),
                lanes: vec![AuthReplayLaneResult {
                    name: "saved_http".to_string(),
                    attempted: true,
                    valid: false,
                    status: "error".to_string(),
                    notebook_count: None,
                    detail: "Vault decryption error".to_string(),
                    error: Some(e.to_string()),
                    latency_ms: 0,
                }],
            };
        }
    };

    let base_url = opts
        .base_url_override
        .clone()
        .or_else(|| {
            loaded.meta.base_host.as_deref().and_then(|h| {
                let t = h.trim();
                if t.is_empty() {
                    None
                } else if t.starts_with("http://") || t.starts_with("https://") {
                    Some(t.trim_end_matches('/').to_string())
                } else {
                    Some(format!("https://{t}"))
                }
            })
        })
        .unwrap_or_else(|| PERSONAL_BASE_URL.to_string());

    let timeout = Duration::from_secs(opts.timeout_secs.max(5));
    let http = match reqwest::Client::builder()
        .timeout(timeout)
        .redirect(reqwest::redirect::Policy::limited(5))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            return AuthReplayForensicsReport {
                ok: false,
                profile: profile.to_string(),
                diagnosis: AuthReplayDiagnosis::AllFailed,
                recommended_transport: "http".to_string(),
                recommendation: format!("Failed to construct HTTP client: {e}"),
                lanes: Vec::new(),
            };
        }
    };

    let cookies = parse_cookies_json(&loaded.secrets.cookies, ".google.com");
    let bl = loaded
        .meta
        .build_label
        .clone()
        .unwrap_or_else(|| crate::remote::constants::DEFAULT_BL.to_string());

    // Lane 1: saved_http
    let t0 = Instant::now();
    let lane1 = match probe_list_notebooks_http(
        &http,
        &base_url,
        &cookies,
        &loaded.secrets.csrf_token,
        &loaded.secrets.session_id,
        &bl,
    )
    .await
    {
        Ok(count) => AuthReplayLaneResult {
            name: "saved_http".to_string(),
            attempted: true,
            valid: true,
            status: "ok".to_string(),
            notebook_count: Some(count),
            detail: "Saved cookies/tokens replayed directly over HTTP.".to_string(),
            error: None,
            latency_ms: t0.elapsed().as_millis() as u64,
        },
        Err(err) => AuthReplayLaneResult {
            name: "saved_http".to_string(),
            attempted: true,
            valid: false,
            status: "failed".to_string(),
            notebook_count: None,
            detail: "Saved cookies/tokens rejected over direct HTTP.".to_string(),
            error: Some(err),
            latency_ms: t0.elapsed().as_millis() as u64,
        },
    };

    // Lane 2: post_rotate_http
    let t1 = Instant::now();
    let mut rotated_cookies = cookies.clone();
    let limiter = CookieRotationLimiter::new(Duration::from_secs(0));
    let rot = rotate_google_cookies(
        &http,
        &mut rotated_cookies,
        &limiter,
        profile,
        opts.rotate_url_override.as_deref(),
        true,
    )
    .await;
    let lane2 = if !rot.success {
        AuthReplayLaneResult {
            name: "post_rotate_http".to_string(),
            attempted: rot.attempted,
            valid: false,
            status: "failed".to_string(),
            notebook_count: None,
            detail: "RotateCookies failed before replay probe.".to_string(),
            error: rot.error.or(rot.skipped_reason),
            latency_ms: t1.elapsed().as_millis() as u64,
        }
    } else {
        match probe_list_notebooks_http(
            &http,
            &base_url,
            &rotated_cookies,
            &loaded.secrets.csrf_token,
            &loaded.secrets.session_id,
            &bl,
        )
        .await
        {
            Ok(count) => AuthReplayLaneResult {
                name: "post_rotate_http".to_string(),
                attempted: true,
                valid: true,
                status: "ok".to_string(),
                notebook_count: Some(count),
                detail: "RotateCookies succeeded and HTTP replay passed.".to_string(),
                error: None,
                latency_ms: t1.elapsed().as_millis() as u64,
            },
            Err(err) => AuthReplayLaneResult {
                name: "post_rotate_http".to_string(),
                attempted: true,
                valid: false,
                status: "failed".to_string(),
                notebook_count: None,
                detail: "RotateCookies succeeded, but HTTP replay still failed.".to_string(),
                error: Some(err),
                latency_ms: t1.elapsed().as_millis() as u64,
            },
        }
    };

    // Lanes 3 & 4: fresh_cdp_http + inpage_cdp_fetch
    let (lane3, lane4) = if !opts.include_cdp {
        (
            AuthReplayLaneResult {
                name: "fresh_cdp_http".to_string(),
                attempted: false,
                valid: false,
                status: "skipped".to_string(),
                notebook_count: None,
                detail: "Skipped (include_cdp=false).".to_string(),
                error: None,
                latency_ms: 0,
            },
            AuthReplayLaneResult {
                name: "inpage_cdp_fetch".to_string(),
                attempted: false,
                valid: false,
                status: "skipped".to_string(),
                notebook_count: None,
                detail: "Skipped (include_cdp=false).".to_string(),
                error: None,
                latency_ms: 0,
            },
        )
    } else {
        probe_cdp_forensics_lanes(
            &http,
            vault.home_dir(),
            profile,
            &base_url,
            &bl,
            timeout,
        )
        .await
    };

    classify_auth_replay_lanes(profile, vec![lane1, lane2, lane3, lane4])
}

async fn probe_cdp_forensics_lanes(
    http: &reqwest::Client,
    home_dir: &Path,
    profile: &str,
    base_url: &str,
    fallback_bl: &str,
    timeout: Duration,
) -> (AuthReplayLaneResult, AuthReplayLaneResult) {
    let browser_dir = home_dir.join("profiles").join(profile).join("browser-profile");
    if !browser_dir.exists() {
        return (
            AuthReplayLaneResult {
                name: "fresh_cdp_http".to_string(),
                attempted: false,
                valid: false,
                status: "skipped".to_string(),
                notebook_count: None,
                detail: "No saved browser profile directory available for CDP.".to_string(),
                error: None,
                latency_ms: 0,
            },
            AuthReplayLaneResult {
                name: "inpage_cdp_fetch".to_string(),
                attempted: false,
                valid: false,
                status: "skipped".to_string(),
                notebook_count: None,
                detail: "No saved browser profile directory available for CDP.".to_string(),
                error: None,
                latency_ms: 0,
            },
        );
    }

    let t_start = Instant::now();
    let launched = match crate::remote::cdp::launch_cdp_browser(&browser_dir, base_url, true).await {
        Ok(b) => b,
        Err(e) => {
            let msg = e.to_string();
            let ms = t_start.elapsed().as_millis() as u64;
            return (
                AuthReplayLaneResult {
                    name: "fresh_cdp_http".to_string(),
                    attempted: true,
                    valid: false,
                    status: "failed".to_string(),
                    notebook_count: None,
                    detail: "Failed to launch headless Chromium for CDP probe.".to_string(),
                    error: Some(msg.clone()),
                    latency_ms: ms,
                },
                AuthReplayLaneResult {
                    name: "inpage_cdp_fetch".to_string(),
                    attempted: true,
                    valid: false,
                    status: "failed".to_string(),
                    notebook_count: None,
                    detail: "Failed to launch headless Chromium for CDP probe.".to_string(),
                    error: Some(msg),
                    latency_ms: ms,
                },
            );
        }
    };

    let ws_url = match crate::remote::cdp::discover_page_ws_url(launched.port(), timeout).await {
        Ok(u) => u,
        Err(e) => {
            let msg = e.to_string();
            let ms = t_start.elapsed().as_millis() as u64;
            return (
                AuthReplayLaneResult {
                    name: "fresh_cdp_http".to_string(),
                    attempted: true,
                    valid: false,
                    status: "failed".to_string(),
                    notebook_count: None,
                    detail: "Could not attach to CDP page WebSocket.".to_string(),
                    error: Some(msg.clone()),
                    latency_ms: ms,
                },
                AuthReplayLaneResult {
                    name: "inpage_cdp_fetch".to_string(),
                    attempted: true,
                    valid: false,
                    status: "failed".to_string(),
                    notebook_count: None,
                    detail: "Could not attach to CDP page WebSocket.".to_string(),
                    error: Some(msg),
                    latency_ms: ms,
                },
            );
        }
    };

    let extracted = match crate::remote::cdp::extract_tokens_over_cdp(&ws_url, base_url, timeout).await
    {
        Ok(t) => t,
        Err(e) => {
            let msg = e.to_string();
            let ms = t_start.elapsed().as_millis() as u64;
            return (
                AuthReplayLaneResult {
                    name: "fresh_cdp_http".to_string(),
                    attempted: true,
                    valid: false,
                    status: "failed".to_string(),
                    notebook_count: None,
                    detail: "CDP profile not signed in or WIZ_global_data missing.".to_string(),
                    error: Some(msg.clone()),
                    latency_ms: ms,
                },
                AuthReplayLaneResult {
                    name: "inpage_cdp_fetch".to_string(),
                    attempted: true,
                    valid: false,
                    status: "failed".to_string(),
                    notebook_count: None,
                    detail: "CDP profile not signed in or WIZ_global_data missing.".to_string(),
                    error: Some(msg),
                    latency_ms: ms,
                },
            );
        }
    };

    let bl = if extracted.build_label.is_empty() {
        fallback_bl.to_string()
    } else {
        extracted.build_label.clone()
    };

    let t3 = Instant::now();
    let lane3 = match probe_list_notebooks_http(
        http,
        base_url,
        &extracted.cookies,
        &extracted.csrf_token,
        &extracted.session_id,
        &bl,
    )
    .await
    {
        Ok(count) => AuthReplayLaneResult {
            name: "fresh_cdp_http".to_string(),
            attempted: true,
            valid: true,
            status: "ok".to_string(),
            notebook_count: Some(count),
            detail: "Fresh CDP cookies/tokens replayed successfully over plain HTTP.".to_string(),
            error: None,
            latency_ms: t3.elapsed().as_millis() as u64,
        },
        Err(err) => AuthReplayLaneResult {
            name: "fresh_cdp_http".to_string(),
            attempted: true,
            valid: false,
            status: "failed".to_string(),
            notebook_count: None,
            detail: "Fresh CDP cookies failed over plain HTTP (possible DBSC binding)."
                .to_string(),
            error: Some(err),
            latency_ms: t3.elapsed().as_millis() as u64,
        },
    };

    let t4 = Instant::now();
    let rpc_url = build_probe_batchexecute_url(base_url, &bl, &extracted.session_id);
    let rpc_body = build_batchexecute_body(
        RPC_LIST_NOTEBOOKS,
        &serde_json::json!([null, 1, null, [2]]),
        &extracted.csrf_token,
    );
    let lane4 =
        match crate::remote::cdp::cdp_fetch_batchexecute(&ws_url, &rpc_url, &rpc_body, timeout)
            .await
        {
            Ok(res) if res.status_code == 200 => match parse_list_notebooks_count(&res.text) {
                Ok(count) => AuthReplayLaneResult {
                    name: "inpage_cdp_fetch".to_string(),
                    attempted: true,
                    valid: true,
                    status: "ok".to_string(),
                    notebook_count: Some(count),
                    detail: "In-page CDP fetch() succeeded inside browser session.".to_string(),
                    error: None,
                    latency_ms: t4.elapsed().as_millis() as u64,
                },
                Err(err) => AuthReplayLaneResult {
                    name: "inpage_cdp_fetch".to_string(),
                    attempted: true,
                    valid: false,
                    status: "failed".to_string(),
                    notebook_count: None,
                    detail: "In-page CDP fetch() returned RPC error.".to_string(),
                    error: Some(err),
                    latency_ms: t4.elapsed().as_millis() as u64,
                },
            },
            Ok(res) => AuthReplayLaneResult {
                name: "inpage_cdp_fetch".to_string(),
                attempted: true,
                valid: false,
                status: "failed".to_string(),
                notebook_count: None,
                detail: format!("In-page CDP fetch() returned HTTP {}.", res.status_code),
                error: Some(format!("HTTP {}", res.status_code)),
                latency_ms: t4.elapsed().as_millis() as u64,
            },
            Err(e) => AuthReplayLaneResult {
                name: "inpage_cdp_fetch".to_string(),
                attempted: true,
                valid: false,
                status: "failed".to_string(),
                notebook_count: None,
                detail: "In-page CDP fetch() transport failure.".to_string(),
                error: Some(e.to_string()),
                latency_ms: t4.elapsed().as_millis() as u64,
            },
        };

    // `launched` is dropped here, killing the headless Chromium child cleanly.
    drop(launched);
    (lane3, lane4)
}

fn build_probe_batchexecute_url(base_url: &str, bl: &str, session_id: &str) -> String {
    let base = base_url.trim_end_matches('/');
    let mut url = format!(
        "{base}{BATCHEXECUTE_PATH}?rpcids={RPC_LIST_NOTEBOOKS}&source-path=%2F&bl={bl}&hl=en&rt=c"
    );
    if !session_id.is_empty() {
        url.push_str("&f.sid=");
        url.push_str(&crate::remote::wire::percent_encode_component(session_id));
    }
    url
}

async fn probe_list_notebooks_http(
    http: &reqwest::Client,
    base_url: &str,
    cookies: &[CookieEntry],
    csrf_token: &str,
    session_id: &str,
    bl: &str,
) -> Result<usize, String> {
    let url = build_probe_batchexecute_url(base_url, bl, session_id);
    let body = build_batchexecute_body(
        RPC_LIST_NOTEBOOKS,
        &serde_json::json!([null, 1, null, [2]]),
        csrf_token,
    );
    let scoped = if is_enterprise_base_url(base_url) || base_url.starts_with("http://127.0.0.1") {
        // On loopback mock servers in tests, accept `.google.com` cookies too.
        let mut m = cookies_for_base(cookies, base_url);
        if m.is_empty() {
            m = cookies_for_base(cookies, PERSONAL_BASE_URL);
        }
        m
    } else {
        cookies_for_base(cookies, base_url)
    };
    let cookie_hdr = format_cookie_header(&scoped);

    let mut req = http
        .post(&url)
        .header(
            "Content-Type",
            "application/x-www-form-urlencoded;charset=UTF-8",
        )
        .header("Origin", base_url.trim_end_matches('/'))
        .header("Referer", format!("{}/", base_url.trim_end_matches('/')))
        .header("X-Same-Domain", "1")
        .header("User-Agent", USER_AGENT)
        .header("Cookie", cookie_hdr)
        .body(body);
    if !csrf_token.is_empty() {
        req = req.header("X-Goog-Csrf-Token", csrf_token);
    }
    let resp = req.send().await.map_err(|e| e.to_string())?;
    let status = resp.status().as_u16();
    let text = resp.text().await.map_err(|e| e.to_string())?;
    if status != 200 {
        return Err(format!("HTTP {status}"));
    }
    parse_list_notebooks_count(&text)
}

fn parse_list_notebooks_count(raw_response: &str) -> Result<usize, String> {
    let parsed = parse_batchexecute_response(raw_response);
    let extracted = extract_rpc_result(&parsed, RPC_LIST_NOTEBOOKS).map_err(|e| e.to_string())?;
    let Some(payload) = extracted.payload else {
        return Err("empty wrb.fr payload".to_string());
    };
    let list = payload
        .as_array()
        .and_then(|outer| outer.first().and_then(Value::as_array).or(Some(outer)))
        .ok_or_else(|| "unexpected notebook list payload".to_string())?;
    Ok(list.len())
}
