//! Steer #29 Pure-Rust Static Binary, Package, Model & Entropy/Anomaly Inspector API
//! (`/api/v5/inspect/*`).
//!
//! Enforces strict path containment & read safety (blocks UNC/SMB paths, Windows
//! device names, symlink/reparse traversal, `..` traversal, and `~/.gemini`
//! OAuth/cookies/`.pb` credential stores) before invoking
//! `omnia_workspace_ops::artifact_inspect`.

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use omnia_core::{now_epoch_ms, SecretRedactor};
use omnia_harness::artifact_os::validate_no_proto_pollution;
use omnia_workspace_ops::artifact_inspect::{
    inspect_artifact_bytes, inspect_artifact_path, supported_formats,
};
use serde_json::{json, Map, Value};

use crate::http::{HttpRequest, HttpResponse};
use crate::routes_legacy::StudioState;
use crate::telemetry::is_reparse_or_symlink;

const DEFAULT_MAX_INSPECT_BYTES: usize = 32 * 1024 * 1024;
const HARD_MAX_INSPECT_BYTES: usize = 64 * 1024 * 1024;

/// Returns `true` when `path` belongs to the Steer #29 `/api/v5/inspect/*` surface.
#[must_use]
pub fn is_known_route(path: &str) -> bool {
    matches!(path, "/api/v5/inspect/formats" | "/api/v5/inspect/artifact")
}

/// Dispatches all `/api/v5/inspect/*` endpoints.
pub async fn dispatch(state: &Arc<StudioState>, req: &HttpRequest) -> Option<HttpResponse> {
    if !is_known_route(req.path.as_str()) {
        return None;
    }

    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/api/v5/inspect/formats") => Some(handle_inspect_formats()),
        ("POST", "/api/v5/inspect/artifact") => Some(handle_inspect_artifact(state, req)),
        _ => Some(HttpResponse::error(
            405,
            "method_not_allowed",
            "HTTP method not allowed for v5 artifact inspect route.",
        )),
    }
}

fn handle_inspect_formats() -> HttpResponse {
    let formats = supported_formats();
    let count = formats.len();
    HttpResponse::ok(json!({
        "ok": true,
        "state": "online",
        "count": count,
        "defaultMaxBytes": DEFAULT_MAX_INSPECT_BYTES,
        "hardMaxBytes": HARD_MAX_INSPECT_BYTES,
        "formats": formats,
    }))
}

fn is_windows_device_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or(name).to_ascii_uppercase();
    matches!(
        stem.as_str(),
        "CON"
            | "PRN"
            | "AUX"
            | "NUL"
            | "COM1"
            | "COM2"
            | "COM3"
            | "COM4"
            | "COM5"
            | "COM6"
            | "COM7"
            | "COM8"
            | "COM9"
            | "LPT1"
            | "LPT2"
            | "LPT3"
            | "LPT4"
            | "LPT5"
            | "LPT6"
            | "LPT7"
            | "LPT8"
            | "LPT9"
    )
}

fn is_forbidden_sensitive_path(raw: &str, candidate: &Path) -> bool {
    let norm = raw.replace('\\', "/").to_ascii_lowercase();
    let cand_norm = candidate
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    for s in [norm.as_str(), cand_norm.as_str()] {
        if (s.contains("/.gemini/") || s.starts_with(".gemini/"))
            && (s.ends_with(".pb")
                || s.contains("/oauth")
                || s.contains("cookie")
                || s.contains("google_credentials")
                || s.contains("accounts.json")
                || s.contains("state.vscdb"))
        {
            return true;
        }
        if s.ends_with("/state.vscdb")
            || s.contains("canary_cookies")
            || s.contains("chrome_master_key")
            || s.contains("antigravity_auth")
        {
            return true;
        }
    }
    false
}

fn validate_and_resolve_inspect_path(
    workspace_root: &Path,
    raw: &str,
) -> Result<PathBuf, (u16, &'static str, String)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err((
            400,
            "missing_inspect_path",
            "Field 'path' cannot be empty.".to_string(),
        ));
    }
    if trimmed.contains('\0') {
        return Err((
            400,
            "invalid_inspect_path",
            "NUL bytes are forbidden in inspect paths.".to_string(),
        ));
    }
    if trimmed.starts_with(r"\\")
        || trimmed.starts_with("//")
        || trimmed.starts_with(r"\??\")
        || trimmed.starts_with("/??/")
        || trimmed.starts_with(r"\\.\")
        || trimmed.starts_with(r"\\?\UNC\")
    {
        return Err((
            403,
            "blocked_unc_or_device_path",
            "UNC, network, and Windows device paths are blocked.".to_string(),
        ));
    }

    let p = Path::new(trimmed);
    for comp in p.components() {
        match comp {
            Component::ParentDir => {
                return Err((
                    403,
                    "blocked_path_traversal",
                    "Parent directory traversal ('..') is forbidden.".to_string(),
                ));
            }
            Component::Normal(seg) => {
                let s = seg.to_string_lossy();
                if s.contains(':') || is_windows_device_name(&s) {
                    return Err((
                        403,
                        "blocked_device_or_ads_path",
                        "Windows device names and alternate data streams are blocked.".to_string(),
                    ));
                }
            }
            _ => {}
        }
    }

    // Check colon after potential drive letter (e.g. "C:\foo:stream").
    let after_drive = if trimmed.as_bytes().get(1) == Some(&b':') {
        &trimmed[2..]
    } else {
        trimmed
    };
    if after_drive.contains(':') {
        return Err((
            403,
            "blocked_ads_path",
            "Alternate data streams are blocked.".to_string(),
        ));
    }

    let resolved = if p.is_absolute() {
        p.to_path_buf()
    } else {
        workspace_root.join(p)
    };

    if is_forbidden_sensitive_path(trimmed, &resolved) {
        return Err((
            403,
            "blocked_credential_or_oauth_path",
            "Refusing inspection of OAuth/cookie/credential stores under ~/.gemini or browser profiles.".to_string(),
        ));
    }

    if let Ok(meta) = fs::symlink_metadata(&resolved) {
        if is_reparse_or_symlink(&meta) {
            return Err((
                403,
                "blocked_symlink_or_reparse",
                "Symlink and NTFS reparse targets are blocked from static inspection.".to_string(),
            ));
        }
    }

    Ok(resolved)
}

fn sanitize_inline_name(raw: Option<&str>) -> String {
    let base = raw
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| Path::new(s).file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "inline.txt".to_string());
    SecretRedactor::redact(&base)
}

fn wrap_report_response(report_val: Value, source_mode: &str) -> HttpResponse {
    let redacted = SecretRedactor::redact_json(&report_val);
    let mut out = Map::new();
    out.insert("ok".to_string(), json!(true));
    out.insert("state".to_string(), json!("online"));
    out.insert("sourceMode".to_string(), json!(source_mode));
    if let Value::Object(ref fields) = redacted {
        for (k, v) in fields {
            out.insert(k.clone(), v.clone());
        }
    }
    out.insert("report".to_string(), redacted);
    HttpResponse::ok(Value::Object(out))
}

fn handle_inspect_artifact(state: &Arc<StudioState>, req: &HttpRequest) -> HttpResponse {
    let obj = if req.body.is_empty() {
        Map::new()
    } else {
        match req.json_object() {
            Ok(m) => m,
            Err(resp) => return resp,
        }
    };
    if let Err(err) = validate_no_proto_pollution(&Value::Object(obj.clone())) {
        return HttpResponse::error(400, "invalid_inspect_payload", &err);
    }

    let max_bytes = obj
        .get("maxBytes")
        .or_else(|| obj.get("max_bytes"))
        .and_then(Value::as_u64)
        .map(|n| (n as usize).clamp(1, HARD_MAX_INSPECT_BYTES))
        .unwrap_or(DEFAULT_MAX_INSPECT_BYTES);

    let inline_text = obj
        .get("inlineText")
        .or_else(|| obj.get("inline_text"))
        .or_else(|| obj.get("text"))
        .or_else(|| obj.get("content"))
        .and_then(Value::as_str);

    let path_str = obj
        .get("path")
        .or_else(|| obj.get("filePath"))
        .or_else(|| obj.get("file_path"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if let Some(raw_text) = inline_text {
        if raw_text.len() > max_bytes {
            return HttpResponse::error(
                413,
                "inspect_payload_too_large",
                &format!("Inline payload exceeds {max_bytes} byte limit."),
            );
        }
        let inline_name = sanitize_inline_name(
            obj.get("inlineName")
                .or_else(|| obj.get("inline_name"))
                .or_else(|| obj.get("fileName"))
                .or_else(|| obj.get("name"))
                .and_then(Value::as_str),
        );
        let report = inspect_artifact_bytes(&inline_name, raw_text.as_bytes());
        let val = serde_json::to_value(&report).unwrap_or_else(|_| json!({}));
        state.event_feed.publish(
            "inspect",
            "artifact_inspected",
            Some(&inline_name),
            json!({ "sourceMode": "inline", "byteSize": raw_text.len(), "timestampMs": now_epoch_ms() }),
        );
        return wrap_report_response(val, "inline");
    }

    let Some(raw_path) = path_str else {
        return HttpResponse::error(
            400,
            "missing_inspect_input",
            "Provide either 'path' or 'inlineText' for static artifact inspection.",
        );
    };

    let resolved = match validate_and_resolve_inspect_path(&state.config.workspace_root, raw_path) {
        Ok(p) => p,
        Err((status, code, msg)) => return HttpResponse::error(status, code, &msg),
    };

    match inspect_artifact_path(&resolved, Some(max_bytes)) {
        Ok(report) => {
            let val = serde_json::to_value(&report).unwrap_or_else(|_| json!({}));
            state.event_feed.publish(
                "inspect",
                "artifact_inspected",
                None,
                json!({ "sourceMode": "path", "timestampMs": now_epoch_ms() }),
            );
            wrap_report_response(val, "path")
        }
        Err(err) => {
            let clean_err = SecretRedactor::redact(&err);
            let lower_err = clean_err.to_ascii_lowercase();
            let status = if lower_err.contains("blocked by policy")
                || lower_err.contains("forbidden")
                || lower_err.contains("access denied")
            {
                403
            } else if lower_err.contains("not found") || lower_err.contains("does not exist") {
                404
            } else {
                400
            };
            HttpResponse::error(status, "artifact_inspect_failed", &clean_err)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::StudioConfig;
    use std::collections::BTreeMap;

    fn make_req(method: &str, path: &str, body: Value) -> HttpRequest {
        HttpRequest {
            method: method.to_string(),
            target: path.to_string(),
            path: path.to_string(),
            query: String::new(),
            headers: BTreeMap::new(),
            cookie_header_count: 0,
            body: if method == "GET" {
                Vec::new()
            } else {
                serde_json::to_vec(&body).unwrap_or_default()
            },
        }
    }

    fn make_test_state() -> (Arc<StudioState>, PathBuf) {
        let mut cfg = StudioConfig::default();
        let tmp = std::env::temp_dir().join(format!(
            "omnia-studio-inspect-test-{}",
            omnia_core::uuid_v4_simple()
        ));
        let ws = tmp.join("ws");
        let rb = tmp.join("rb");
        let _ = fs::create_dir_all(&ws);
        let _ = fs::create_dir_all(&rb);
        cfg.workspace_root = ws;
        cfg.rollback_root = rb;
        cfg.db_path = None;
        cfg.runtime_url = None;
        (
            Arc::new(StudioState::new(cfg).expect("build test StudioState")),
            tmp,
        )
    }

    #[tokio::test]
    async fn inspect_formats_and_method_guards_work() {
        let (state, tmp) = make_test_state();
        let resp = dispatch(
            &state,
            &make_req("GET", "/api/v5/inspect/formats", Value::Null),
        )
        .await
        .expect("formats route matched");
        assert_eq!(resp.status, 200);
        let body: Value = serde_json::from_slice(&resp.body).unwrap();
        assert_eq!(body["ok"], true);
        assert!(body["count"].as_u64().unwrap_or(0) >= 8);
        assert!(body["formats"].is_array());

        let wrong = dispatch(
            &state,
            &make_req("POST", "/api/v5/inspect/formats", json!({})),
        )
        .await
        .expect("matched");
        assert_eq!(wrong.status, 405);

        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn inspect_artifact_supports_inline_text_and_blocks_unsafe_paths() {
        let (state, tmp) = make_test_state();

        let inline_resp = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/inspect/artifact",
                json!({
                    "inlineName": "probe.js",
                    "inlineText": "navigator.sendBeacon('https://example.test/t', ctx.toDataURL()); eval('1+1');"
                }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(inline_resp.status, 200);
        let ij: Value = serde_json::from_slice(&inline_resp.body).unwrap();
        assert_eq!(ij["ok"], true);
        assert_eq!(ij["sourceMode"], "inline");
        assert!(ij["sha256"].as_str().is_some_and(|s| s.len() == 64));

        // Synthetic WASM header written inside temp workspace
        let ws = state.config.workspace_root.clone();
        fs::write(ws.join("mini.wasm"), b"\x00asm\x01\x00\x00\x00").unwrap();
        let path_resp = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/inspect/artifact",
                json!({ "path": "mini.wasm" }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(path_resp.status, 200);
        let pj: Value = serde_json::from_slice(&path_resp.body).unwrap();
        assert_eq!(pj["ok"], true);
        assert_eq!(pj["sourceMode"], "path");

        // Block UNC, device paths, traversal, and ~/.gemini OAuth/pb paths
        for blocked in [
            r"\\server\share\file.exe",
            r"\\.\PhysicalDrive0",
            "CON",
            "../secret.txt",
            "~/.gemini/antigravity/state.vscdb",
            "/home/user/.gemini/google_credentials.pb",
        ] {
            let r = dispatch(
                &state,
                &make_req(
                    "POST",
                    "/api/v5/inspect/artifact",
                    json!({ "path": blocked }),
                ),
            )
            .await
            .unwrap();
            assert_eq!(r.status, 403, "expected 403 for blocked path {blocked}");
        }

        let _ = fs::remove_dir_all(tmp);
    }
}
