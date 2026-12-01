//! GHSA-92q4-hardened Studio artifact downloads with strict root containment,
//! canonical path & symlink/junction blocking, sensitive directory/dotfile denylists,
//! `Path::file_name()` basename stripping, atomic temp-file writes, and strict cookie
//! host isolation (NEVER sends `.google.com` cookies to `.googleusercontent.com` hosts!).

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::error::NotebookError;
use crate::remote::auth::{cookies_for_download_host, format_cookie_header};
use crate::remote::client::RemoteNotebookClient;
use crate::remote::constants::{
    resolve_notebooklm_home, resolve_user_home_dir, USER_AGENT,
};
use crate::remote::crypto::{atomic_write_bytes, reject_symlink_or_reparse};
use crate::remote::studio::render_interactive_report_markdown;
use crate::remote::wire::studio_download_url_for_format;

/// Environment variable overriding the enforced download root directory.
pub const ENV_DOWNLOAD_DIR: &str = "NOTEBOOKLM_DOWNLOAD_DIR";

/// Sensitive directories that are unconditionally blocked as download destinations (GHSA-92q4).
pub const BLOCKED_DOWNLOAD_DIRS: &[&str] = &[
    ".ssh",
    ".gnupg",
    ".claude",
    ".config",
    ".aws",
    ".kube",
    ".codex",
    ".cursor",
    ".gemini",
    ".agents",
    ".cline",
    ".windsurf",
    ".github",
    ".local",
    ".git",
    ".docker",
    "launchagents",
    "launchdaemons",
];

/// Sensitive dotfiles/credential targets unconditionally blocked from overwrite (GHSA-92q4).
pub const BLOCKED_SENSITIVE_FILES: &[&str] = &[
    ".bashrc",
    ".zshrc",
    ".profile",
    ".bash_profile",
    ".gitconfig",
    "authorized_keys",
    "known_hosts",
    "id_rsa",
    "id_ed25519",
    ".zshenv",
    ".zprofile",
    ".zlogin",
    ".zlogout",
    ".bash_login",
    ".bash_logout",
    ".netrc",
    ".npmrc",
    ".pypirc",
];

/// Windows reserved device filenames that must never be emitted unprefixed.
const WINDOWS_RESERVED_BASENAMES: &[&str] = &[
    "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7", "COM8",
    "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
];

/// Audio suffixes incompatible with NotebookLM's AAC-in-MP4 container.
const MISMATCHED_AUDIO_EXTENSIONS: &[&str] = &[".mp3", ".wav", ".ogg", ".flac", ".aiff", ".wma"];

/// Receipt returned after an artifact download completes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadArtifactReceipt {
    pub artifact_type: String,
    pub artifact_id: String,
    pub saved_path: String,
    pub bytes_written: u64,
}

/// Resolve the default download containment root:
/// 1. Explicit `override_root`, if provided.
/// 2. `NOTEBOOKLM_DOWNLOAD_DIR` environment variable, if set.
/// 3. `~/Downloads/omnia-notebooklm` when `~/Downloads` exists.
/// 4. `<home>/downloads` fallback.
#[must_use]
pub fn resolve_download_root(
    override_root: Option<&Path>,
    home_override: Option<&Path>,
) -> PathBuf {
    if let Some(r) = override_root {
        return r.to_path_buf();
    }
    if let Ok(env_dir) = std::env::var(ENV_DOWNLOAD_DIR) {
        let trimmed = env_dir.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    let downloads = resolve_user_home_dir().join("Downloads");
    if downloads.is_dir() {
        return downloads.join("omnia-notebooklm");
    }
    resolve_notebooklm_home(home_override).join("downloads")
}

/// Strip directory segments via `Path::file_name()`, neutralize unsafe characters and Windows
/// reserved device names (`CON`, `NUL`, `COM1`, ...), and bound length.
#[must_use]
pub fn sanitize_download_basename(raw_name: &str, fallback: &str, max_len: usize) -> String {
    let normalized = raw_name.replace('\\', "/");
    let leaf = Path::new(&normalized)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(fallback);

    let mut cleaned = String::with_capacity(leaf.len());
    for ch in leaf.chars() {
        if ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*') {
            cleaned.push('_');
        } else {
            cleaned.push(ch);
        }
    }
    let collapsed: String = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut trimmed: String = collapsed.chars().take(max_len.max(8)).collect();
    while trimmed.ends_with(['.', ' ']) {
        trimmed.pop();
    }
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return fallback.to_string();
    }
    let stem = trimmed.split('.').next().unwrap_or(&trimmed).to_ascii_uppercase();
    if WINDOWS_RESERVED_BASENAMES.contains(&stem.as_str()) {
        format!("_{trimmed}")
    } else {
        trimmed
    }
}

/// Reject incompatible audio container extensions (NotebookLM delivers AAC-in-MP4).
pub fn validate_audio_extension(path: &Path) -> Result<(), NotebookError> {
    if let Some(ext) = path.extension().and_then(|e| e.to_str()) {
        let dotted = format!(".{}", ext.to_ascii_lowercase());
        if MISMATCHED_AUDIO_EXTENSIONS.contains(&dotted.as_str()) {
            return Err(NotebookError::InvalidInput(format!(
                "NotebookLM delivers AAC audio in an MP4/M4A container; cannot honor '{dotted}' suffix (use .m4a or .mp4)"
            )));
        }
    }
    Ok(())
}

/// GHSA-92q4 download path validation & root containment.
///
/// Always checks:
/// - No control chars or `..` parent traversal segments.
/// - No blocked sensitive directory components (`.ssh`, `.gemini`, `.codex`, `.agents`, `LaunchAgents`, ...).
/// - No sensitive dotfile basenames (`.bashrc`, `authorized_keys`, `id_rsa`, ...).
/// - No symlinks or Windows junctions/reparse points on ANY existing ancestor or target!
/// - When `enforce_root == true`, anchors relative paths inside `root`, canonicalizes both
///   `root` and the target's deepest existing ancestor, and verifies case-insensitive-safe containment!
pub fn validate_download_path(
    output_path: &Path,
    root: &Path,
    enforce_root: bool,
) -> Result<PathBuf, NotebookError> {
    let raw_str = output_path.to_string_lossy();
    if raw_str.trim().is_empty() || raw_str.bytes().any(|b| b <= 0x1f || b == 0x7f) {
        return Err(NotebookError::SecurityRejected {
            code: "DOWNLOAD_PATH_INVALID",
            reason: "download path is empty or contains control characters".to_string(),
        });
    }

    // Check blocked directories & sensitive filenames on raw input components BEFORE normalization.
    check_sensitive_components(output_path)?;

    let candidate = if enforce_root && !output_path.is_absolute() {
        // Normalize relative segments strictly inside `root`; any `..` escaping above `root` fails closed!
        let mut rel_parts: Vec<std::ffi::OsString> = Vec::new();
        for comp in output_path.components() {
            match comp {
                Component::CurDir => {}
                Component::Normal(seg) => rel_parts.push(seg.to_os_string()),
                Component::ParentDir => {
                    if rel_parts.is_empty() {
                        return Err(NotebookError::SecurityRejected {
                            code: "DOWNLOAD_PATH_TRAVERSAL",
                            reason: format!(
                                "parent directory traversal ('..') escapes download root in '{}'",
                                output_path.display()
                            ),
                        });
                    }
                    // Ensure the traversed directory is not a symlink/junction before popping.
                    let mut traversed = root.to_path_buf();
                    for p in &rel_parts {
                        traversed.push(p);
                    }
                    reject_symlink_or_reparse(&traversed)?;
                    rel_parts.pop();
                }
                Component::RootDir | Component::Prefix(_) => {}
            }
        }
        let mut anchored = root.to_path_buf();
        for p in rel_parts {
            anchored.push(p);
        }
        anchored
    } else {
        // Lexically normalize absolute/unenforced paths while blocking symlinks on any traversed segment.
        let mut normalized = PathBuf::new();
        for comp in output_path.components() {
            match comp {
                Component::Prefix(p) => normalized.push(p.as_os_str()),
                Component::RootDir => normalized.push(comp.as_os_str()),
                Component::CurDir => {}
                Component::Normal(seg) => normalized.push(seg),
                Component::ParentDir => {
                    reject_symlink_or_reparse(&normalized)?;
                    if !normalized.pop() {
                        return Err(NotebookError::SecurityRejected {
                            code: "DOWNLOAD_PATH_TRAVERSAL",
                            reason: format!(
                                "parent directory traversal ('..') rejected in '{}'",
                                output_path.display()
                            ),
                        });
                    }
                }
            }
        }
        normalized
    };

    // Check blocked directories & sensitive filenames on normalized path components BEFORE filesystem I/O.
    check_sensitive_components(&candidate)?;

    // Reject symlinks/junctions on root and any existing ancestor/target.
    reject_symlink_or_reparse(root)?;
    reject_symlink_or_reparse(&candidate)?;

    // Resolve the deepest existing ancestor to catch symlink-planted escapes even when target doesn't exist yet.
    let resolved_candidate = resolve_with_deepest_canonical_ancestor(&candidate)?;
    check_sensitive_components(&resolved_candidate)?;

    if enforce_root {
        fs::create_dir_all(root)
            .map_err(|e| NotebookError::Io(format!("create_dir_all {}: {e}", root.display())))?;
        reject_symlink_or_reparse(root)?;
        let canonical_root = fs::canonicalize(root)
            .map_err(|e| NotebookError::Io(format!("canonicalize {}: {e}", root.display())))?;

        if !is_path_contained(&resolved_candidate, &canonical_root) {
            return Err(NotebookError::SecurityRejected {
                code: "DOWNLOAD_OUTSIDE_ROOT",
                reason: format!(
                    "refusing write outside download containment root: '{}' is not inside '{}'",
                    resolved_candidate.display(),
                    canonical_root.display()
                ),
            });
        }
    }

    Ok(resolved_candidate)
}

fn check_sensitive_components(path: &Path) -> Result<(), NotebookError> {
    for comp in path.components() {
        if let Component::Normal(os_str) = comp {
            let lower = os_str.to_string_lossy().to_ascii_lowercase();
            if BLOCKED_DOWNLOAD_DIRS.contains(&lower.as_str()) {
                return Err(NotebookError::SecurityRejected {
                    code: "DOWNLOAD_SENSITIVE_DIR_BLOCKED",
                    reason: format!(
                        "refusing download into sensitive directory component '{lower}'"
                    ),
                });
            }
        }
    }
    if let Some(fname) = path.file_name().and_then(|n| n.to_str()) {
        let lower = fname.to_ascii_lowercase();
        if BLOCKED_SENSITIVE_FILES.contains(&lower.as_str()) {
            return Err(NotebookError::SecurityRejected {
                code: "DOWNLOAD_SENSITIVE_FILE_BLOCKED",
                reason: format!("refusing to overwrite sensitive file '{fname}'"),
            });
        }
    }
    Ok(())
}

fn resolve_with_deepest_canonical_ancestor(path: &Path) -> Result<PathBuf, NotebookError> {
    let abs = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|e| NotebookError::Io(format!("current_dir: {e}")))?
            .join(path)
    };

    let mut tail: Vec<std::ffi::OsString> = Vec::new();
    let mut cursor = abs.as_path();
    while !cursor.exists() {
        if let Some(name) = cursor.file_name() {
            tail.push(name.to_os_string());
        }
        let Some(parent) = cursor.parent() else {
            break;
        };
        cursor = parent;
    }

    let mut base = if cursor.exists() {
        reject_symlink_or_reparse(cursor)?;
        fs::canonicalize(cursor)
            .map_err(|e| NotebookError::Io(format!("canonicalize {}: {e}", cursor.display())))?
    } else {
        cursor.to_path_buf()
    };

    for seg in tail.into_iter().rev() {
        base.push(seg);
    }
    Ok(base)
}

fn normalize_for_containment(p: &Path) -> String {
    let s = p.to_string_lossy();
    let stripped = s.strip_prefix(r"\\?\").unwrap_or(&s);
    let unified = stripped.replace('\\', "/");
    let trimmed = unified.trim_end_matches('/');
    #[cfg(windows)]
    {
        trimmed.to_ascii_lowercase()
    }
    #[cfg(not(windows))]
    {
        trimmed.to_string()
    }
}

fn is_path_contained(candidate: &Path, root: &Path) -> bool {
    let c = normalize_for_containment(candidate);
    let r = normalize_for_containment(root);
    c == r || c.starts_with(&format!("{r}/"))
}

fn is_html_login_redirect(first_chunk: &[u8]) -> bool {
    let lower = String::from_utf8_lossy(first_chunk).to_ascii_lowercase();
    lower.contains("<!doctype html") || lower.contains("<html") && lower.contains("sign in")
}

// =============================================================================
// `RemoteNotebookClient` Download Operations
// =============================================================================

impl RemoteNotebookClient {
    /// Stream-download an artifact URL to a GHSA-92q4-validated path using an exclusive atomic
    /// temp file and strict cookie host isolation (NEVER sends `.google.com` cookies to
    /// `.googleusercontent.com` hosts!).
    pub async fn download_artifact_url<F>(
        &self,
        url: &str,
        output_path: &Path,
        root_override: Option<&Path>,
        enforce_root: bool,
        mut on_progress: F,
    ) -> Result<(PathBuf, u64), NotebookError>
    where
        F: FnMut(u64, u64),
    {
        let root = resolve_download_root(root_override, self.config.home_dir.as_deref());
        let safe_target = validate_download_path(output_path, &root, enforce_root)?;

        if let Some(parent) = safe_target.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                NotebookError::Io(format!("create_dir_all {}: {e}", parent.display()))
            })?;
            reject_symlink_or_reparse(parent)?;
        }

        let bundle = self.auth.load_or_resolve()?;
        // HARD SECURITY WALL: strict host-scoped cookies — NEVER leak .google.com to .googleusercontent.com!
        let scoped_cookies = cookies_for_download_host(&bundle.cookies, url);
        let cookie_hdr = format_cookie_header(&scoped_cookies);
        let base = self.effective_base_url();

        let mut req = self
            .http
            .get(url)
            .timeout(Duration::from_secs(300))
            .header("User-Agent", USER_AGENT)
            .header("Referer", format!("{base}/"))
            .header("Sec-Fetch-Site", "cross-site")
            .header("Sec-Fetch-Dest", "document")
            .header("Sec-Fetch-Mode", "navigate")
            .header("Sec-Fetch-User", "?1");
        if !cookie_hdr.is_empty() {
            req = req.header("Cookie", cookie_hdr);
        }

        let mut resp = req
            .send()
            .await
            .map_err(|e| NotebookError::Http(format!("download GET failed: {e}")))?;

        let status = resp.status().as_u16();
        if !(200..300).contains(&status) {
            return Err(NotebookError::Http(format!(
                "artifact download returned HTTP {status}"
            )));
        }

        let total_bytes = resp.content_length().unwrap_or(0);
        let is_html_ct = resp
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(|ct| ct.to_ascii_lowercase().contains("text/html"));

        let parent = safe_target.parent().ok_or_else(|| {
            NotebookError::Io("download target has no parent directory".to_string())
        })?;
        let tmp_path = parent.join(format!(".omnia-dl-{}.tmp", Uuid::new_v4().simple()));
        let mut tmp_file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
            .map_err(|e| NotebookError::Io(format!("open temp {}: {e}", tmp_path.display())))?;

        let mut written: u64 = 0;
        let mut checked_first = false;
        let stream_result: Result<(), NotebookError> = async {
            while let Some(chunk) = resp
                .chunk()
                .await
                .map_err(|e| NotebookError::Http(format!("download stream error: {e}")))?
            {
                if !checked_first {
                    checked_first = true;
                    if is_html_ct && is_html_login_redirect(&chunk) {
                        return Err(NotebookError::PolicyBlocked {
                            code: "REMOTE_UNAUTHENTICATED",
                            reason:
                                "artifact download redirected to Google sign-in page; re-authenticate"
                                    .to_string(),
                        });
                    }
                }
                tmp_file
                    .write_all(&chunk)
                    .map_err(|e| NotebookError::Io(format!("write temp: {e}")))?;
                written = written.saturating_add(chunk.len() as u64);
                on_progress(written, total_bytes);
            }
            tmp_file
                .sync_all()
                .map_err(|e| NotebookError::Io(format!("sync temp: {e}")))?;
            Ok(())
        }
        .await;

        drop(tmp_file);
        if let Err(err) = stream_result {
            let _ = fs::remove_file(&tmp_path);
            return Err(err);
        }

        // Atomic publish
        if let Err(e) = fs::rename(&tmp_path, &safe_target) {
            let _ = fs::remove_file(&safe_target);
            if let Err(e2) = fs::rename(&tmp_path, &safe_target) {
                let _ = fs::remove_file(&tmp_path);
                return Err(NotebookError::Io(format!(
                    "atomic rename download failed ({e}; retry: {e2})"
                )));
            }
        }

        Ok((safe_target, written))
    }

    /// Download a completed binary Studio artifact (`audio`, `video`, `infographic`, `slide_deck` PDF/PPTX).
    #[allow(clippy::too_many_arguments)]
    pub async fn download_studio_binary(
        &self,
        notebook_id: &str,
        artifact_type: &str,
        artifact_id: Option<&str>,
        slide_format: Option<&str>,
        output_path: &Path,
        root_override: Option<&Path>,
        enforce_root: bool,
    ) -> Result<DownloadArtifactReceipt, NotebookError> {
        if artifact_type == "audio" {
            validate_audio_extension(output_path)?;
        }
        let rows = self.list_studio_raw(notebook_id).await?;
        let target_row = rows
            .iter()
            .filter_map(serde_json::Value::as_array)
            .find(|row| {
                let matches_type = crate::remote::wire::studio_type_name(row) == artifact_type;
                let ready = crate::remote::wire::normalize_studio_status(row) == "completed";
                let matches_id = artifact_id
                    .is_none_or(|id| row.first().and_then(|v| v.as_str()) == Some(id));
                matches_type && ready && matches_id
            })
            .ok_or_else(|| NotebookError::NotFound {
                entity: "completed_studio_artifact",
                id: artifact_id.unwrap_or(artifact_type).to_string(),
            })?;

        let resolved_id = target_row
            .first()
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let url = studio_download_url_for_format(target_row, slide_format).ok_or_else(|| {
            NotebookError::Http(format!(
                "no downloadable HTTPS URL found on {artifact_type} artifact '{resolved_id}'"
            ))
        })?;

        let (saved, bytes_written) = self
            .download_artifact_url(&url, output_path, root_override, enforce_root, |_, _| {})
            .await?;

        Ok(DownloadArtifactReceipt {
            artifact_type: artifact_type.to_string(),
            artifact_id: resolved_id,
            saved_path: saved.display().to_string(),
            bytes_written,
        })
    }

    /// Download a completed classic or Interactive Report artifact as UTF-8 Markdown.
    pub async fn download_report_markdown(
        &self,
        notebook_id: &str,
        artifact_id: Option<&str>,
        output_path: &Path,
        root_override: Option<&Path>,
        enforce_root: bool,
    ) -> Result<DownloadArtifactReceipt, NotebookError> {
        let root = resolve_download_root(root_override, self.config.home_dir.as_deref());
        let safe_target = validate_download_path(output_path, &root, enforce_root)?;

        let rows = self.list_studio_raw(notebook_id).await?;
        let target_row = rows
            .iter()
            .filter_map(serde_json::Value::as_array)
            .find(|row| {
                let kind = crate::remote::wire::studio_type_name(row);
                let is_report = kind == "report" || kind == "interactive_report";
                let ready = crate::remote::wire::normalize_studio_status(row) == "completed";
                let matches_id = artifact_id
                    .is_none_or(|id| row.first().and_then(|v| v.as_str()) == Some(id));
                is_report && ready && matches_id
            })
            .ok_or_else(|| NotebookError::NotFound {
                entity: "completed_report",
                id: artifact_id.unwrap_or("report").to_string(),
            })?;

        let resolved_id = target_row
            .first()
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string();
        let kind = crate::remote::wire::studio_type_name(target_row);
        let title = target_row
            .get(1)
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let markdown = if kind == "interactive_report" {
            let body = render_interactive_report_markdown(target_row).ok_or_else(|| {
                NotebookError::Http("interactive report has no rendered document yet".to_string())
            })?;
            if title.is_empty() {
                body
            } else {
                format!("# {title}\n\n{body}")
            }
        } else {
            target_row
                .get(7)
                .and_then(|v| {
                    v.as_str().map(str::to_string).or_else(|| {
                        v.as_array().and_then(|a| {
                            a.first()
                                .and_then(|x| x.as_str())
                                .or_else(|| {
                                    a.get(1)
                                        .and_then(|x| x.as_array())
                                        .and_then(|c| c.first())
                                        .and_then(|x| x.as_str())
                                })
                                .map(str::to_string)
                        })
                    })
                })
                .ok_or_else(|| NotebookError::Http("report has no markdown content".to_string()))?
        };

        let bytes = markdown.as_bytes();
        atomic_write_bytes(&safe_target, bytes)?;
        Ok(DownloadArtifactReceipt {
            artifact_type: kind.to_string(),
            artifact_id: resolved_id,
            saved_path: safe_target.display().to_string(),
            bytes_written: bytes.len() as u64,
        })
    }
}
