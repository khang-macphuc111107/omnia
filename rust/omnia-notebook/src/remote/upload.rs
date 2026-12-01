//! 3-Step Google Resumable File Upload (`o4cbdc` -> `/upload/_/` -> finalize),
//! 43-extension admission validation, strict `http`/`https` URL scheme validation on
//! BOTH single & bulk adds, `Path::file_name()` filename sanitization, and source add RPCs.

use std::path::Path;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use url::Url;

use crate::error::NotebookError;
use crate::remote::client::{RemoteNotebookClient, RemoteSourceSummary};
use crate::remote::constants::{
    is_supported_upload_extension, is_transient_media_extension, EXTENDED_TIMEOUT_SECS,
    RESEARCH_IMPORT_TIMEOUT_SECS, RPC_ADD_SOURCE, RPC_ADD_SOURCE_FILE, RPC_ADD_SOURCE_V2,
    SOURCE_STATUS_ERROR, SOURCE_STATUS_READY, SOURCE_TYPE_GENERATED_TEXT, SOURCE_TYPE_IMAGE,
    SOURCE_TYPE_PASTED_TEXT, SOURCE_TYPE_PDF, SOURCE_TYPE_UPLOADED_FILE, SOURCE_TYPE_WEB_PAGE,
    SOURCE_TYPE_WORD_DOC, SOURCE_TYPE_YOUTUBE, SUPPORTED_UPLOAD_EXTENSIONS, USER_AGENT,
};

/// Result of adding or uploading a remote source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AddedRemoteSource {
    pub id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
}

/// Strict URL validator enforced on BOTH single `add_url_source` and bulk `add_url_sources`.
///
/// Permits ONLY `http://` and `https://` with a non-empty host and zero control characters;
/// rejects `file://`, `javascript:`, `data:`, `ftp://`, `chrome://`, and empty/malformed inputs.
pub fn validate_remote_source_url(raw_url: &str) -> Result<String, NotebookError> {
    let trimmed = raw_url.trim();
    if trimmed.is_empty() {
        return Err(NotebookError::InvalidInput(
            "source URL cannot be empty".to_string(),
        ));
    }
    if trimmed.bytes().any(|b| b <= 0x1f || b == 0x7f) {
        return Err(NotebookError::SecurityRejected {
            code: "INVALID_URL_CONTROL_CHARS",
            reason: "source URL contains control characters".to_string(),
        });
    }
    let parsed = Url::parse(trimmed).map_err(|e| {
        NotebookError::InvalidInput(format!("invalid source URL '{trimmed}': {e}"))
    })?;
    let scheme = parsed.scheme().to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Err(NotebookError::SecurityRejected {
            code: "DISALLOWED_URL_SCHEME",
            reason: format!(
                "source URL scheme '{scheme}://' is rejected; only http:// and https:// are permitted"
            ),
        });
    }
    if parsed.host_str().is_none_or(|h| h.trim().is_empty()) {
        return Err(NotebookError::InvalidInput(format!(
            "source URL '{trimmed}' is missing a valid host"
        )));
    }
    Ok(trimmed.to_string())
}

/// Sanitize a filename using strict `Path::file_name()` basename extraction so directory traversal
/// segments (`../`, `C:\...`, `/etc/...`) can never leak into upload registration payloads.
pub fn sanitize_upload_filename(raw_path: &Path) -> Result<String, NotebookError> {
    let raw_str = raw_path.to_string_lossy();
    if raw_str.bytes().any(|b| b <= 0x1f || b == 0x7f) {
        return Err(NotebookError::SecurityRejected {
            code: "INVALID_UPLOAD_FILENAME",
            reason: "upload filename contains control characters".to_string(),
        });
    }
    // Normalize both POSIX and Windows separators before extracting the final basename component.
    let normalized = raw_str.replace('\\', "/");
    let leaf = Path::new(&normalized)
        .file_name()
        .and_then(|n| n.to_str())
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "." && *s != "..")
        .ok_or_else(|| NotebookError::SecurityRejected {
            code: "INVALID_UPLOAD_FILENAME",
            reason: format!("cannot extract safe basename from '{}'", raw_path.display()),
        })?;
    Ok(leaf.to_string())
}

/// Validate a local file against the official 43-extension NotebookLM upload admission contract.
/// Returns `(sanitized_filename, file_size_bytes, lowercase_extension_with_dot)`.
pub fn validate_upload_file_admission(path: &Path) -> Result<(String, u64, String), NotebookError> {
    if !path.exists() {
        return Err(NotebookError::NotFound {
            entity: "upload_file",
            id: path.display().to_string(),
        });
    }
    let meta = std::fs::metadata(path)
        .map_err(|e| NotebookError::Io(format!("stat {}: {e}", path.display())))?;
    if !meta.is_file() {
        return Err(NotebookError::InvalidInput(format!(
            "not a regular file: {}",
            path.display()
        )));
    }
    let size = meta.len();
    if size == 0 {
        return Err(NotebookError::InvalidInput(format!(
            "file is empty (0 bytes): {}",
            path.display()
        )));
    }
    let filename = sanitize_upload_filename(path)?;
    let ext = Path::new(&filename)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{}", e.to_ascii_lowercase()))
        .unwrap_or_default();
    if !is_supported_upload_extension(&ext) {
        return Err(NotebookError::SecurityRejected {
            code: "UNSUPPORTED_UPLOAD_EXTENSION",
            reason: format!(
                "extension '{}' is outside the 43-extension NotebookLM upload contract ({})",
                if ext.is_empty() { "[none]" } else { &ext },
                SUPPORTED_UPLOAD_EXTENSIONS.join(", ")
            ),
        });
    }
    Ok((filename, size, ext))
}

/// Validate raw in-memory bytes + filename against the 43-extension admission contract.
pub fn validate_upload_bytes_admission(
    filename: &str,
    bytes: &[u8],
) -> Result<(String, String), NotebookError> {
    if bytes.is_empty() {
        return Err(NotebookError::InvalidInput(
            "upload payload cannot be empty (0 bytes)".to_string(),
        ));
    }
    let safe_name = sanitize_upload_filename(Path::new(filename))?;
    let ext = Path::new(&safe_name)
        .extension()
        .and_then(|e| e.to_str())
        .map(|e| format!(".{}", e.to_ascii_lowercase()))
        .unwrap_or_default();
    if !is_supported_upload_extension(&ext) {
        return Err(NotebookError::SecurityRejected {
            code: "UNSUPPORTED_UPLOAD_EXTENSION",
            reason: format!(
                "extension '{}' is outside the 43-extension NotebookLM upload contract",
                if ext.is_empty() { "[none]" } else { &ext }
            ),
        });
    }
    Ok((safe_name, ext))
}

impl RemoteNotebookClient {
    // =========================================================================
    // 3-Step Google Resumable File Upload (`o4cbdc` -> `/upload/_/` -> finalize)
    // =========================================================================

    /// Step 1: Register file source intent (`o4cbdc`) and extract the assigned `source_id`.
    pub async fn register_file_source(
        &self,
        notebook_id: &str,
        raw_filename: &str,
    ) -> Result<String, NotebookError> {
        let filename = sanitize_upload_filename(Path::new(raw_filename))?;
        let params = json!([
            [[filename]],
            notebook_id,
            [2],
            [1, null, null, null, null, null, null, null, null, null, [1]]
        ]);
        let res = self
            .call_rpc(
                "RPC_ADD_SOURCE_FILE",
                RPC_ADD_SOURCE_FILE,
                &params,
                &format!("/notebook/{notebook_id}"),
                Some(Duration::from_secs(60)),
                false,
            )
            .await?
            .ok_or_else(|| {
                NotebookError::Http(format!(
                    "o4cbdc file registration returned empty payload for '{filename}'"
                ))
            })?;

        extract_first_nested_string(&res).ok_or_else(|| {
            NotebookError::Http(format!(
                "o4cbdc response did not contain SOURCE_ID for '{filename}'"
            ))
        })
    }

    /// Step 2: Initiate Google Resumable Upload session at `/upload/_/?authuser=0`
    /// and extract the `x-goog-upload-url` session endpoint.
    pub async fn start_resumable_upload(
        &self,
        notebook_id: &str,
        filename: &str,
        file_size: u64,
        source_id: &str,
    ) -> Result<String, NotebookError> {
        let safe_name = sanitize_upload_filename(Path::new(filename))?;
        let bundle = self.auth.load_or_resolve()?;
        let base = self.effective_base_url();
        let url = format!("{}?authuser=0", self.upload_endpoint());
        let body = serde_json::to_string(&json!({
            "PROJECT_ID": notebook_id,
            "SOURCE_NAME": safe_name,
            "SOURCE_ID": source_id,
        }))?;

        let resp = self
            .http
            .post(&url)
            .timeout(Duration::from_secs(60))
            .header("Accept", "*/*")
            .header(
                "Content-Type",
                "application/x-www-form-urlencoded;charset=UTF-8",
            )
            .header("Origin", &base)
            .header("Referer", format!("{base}/"))
            .header("User-Agent", USER_AGENT)
            .header("x-goog-authuser", "0")
            .header("x-goog-upload-command", "start")
            .header("x-goog-upload-header-content-length", file_size.to_string())
            .header("x-goog-upload-protocol", "resumable")
            .header("Cookie", self.cookie_header_for_base(&bundle))
            .body(body)
            .send()
            .await
            .map_err(|e| NotebookError::Http(format!("resumable upload start failed: {e}")))?;

        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(NotebookError::Http(format!(
                "resumable upload start returned HTTP {status}"
            )));
        }

        let raw_url = resp
            .headers()
            .get("x-goog-upload-url")
            .and_then(|v| v.to_str().ok())
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                NotebookError::Http(
                    "resumable upload start response missing x-goog-upload-url header".to_string(),
                )
            })?;
        if raw_url.starts_with('/') {
            Ok(format!("{base}{raw_url}"))
        } else {
            Ok(raw_url.to_string())
        }
    }

    /// Step 3: Stream/upload bytes to `upload_url` with `x-goog-upload-command: upload, finalize`.
    pub async fn finalize_resumable_upload(
        &self,
        upload_url: &str,
        bytes: Vec<u8>,
    ) -> Result<(), NotebookError> {
        let bundle = self.auth.load_or_resolve()?;
        let base = self.effective_base_url();
        let resp = self
            .http
            .post(upload_url)
            .timeout(Duration::from_secs(RESEARCH_IMPORT_TIMEOUT_SECS))
            .header("Accept", "*/*")
            .header(
                "Content-Type",
                "application/x-www-form-urlencoded;charset=utf-8",
            )
            .header("Origin", &base)
            .header("Referer", format!("{base}/"))
            .header("User-Agent", USER_AGENT)
            .header("x-goog-authuser", "0")
            .header("x-goog-upload-command", "upload, finalize")
            .header("x-goog-upload-offset", "0")
            .header("Cookie", self.cookie_header_for_base(&bundle))
            .body(bytes)
            .send()
            .await
            .map_err(|e| NotebookError::Http(format!("resumable upload finalize failed: {e}")))?;

        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(NotebookError::Http(format!(
                "resumable upload finalize returned HTTP {status}"
            )));
        }
        Ok(())
    }

    /// Execute the full 3-step Google Resumable File Upload for a local file on disk.
    pub async fn upload_file(
        &self,
        notebook_id: &str,
        file_path: &Path,
        wait: bool,
        wait_timeout: Duration,
    ) -> Result<AddedRemoteSource, NotebookError> {
        let (filename, file_size, ext) = validate_upload_file_admission(file_path)?;
        let bytes = tokio::fs::read(file_path)
            .await
            .map_err(|e| NotebookError::Io(format!("read {}: {e}", file_path.display())))?;
        let source_id = self.register_file_source(notebook_id, &filename).await?;
        let upload_url = self
            .start_resumable_upload(notebook_id, &filename, file_size, &source_id)
            .await?;
        self.finalize_resumable_upload(&upload_url, bytes).await?;

        if wait {
            let ready = self
                .wait_for_source_ready(
                    notebook_id,
                    &source_id,
                    wait_timeout,
                    Duration::from_secs(3),
                    is_transient_media_extension(&ext),
                )
                .await?;
            return Ok(AddedRemoteSource {
                id: ready.id,
                title: ready.title,
                status: Some("ready".to_string()),
            });
        }

        Ok(AddedRemoteSource {
            id: source_id,
            title: filename,
            status: Some("uploaded".to_string()),
        })
    }

    /// Execute the full 3-step Google Resumable File Upload from an in-memory byte buffer.
    pub async fn upload_bytes(
        &self,
        notebook_id: &str,
        filename: &str,
        bytes: Vec<u8>,
    ) -> Result<AddedRemoteSource, NotebookError> {
        let (safe_name, _ext) = validate_upload_bytes_admission(filename, &bytes)?;
        let size = bytes.len() as u64;
        let source_id = self.register_file_source(notebook_id, &safe_name).await?;
        let upload_url = self
            .start_resumable_upload(notebook_id, &safe_name, size, &source_id)
            .await?;
        self.finalize_resumable_upload(&upload_url, bytes).await?;
        Ok(AddedRemoteSource {
            id: source_id,
            title: safe_name,
            status: Some("uploaded".to_string()),
        })
    }

    // =========================================================================
    // URL, Bulk URL, Text & Drive Source Add RPCs
    // =========================================================================

    /// Add a single HTTP(S) or YouTube URL source (`izAoDd` with automatic fallback to `ozz5Z`).
    pub async fn add_url_source(
        &self,
        notebook_id: &str,
        raw_url: &str,
    ) -> Result<AddedRemoteSource, NotebookError> {
        let url = validate_remote_source_url(raw_url)?;
        let source_path = format!("/notebook/{notebook_id}");
        let version = *self.source_rpc_version.lock();

        let res = match version {
            Some("v2") => self.add_url_v2_rpc(&url, &source_path).await?,
            Some("v1") => self.add_url_v1_rpc(notebook_id, &url, &source_path).await?,
            _ => match self.add_url_v1_rpc(notebook_id, &url, &source_path).await {
                Ok(v) => {
                    *self.source_rpc_version.lock() = Some("v1");
                    v
                }
                Err(e) if e.to_string().contains("code 3") => {
                    // Fallback to v2 (`ozz5Z`) on INVALID_ARGUMENT
                    let v2 = self.add_url_v2_rpc(&url, &source_path).await?;
                    *self.source_rpc_version.lock() = Some("v2");
                    v2
                }
                Err(e) => return Err(e),
            },
        };

        parse_added_source_single(res.as_ref()).ok_or_else(|| {
            NotebookError::Http(format!("add_url_source returned no source id for '{url}'"))
        })
    }

    /// Add multiple HTTP(S) URLs in one RPC call (`izAoDd` / `ozz5Z`).
    /// Strictly validates EVERY URL against `http`/`https` BEFORE issuing any network request!
    pub async fn add_url_sources(
        &self,
        notebook_id: &str,
        raw_urls: &[String],
    ) -> Result<Vec<AddedRemoteSource>, NotebookError> {
        if raw_urls.is_empty() {
            return Err(NotebookError::InvalidInput(
                "url list cannot be empty".to_string(),
            ));
        }
        // Fail closed on ANY disallowed scheme across the entire batch before sending anything.
        let mut validated = Vec::with_capacity(raw_urls.len());
        for raw in raw_urls {
            validated.push(validate_remote_source_url(raw)?);
        }

        let source_path = format!("/notebook/{notebook_id}");
        let version = *self.source_rpc_version.lock();
        let res = match version {
            Some("v2") => self.add_urls_v2_rpc(&validated, &source_path).await?,
            Some("v1") => self.add_urls_v1_rpc(notebook_id, &validated, &source_path).await?,
            _ => match self.add_urls_v1_rpc(notebook_id, &validated, &source_path).await {
                Ok(v) => {
                    *self.source_rpc_version.lock() = Some("v1");
                    v
                }
                Err(e) if e.to_string().contains("code 3") => {
                    let v2 = self.add_urls_v2_rpc(&validated, &source_path).await?;
                    *self.source_rpc_version.lock() = Some("v2");
                    v2
                }
                Err(e) => return Err(e),
            },
        };
        Ok(parse_added_source_list(res.as_ref()))
    }

    async fn add_url_v1_rpc(
        &self,
        notebook_id: &str,
        url: &str,
        source_path: &str,
    ) -> Result<Option<Value>, NotebookError> {
        let lower = url.to_ascii_lowercase();
        let is_youtube = lower.contains("youtube.com") || lower.contains("youtu.be");
        let source_data = if is_youtube {
            json!([null, null, null, null, null, null, null, [url], null, null, 1])
        } else {
            json!([null, null, [url], null, null, null, null, null, null, null, 1])
        };
        let params = json!([
            [source_data],
            notebook_id,
            [2],
            [1, null, null, null, null, null, null, null, null, null, [1]]
        ]);
        self.call_rpc(
            "RPC_ADD_SOURCE",
            RPC_ADD_SOURCE,
            &params,
            source_path,
            Some(Duration::from_secs(EXTENDED_TIMEOUT_SECS)),
            false,
        )
        .await
    }

    async fn add_url_v2_rpc(
        &self,
        url: &str,
        source_path: &str,
    ) -> Result<Option<Value>, NotebookError> {
        let source_data = json!([
            [null, url, 627],
            [null, null, null, null, null, null, null, null, null, [null, null, 1]],
            1
        ]);
        self.call_rpc(
            "RPC_ADD_SOURCE_V2",
            RPC_ADD_SOURCE_V2,
            &json!([[source_data]]),
            source_path,
            Some(Duration::from_secs(EXTENDED_TIMEOUT_SECS)),
            false,
        )
        .await
    }

    async fn add_urls_v1_rpc(
        &self,
        notebook_id: &str,
        urls: &[String],
        source_path: &str,
    ) -> Result<Option<Value>, NotebookError> {
        let items: Vec<Value> = urls
            .iter()
            .map(|url| {
                let lower = url.to_ascii_lowercase();
                if lower.contains("youtube.com") || lower.contains("youtu.be") {
                    json!([null, null, null, null, null, null, null, [url], null, null, 1])
                } else {
                    json!([null, null, [url], null, null, null, null, null, null, null, 1])
                }
            })
            .collect();
        let params = json!([
            items,
            notebook_id,
            [2],
            [1, null, null, null, null, null, null, null, null, null, [1]]
        ]);
        self.call_rpc(
            "RPC_ADD_SOURCE",
            RPC_ADD_SOURCE,
            &params,
            source_path,
            Some(Duration::from_secs(EXTENDED_TIMEOUT_SECS)),
            false,
        )
        .await
    }

    async fn add_urls_v2_rpc(
        &self,
        urls: &[String],
        source_path: &str,
    ) -> Result<Option<Value>, NotebookError> {
        let items: Vec<Value> = urls
            .iter()
            .map(|url| {
                json!([
                    [null, url, 627],
                    [null, null, null, null, null, null, null, null, null, [null, null, 1]],
                    1
                ])
            })
            .collect();
        self.call_rpc(
            "RPC_ADD_SOURCE_V2",
            RPC_ADD_SOURCE_V2,
            &json!([items]),
            source_path,
            Some(Duration::from_secs(EXTENDED_TIMEOUT_SECS)),
            false,
        )
        .await
    }

    /// Add pasted text as a remote source (`izAoDd`).
    pub async fn add_text_source(
        &self,
        notebook_id: &str,
        title: &str,
        text: &str,
    ) -> Result<AddedRemoteSource, NotebookError> {
        if text.trim().is_empty() {
            return Err(NotebookError::InvalidInput(
                "text source payload cannot be empty".to_string(),
            ));
        }
        let clean_title = if title.trim().is_empty() {
            "Pasted Text"
        } else {
            title.trim()
        };
        let source_data = json!([
            null,
            [clean_title, text],
            null,
            2,
            null,
            null,
            null,
            null,
            null,
            null,
            1
        ]);
        let params = json!([
            [source_data],
            notebook_id,
            [2],
            [1, null, null, null, null, null, null, null, null, null, [1]]
        ]);
        let res = self
            .call_rpc(
                "RPC_ADD_SOURCE",
                RPC_ADD_SOURCE,
                &params,
                &format!("/notebook/{notebook_id}"),
                Some(Duration::from_secs(EXTENDED_TIMEOUT_SECS)),
                false,
            )
            .await?;
        parse_added_source_single(res.as_ref()).ok_or_else(|| {
            NotebookError::Http("add_text_source returned no source id".to_string())
        })
    }

    /// Add a Google Drive document as a remote source (`izAoDd`).
    pub async fn add_drive_source(
        &self,
        notebook_id: &str,
        document_id: &str,
        title: &str,
        mime_type: &str,
    ) -> Result<AddedRemoteSource, NotebookError> {
        if document_id.trim().is_empty() {
            return Err(NotebookError::InvalidInput(
                "document_id cannot be empty".to_string(),
            ));
        }
        let effective_mime = if mime_type.trim().is_empty() {
            "application/vnd.google-apps.document"
        } else {
            mime_type.trim()
        };
        let source_data = json!([
            [document_id, effective_mime, 1, title],
            null,
            null,
            null,
            null,
            null,
            null,
            null,
            null,
            null,
            1
        ]);
        let params = json!([
            [source_data],
            notebook_id,
            [2],
            [1, null, null, null, null, null, null, null, null, null, [1]]
        ]);
        let res = self
            .call_rpc(
                "RPC_ADD_SOURCE",
                RPC_ADD_SOURCE,
                &params,
                &format!("/notebook/{notebook_id}"),
                Some(Duration::from_secs(EXTENDED_TIMEOUT_SECS)),
                false,
            )
            .await?;
        parse_added_source_single(res.as_ref()).ok_or_else(|| {
            NotebookError::Http("add_drive_source returned no source id".to_string())
        })
    }

    /// Poll `list_remote_sources` until `source_id` reports `SOURCE_STATUS_READY` (2) or fails.
    pub async fn wait_for_source_ready(
        &self,
        notebook_id: &str,
        source_id: &str,
        timeout: Duration,
        poll_interval: Duration,
        allow_transient_error: bool,
    ) -> Result<RemoteSourceSummary, NotebookError> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            let sources = self.list_remote_sources(notebook_id).await?;
            if let Some(src) = sources.into_iter().find(|s| s.id == source_id) {
                if src.status == SOURCE_STATUS_READY {
                    return Ok(src);
                }
                let is_terminal_non_audio = matches!(
                    src.source_type,
                    Some(
                        SOURCE_TYPE_PDF
                            | SOURCE_TYPE_PASTED_TEXT
                            | SOURCE_TYPE_WEB_PAGE
                            | SOURCE_TYPE_GENERATED_TEXT
                            | SOURCE_TYPE_YOUTUBE
                            | SOURCE_TYPE_UPLOADED_FILE
                            | SOURCE_TYPE_IMAGE
                            | SOURCE_TYPE_WORD_DOC
                    )
                );
                if src.status == SOURCE_STATUS_ERROR
                    && (is_terminal_non_audio || !allow_transient_error)
                {
                    return Err(NotebookError::Http(format!(
                        "remote source '{source_id}' entered terminal error status (3)"
                    )));
                }
            }
            tokio::time::sleep(poll_interval).await;
        }
        Err(NotebookError::Http(format!(
            "timed out waiting for remote source '{source_id}' to become ready"
        )))
    }
}

fn extract_first_nested_string(val: &Value) -> Option<String> {
    match val {
        Value::String(s) if !s.trim().is_empty() => Some(s.clone()),
        Value::Array(arr) => arr.first().and_then(extract_first_nested_string),
        _ => None,
    }
}

fn parse_added_source_single(res: Option<&Value>) -> Option<AddedRemoteSource> {
    parse_added_source_list(res).into_iter().next()
}

fn parse_added_source_list(res: Option<&Value>) -> Vec<AddedRemoteSource> {
    let Some(outer) = res.and_then(Value::as_array) else {
        return Vec::new();
    };
    let list = outer
        .first()
        .and_then(Value::as_array)
        .unwrap_or(outer);
    let mut out = Vec::new();
    for item in list {
        let Some(row) = item.as_array() else {
            continue;
        };
        let Some(id) = row
            .first()
            .and_then(|v| {
                v.as_str()
                    .or_else(|| v.as_array().and_then(|a| a.first()).and_then(Value::as_str))
            })
        else {
            continue;
        };
        let title = row
            .get(1)
            .and_then(Value::as_str)
            .unwrap_or("Untitled")
            .to_string();
        out.push(AddedRemoteSource {
            id: id.to_string(),
            title,
            status: None,
        });
    }
    out
}
