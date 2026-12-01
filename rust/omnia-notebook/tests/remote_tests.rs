//! Comprehensive verification suite for `omnia-notebook::remote`.
//!
//! Validates all 12 remote submodules against the locked Wave 1 wire fixtures in
//! `tests/fixtures/notebooklm_wire/` plus live loopback mock HTTP round-trips.
//! Strictly uses `InMemoryKeyProvider` and isolated temp directories so tests NEVER
//! touch real Windows Credential Manager or user profile directories.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use omnia_notebook::policy::{
    AuthChallengeCircuitBreaker, VisibleHandoffManager, MANUAL_VISIBLE_BROWSER_ONLY,
};
use omnia_notebook::remote::auth::{
    classify_auth_replay_lanes, cookie_applies_to_base, cookies_for_base,
    cookies_for_download_host, extract_page_tokens, format_cookie_header, parse_set_cookie_header,
    run_auth_replay_forensics, AuthBundle, AuthForensicsOptions, AuthManager, AuthRecoveryBudget,
    AuthReplayDiagnosis, AuthReplayLaneResult, CookieEntry, CookieRotationLimiter,
};
use omnia_notebook::remote::cdp::{
    build_cdp_launch_args, is_loopback_ws_url, parse_devtools_port_line,
};
use omnia_notebook::remote::client::{
    ConfirmAction, ConfirmGate, ConversationCache, RemoteClientConfig, RemoteNotebookClient,
};
use omnia_notebook::remote::constants::{
    client_context_json, is_notebooklm_url, is_replay_safe_read_rpc, is_supported_upload_extension,
    RpcCatalog, BATCHEXECUTE_PATH, PERSONAL_BASE_URL, REPLAY_SAFE_READ_RPCS, RPC_METHOD_SPECS,
    SUPPORTED_UPLOAD_EXTENSIONS, TRANSIENT_MEDIA_EXTENSIONS,
};
use omnia_notebook::remote::crypto::{
    build_envelope_aad, decrypt_envelope, dek_target_name, encrypt_envelope, validate_profile_slug,
    CredentialVault, EncryptedSecretPayload, InMemoryKeyProvider, ProfileMetadata,
    MAX_CREDENTIAL_ENVELOPE_BYTES,
};
use omnia_notebook::remote::download::{
    sanitize_download_basename, validate_audio_extension, validate_download_path,
};
use omnia_notebook::remote::registry::{
    is_uuid_fast, AddRegistryEntryInput, CuratedRegistry, RegistryDocument, ToolProfile,
    ToolProfileFilter,
};
use omnia_notebook::remote::research::{
    derive_cited_source_positions, filter_sources_for_import, parse_bibliography_urls,
    parse_citation_numbers, ImportGuardState, ResearchDiscoveredSource, ResearchImportGuard,
};
use omnia_notebook::remote::studio::{
    extract_interactive_report_elements, parse_studio_artifact_row,
    render_interactive_report_markdown,
};
use omnia_notebook::remote::sync::{
    pull_remote_notebook_to_local, push_local_notebook_to_remote, PullSyncRequest, PushSyncRequest,
};
use omnia_notebook::remote::upload::{
    sanitize_upload_filename, validate_remote_source_url, validate_upload_bytes_admission,
};
use omnia_notebook::remote::wire::{
    extract_rpc_result, extract_text_from_blocks, normalize_studio_status,
    parse_batchexecute_response, parse_streamed_query_chunks, resolve_source_type_name,
    studio_download_url, studio_download_url_for_format, studio_slide_deck_urls, studio_type_name,
    StreamedQueryAccumulator, WireError,
};
use omnia_notebook::source_library::{CreateNotebookRequest, SourceFilter};
use omnia_notebook::{IngestSourceRequest, NotebookEngine, NotebookError};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use uuid::Uuid;

// =============================================================================
// Test Helpers (Temp Dir Guard, Fixture Loader, Loopback Mock HTTP Server)
// =============================================================================

struct TempDirGuard {
    path: PathBuf,
}

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "omnia_remote_test_{prefix}_{}",
            Uuid::new_v4().simple()
        ));
        fs::create_dir_all(&dir).expect("create temp dir");
        Self { path: dir }
    }

    fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn load_fixture_json(filename: &str) -> Value {
    let fixture_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("fixtures")
        .join("notebooklm_wire")
        .join(filename);
    let raw = fs::read_to_string(&fixture_path)
        .unwrap_or_else(|e| panic!("failed reading fixture {}: {e}", fixture_path.display()));
    serde_json::from_str(&raw)
        .unwrap_or_else(|e| panic!("failed parsing JSON fixture {}: {e}", fixture_path.display()))
}

fn dummy_cookies(sidcc: &str) -> Vec<CookieEntry> {
    vec![
        CookieEntry {
            name: "SID".to_string(),
            value: "DUMMY_SID_001".to_string(),
            domain: ".google.com".to_string(),
            path: "/".to_string(),
            expires: None,
            secure: true,
            http_only: false,
        },
        CookieEntry {
            name: "HSID".to_string(),
            value: "DUMMY_HSID_001".to_string(),
            domain: ".google.com".to_string(),
            path: "/".to_string(),
            expires: None,
            secure: true,
            http_only: true,
        },
        CookieEntry {
            name: "SSID".to_string(),
            value: "DUMMY_SSID_001".to_string(),
            domain: ".google.com".to_string(),
            path: "/".to_string(),
            expires: None,
            secure: true,
            http_only: true,
        },
        CookieEntry {
            name: "APISID".to_string(),
            value: "DUMMY_APISID_001".to_string(),
            domain: ".google.com".to_string(),
            path: "/".to_string(),
            expires: None,
            secure: true,
            http_only: false,
        },
        CookieEntry {
            name: "SAPISID".to_string(),
            value: "DUMMY_SAPISID_001".to_string(),
            domain: ".google.com".to_string(),
            path: "/".to_string(),
            expires: None,
            secure: true,
            http_only: false,
        },
        CookieEntry {
            name: "__Secure-1PSIDCC".to_string(),
            value: sidcc.to_string(),
            domain: ".google.com".to_string(),
            path: "/".to_string(),
            expires: None,
            secure: true,
            http_only: true,
        },
        CookieEntry {
            name: "OSID".to_string(),
            value: "DUMMY_OSID_HOST_ONLY".to_string(),
            domain: "notebook.google.com".to_string(),
            path: "/".to_string(),
            expires: None,
            secure: true,
            http_only: true,
        },
    ]
}

fn dummy_bundle(profile: &str, base_url: &str, csrf: &str, sid: &str, is_env: bool) -> AuthBundle {
    AuthBundle {
        profile: profile.to_string(),
        cookies: dummy_cookies("INITIAL_SIDCC_TOKEN"),
        csrf_token: csrf.to_string(),
        session_id: sid.to_string(),
        build_label: "boq_labs-tailwind-frontend_20260419.02_p0".to_string(),
        base_host: base_url.to_string(),
        email: Some("tester@example.test".to_string()),
        revision: Some("rev-init-1".to_string()),
        extracted_at_ms: 1_792_332_000_000,
        is_env_auth: is_env,
    }
}

#[derive(Debug, Clone)]
struct RecordedHttpRequest {
    method: String,
    target: String,
    headers: BTreeMap<String, String>,
    body: String,
}

#[derive(Debug, Clone)]
struct MockHttpResponse {
    status: u16,
    headers: Vec<(String, String)>,
    chunks: Vec<Vec<u8>>,
}

impl MockHttpResponse {
    fn ok_text(body: impl Into<String>) -> Self {
        Self {
            status: 200,
            headers: vec![("Content-Type".to_string(), "text/plain; charset=utf-8".to_string())],
            chunks: vec![body.into().into_bytes()],
        }
    }

    fn status_text(status: u16, body: impl Into<String>, extra_headers: Vec<(&str, &str)>) -> Self {
        let mut headers = vec![("Content-Type".to_string(), "text/plain; charset=utf-8".to_string())];
        for (k, v) in extra_headers {
            headers.push((k.to_string(), v.to_string()));
        }
        Self {
            status,
            headers,
            chunks: vec![body.into().into_bytes()],
        }
    }

    fn ok_chunked(chunks: Vec<String>) -> Self {
        Self {
            status: 200,
            headers: vec![("Content-Type".to_string(), "text/plain; charset=utf-8".to_string())],
            chunks: chunks.into_iter().map(String::into_bytes).collect(),
        }
    }
}

fn wrap_wrb_envelope(rpc_id: &str, payload: &Value, rotated_sid: Option<&str>) -> String {
    let payload_str = serde_json::to_string(payload).expect("serialize payload");
    let mut frames = vec![json!(["wrb.fr", rpc_id, payload_str, null, null, null, "generic"])];
    if let Some(sid) = rotated_sid {
        frames.push(json!(["af.httprm", 99, sid, 0]));
    }
    let frame_str = serde_json::to_string(&frames).expect("serialize frame");
    format!(")]}}'\n\n{}\n{}\n", frame_str.len(), frame_str)
}

async fn read_http_request(socket: &mut tokio::net::TcpStream) -> Option<RecordedHttpRequest> {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 4096];
    let header_end = loop {
        let n = socket.read(&mut tmp).await.ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
    };

    let head_str = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head_str.split("\r\n");
    let req_line = lines.next()?;
    let mut parts = req_line.split_whitespace();
    let method = parts.next()?.to_string();
    let target = parts.next()?.to_string();

    let mut headers = BTreeMap::new();
    let mut content_len: usize = 0;
    for line in lines {
        if line.is_empty() {
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim().to_ascii_lowercase();
            let val = v.trim().to_string();
            if key == "content-length" {
                content_len = val.parse().unwrap_or(0);
            }
            headers.insert(key, val);
        }
    }

    let mut body_bytes = buf[header_end..].to_vec();
    while body_bytes.len() < content_len {
        let n = socket.read(&mut tmp).await.ok()?;
        if n == 0 {
            break;
        }
        body_bytes.extend_from_slice(&tmp[..n]);
    }
    body_bytes.truncate(content_len);

    Some(RecordedHttpRequest {
        method,
        target,
        headers,
        body: String::from_utf8_lossy(&body_bytes).to_string(),
    })
}

async fn spawn_mock_http_server<F>(
    handler: F,
) -> (String, tokio::task::JoinHandle<()>)
where
    F: Fn(RecordedHttpRequest) -> MockHttpResponse + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("bind loopback");
    let addr = listener.local_addr().expect("local_addr");
    let handler = Arc::new(handler);

    let handle = tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let h = Arc::clone(&handler);
            tokio::spawn(async move {
                let Some(req) = read_http_request(&mut socket).await else {
                    return;
                };
                let resp = h(req);
                let reason = match resp.status {
                    200 => "OK",
                    401 => "Unauthorized",
                    403 => "Forbidden",
                    429 => "Too Many Requests",
                    503 => "Service Unavailable",
                    _ => "Status",
                };
                let use_chunked = resp.chunks.len() > 1;
                let mut head = format!("HTTP/1.1 {} {}\r\nConnection: close\r\n", resp.status, reason);
                for (k, v) in &resp.headers {
                    head.push_str(&format!("{k}: {v}\r\n"));
                }
                if use_chunked {
                    head.push_str("Transfer-Encoding: chunked\r\n\r\n");
                    let _ = socket.write_all(head.as_bytes()).await;
                    for chunk in &resp.chunks {
                        let chunk_hdr = format!("{:x}\r\n", chunk.len());
                        let _ = socket.write_all(chunk_hdr.as_bytes()).await;
                        let _ = socket.write_all(chunk).await;
                        let _ = socket.write_all(b"\r\n").await;
                        let _ = socket.flush().await;
                        tokio::time::sleep(Duration::from_millis(5)).await;
                    }
                    let _ = socket.write_all(b"0\r\n\r\n").await;
                } else {
                    let body = resp.chunks.first().map(Vec::as_slice).unwrap_or(&[]);
                    head.push_str(&format!("Content-Length: {}\r\n\r\n", body.len()));
                    let _ = socket.write_all(head.as_bytes()).await;
                    let _ = socket.write_all(body).await;
                }
                let _ = socket.shutdown().await;
            });
        }
    });

    (format!("http://127.0.0.1:{}", addr.port()), handle)
}

// =============================================================================
// 1. Constants, 38+ RPC Catalog, 14-RPC Replay Allowlist & `rpc_overrides.json`
// =============================================================================

#[test]
fn test_rpc_catalog_38_fixture_and_14_rpc_allowlist() {
    let fixture = load_fixture_json("rpc_catalog_38.json");

    // Verify Oct 2026 CLIENT_CONTEXT exact wire match
    assert_eq!(client_context_json(), fixture["client_context_2026_10"]);

    // Verify exact 14-RPC replay-safe read allowlist
    let fixture_allow: BTreeSet<String> = fixture["replay_safe_read_rpcs"]
        .as_array()
        .expect("replay_safe_read_rpcs array")
        .iter()
        .map(|v| v.as_str().expect("rpc string").to_string())
        .collect();
    let code_allow: BTreeSet<String> = REPLAY_SAFE_READ_RPCS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    assert_eq!(fixture_allow.len(), 14);
    assert_eq!(code_allow, fixture_allow);

    // Dual-use & non-replayable exclusions MUST return false!
    for excluded in ["ozz5Z", "cFji9", "ASU5Oe", "agX4Bc", "Rytqqe", "LBwxtb", "WWINqb", "UNKNOWN"] {
        assert!(
            !is_replay_safe_read_rpc(excluded),
            "RPC '{excluded}' MUST NOT be replay-safe"
        );
    }

    // All 45 unique active RPC IDs in rpc_catalog_38.json must exist in RPC_METHOD_SPECS
    let spec_ids: BTreeSet<&str> = RPC_METHOD_SPECS.iter().map(|s| s.default_id).collect();
    for entry in fixture["rpcs"].as_array().expect("rpcs array") {
        let rpc_id = entry["rpc_id"].as_str().expect("rpc_id");
        assert!(
            spec_ids.contains(rpc_id),
            "Missing RPC ID '{rpc_id}' from RPC_METHOD_SPECS"
        );
        let expected_replay = entry["replay_safe"].as_bool().expect("replay_safe");
        assert_eq!(
            is_replay_safe_read_rpc(rpc_id),
            expected_replay,
            "Replay-safety mismatch for '{rpc_id}'"
        );
    }

    // Verify exact 43 upload extensions and 22 transient media extensions
    let fixture_exts: BTreeSet<String> = fixture["code_maps"]["supported_file_extensions_43"]
        .as_array()
        .expect("43 exts")
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    let code_exts: BTreeSet<String> = SUPPORTED_UPLOAD_EXTENSIONS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    assert_eq!(code_exts.len(), 43);
    assert_eq!(code_exts, fixture_exts);
    assert!(is_supported_upload_extension(".pdf"));
    assert!(is_supported_upload_extension("DOCX"));
    assert!(!is_supported_upload_extension(".exe"));

    let fixture_media: BTreeSet<String> = fixture["code_maps"]["transient_media_file_extensions_22"]
        .as_array()
        .expect("22 media exts")
        .iter()
        .map(|v| v.as_str().unwrap().to_string())
        .collect();
    let code_media: BTreeSet<String> = TRANSIENT_MEDIA_EXTENSIONS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    assert_eq!(code_media.len(), 22);
    assert_eq!(code_media, fixture_media);
}

#[test]
fn test_rpc_overrides_hot_patch_and_url_detection() {
    let tmp = TempDirGuard::new("rpc_overrides");
    // Write using CONTRACT_MANIFEST.json alias keys ("overrides" + "build_label_override")
    let override_json = json!({
        "build_label_override": "boq_labs-tailwind-frontend_20261201.01_p0",
        "overrides": {
            "RPC_LIST_NOTEBOOKS": "newList99",
            "RPC_CREATE_NOTEBOOK": "newCreate88"
        }
    });
    fs::write(
        tmp.path().join("rpc_overrides.json"),
        serde_json::to_string_pretty(&override_json).unwrap(),
    )
    .unwrap();

    let catalog = RpcCatalog::load(Some(tmp.path()));
    assert_eq!(catalog.resolve("RPC_LIST_NOTEBOOKS", "wXbhsf"), "newList99");
    assert_eq!(catalog.resolve("RPC_CREATE_NOTEBOOK", "CCqFvf"), "newCreate88");
    assert_eq!(
        catalog.effective_bl(false, "old_bl"),
        "boq_labs-tailwind-frontend_20261201.01_p0"
    );
    // Hot-patched read-only RPC inherits replay safety; mutation stays fail-closed!
    assert!(catalog.is_replay_safe("newList99"));
    assert!(!catalog.is_replay_safe("newCreate88"));

    // URL detection (Personal + Legacy redirect + Enterprise)
    assert!(is_notebooklm_url("https://notebook.google.com/notebook/abc"));
    assert!(is_notebooklm_url("https://notebooklm.google.com/"));
    assert!(is_notebooklm_url("https://notebook.cloud.google.com/global"));
    assert!(is_notebooklm_url("https://vertexaisearch.cloud.google.com/notebooklm/us"));
    assert!(!is_notebooklm_url("https://accounts.google.com/ServiceLogin"));
    assert!(!is_notebooklm_url("https://evilnotebook.google.com/"));
}

// =============================================================================
// 2. Wire Parsers: `batchexecute_envelopes.json`, Table Flatten, Errors, Drift
// =============================================================================

#[test]
fn test_batchexecute_envelopes_fixture_all_cases() {
    let fixture = load_fixture_json("batchexecute_envelopes.json");
    let cases = fixture["cases"].as_array().expect("cases array");
    let mut verified_ids = BTreeSet::new();

    for case in cases {
        let id = case["id"].as_str().expect("case id");
        let rpc_id = case["rpc_id"].as_str().expect("rpc_id");
        let raw = case["raw_response"].as_str().expect("raw_response");
        let expected = &case["expected"];
        let chunks = parse_batchexecute_response(raw);

        match id {
            "list_notebooks_personal_with_af_httprm_rotation" => {
                let res = extract_rpc_result(&chunks, rpc_id).expect("list_notebooks ok");
                assert_eq!(
                    res.rotated_session_id.as_deref(),
                    expected["rotated_session_id"].as_str()
                );
                assert!(res.payload.is_some());
                verified_ids.insert(id);
            }
            "list_notebooks_enterprise" | "get_notebook_summary_nested" => {
                let res = extract_rpc_result(&chunks, rpc_id).expect("rpc ok");
                assert!(res.payload.is_some());
                verified_ids.insert(id);
            }
            "get_notebook_typed_sources" => {
                let res = extract_rpc_result(&chunks, rpc_id).expect("get_notebook ok");
                let payload = res.payload.expect("payload");
                // Verify Drive-picker PDF disambiguation on src-drv-pdf-5 (type 14 + application/pdf => "pdf")
                let sources = payload[0][1].as_array().expect("sources");
                let drv_pdf = sources[4].as_array().expect("5th source");
                let meta = drv_pdf[2].as_array().expect("metadata");
                assert_eq!(resolve_source_type_name(Some(14), meta), "pdf");
                verified_ids.insert(id);
            }
            "get_source_fulltext_with_table_flatten" => {
                let res = extract_rpc_result(&chunks, rpc_id).expect("hizoJc ok");
                let payload = res.payload.expect("payload");
                let flattened = extract_text_from_blocks(&payload[3]);
                let expected_text = expected["flattened_text"].as_str().expect("flattened_text");
                assert_eq!(flattened, expected_text);
                verified_ids.insert(id);
            }
            "grpc_error_code_16_unauthenticated" => {
                let err = extract_rpc_result(&chunks, rpc_id).unwrap_err();
                assert!(matches!(err, WireError::Unauthenticated(_)));
                verified_ids.insert(id);
            }
            "grpc_error_code_8_resource_exhausted" => {
                let err = extract_rpc_result(&chunks, rpc_id).unwrap_err();
                assert!(matches!(err, WireError::ResourceExhausted { .. }));
                verified_ids.insert(id);
            }
            "grpc_error_code_3_invalid_argument_with_user_displayable" => {
                let err = extract_rpc_result(&chunks, rpc_id).unwrap_err();
                match err {
                    WireError::RpcError { code, message, .. } => {
                        assert_eq!(code, 3);
                        assert!(message.contains(expected["extracted_user_message"].as_str().unwrap()));
                    }
                    other => panic!("expected RpcError(3), got {other:?}"),
                }
                verified_ids.insert(id);
            }
            "grpc_error_code_5_not_found" | "grpc_error_code_7_permission_denied" => {
                let err = extract_rpc_result(&chunks, rpc_id).unwrap_err();
                let exp_code = expected["error_code"].as_i64().unwrap();
                match err {
                    WireError::RpcError { code, .. } => assert_eq!(code, exp_code),
                    other => panic!("expected RpcError({exp_code}), got {other:?}"),
                }
                verified_ids.insert(id);
            }
            "rpc_drift_rotated_id" => {
                let err = extract_rpc_result(&chunks, rpc_id).unwrap_err();
                match &err {
                    WireError::RpcDrift {
                        expected_rpc_id,
                        present_rpc_ids,
                    } => {
                        assert_eq!(expected_rpc_id, rpc_id);
                        assert_eq!(present_rpc_ids, &vec!["Xr9TzQ".to_string()]);
                        assert!(err.to_string().contains("NOTEBOOKLM_RPC_OVERRIDES"));
                    }
                    other => panic!("expected RpcDrift, got {other:?}"),
                }
                verified_ids.insert(id);
            }
            "af_httprm_session_rotation" => {
                let res = extract_rpc_result(&chunks, rpc_id).expect("af.httprm rotation ok");
                assert_eq!(
                    res.rotated_session_id.as_deref(),
                    expected["rotated_session_id"].as_str()
                );
                verified_ids.insert(id);
            }
            _ => {
                // Other cases (e.g., ASU5Oe passages or malformed chunk) should not panic
                let _ = extract_rpc_result(&chunks, rpc_id);
                verified_ids.insert(id);
            }
        }
    }

    assert!(
        verified_ids.contains("get_source_fulltext_with_table_flatten"),
        "table flatten case must be verified"
    );
    assert!(
        verified_ids.contains("rpc_drift_rotated_id"),
        "RPC drift case must be verified"
    );
    assert!(
        verified_ids.contains("af_httprm_session_rotation"),
        "af.httprm rotation case must be verified"
    );
}

// =============================================================================
// 3. Streamed Query Parser (`streamed_query_chunks.json`) & Turn-1 Conv Cache
// =============================================================================

#[test]
fn test_streamed_query_chunks_fixture_and_turn1_conversation_cache() {
    let fixture = load_fixture_json("streamed_query_chunks.json");
    let cases = fixture["cases"].as_array().expect("cases");

    for case in cases {
        let id = case["id"].as_str().unwrap();
        let expected = &case["expected"];

        match id {
            "multi_chunk_thinking_vs_answer_with_citations_and_table" => {
                let raw = case["raw_response"].as_str().unwrap();
                // Verify both buffered parser and incremental streaming accumulator!
                let parsed = parse_streamed_query_chunks(raw).expect("parse streamed query");
                assert_eq!(parsed.answer, expected["answer"].as_str().unwrap());
                assert_eq!(
                    parsed.server_conv_id.as_deref(),
                    expected["server_conv_id"].as_str()
                );
                assert_eq!(
                    parsed.rotated_session_id.as_deref(),
                    expected["rotated_session_id"].as_str()
                );
                assert!(!parsed.thinking.is_empty());
                assert_eq!(parsed.references.len(), 3);
                assert_eq!(parsed.references[0].citation_number, 1);
                assert_eq!(parsed.references[0].source_id, "src-uuid-0001");
                assert_eq!(parsed.references[0].chunk_id.as_deref(), Some("passage-opaque-001"));
                assert!(parsed.references[0].cited_text.is_some());
                assert_eq!(parsed.references[1].citation_number, 2);
                assert_eq!(parsed.references[1].source_id, "src-uuid-0001");
                assert_eq!(parsed.references[2].citation_number, 3);
                assert_eq!(parsed.references[2].source_id, "src-uuid-0002");
                assert_eq!(parsed.references[2].chunk_id.as_deref(), Some("passage-opaque-003"));
                let tbl = parsed.references[2]
                    .cited_table
                    .as_ref()
                    .expect("cited_table present");
                assert_eq!(tbl.num_columns, 2);
                assert_eq!(tbl.rows.len(), 2);
                assert_eq!(tbl.rows[0], vec!["Metric".to_string(), "Value".to_string()]);
                assert_eq!(tbl.rows[1], vec!["Latency".to_string(), "12ms".to_string()]);

                // Verify incremental line-by-line accumulator emits thinking & answer callbacks
                let mut acc = StreamedQueryAccumulator::new();
                let mut thinking_events = 0usize;
                let mut answer_events = 0usize;
                for line in raw.lines() {
                    if let Some(ev) = acc.push_line(line) {
                        if ev.is_answer {
                            answer_events += 1;
                        } else {
                            thinking_events += 1;
                        }
                    }
                }
                assert!(thinking_events >= 1);
                assert!(answer_events >= 1);
                let streamed = acc.finish().expect("finish streamed");
                assert_eq!(streamed, parsed);
            }
            "short_type1_answer_beats_longer_type2_thinking" => {
                let raw = case["raw_response"].as_str().unwrap();
                let parsed = parse_streamed_query_chunks(raw).expect("regression #214");
                // Short type=1 answer MUST NOT be overwritten by longer type=2 thinking!
                assert_eq!(parsed.answer, expected["answer"].as_str().unwrap());
                assert!(parsed.thinking.len() > parsed.answer.len());
            }
            "malformed_passage_preserves_1based_indices" => {
                let raw = case["raw_response"].as_str().unwrap();
                let parsed = parse_streamed_query_chunks(raw).expect("malformed passages ok");
                assert_eq!(parsed.citations.get(&1).map(String::as_str), Some("src-A"));
                assert_eq!(parsed.citations.get(&4).map(String::as_str), Some("src-B"));
                assert!(!parsed.citations.contains_key(&2));
                assert!(!parsed.citations.contains_key(&3));
            }
            "turn1_server_conv_id_differs_from_client_conv_id_regression" => {
                let raw = case["raw_response"].as_str().unwrap();
                let parsed = parse_streamed_query_chunks(raw).expect("turn1 conv id");
                let server_cid = parsed.server_conv_id.expect("server_conv_id");
                let client_cid = case["client_conv_id"].as_str().unwrap();
                assert_ne!(server_cid, client_cid);
                let mut cache = ConversationCache::new(2, 3, 200);
                // Turn 1: client UUID is NOT in cache yet — migrate MUST NOT panic/KeyError!
                cache.migrate_conversation_id(client_cid, &server_cid);
                let qtext = case["query_text"].as_str().unwrap();
                let turn_num = cache.record_turn(&server_cid, qtext, &parsed.answer);
                assert_eq!(turn_num, 1);
                let wire_hist = cache
                    .build_wire_history(&server_cid)
                    .expect("turn 2 wire history");
                assert_eq!(wire_hist, expected["turn2_history_payload"]);

                // Verify bounded LRU eviction (max_conversations = 2)
                cache.record_turn("conv-b", "q2", "a2");
                cache.record_turn("conv-c", "q3", "a3");
                assert_eq!(cache.stats().conversations, 2);
                assert!(cache.get_turns(&server_cid).is_none());
            }
            "query_rejected_errors" => {
                for err_case in case["error_cases"].as_array().unwrap() {
                    let chunk_str = serde_json::to_string(&err_case["chunk"]).unwrap();
                    let raw = format!(")]}}'\n\n{}\n{}\n", chunk_str.len(), chunk_str);
                    let exp_code = err_case["expected_error_code"].as_i64().unwrap();
                    let err = parse_streamed_query_chunks(&raw).unwrap_err();
                    if exp_code == 16 {
                        assert!(matches!(err, WireError::Unauthenticated(_)));
                    } else {
                        match err {
                            WireError::QueryRejected { code, .. } => assert_eq!(code, exp_code),
                            other => panic!("expected QueryRejected({exp_code}), got {other:?}"),
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

// =============================================================================
// 4. Studio All-11 Fixture (`studio_all_11.json`), Type-4 Disambig, PDF/PPTX, Interactive Reports
// =============================================================================

#[test]
fn test_studio_all_11_fixture_disambiguation_and_downloads() {
    let fixture = load_fixture_json("studio_all_11.json");
    let rows = fixture["studio_types"].as_array().expect("studio_types array");
    assert_eq!(rows.len(), 11);

    let mut seen_types = BTreeSet::new();
    for entry in rows {
        let expected_type = entry["name"].as_str().unwrap();
        let row = entry["gArtLc_row"].as_array().expect("gArtLc_row array");
        let exp = &entry["expected"];

        assert_eq!(studio_type_name(row), expected_type);
        if let Some(exp_status) = exp.get("status").and_then(Value::as_str) {
            assert_eq!(normalize_studio_status(row), exp_status);
        }
        if let Some(exp_url) = exp
            .get("preferred_download_url_dv")
            .or_else(|| exp.get("studio_download_url"))
            .and_then(Value::as_str)
        {
            assert_eq!(studio_download_url(row).as_deref(), Some(exp_url));
        }
        if expected_type == "slide_deck" {
            let (pdf, pptx) = studio_slide_deck_urls(row);
            assert_eq!(pdf.as_deref(), exp["studio_download_url_pdf"].as_str());
            assert_eq!(pptx.as_deref(), exp["studio_download_url_pptx"].as_str());
            assert_eq!(
                studio_download_url_for_format(row, Some("pptx")).as_deref(),
                exp["studio_download_url_pptx"].as_str()
            );
        }
        if expected_type == "interactive_report" {
            let elements = extract_interactive_report_elements(row);
            assert!(!elements.is_empty());
            let md = render_interactive_report_markdown(row).expect("rendered markdown");
            assert!(md.contains("[Embedded element:"));
        }
        let parsed = parse_studio_artifact_row(row).expect("parse_studio_artifact_row");
        assert_eq!(parsed.artifact_type, expected_type);
        seen_types.insert(expected_type.to_string());
    }

    // Verify negative download URL cases (no char-leak on string slot, non-https rejected)
    for neg in fixture["download_url_negative_cases"].as_array().unwrap() {
        let row_type = neg["row_type"].as_i64().unwrap();
        if row_type == 7 {
            let mut row = vec![Value::Null; 15];
            row[2] = json!(7);
            row[14] = neg["row_index_14"].clone();
            assert_eq!(studio_download_url(&row), None);
        } else if row_type == 8 {
            let mut row = vec![Value::Null; 17];
            row[2] = json!(8);
            row[16] = neg["row_index_16"].clone();
            assert_eq!(studio_slide_deck_urls(&row), (None, None));
        }
    }

    for required in [
        "audio",
        "report",
        "video",
        "flashcards",
        "quiz",
        "mind_map",
        "infographic",
        "slide_deck",
        "data_table",
        "data_table_xlsx",
        "interactive_report",
    ] {
        assert!(seen_types.contains(required), "missing studio type {required}");
    }
}

// =============================================================================
// 5. Zero-Plaintext Encrypted Vault (`crypto.rs`) — InMemoryKeyProvider ONLY!
// =============================================================================

#[test]
fn test_crypto_vault_encrypt_decrypt_aad_tamper_and_cas() {
    let tmp = TempDirGuard::new("crypto_vault");
    let kp = Arc::new(InMemoryKeyProvider::new());
    let vault = CredentialVault::with_key_provider(tmp.path().to_path_buf(), kp);

    assert_eq!(dek_target_name("work-1").unwrap(), "omnia:notebooklm:dek:work-1");
    assert!(validate_profile_slug("../escape").is_err());
    assert!(validate_profile_slug("..").is_err());
    assert!(validate_profile_slug("bad/slug").is_err());

    let secrets = EncryptedSecretPayload {
        cookies: json!([
            {"name": "SID", "value": "SUPER_SECRET_SID_VALUE_999==", "domain": ".google.com"}
        ]),
        csrf_token: "SUPER_SECRET_CSRF_TOKEN_777".to_string(),
        session_id: "-9876543210987654".to_string(),
        extracted_at_ms: 1_792_332_000_000,
    };
    let meta = ProfileMetadata {
        profile: "work".to_string(),
        email: Some("dev@example.test".to_string()),
        build_label: Some("boq_labs-tailwind-frontend_20260419.02_p0".to_string()),
        base_host: Some("https://notebook.google.com".to_string()),
        browser_backend: Some("cdp_loopback".to_string()),
        last_validated: None,
        updated_at: String::new(),
    };

    let rev1 = vault
        .save_profile("work", &secrets, meta.clone(), None)
        .expect("save profile rev1");

    // Verify zero plaintext leakage on disk in BOTH credentials.enc AND meta.json!
    let enc_raw = fs::read_to_string(vault.credentials_path("work").unwrap()).unwrap();
    let meta_raw = fs::read_to_string(vault.meta_path("work").unwrap()).unwrap();
    for secret_needle in [
        "SUPER_SECRET_SID_VALUE_999==",
        "SUPER_SECRET_CSRF_TOKEN_777",
        "-9876543210987654",
    ] {
        assert!(!enc_raw.contains(secret_needle), "plaintext leaked into credentials.enc!");
        assert!(!meta_raw.contains(secret_needle), "plaintext leaked into meta.json!");
    }

    // Round-trip decrypt succeeds
    let loaded = vault.load_profile("work").unwrap().expect("loaded profile");
    assert_eq!(loaded.secrets, secrets);
    assert_eq!(loaded.revision, rev1);

    // Optimistic CAS fails on stale expected_revision
    let cas_err = vault
        .save_profile("work", &secrets, meta.clone(), Some("wrong-rev"))
        .unwrap_err();
    assert!(cas_err.to_string().contains("stale credential revision"));

    // Direct low-level tamper tests (ciphertext, IV, MAC, and AAD profile/revision mismatch)
    let dek = [0x42u8; 32];
    let env = encrypt_envelope(&dek, "work", "rev-1", b"secret-payload-xyz").unwrap();
    assert_eq!(build_envelope_aad(1, "rev-1", "work"), b"1:rev-1:work");
    assert_eq!(decrypt_envelope(&dek, &env).unwrap(), b"secret-payload-xyz");

    let mut bad_aad_profile = env.clone();
    bad_aad_profile.profile = "other".to_string();
    assert!(decrypt_envelope(&dek, &bad_aad_profile).is_err());

    let mut bad_aad_rev = env.clone();
    bad_aad_rev.revision = "rev-2".to_string();
    assert!(decrypt_envelope(&dek, &bad_aad_rev).is_err());

    let mut bad_ct = env.clone();
    let mut ct_chars: Vec<char> = bad_ct.ciphertext.chars().collect();
    ct_chars[0] = if ct_chars[0] == 'A' { 'B' } else { 'A' };
    bad_ct.ciphertext = ct_chars.into_iter().collect();
    assert!(decrypt_envelope(&dek, &bad_ct).is_err());

    // Tampered file on disk fails closed
    fs::write(vault.credentials_path("work").unwrap(), serde_json::to_string(&bad_ct).unwrap()).unwrap();
    assert!(vault.load_profile("work").is_err());

    // Oversized envelope rejected
    let huge = vec![b'x'; MAX_CREDENTIAL_ENVELOPE_BYTES + 16];
    fs::write(vault.credentials_path("work").unwrap(), huge).unwrap();
    assert!(vault.load_profile("work").is_err());
}

// =============================================================================
// 6. Auth Security (`auth_security_and_gates.json`): Cookies, Tokens, Budget, Forensics, CDP
// =============================================================================

#[test]
fn test_auth_security_cookies_tokens_env_isolation_and_cdp_args() {
    let fixture = load_fixture_json("auth_security_and_gates.json");

    // (a) Set-Cookie `=` preservation via split_once('=')
    for case in fixture["set_cookie_equals_preservation_cases"]
        .as_array()
        .unwrap()
    {
        let hdr = case["header"].as_str().unwrap();
        let parsed = parse_set_cookie_header(hdr, ".google.com");
        if case.get("expected_parsed").is_some_and(Value::is_null) {
            assert!(parsed.is_none());
        } else {
            let c = parsed.expect("parsed Set-Cookie");
            assert_eq!(c.name, case["expected_name"].as_str().unwrap());
            assert_eq!(c.value, case["expected_value"].as_str().unwrap());
        }
    }

    // (b) Domain applicability cases (all 11)
    let base = fixture["cookie_disambiguation"]["base_url"].as_str().unwrap();
    for case in fixture["cookie_disambiguation"]["domain_applicability_cases"]
        .as_array()
        .unwrap()
    {
        let dom = case["domain"].as_str().unwrap_or("");
        let expected = case["applies"].as_bool().unwrap();
        assert_eq!(
            cookie_applies_to_base(dom, base),
            expected,
            "domain_applicability mismatch for '{dom}'"
        );
    }

    // (c) Host-scoped OSID disambiguation cases (order-independent exact host precedence)
    for case in fixture["cookie_disambiguation"]["host_scoped_osid_cases"]
        .as_array()
        .unwrap()
    {
        let input: Vec<CookieEntry> = case["input_cookies"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| CookieEntry {
                name: c["name"].as_str().unwrap().to_string(),
                value: c["value"].as_str().unwrap().to_string(),
                domain: c["domain"].as_str().unwrap().to_string(),
                path: "/".to_string(),
                expires: None,
                secure: true,
                http_only: true,
            })
            .collect();
        let scoped = cookies_for_base(&input, base);
        for (k, v) in case["expected"].as_object().unwrap() {
            assert_eq!(scoped.get(k).map(String::as_str), v.as_str());
        }
        if let Some(must_not) = case.get("must_not_contain").and_then(Value::as_array) {
            for k in must_not {
                assert!(!scoped.contains_key(k.as_str().unwrap()));
            }
        }
    }

    // (d) Media CDN isolation: NEVER send `.google.com` cookies to `.googleusercontent.com` & strip OSID!
    let all_cookies = dummy_cookies("SIDCC_X");
    let guc = cookies_for_download_host(&all_cookies, "https://lh3.googleusercontent.com/media/abc");
    assert!(guc.is_empty(), "MUST NOT leak .google.com cookies to .googleusercontent.com");
    let drum = cookies_for_download_host(&all_cookies, "https://drum.usercontent.google.com/audio/1");
    assert!(!drum.contains_key("OSID"));
    assert!(!drum.contains_key("__Secure-OSID"));
    assert!(drum.contains_key("SID"));

    // (e) Strict HTML token extraction (NEVER falls back to FdrFJe for CSRF!)
    for case in fixture["html_token_extraction_cases"].as_array().unwrap() {
        let Some(html) = case.get("html").and_then(Value::as_str) else {
            continue;
        };
        let tokens = extract_page_tokens(html);
        let exp = &case["expected"];
        assert_eq!(tokens.csrf_token.as_deref(), exp["csrf_token"].as_str());
        if let Some(sid) = exp.get("session_id") {
            assert_eq!(tokens.session_id.as_deref(), sid.as_str());
        }
        if let Some(bl) = exp.get("build_label") {
            assert_eq!(tokens.build_label.as_deref(), bl.as_str());
        }
        if let Some(so) = exp.get("signed_out").and_then(Value::as_bool) {
            assert_eq!(tokens.signed_out, so);
        }
    }

    // (f) Env-var `is_env_auth = true` bundle is NEVER written to disk on mutation!
    let tmp = TempDirGuard::new("env_auth_no_disk");
    let kp = Arc::new(InMemoryKeyProvider::new());
    let vault = CredentialVault::with_key_provider(tmp.path().to_path_buf(), kp);
    let mgr = AuthManager::new(
        "envprof".to_string(),
        vault.clone(),
        Arc::new(AuthChallengeCircuitBreaker::new()),
        Arc::new(VisibleHandoffManager::new()),
    );
    mgr.set_bundle(dummy_bundle("envprof", PERSONAL_BASE_URL, "csrf", "sid", true));
    mgr.record_session_id("-55555555555");
    mgr.record_set_cookies(&["__Secure-1PSIDCC=ROTATED=VAL==; Domain=.google.com".to_string()], ".google.com");
    assert!(!vault.credentials_path("envprof").unwrap().exists());
    assert!(!vault.meta_path("envprof").unwrap().exists());

    // (g) AuthRecoveryBudget (900s cooldown, max 3 failures, resets on fingerprint change)
    let budget = AuthRecoveryBudget::new(Duration::from_secs(900), 3);
    let now = Instant::now();
    assert!(budget.try_reserve("p1", "fp-1", now));
    budget.record_outcome("p1", false);
    assert!(!budget.try_reserve("p1", "fp-1", now + Duration::from_secs(10)));
    // Changing fingerprint resets cooldown & failures immediately
    assert!(budget.try_reserve("p1", "fp-2", now + Duration::from_secs(10)));
    budget.record_outcome("p1", false);
    assert!(budget.try_reserve("p1", "fp-2", now + Duration::from_secs(920)));
    budget.record_outcome("p1", false);
    assert!(budget.try_reserve("p1", "fp-2", now + Duration::from_secs(1830)));
    budget.record_outcome("p1", false);
    assert_eq!(budget.failures_for("p1"), 3);
    // 3 failures exhausted even after cooldown expires!
    assert!(!budget.try_reserve("p1", "fp-2", now + Duration::from_secs(5000)));

    // (h) RotateCookies 60s limiter + VisibleHandoffManager (`MANUAL_VISIBLE_BROWSER_ONLY`)
    let limiter = CookieRotationLimiter::new(Duration::from_secs(60));
    assert!(limiter.try_claim("p1", now));
    assert!(!limiter.try_claim("p1", now + Duration::from_secs(30)));
    assert!(limiter.try_claim("p1", now + Duration::from_secs(61)));
    let tripped = mgr.circuit_breaker().trip(
        mgr.handoff_manager(),
        "https://notebook.google.com/",
        "CAPTCHA_REQUIRED",
    );
    match tripped {
        NotebookError::AuthChallengeRequired { handoff, .. } => {
            assert_eq!(handoff.execution_mode, MANUAL_VISIBLE_BROWSER_ONLY);
            assert!(!handoff.auto_solve_permitted);
        }
        other => panic!("expected AuthChallengeRequired, got {other:?}"),
    }

    // (i) 4-Lane Auth Replay Forensics classifier (DBSC vs StaleCookies vs CookieFreshness)
    let lane = |name: &str, attempted: bool, valid: bool| AuthReplayLaneResult {
        name: name.to_string(),
        attempted,
        valid,
        status: if valid { "ok" } else { "failed" }.to_string(),
        notebook_count: valid.then_some(3),
        detail: String::new(),
        error: None,
        latency_ms: 12,
    };
    let dbsc = classify_auth_replay_lanes(
        "p1",
        vec![
            lane("saved_http", true, false),
            lane("post_rotate_http", true, false),
            lane("fresh_cdp_http", true, false),
            lane("inpage_cdp_fetch", true, true),
        ],
    );
    assert_eq!(dbsc.diagnosis, AuthReplayDiagnosis::DbscDeviceBound);
    assert_eq!(dbsc.recommended_transport, "cdp");

    let stale = classify_auth_replay_lanes(
        "p1",
        vec![
            lane("saved_http", true, false),
            lane("post_rotate_http", true, false),
            lane("fresh_cdp_http", true, true),
            lane("inpage_cdp_fetch", true, true),
        ],
    );
    assert_eq!(stale.diagnosis, AuthReplayDiagnosis::StaleCookies);
    assert_eq!(stale.recommended_transport, "http");

    // (j) CDP launch args security invariants + stderr port parser + loopback guard
    let cdp_args = build_cdp_launch_args(tmp.path(), "https://notebook.google.com/", true);
    assert!(cdp_args.iter().any(|a| a == "--remote-debugging-port=0"));
    assert!(cdp_args.iter().any(|a| a == "--remote-debugging-address=127.0.0.1"));
    assert!(
        !cdp_args.iter().any(|a| a.contains("IsolateOrigins") || a.contains("site-per-process")),
        "MUST NEVER weaken Chromium Site Isolation!"
    );
    assert_eq!(
        parse_devtools_port_line("DevTools listening on ws://127.0.0.1:54321/devtools/browser/abc"),
        Some(54321)
    );
    assert!(is_loopback_ws_url("ws://127.0.0.1:54321/devtools/page/1"));
    assert!(is_loopback_ws_url("ws://localhost:54321/devtools/page/1"));
    assert!(!is_loopback_ws_url("ws://192.168.1.5:54321/devtools/page/1"));
    assert!(!is_loopback_ws_url("wss://evil.example.test/devtools/page/1"));
}

// =============================================================================
// 7. GHSA-92q4 Download Containment, URL Scheme Validation, ConfirmGate & Import Guard
// =============================================================================

#[test]
fn test_ghsa_92q4_download_containment_and_url_scheme_validation() {
    let fixture = load_fixture_json("auth_security_and_gates.json");
    let tmp = TempDirGuard::new("ghsa_92q4");
    let root = tmp.path().join("omnia-notebooklm");
    fs::create_dir_all(&root).unwrap();

    // Parent traversals escaping root MUST fail closed
    assert!(validate_download_path(Path::new("../../.zshenv"), &root, true).is_err());
    assert!(validate_download_path(Path::new("sub/../../../.ssh/authorized_keys"), &root, true).is_err());

    // Blocked directories & sensitive dotfiles blocked even when enforce_root == false
    for evil in [
        tmp.path().join(".ssh").join("id_ed25519"),
        tmp.path().join(".gemini").join("GEMINI.md"),
        tmp.path().join(".codex").join("AGENTS.md"),
        tmp.path().join(".agents").join("skills").join("evil").join("SKILL.md"),
        tmp.path().join("project").join(".git").join("hooks").join("pre-commit"),
        tmp.path().join("Library").join("LaunchAgents").join("evil.plist"),
        tmp.path().join(".netrc"),
        tmp.path().join(".bashrc"),
    ] {
        assert!(
            validate_download_path(&evil, &root, false).is_err(),
            "expected sensitive path '{}' to be rejected",
            evil.display()
        );
    }

    // Absolute path outside root rejected when enforce_root == true
    let outside = tmp.path().join("outside").join("report.md");
    assert!(validate_download_path(&outside, &root, true).is_err());

    // Valid relative path & safe interior normalized `..` staying inside root allowed!
    let anchored = validate_download_path(Path::new("report.md"), &root, true).unwrap();
    assert!(anchored.ends_with("report.md"));
    let nested = validate_download_path(Path::new("My Notebook/sub/../briefing.md"), &root, true).unwrap();
    assert!(nested.ends_with(Path::new("My Notebook").join("briefing.md")));

    // Basename sanitization & Windows reserved device names + audio suffix guard
    assert_eq!(sanitize_download_basename("../../evil/CON.md", "out.md", 64), "_CON.md");
    assert_eq!(sanitize_download_basename(r"C:\Temp\my_deck.pdf", "out.pdf", 64), "my_deck.pdf");
    assert!(validate_audio_extension(Path::new("podcast.mp3")).is_err());
    assert!(validate_audio_extension(Path::new("podcast.m4a")).is_ok());

    // Upload URL scheme validation across EVERY case in auth_security_and_gates.json
    for case in fixture["url_scheme_validation_cases"]["cases"]
        .as_array()
        .unwrap()
    {
        let allowed = case["allowed"].as_bool().unwrap();
        let urls = case["urls"].as_array().unwrap();
        let all_ok = urls
            .iter()
            .all(|u| validate_remote_source_url(u.as_str().unwrap()).is_ok());
        assert_eq!(
            all_ok,
            allowed,
            "URL scheme validation mismatch for case {}",
            case["id"]
        );
    }

    // Upload filename sanitization & 43-ext byte admission
    assert_eq!(
        sanitize_upload_filename(Path::new(r"C:\Users\secret\..\..\notes.md")).unwrap(),
        "notes.md"
    );
    assert!(validate_upload_bytes_admission("spec.pdf", b"%PDF-1.7").is_ok());
    assert!(validate_upload_bytes_admission("malware.exe", b"MZ").is_err());

    // All 12 ConfirmGate actions enforce confirm == true
    let all_actions = [
        ConfirmAction::NotebookDelete,
        ConfirmAction::SourceDelete,
        ConfirmAction::SourceSyncDrive,
        ConfirmAction::ChatDelete,
        ConfirmAction::StudioCreate,
        ConfirmAction::StudioDelete,
        ConfirmAction::StudioRevise,
        ConfirmAction::BatchDelete,
        ConfirmAction::BatchStudio,
        ConfirmAction::PipelineRunDestructive,
        ConfirmAction::ShareBatch,
        ConfirmAction::CleanupData,
        ConfirmAction::SharePublic,
        ConfirmAction::LabelDelete,
    ];
    for action in all_actions {
        assert!(ConfirmGate::unconfirmed().require(action, "target-1").is_err());
        assert!(ConfirmGate::confirmed().require(action, "target-1").is_ok());
    }
}

#[tokio::test]
async fn test_research_cited_only_parser_and_o_creat_o_excl_import_guard() {
    // 1. cited_only inline citation + bibliography parser
    let report = r#"
Key finding from Rust architecture [1, 3-4] and Wire protocol [2].

Sources:
1. https://docs.example.test/one
2. https://docs.example.test/two
3. https://docs.example.test/three
4. https://docs.example.test/four
"#;
    assert_eq!(parse_citation_numbers(report), BTreeSet::from([1, 2, 3, 4]));
    let bib = parse_bibliography_urls(report);
    assert_eq!(bib.get(&3).map(String::as_str), Some("https://docs.example.test/three"));

    let discovered: Vec<ResearchDiscoveredSource> = (1..=5)
        .map(|i| ResearchDiscoveredSource {
            index: i,
            url: format!("https://docs.example.test/src-{i}"),
            title: format!("Source {i}"),
            description: String::new(),
            result_type: 1,
            result_type_name: "web".to_string(),
            cited: false,
        })
        .collect();
    let report_exact = r#"
Executive findings cite [1] and [2-3].

References:
1. Source 2 https://docs.example.test/src-2
2. Source 4 https://docs.example.test/src-4
3. Source 5 https://docs.example.test/src-5
"#;
    // Note: derive_cited_source_positions returns 0-based positions; sources have 1-based `index`.
    let cited_pos = derive_cited_source_positions(report_exact, &discovered);
    assert_eq!(cited_pos, BTreeSet::from([1, 3, 4]));
    let filtered = filter_sources_for_import(&discovered, report_exact, true, None);
    assert_eq!(filtered.len(), 3);
    assert_eq!(filtered[0].index, 2);
    assert_eq!(filtered[1].index, 4);
    assert_eq!(filtered[2].index, 5);

    // 2. Durable O_CREAT | O_EXCL SHA-256 ResearchImportGuard
    let tmp = TempDirGuard::new("import_guard");
    let guard = ResearchImportGuard::open(Some(tmp.path()));

    // Refuses env-only auth
    let env_res: omnia_notebook::remote::research::GuardedImportOutcome<usize> = guard
        .execute_once("default", true, "nb-1", "task-1", || async { Ok(1) })
        .await;
    assert_eq!(env_res.state, ImportGuardState::GuardUnavailable);

    // First confirmed execution runs once and transitions to ConfirmedNow
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_c = Arc::clone(&calls);
    let first = guard
        .execute_once("default", false, "nb-1", "task-ok", move || async move {
            calls_c.fetch_add(1, Ordering::SeqCst);
            Ok(42usize)
        })
        .await;
    assert_eq!(first.state, ImportGuardState::ConfirmedNow);
    assert_eq!(first.value, Some(42));
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // Replaying confirmed task skips execution cleanly (AlreadyConfirmed)
    let calls_c2 = Arc::clone(&calls);
    let replay_ok = guard
        .execute_once("default", false, "nb-1", "task-ok", move || async move {
            calls_c2.fetch_add(1, Ordering::SeqCst);
            Ok(99usize)
        })
        .await;
    assert_eq!(replay_ok.state, ImportGuardState::AlreadyConfirmed);
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // Failed/crashed import leaves pending claim and BLOCKS future replay (UnconfirmedBlocked)!
    let fail_calls = Arc::new(AtomicUsize::new(0));
    let fc1 = Arc::clone(&fail_calls);
    let crashed: omnia_notebook::remote::research::GuardedImportOutcome<usize> = guard
        .execute_once("default", false, "nb-1", "task-crash", move || async move {
            fc1.fetch_add(1, Ordering::SeqCst);
            Err(NotebookError::Http("simulated timeout".to_string()))
        })
        .await;
    assert_eq!(crashed.state, ImportGuardState::UnconfirmedBlocked);

    let fc2 = Arc::clone(&fail_calls);
    let retry_crashed: omnia_notebook::remote::research::GuardedImportOutcome<usize> = guard
        .execute_once("default", false, "nb-1", "task-crash", move || async move {
            fc2.fetch_add(1, Ordering::SeqCst);
            Ok(1)
        })
        .await;
    assert_eq!(retry_crashed.state, ImportGuardState::UnconfirmedBlocked);
    assert_eq!(fail_calls.load(Ordering::SeqCst), 1, "MUST NEVER replay unconfirmed import!");
}

// =============================================================================
// 8. Curated Registry (`registry.rs`): CRUD, UUID Fast-Path, Bilingual RRF, Tool Profiles
// =============================================================================

#[test]
fn test_curated_registry_uuid_fastpath_bilingual_search_and_profiles() {
    let tmp = TempDirGuard::new("curated_registry");

    // UUID fast-path MUST NOT touch disk — prove it against a corrupt registry.json!
    let corrupt_path = tmp.path().join("corrupt_registry.json");
    fs::write(&corrupt_path, "{ not valid json !!!").unwrap();
    let corrupt_reg = CuratedRegistry::from_path(corrupt_path);
    let uuid_input = "11111111-2222-4333-8444-555555555555";
    assert!(is_uuid_fast(uuid_input));
    assert_eq!(corrupt_reg.resolve_id_or_alias(uuid_input).unwrap(), uuid_input);
    // Non-UUID alias hits disk and surfaces parse error cleanly
    assert!(corrupt_reg.resolve_id_or_alias("my-alias").is_err());

    // Normal CRUD + bilingual Vietnamese/English RRF search
    let reg = CuratedRegistry::open(Some(tmp.path()));
    let e1 = reg
        .add_entry(AddRegistryEntryInput {
            remote_id: Some("aaaaaaaa-1111-4222-8333-bbbbbbbbbbbb".to_string()),
            name: "Kiến Trúc Hệ Thống Rust".to_string(),
            description: "Tài liệu thiết kế pure-Rust và đồng bộ hóa SQLite FTS5".to_string(),
            topics: vec!["rust".to_string(), "sqlite".to_string()],
            use_cases: vec!["backend architecture review".to_string()],
            tags: vec!["core".to_string()],
            aliases: vec!["rust-arch".to_string()],
            ..Default::default()
        })
        .unwrap();
    let _e2 = reg
        .add_entry(AddRegistryEntryInput {
            remote_id: Some("cccccccc-1111-4222-8333-dddddddddddd".to_string()),
            name: "Marketing Deck Q4".to_string(),
            description: "Slide presentations and social posts".to_string(),
            topics: vec!["marketing".to_string()],
            aliases: vec!["mkt-q4".to_string()],
            ..Default::default()
        })
        .unwrap();

    assert_eq!(
        reg.resolve_id_or_alias("rust-arch").unwrap(),
        "aaaaaaaa-1111-4222-8333-bbbbbbbbbbbb"
    );

    // Diacritic-insensitive Vietnamese query matches e1 top-1
    let hits = reg.search_registry("kien truc rust sqlite", 5).unwrap();
    assert!(!hits.is_empty());
    assert_eq!(hits[0].entry.id, e1.id);

    // Alias schema deserialization ("active_notebook_id" & "notebooks")
    let alt_json = json!({
        "version": "1.0.0",
        "active_notebook_id": e1.id,
        "last_modified": "2026-10-18T00:00:00Z",
        "notebooks": [e1]
    });
    let alt_doc: RegistryDocument = serde_json::from_value(alt_json).unwrap();
    assert_eq!(alt_doc.active_id.as_deref(), Some(alt_doc.entries[0].id.as_str()));
    assert_eq!(alt_doc.entries.len(), 1);

    // ToolProfileFilter (Minimal / Standard / Full + explicit disabled action)
    let minimal = ToolProfileFilter::new(ToolProfile::Minimal, ["source_add".to_string()]);
    assert!(minimal.allows("notebook_query"));
    assert!(!minimal.allows("source_add")); // explicitly disabled
    assert!(!minimal.allows("studio_create")); // outside minimal
    let full = ToolProfileFilter::new(ToolProfile::Full, []);
    assert!(full.allows("studio_create"));
    assert!(full.allows("share_batch"));
}

// =============================================================================
// 9. Live Loopback Mock HTTP Round-Trips (Retry, Streaming, Upload, Download, Forensics, Sync)
// =============================================================================

#[tokio::test]
async fn test_loopback_http_batchexecute_replay_source_path_and_401_recovery() {
    let tmp = TempDirGuard::new("mock_rpc");
    let read_attempts = Arc::new(AtomicUsize::new(0));
    let mut_attempts = Arc::new(AtomicUsize::new(0));
    let auth_attempts = Arc::new(AtomicUsize::new(0));
    let saw_source_path = Arc::new(AtomicUsize::new(0));

    let ra = Arc::clone(&read_attempts);
    let ma = Arc::clone(&mut_attempts);
    let aa = Arc::clone(&auth_attempts);
    let sp = Arc::clone(&saw_source_path);

    let (base_url, server) = spawn_mock_http_server(move |req| {
        if req.method == "GET" && req.target == "/" {
            // Homepage refresh supplies fresh SNlM0e CSRF + FdrFJe session ID
            return MockHttpResponse::ok_text(
                r#"<!doctype html><html><script>window.WIZ_global_data = {"SNlM0e":"FRESH_CSRF_999:1792332999","FdrFJe":"-777777777777","cfb2h":"boq_labs-tailwind-frontend_20260419.02_p0"};</script></html>"#,
            );
        }
        if req.target.contains("source-path=") {
            sp.fetch_add(1, Ordering::SeqCst);
        }
        if req.target.contains("rpcids=wXbhsf") {
            let n = ra.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                // First attempt returns 429 with Retry-After: 0 -> MUST replay (allowlisted read)!
                return MockHttpResponse::status_text(429, "rate limited", vec![("Retry-After", "0")]);
            }
            let payload = json!([[
                ["Loopback Notebook", [], "11111111-1111-4111-8111-111111111111", "📘", null, [1, false, true]]
            ]]);
            return MockHttpResponse::ok_text(wrap_wrb_envelope("wXbhsf", &payload, Some("-999888777")));
        }
        if req.target.contains("rpcids=CCqFvf") {
            ma.fetch_add(1, Ordering::SeqCst);
            // Mutation returns 503 -> MUST NOT replay!
            return MockHttpResponse::status_text(503, "ambiguous error", vec![]);
        }
        if req.target.contains("rpcids=VfAZjd") {
            let n = aa.fetch_add(1, Ordering::SeqCst);
            if n == 0 {
                // First attempt 401 -> triggers single-flight homepage refresh -> second attempt sends FRESH_CSRF_999!
                return MockHttpResponse::status_text(401, "expired", vec![]);
            }
            assert!(
                req.body.contains("FRESH_CSRF_999"),
                "retry after 401 refresh must send fresh SNlM0e token"
            );
            let payload = json!([
                [["Recovered summary text"], [[["Q1", "P1"]]], null, null, null, null],
                "tok-1"
            ]);
            return MockHttpResponse::ok_text(wrap_wrb_envelope("VfAZjd", &payload, None));
        }
        MockHttpResponse::status_text(404, "not found", vec![])
    })
    .await;

    let kp = Arc::new(InMemoryKeyProvider::new());
    let cfg = RemoteClientConfig {
        profile: "mock".to_string(),
        home_dir: Some(tmp.path().to_path_buf()),
        base_url_override: Some(base_url.clone()),
        base_retry_delay_ms: 1,
        max_retries: 2,
        rate_limit_max_retries: 2,
        ..Default::default()
    };
    let client = RemoteNotebookClient::with_key_provider(cfg, kp).unwrap();
    client.set_auth_bundle(dummy_bundle("mock", &base_url, "OLD_CSRF", "-111", false));

    // 1. Read RPC (`wXbhsf`) replays after 429 and rotates session ID via `af.httprm`!
    let notebooks = client.list_notebooks().await.expect("list_notebooks");
    assert_eq!(notebooks.len(), 1);
    assert_eq!(notebooks[0].title, "Loopback Notebook");
    assert_eq!(read_attempts.load(Ordering::SeqCst), 2);
    assert_eq!(client.auth().load_or_resolve().unwrap().session_id, "-999888777");
    assert!(saw_source_path.load(Ordering::SeqCst) >= 2);

    // 2. Mutation RPC (`CCqFvf`) MUST NOT replay on 503 (exactly 1 attempt)!
    assert!(client.create_notebook("Should Not Replay").await.is_err());
    assert_eq!(mut_attempts.load(Ordering::SeqCst), 1);

    // 3. HTTP 401 triggers single-flight homepage refresh & recovers `VfAZjd` nested summary!
    let summary = client
        .get_notebook_summary("11111111-1111-4111-8111-111111111111")
        .await
        .expect("recovered summary");
    assert_eq!(summary.summary, "Recovered summary text");
    assert_eq!(summary.suggested_topics.len(), 1);
    assert_eq!(auth_attempts.load(Ordering::SeqCst), 2);
    assert_eq!(summary.provenance.trust_level, "untrusted_external_rag");
    assert!(summary.provenance.ai_generated);

    // 4. ConfirmGate & list_collections(false) execute ZERO HTTP calls when unconfirmed!
    let nb_id = "11111111-1111-4111-8111-111111111111";
    assert!(client.delete_notebook(nb_id, ConfirmGate::unconfirmed()).await.is_err());
    assert!(client.delete_source("src-1", ConfirmGate::unconfirmed()).await.is_err());
    assert!(client.delete_chat_history(nb_id, "conv-1", ConfirmGate::unconfirmed()).await.is_err());
    assert!(client
        .create_audio_overview(nb_id, Some(vec!["s1".to_string()]), "deep_dive", "default", "en", "", ConfirmGate::unconfirmed())
        .await
        .is_err());
    assert!(client.delete_studio_artifact("art-1", Some(nb_id), ConfirmGate::unconfirmed()).await.is_err());
    assert!(client.revise_slide_deck("art-1", &[(0, "tweak".to_string())], ConfirmGate::unconfirmed()).await.is_err());
    assert!(client.list_collections(false).await.is_err());

    // 5. Bulk URL add rejects mixed scheme batch BEFORE making any RPC!
    let bulk_err = client
        .add_url_sources(
            nb_id,
            &[
                "https://docs.example.test/ok".to_string(),
                "file:///etc/passwd".to_string(),
            ],
        )
        .await
        .unwrap_err();
    assert!(matches!(
        bulk_err,
        NotebookError::SecurityRejected {
            code: "DISALLOWED_URL_SCHEME",
            ..
        }
    ));

    server.abort();
}

#[tokio::test]
async fn test_loopback_streaming_query_resumable_upload_download_and_4lane_forensics() {
    let tmp = TempDirGuard::new("mock_e2e");
    let fixture_stream = load_fixture_json("streamed_query_chunks.json");
    let multi_chunk_raw = fixture_stream["cases"][0]["raw_response"]
        .as_str()
        .unwrap()
        .to_string();

    let upload_steps = Arc::new(AtomicUsize::new(0));
    let download_saw_osid = Arc::new(AtomicUsize::new(0));
    let us = Arc::clone(&upload_steps);
    let dso = Arc::clone(&download_saw_osid);

    let (base_url, server) = spawn_mock_http_server(move |req| {
        if req.target.contains("GenerateFreeFormStreamed") {
            let lines: Vec<String> = multi_chunk_raw
                .lines()
                .map(|l| format!("{l}\n"))
                .collect();
            return MockHttpResponse::ok_chunked(lines);
        }
        if req.target.contains("rpcids=o4cbdc") {
            us.fetch_add(1, Ordering::SeqCst);
            let payload = json!([[[["uploaded-src-777"], "spec.md"]]]);
            return MockHttpResponse::ok_text(wrap_wrb_envelope("o4cbdc", &payload, None));
        }
        if req.target.contains("/upload/_/") {
            let step = us.fetch_add(1, Ordering::SeqCst);
            if req.headers.get("x-goog-upload-command").map(String::as_str) == Some("start") {
                return MockHttpResponse::status_text(
                    200,
                    "",
                    vec![("X-Goog-Upload-URL", &format!("/upload/_/?upload_id=u{step}"))],
                );
            }
            return MockHttpResponse::ok_text("uploaded-ok");
        }
        if req.target.contains("rpcids=gArtLc") {
            let dl_url = format!("http://{}/cdn/slides.pdf", req.headers.get("host").cloned().unwrap_or_default());
            let mut row = vec![
                json!("slide-art-1"),
                json!("Q4 Architecture Deck"),
                json!(8),
                json!([]),
                json!(3),
            ];
            row.resize(17, Value::Null);
            row[16] = json!([null, null, null, dl_url, null]);
            return MockHttpResponse::ok_text(wrap_wrb_envelope("gArtLc", &json!([[row]]), None));
        }
        if req.target.starts_with("/cdn/slides.pdf") {
            if let Some(cookie) = req.headers.get("cookie") {
                if cookie.contains("OSID=") {
                    dso.fetch_add(1, Ordering::SeqCst);
                }
            }
            return MockHttpResponse::ok_text("%PDF-1.7\nMockSlideBytes\n");
        }
        if req.target == "/RotateCookies" {
            return MockHttpResponse::status_text(
                200,
                "[\"-1\",[]]",
                vec![(
                    "Set-Cookie",
                    "__Secure-1PSIDCC=ROTATED_FRESH_SIDCC==; Path=/; Domain=.google.com; Secure; HttpOnly",
                )],
            );
        }
        if req.target.contains("rpcids=wXbhsf") {
            // Forensics Lane 1 uses INITIAL_SIDCC_TOKEN -> 401; Lane 2 uses ROTATED_FRESH_SIDCC== -> 200!
            let cookie = req.headers.get("cookie").cloned().unwrap_or_default();
            if cookie.contains("ROTATED_FRESH_SIDCC==") {
                let payload = json!([[["Recovered Notebook", [], "22222222-2222-4222-8222-222222222222", null, null, [1, false, true]]]]);
                return MockHttpResponse::ok_text(wrap_wrb_envelope("wXbhsf", &payload, None));
            }
            return MockHttpResponse::status_text(401, "stale sidcc", vec![]);
        }
        MockHttpResponse::status_text(404, "unknown mock route", vec![])
    })
    .await;

    let kp = Arc::new(InMemoryKeyProvider::new());
    let vault = CredentialVault::with_key_provider(tmp.path().to_path_buf(), kp.clone());

    // Save initial stale bundle into encrypted vault for Forensics test
    let initial_bundle = dummy_bundle("forensics", &base_url, "CSRF_1", "-100", false);
    let secrets = EncryptedSecretPayload {
        cookies: serde_json::to_value(&initial_bundle.cookies).unwrap(),
        csrf_token: initial_bundle.csrf_token.clone(),
        session_id: initial_bundle.session_id.clone(),
        extracted_at_ms: initial_bundle.extracted_at_ms,
    };
    vault
        .save_profile(
            "forensics",
            &secrets,
            ProfileMetadata {
                profile: "forensics".to_string(),
                email: initial_bundle.email.clone(),
                build_label: Some(initial_bundle.build_label.clone()),
                base_host: Some(base_url.clone()),
                browser_backend: Some("http".to_string()),
                last_validated: None,
                updated_at: String::new(),
            },
            None,
        )
        .unwrap();

    // 1. True chunked streaming query with callback + turn-1 server_conv_id + _provenance
    let cfg = RemoteClientConfig {
        profile: "forensics".to_string(),
        home_dir: Some(tmp.path().to_path_buf()),
        base_url_override: Some(base_url.clone()),
        rotate_url_override: Some(format!("{base_url}/RotateCookies")),
        ..Default::default()
    };
    let client = RemoteNotebookClient::with_key_provider(cfg, kp).unwrap();
    client.set_auth_bundle(initial_bundle);

    let mut streamed_chunks = Vec::new();
    let qres = client
        .query_notebook_streaming(
            "11111111-1111-4111-8111-111111111111",
            "What is the latency?",
            Some(vec!["src-uuid-1111".to_string()]),
            None,
            true,
            |ev| streamed_chunks.push(ev.clone()),
        )
        .await
        .expect("streamed query");
    assert!(streamed_chunks.len() >= 2);
    assert_eq!(qres.references.len(), 3);
    assert_eq!(qres.provenance.trust_level, "untrusted_external_rag");
    assert!(qres.provenance.ai_generated);
    assert_eq!(client.conversation_cache_stats().total_turns, 1);

    // 2. 3-Step Google Resumable File Upload (o4cbdc -> start -> finalize)
    let uploaded = client
        .upload_bytes(
            "11111111-1111-4111-8111-111111111111",
            "spec.md",
            b"# Architecture Spec\nHello Omnia!\n".to_vec(),
        )
        .await
        .expect("resumable upload");
    assert_eq!(uploaded.id, "uploaded-src-777");
    assert_eq!(upload_steps.load(Ordering::SeqCst), 3);

    // 3. GHSA-92q4 Artifact Download with OSID cookie stripping over loopback HTTP
    let dl_root = tmp.path().join("downloads");
    fs::create_dir_all(&dl_root).unwrap();
    let (saved_path, bytes_written) = client
        .download_artifact_url(
            &format!("{base_url}/cdn/slides.pdf"),
            Path::new("deck.pdf"),
            Some(&dl_root),
            true,
            |_, _| {},
        )
        .await
        .expect("download slide pdf");
    assert!(saved_path.exists());
    assert!(bytes_written > 0);
    assert_eq!(download_saw_osid.load(Ordering::SeqCst), 0, "OSID MUST NOT be sent to download host!");

    // 4. 4-Lane Auth Replay Forensics (Lane 1 fail -> RotateCookies -> Lane 2 ok => CookieFreshness!)
    let forensics = run_auth_replay_forensics(
        &vault,
        "forensics",
        &AuthForensicsOptions {
            include_cdp: false,
            base_url_override: Some(base_url.clone()),
            rotate_url_override: Some(format!("{base_url}/RotateCookies")),
            home_override: Some(tmp.path().to_path_buf()),
            timeout_secs: 10,
        },
    )
    .await;
    assert!(forensics.ok);
    assert_eq!(forensics.diagnosis, AuthReplayDiagnosis::CookieFreshness);
    assert_eq!(forensics.lanes.len(), 4);
    assert!(!forensics.lanes[0].valid);
    assert!(forensics.lanes[1].valid);

    // Sanity check format_cookie_header formatting
    let hdr = format_cookie_header(&BTreeMap::from([("A".to_string(), "1=2==".to_string())]));
    assert_eq!(hdr, "A=1=2==");

    server.abort();
}

#[tokio::test]
async fn test_bidirectional_sync_push_and_tombstone_safe_pull() {
    let tmp = TempDirGuard::new("bidirectional_sync");
    let db_path = tmp.path().join("atelier.sqlite3");
    let engine = NotebookEngine::open(&db_path).expect("open NotebookEngine");

    let local_nb = engine
        .create_notebook(CreateNotebookRequest {
            title: "Local Atelier Sync Test".to_string(),
            description: "Bidirectional sync verification".to_string(),
            allow_overflow_notebook: false,
            max_sources: 50,
            model_id: "gemini-3.5-flash-lite".to_string(),
            effort_level: "medium".to_string(),
        })
        .expect("create local notebook");

    engine
        .ingest_source(IngestSourceRequest {
            notebook_id: local_nb.notebook_id.clone(),
            title: Some("Local Spec".to_string()),
            filename: "local_spec.md".to_string(),
            mime_type: Some("text/markdown".to_string()),
            remote_id: None,
            bytes: b"# Local Atelier Spec\nPure Rust FTS5 grounding.\n".to_vec(),
            copied_text_fallback: None,
            max_chunk_bytes: None,
            metadata: json!({}),
        })
        .expect("ingest local source");

    let (base_url, server) = spawn_mock_http_server(move |req| {
        if req.target.contains("rpcids=CCqFvf") {
            let payload = json!(["Local Atelier Sync Test", [], "55555555-5555-4555-8555-555555555555"]);
            return MockHttpResponse::ok_text(wrap_wrb_envelope("CCqFvf", &payload, None));
        }
        if req.target.contains("rpcids=rLM1Ne") {
            let payload = json!([[
                "Cloud Mirror Notebook",
                [
                    [["rem-src-1"], "Remote Alpha", [null, 40, null, null, 4], [null, 2]],
                    [["rem-src-2"], "Remote Beta", [null, 50, null, null, 4], [null, 2]]
                ],
                "55555555-5555-4555-8555-555555555555",
                "📘",
                null,
                [1, false, true]
            ]]);
            return MockHttpResponse::ok_text(wrap_wrb_envelope("rLM1Ne", &payload, None));
        }
        if req.target.contains("rpcids=o4cbdc") {
            let payload = json!([[[["pushed-rem-1"], "local_spec.md"]]]);
            return MockHttpResponse::ok_text(wrap_wrb_envelope("o4cbdc", &payload, None));
        }
        if req.target.contains("/upload/_/") {
            if req.headers.get("x-goog-upload-command").map(String::as_str) == Some("start") {
                return MockHttpResponse::status_text(
                    200,
                    "",
                    vec![("X-Goog-Upload-URL", "/upload/_/?upload_id=sync1")],
                );
            }
            return MockHttpResponse::ok_text("ok");
        }
        if req.target.contains("rpcids=hizoJc") {
            let (sid, title, body) = if req.body.contains("rem-src-1") {
                ("rem-src-1", "Remote Alpha", "Alpha fulltext synced into SQLite FTS5.")
            } else {
                ("rem-src-2", "Remote Beta", "Beta fulltext synced into SQLite FTS5.")
            };
            let payload = json!([
                [[sid], title, [null, 20, null, null, 4]],
                null,
                null,
                [[[[0, 40, [[[0, 40, [body, []]]], [null, 1]]]]]]
            ]);
            return MockHttpResponse::ok_text(wrap_wrb_envelope("hizoJc", &payload, None));
        }
        MockHttpResponse::status_text(404, "not found", vec![])
    })
    .await;

    let kp = Arc::new(InMemoryKeyProvider::new());
    let cfg = RemoteClientConfig {
        profile: "sync".to_string(),
        home_dir: Some(tmp.path().to_path_buf()),
        base_url_override: Some(base_url.clone()),
        ..Default::default()
    };
    let remote = RemoteNotebookClient::with_key_provider(cfg, kp).unwrap();
    remote.set_auth_bundle(dummy_bundle("sync", &base_url, "CSRF_SYNC", "-202", false));

    // 1. Push local Atelier source -> Cloud
    let push_report = push_local_notebook_to_remote(
        &engine,
        &remote,
        PushSyncRequest {
            local_notebook_id: local_nb.notebook_id.clone(),
            home_override: Some(tmp.path().to_path_buf()),
            ..Default::default()
        },
    )
    .await
    .expect("push sync");
    assert_eq!(push_report.remote_notebook_id, "55555555-5555-4555-8555-555555555555");
    assert_eq!(push_report.uploaded_sources.len(), 1);
    assert_eq!(push_report.uploaded_sources[0].healer_tier, 0);

    // 2. Pull remote notebook -> Local SQLite FTS5
    let pull1 = pull_remote_notebook_to_local(
        &engine,
        &remote,
        PullSyncRequest {
            remote_notebook_id: "55555555-5555-4555-8555-555555555555".to_string(),
            local_notebook_id: Some(local_nb.notebook_id.clone()),
            include_fulltext: true,
            include_artifacts: false,
            home_override: Some(tmp.path().to_path_buf()),
        },
    )
    .await
    .expect("pull sync 1");
    assert_eq!(pull1.ingested_count, 2);
    assert!(pull1.suppressed_tombstoned_ids.is_empty());

    // 3. Delete `rem-src-1` locally (creating a durable tombstone), then pull again!
    let sources = engine
        .list_sources(&local_nb.notebook_id, &SourceFilter::default())
        .unwrap();
    let alpha = sources
        .iter()
        .find(|s| s.remote_id.as_deref() == Some("rem-src-1"))
        .expect("rem-src-1 present locally");
    engine
        .delete_source(&local_nb.notebook_id, &alpha.source_id, Some("user_removed"))
        .expect("tombstone delete");

    let pull2 = pull_remote_notebook_to_local(
        &engine,
        &remote,
        PullSyncRequest {
            remote_notebook_id: "55555555-5555-4555-8555-555555555555".to_string(),
            local_notebook_id: Some(local_nb.notebook_id.clone()),
            include_fulltext: true,
            include_artifacts: false,
            home_override: Some(tmp.path().to_path_buf()),
        },
    )
    .await
    .expect("pull sync 2");
    assert!(
        pull2.suppressed_tombstoned_ids.contains(&"rem-src-1".to_string()),
        "locally deleted remote source MUST stay suppressed by tombstone!"
    );
    let after_sources = engine
        .list_sources(&local_nb.notebook_id, &SourceFilter::default())
        .unwrap();
    assert!(
        after_sources
            .iter()
            .all(|s| s.remote_id.as_deref() != Some("rem-src-1")),
        "tombstoned source MUST NOT be resurrected!"
    );

    // Silence unused-import warning on BATCHEXECUTE_PATH by asserting constant contract
    assert!(BATCHEXECUTE_PATH.ends_with("/batchexecute"));

    server.abort();
}

// =============================================================================
// 10. Audit #24 Fixes: Lenient Registry Roundtrip, rpc_overrides Hardening, Share/Label Gates
// =============================================================================

#[test]
fn test_registry_cross_format_roundtrip_and_canonical_snake_case_write() {
    let tmp = TempDirGuard::new("registry_roundtrip");
    let reg_path = tmp.path().join("registry.json");

    // agy-fast / camelCase / numeric-version writer shape (+ minimal sparse entry)
    let foreign = json!({
        "schemaVersion": 1,
        "activeNotebookId": "alpha",
        "updatedAt": "2026-10-18T00:00:00Z",
        "notebooks": [
            {
                "id": "alpha",
                "name": "Alpha Notebook",
                "remoteId": "aaaaaaaa-1111-4222-8333-bbbbbbbbbbbb",
                "localNotebookId": "local-1",
                "useCases": ["review"],
                "accountProfile": "work",
                "useCount": 3,
                "addedAt": "2026-10-01T00:00:00Z",
                "lastUsed": "2026-10-02T00:00:00Z",
                "syncWatermark": "wm-1"
            },
            { "id": "sparse-entry", "name": "Sparse" }
        ]
    });
    fs::write(&reg_path, serde_json::to_string_pretty(&foreign).unwrap()).unwrap();

    let reg = CuratedRegistry::from_path(reg_path.clone());
    let mut doc = reg.load().expect("lenient load of camelCase registry");
    assert_eq!(doc.version, "1");
    assert_eq!(doc.active_id.as_deref(), Some("alpha"));
    assert_eq!(doc.entries.len(), 2);
    let alpha = &doc.entries[0];
    assert_eq!(alpha.remote_id.as_deref(), Some("aaaaaaaa-1111-4222-8333-bbbbbbbbbbbb"));
    assert_eq!(alpha.local_notebook_id.as_deref(), Some("local-1"));
    assert_eq!(alpha.use_cases, vec!["review".to_string()]);
    assert_eq!(alpha.account_profile, "work");
    assert_eq!(alpha.use_count, 3);
    assert_eq!(alpha.sync_watermark.as_deref(), Some("wm-1"));
    assert_eq!(doc.entries[1].account_profile, "default");
    assert!(!doc.entries[1].added_at.is_empty());
    assert_eq!(
        reg.resolve_id_or_alias("alpha").unwrap(),
        "aaaaaaaa-1111-4222-8333-bbbbbbbbbbbb"
    );

    // Save rewrites ONE canonical snake_case shape (no camelCase keys remain)
    reg.save(&mut doc).expect("canonical save");
    let rewritten: Value = serde_json::from_str(&fs::read_to_string(&reg_path).unwrap()).unwrap();
    let top = rewritten.as_object().unwrap();
    for key in ["version", "active_id", "entries", "last_modified"] {
        assert!(top.contains_key(key), "canonical key '{key}' missing");
    }
    for bad in ["schemaVersion", "activeNotebookId", "notebooks", "updatedAt"] {
        assert!(!top.contains_key(bad), "legacy key '{bad}' must not be written");
    }
    let entry0 = rewritten["entries"][0].as_object().unwrap();
    for key in [
        "remote_id",
        "local_notebook_id",
        "use_cases",
        "account_profile",
        "use_count",
        "added_at",
        "last_used",
        "sync_watermark",
    ] {
        assert!(entry0.contains_key(key), "canonical entry key '{key}' missing");
    }
    for bad in ["remoteId", "useCases", "accountProfile", "addedAt", "lastUsed"] {
        assert!(!entry0.contains_key(bad), "camelCase key '{bad}' must not be written");
    }

    // Re-read of the canonical file is lossless
    let again = reg.load().unwrap();
    assert_eq!(again.entries, doc.entries);
}

#[test]
fn test_rpc_overrides_charset_collision_guard_and_dual_schema() {
    let tmp = TempDirGuard::new("rpc_overrides_hardening");
    // Both schemas present at once (must NOT hit duplicate-field errors) + hostile entries.
    let body = json!({
        "bl": "boq_labs-tailwind-frontend_20261201.01_p0",
        "build_label_override": "ignored_second",
        "rpcs": {
            "RPC_GET_SUMMARY": "newSum1.v2-x",
            "RPC_LIST_NOTEBOOKS": "ozz5Z",
            "RPC_GET_NOTEBOOK": "bad id;rm -rf"
        },
        "overrides": {
            "RPC_GET_SOURCE": "newSrc_9"
        }
    });
    fs::write(
        tmp.path().join("rpc_overrides.json"),
        serde_json::to_string_pretty(&body).unwrap(),
    )
    .unwrap();
    let catalog = RpcCatalog::load(Some(tmp.path()));

    // Accepted overrides from BOTH nested keys
    assert_eq!(catalog.resolve("RPC_GET_SUMMARY", "VfAZjd"), "newSum1.v2-x");
    assert_eq!(catalog.resolve("RPC_GET_SOURCE", "hizoJc"), "newSrc_9");
    assert!(catalog.is_replay_safe("newSum1.v2-x"));
    assert_eq!(
        catalog.effective_bl(false, "old"),
        "boq_labs-tailwind-frontend_20261201.01_p0"
    );

    // Collision with a dual-use mutating RPC ID rejected: slot keeps default, ozz5Z never replay-safe
    assert_eq!(catalog.resolve("RPC_LIST_NOTEBOOKS", "wXbhsf"), "wXbhsf");
    assert!(!catalog.is_replay_safe("ozz5Z"));
    // Charset violation rejected
    assert_eq!(catalog.resolve("RPC_GET_NOTEBOOK", "rLM1Ne"), "rLM1Ne");
    assert!(catalog.overrides_rejected.len() >= 2);
    assert!(omnia_notebook::remote::is_valid_override_token("a.B_c-9"));
    assert!(!omnia_notebook::remote::is_valid_override_token("a b"));
    assert!(!omnia_notebook::remote::is_valid_override_token(""));

    // Parser accepts flat RPC_* keys + invalid JSON yields None
    let flat = omnia_notebook::remote::parse_rpc_overrides_text(r#"{"RPC_GET_USAGE":"u1"}"#).unwrap();
    assert_eq!(flat.extra.get("RPC_GET_USAGE").and_then(Value::as_str), Some("u1"));
    assert!(omnia_notebook::remote::parse_rpc_overrides_text("not json").is_none());
}

#[test]
fn test_rpc_overrides_file_serializes_canonical_keys_and_accepts_legacy_aliases() {
    use omnia_notebook::remote::RpcOverridesFile;

    let file = RpcOverridesFile {
        bl: Some("boq_labs-tailwind-frontend_20261201.01_p0".to_string()),
        bl_enterprise: None,
        rpcs: BTreeMap::from([("RPC_LIST_NOTEBOOKS".to_string(), "newList42".to_string())]),
        extra: BTreeMap::new(),
    };
    let serialized = serde_json::to_value(&file).expect("serialize RpcOverridesFile");
    let obj = serialized.as_object().expect("JSON object");
    assert_eq!(
        obj.get("build_label_override").and_then(Value::as_str),
        Some("boq_labs-tailwind-frontend_20261201.01_p0")
    );
    assert_eq!(
        obj.get("overrides")
            .and_then(|v| v.get("RPC_LIST_NOTEBOOKS"))
            .and_then(Value::as_str),
        Some("newList42")
    );
    assert!(!obj.contains_key("bl"), "legacy key 'bl' must not be emitted");
    assert!(!obj.contains_key("rpcs"), "legacy key 'rpcs' must not be emitted");
    assert!(!obj.contains_key("bl_enterprise"), "None bl_enterprise omitted");

    // Direct serde_json deserialization accepts BOTH canonical and legacy alias shapes
    let roundtrip: RpcOverridesFile =
        serde_json::from_value(serialized).expect("deserialize canonical");
    assert_eq!(roundtrip.bl, file.bl);
    assert_eq!(roundtrip.rpcs, file.rpcs);

    let legacy_json = json!({
        "bl": "boq_legacy_bl",
        "build_label_enterprise_override": "boq_ent_bl",
        "rpcs": { "RPC_GET_USAGE": "altUsage1" }
    });
    let from_legacy: RpcOverridesFile =
        serde_json::from_value(legacy_json).expect("deserialize legacy aliases");
    assert_eq!(from_legacy.bl.as_deref(), Some("boq_legacy_bl"));
    assert_eq!(from_legacy.bl_enterprise.as_deref(), Some("boq_ent_bl"));
    assert_eq!(
        from_legacy.rpcs.get("RPC_GET_USAGE").map(String::as_str),
        Some("altUsage1")
    );
}

#[test]
fn test_canonical_unified_tool_profile_allowlists_and_all_rpc_collision_guard() {
    // 1. Canonical Unified Minimal / Standard / Full allowlists (#56 / #63 Error #5)
    let minimal = ToolProfileFilter::new(ToolProfile::Minimal, []);
    for allowed in [
        "status",
        "get_health",
        "doctor",
        "auth_doctor",
        "quota",
        "usage",
        "profile",
        "profiles",
        "ask",
        "notebook_query",
        "registry",
        "alias_resolve",
        "rpc_catalog",
        "import_to_vault",
        "sync_vault",
        "dossier",
        "render_dossier",
    ] {
        assert!(minimal.allows(allowed), "Minimal must allow '{allowed}'");
    }
    for blocked in ["auth_login", "sources", "studio_status", "studio_create", "sync_pull"] {
        assert!(!minimal.allows(blocked), "Minimal must block '{blocked}'");
    }

    let standard = ToolProfileFilter::new(ToolProfile::Standard, []);
    for allowed in [
        "auth",
        "auth_status",
        "auth_login",
        "setup_auth",
        "auth_refresh",
        "notebook_describe",
        "registry_upsert",
        "registry_remove",
        "registry_delete",
        "alias_set",
        "sources",
        "source_get",
        "source_list_drive",
        "source_content",
        "source_describe",
        "chat_history",
        "studio",
        "studio_status",
        "report_elements",
        "research",
        "research_status",
        "notes_list",
        "labels_list",
        "share_status",
        "profile_select",
        "overrides",
        "rpc_overrides",
        "rpc_override_get",
        "rpc_override_set",
        "doctor",
        "profiles",
    ] {
        assert!(standard.allows(allowed), "Standard must allow '{allowed}'");
    }
    for full_only in [
        "studio_create",
        "studio_revise",
        "studio_delete",
        "research_start",
        "research_import",
        "sync_pull",
        "sync_push",
        "batch",
        "batch_delete",
        "batch_studio",
        "pipeline",
        "pipeline_run_destructive",
        "share_public",
        "share_batch",
        "label_delete",
        "notebook_delete",
        "source_delete",
    ] {
        assert!(!standard.allows(full_only), "Standard must block Full-only '{full_only}'");
    }

    // 2. RPC override collision guard (#63 Error #7):
    //    - Setting a key to its OWN default ID (incl. dual-use ozz5Z) MUST succeed
    //    - Colliding with ANY OTHER RPC spec's default ID (read OR destructive) MUST be rejected
    let tmp = TempDirGuard::new("rpc_collision_all");
    let body = json!({
        "overrides": {
            "RPC_ADD_SOURCE_V2": "ozz5Z",
            "RPC_GET_ENTITLEMENT": "ozz5Z",
            "RPC_DELETE_NOTEBOOK": "wXbhsf",
            "RPC_LIST_NOTEBOOKS": "rLM1Ne",
            "RPC_GET_USAGE": "ozz5Z"
        }
    });
    fs::write(
        tmp.path().join("rpc_overrides.json"),
        serde_json::to_string_pretty(&body).unwrap(),
    )
    .unwrap();
    let catalog = RpcCatalog::load(Some(tmp.path()));

    // Own default IDs allowed (even shared dual-use ozz5Z)
    assert_eq!(catalog.resolve("RPC_ADD_SOURCE_V2", "ozz5Z"), "ozz5Z");
    assert_eq!(catalog.resolve("RPC_GET_ENTITLEMENT", "ozz5Z"), "ozz5Z");
    assert!(catalog.overrides_applied.contains(&"RPC_ADD_SOURCE_V2".to_string()));
    assert!(catalog.overrides_applied.contains(&"RPC_GET_ENTITLEMENT".to_string()));

    // Collisions with ANY OTHER RPC spec's default ID (read OR write) rejected
    assert_eq!(catalog.resolve("RPC_DELETE_NOTEBOOK", "WWINqb"), "WWINqb");
    assert_eq!(catalog.resolve("RPC_LIST_NOTEBOOKS", "wXbhsf"), "wXbhsf");
    assert_eq!(catalog.resolve("RPC_GET_USAGE", "EylDcb"), "EylDcb");
    assert_eq!(catalog.overrides_rejected.len(), 3);
}

#[tokio::test]
async fn test_share_public_and_label_delete_confirm_gates() {
    let tmp = TempDirGuard::new("share_label_gates");
    let calls = Arc::new(AtomicUsize::new(0));
    let calls_c = Arc::clone(&calls);
    let (base_url, server) = spawn_mock_http_server(move |req| {
        calls_c.fetch_add(1, Ordering::SeqCst);
        if req.target.contains("rpcids=QDyure") {
            return MockHttpResponse::ok_text(wrap_wrb_envelope("QDyure", &json!([]), None));
        }
        if req.target.contains("rpcids=GyzE7e") {
            return MockHttpResponse::ok_text(wrap_wrb_envelope("GyzE7e", &json!([]), None));
        }
        MockHttpResponse::status_text(404, "not found", vec![])
    })
    .await;

    let kp = Arc::new(InMemoryKeyProvider::new());
    let cfg = RemoteClientConfig {
        profile: "gates".to_string(),
        home_dir: Some(tmp.path().to_path_buf()),
        base_url_override: Some(base_url.clone()),
        base_retry_delay_ms: 1,
        ..Default::default()
    };
    let client = RemoteNotebookClient::with_key_provider(cfg, kp).unwrap();
    client.set_auth_bundle(dummy_bundle("gates", &base_url, "CSRF", "-1", false));
    let nb = "11111111-1111-4111-8111-111111111111";

    // Unconfirmed: all fail closed with CONFIRMATION_REQUIRED and ZERO upstream calls
    let e1 = client.set_public_access(nb, true).await.unwrap_err();
    let e2 = client
        .set_public_access_confirmed(nb, true, ConfirmGate::unconfirmed())
        .await
        .unwrap_err();
    let e3 = client.delete_labels(nb, &["l1".to_string()]).await.unwrap_err();
    let e4 = client
        .delete_labels_confirmed(nb, &["l1".to_string()], ConfirmGate::unconfirmed())
        .await
        .unwrap_err();
    for err in [e1, e2, e3, e4] {
        assert!(
            matches!(err, NotebookError::PolicyBlocked { code: "CONFIRMATION_REQUIRED", .. }),
            "expected CONFIRMATION_REQUIRED, got {err:?}"
        );
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0, "gated ops must make zero RPC calls");

    // Restricting access (public=false) is always safe and needs no confirmation
    assert!(client.set_public_access(nb, false).await.is_ok());
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    // Confirmed paths execute exactly one RPC each
    let link = client
        .set_public_access_confirmed(nb, true, ConfirmGate::confirmed())
        .await
        .expect("confirmed public share");
    assert!(link.is_some());
    assert!(client
        .delete_labels_confirmed(nb, &["l1".to_string()], ConfirmGate::confirmed())
        .await
        .is_ok());
    assert_eq!(calls.load(Ordering::SeqCst), 3);

    server.abort();
}