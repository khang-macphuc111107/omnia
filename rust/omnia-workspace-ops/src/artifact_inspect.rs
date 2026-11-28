//! Pure-Rust Zero-Dependency Static Binary, Package, Model & Entropy/Anomaly Inspector.
//!
//! Safely parses headers and structural tables (without executing code or decompressing
//! untrusted archive payloads) for PE32/PE32+, ELF32/ELF64, Mach-O, WebAssembly, GGUF,
//! Safetensors, Python `.pyc`, ZIP/APK/JAR/Office OOXML, SQLite, and JS/HTML/Text scripts.
//! Strict path/SSRF guards block UNC paths, Windows device prefixes, symlinks/junctions,
//! and sensitive Antigravity/browser OAuth/cookie/state databases.

use crate::path_guard::is_reparse_point_metadata;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

/// Default maximum bytes read when inspecting a file on disk (`32 MiB`).
pub const DEFAULT_INSPECT_MAX_BYTES: usize = 32 * 1024 * 1024;
/// Absolute upper limit on bytes inspected from disk (`64 MiB`).
pub const MAX_INSPECT_LIMIT_BYTES: usize = 64 * 1024 * 1024;
/// Shannon entropy threshold (`0.0..=8.0`) flagging packed or encrypted sections.
pub const PACKED_ENTROPY_THRESHOLD: f64 = 7.2;

/// Descriptor of one supported static artifact format returned by [`supported_formats`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormatCapability {
    pub id: String,
    pub label: String,
    pub extensions: Vec<String>,
    pub magic: String,
    pub capabilities: Vec<String>,
}

/// Section or container-chunk inspection record with Shannon entropy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SectionReport {
    pub name: String,
    pub virtual_size: u64,
    pub raw_size: u64,
    pub file_offset: u64,
    pub entropy: f64,
    pub packed_suspected: bool,
    pub characteristics: Option<String>,
}

/// Binary hardening and cryptographic metadata signals.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecuritySignals {
    pub authenticode_present: bool,
    pub authenticode_size: u64,
    pub tls_dir_present: bool,
    pub load_config_present: bool,
    pub note_present: bool,
    pub nx_compat: Option<bool>,
    pub dynamic_base_aslr: Option<bool>,
    pub high_entropy_va: Option<bool>,
    pub control_flow_guard: Option<bool>,
    pub details: Vec<String>,
}

/// Bounded ZIP/APK/JAR/Office Central Directory entry metadata (zero decompression).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArchiveEntrySample {
    pub name: String,
    pub compressed_size: u64,
    pub uncompressed_size: u64,
    pub ratio: f64,
}

/// Model container header summary (GGUF / Safetensors / SQLite / `.pyc`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInspectMeta {
    pub kind: String,
    pub version: Option<u32>,
    pub tensor_count: Option<u64>,
    pub kv_count: Option<u64>,
    pub metadata_keys: Vec<String>,
}

/// Static anomaly, tracker, hardening gap, or zip-bomb warning.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InspectAnomaly {
    pub kind: String,
    pub severity: String,
    pub message: String,
    pub offset: Option<usize>,
}

/// Structured static artifact inspection envelope (`agent-harness-construction` style).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtifactInspectReport {
    pub status: String,
    pub summary: String,
    pub format: String,
    pub file_name: String,
    pub byte_size: usize,
    pub sha256: String,
    pub overall_entropy: f64,
    pub packed_suspected: bool,
    pub arch: Option<String>,
    pub sections: Vec<SectionReport>,
    pub imports: Vec<String>,
    pub delay_load_imports: Vec<String>,
    pub exports_count: usize,
    pub export_dll_name: Option<String>,
    pub security_signals: SecuritySignals,
    pub archive_entry_count: usize,
    pub archive_sample: Vec<ArchiveEntrySample>,
    pub model_meta: Option<ModelInspectMeta>,
    pub anomalies: Vec<InspectAnomaly>,
    pub next_actions: Vec<String>,
    pub unknowns: Vec<String>,
}

/// Lists all binary, package, model, database, and script formats handled statically.
#[must_use]
pub fn supported_formats() -> Vec<FormatCapability> {
    vec![
        FormatCapability {
            id: "pe".to_string(),
            label: "PE32 / PE32+ (Windows EXE/DLL/SYS)".to_string(),
            extensions: vec![".exe".into(), ".dll".into(), ".sys".into(), ".ocx".into()],
            magic: "MZ + PE\\0\\0".to_string(),
            capabilities: vec![
                "machine-arch".into(),
                "subsystem".into(),
                "section-entropy".into(),
                "imports".into(),
                "delay-load-imports".into(),
                "exports".into(),
                "authenticode".into(),
                "aslr-nx-cfg".into(),
            ],
        },
        FormatCapability {
            id: "elf".to_string(),
            label: "ELF32 / ELF64 (Linux/Unix Executable/Shared Object)".to_string(),
            extensions: vec![".so".into(), ".elf".into(), ".o".into()],
            magic: "\\x7fELF".to_string(),
            capabilities: vec![
                "class-endianness".into(),
                "machine-arch".into(),
                "section-entropy".into(),
                "pt-note-sht-note".into(),
            ],
        },
        FormatCapability {
            id: "macho".to_string(),
            label: "Mach-O / Universal Binary (macOS)".to_string(),
            extensions: vec![".dylib".into(), ".bundle".into(), ".o".into()],
            magic: "0xFEEDFACE / 0xFEEDFACF / 0xCAFEBABE".to_string(),
            capabilities: vec!["cputype".into(), "filetype".into(), "load-commands-count".into()],
        },
        FormatCapability {
            id: "wasm".to_string(),
            label: "WebAssembly Module".to_string(),
            extensions: vec![".wasm".into()],
            magic: "\\0asm + version".to_string(),
            capabilities: vec!["wasm-version".into(), "section-ids".into(), "section-entropy".into()],
        },
        FormatCapability {
            id: "gguf".to_string(),
            label: "GGUF Quantized LLM Weights".to_string(),
            extensions: vec![".gguf".into()],
            magic: "GGUF".to_string(),
            capabilities: vec!["version".into(), "tensor-count".into(), "kv-count".into(), "metadata-keys".into()],
        },
        FormatCapability {
            id: "safetensors".to_string(),
            label: "Safetensors Model Weights".to_string(),
            extensions: vec![".safetensors".into()],
            magic: "<u64_le_len> + JSON header".to_string(),
            capabilities: vec!["tensor-count".into(), "metadata-keys".into()],
        },
        FormatCapability {
            id: "pyc".to_string(),
            label: "Python Bytecode (.pyc)".to_string(),
            extensions: vec![".pyc".into()],
            magic: "PEP 552 magic + 0x0D0A".to_string(),
            capabilities: vec!["cpython-magic".into(), "pep552-bitfield".into()],
        },
        FormatCapability {
            id: "zip".to_string(),
            label: "ZIP / APK / JAR / Office OOXML".to_string(),
            extensions: vec![".zip".into(), ".apk".into(), ".jar".into(), ".docx".into(), ".xlsx".into(), ".pptx".into()],
            magic: "PK\\x03\\x04 / PK\\x05\\x06".to_string(),
            capabilities: vec!["eocd-central-dir".into(), "member-inventory".into(), "zip-bomb-ratio".into()],
        },
        FormatCapability {
            id: "sqlite".to_string(),
            label: "SQLite 3 Database".to_string(),
            extensions: vec![".db".into(), ".sqlite".into(), ".sqlite3".into()],
            magic: "SQLite format 3\\0".to_string(),
            capabilities: vec!["page-size".into(), "wal-format-flags".into()],
        },
        FormatCapability {
            id: "web_text".to_string(),
            label: "JavaScript / HTML / Script / Text".to_string(),
            extensions: vec![".js".into(), ".mjs".into(), ".ts".into(), ".html".into(), ".ps1".into(), ".py".into(), ".sh".into()],
            magic: "UTF-8 / ASCII text".to_string(),
            capabilities: vec![
                "eval-obfuscation".into(),
                "canvas-webgl-fingerprint".into(),
                "tracker-beacons".into(),
                "high-entropy-strings".into(),
            ],
        },
    ]
}

fn round3(v: f64) -> f64 {
    if !v.is_finite() {
        return 0.0;
    }
    (v * 1000.0).round() / 1000.0
}

/// Computes Shannon entropy (`0.0..=8.0` bits/byte) across `data`.
#[must_use]
pub fn compute_shannon_entropy(data: &[u8]) -> f64 {
    if data.is_empty() {
        return 0.0;
    }
    let mut counts = [0u64; 256];
    for &b in data {
        counts[usize::from(b)] += 1;
    }
    let len = data.len() as f64;
    let mut h = 0.0f64;
    for &c in &counts {
        if c > 0 {
            let p = (c as f64) / len;
            h -= p * p.log2();
        }
    }
    round3(h.clamp(0.0, 8.0))
}

/// Scrubs obvious credential/token shapes before returning extracted strings.
#[must_use]
pub fn redact_inspect_string(raw: &str) -> String {
    let mut out = raw.replace('\0', "");
    let lower = out.to_ascii_lowercase();
    for needle in [
        "bearer ",
        "authorization:",
        "cookie:",
        "x-api-key",
        "oauth_token",
        "refresh_token",
        "access_token",
        "client_secret",
    ] {
        if lower.contains(needle) {
            return "[REDACTED_SENSITIVE_TEXT]".to_string();
        }
    }
    for prefix in ["sk-ant-", "sk-proj-", "ghp_", "github_pat_", "AIza", "AKIA", "ya29."] {
        if let Some(pos) = out.find(prefix) {
            let end = out[pos..]
                .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';'))
                .map(|i| pos + i)
                .unwrap_or(out.len());
            out.replace_range(pos..end, "[REDACTED_TOKEN]");
        }
    }
    out
}

fn is_forbidden_inspect_path(raw: &str) -> Option<&'static str> {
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

    // Reject Windows Alternate Data Streams (`:` after drive prefix) & reserved device names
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
    }

    // Block ~/.gemini OAuth tokens, Antigravity user state databases, and browser credential stores
    let slash_norm = lower.replace('\\', "/");
    if slash_norm.contains("/.gemini/")
        || slash_norm.ends_with("/.gemini")
        || slash_norm.contains("/antigravity/") && (slash_norm.ends_with(".pb") || slash_norm.contains("oauth"))
        || slash_norm.contains("oauth_creds")
        || slash_norm.contains("credentials.json")
        || slash_norm.contains("/user data/") && (slash_norm.contains("cookies") || slash_norm.contains("login data"))
        || slash_norm.ends_with("/state.vscdb")
    {
        return Some("Sensitive credential, OAuth, cookie, or Antigravity state path blocked by policy.");
    }

    None
}

/// Validates and statically inspects an artifact file on disk without executing it.
/// Default cap is `32 MiB` (`max_bytes`), refusing UNC/device paths, symlinks/junctions,
/// and `~/.gemini` / OAuth / cookie / Antigravity `.pb` credential files.
pub fn inspect_artifact_path(
    path: &Path,
    max_bytes: Option<usize>,
) -> Result<ArtifactInspectReport, String> {
    let raw = path.to_string_lossy();
    if let Some(reason) = is_forbidden_inspect_path(&raw) {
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

    if let Ok(canon) = fs::canonicalize(path) {
        let canon_s = canon.to_string_lossy();
        if let Some(reason) = is_forbidden_inspect_path(&canon_s) {
            return Err(reason.to_string());
        }
    }

    let cap = max_bytes
        .unwrap_or(DEFAULT_INSPECT_MAX_BYTES)
        .clamp(64, MAX_INSPECT_LIMIT_BYTES);
    let file_len = meta.len();
    let mut file = File::open(path)
        .map_err(|e| format!("Cannot open '{}': {e}", path.display()))?;
    let to_read = (file_len as usize).min(cap);
    let mut buf = Vec::with_capacity(to_read);
    file.by_ref()
        .take(cap as u64)
        .read_to_end(&mut buf)
        .map_err(|e| format!("Cannot read '{}': {e}", path.display()))?;

    let file_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("artifact")
        .to_string();
    let mut report = inspect_artifact_bytes(&file_name, &buf);
    if file_len > cap as u64 {
        report.status = "warning".to_string();
        report.unknowns.push(format!(
            "Bounded read capped at {} bytes (actual file length {} bytes); pass higher maxBytes (up to {} bytes) for full scan.",
            cap, file_len, MAX_INSPECT_LIMIT_BYTES
        ));
        report.next_actions.push(format!(
            "Re-run with maxBytes >= {} (<= {}) if full central-directory or tail hashing is required.",
            file_len.min(MAX_INSPECT_LIMIT_BYTES as u64),
            MAX_INSPECT_LIMIT_BYTES
        ));
    }
    Ok(report)
}

/// Pure deterministic offline inspection of an in-memory artifact buffer.
#[must_use]
pub fn inspect_artifact_bytes(name: &str, bytes: &[u8]) -> ArtifactInspectReport {
    let clean_name = redact_inspect_string(name);
    let byte_size = bytes.len();
    let sha_digest = Sha256::digest(bytes);
    let mut sha256 = String::with_capacity(64);
    for b in sha_digest {
        use std::fmt::Write as _;
        let _ = write!(&mut sha256, "{b:02x}");
    }
    let overall_entropy = compute_shannon_entropy(bytes);

    let mut report = ArtifactInspectReport {
        status: "success".to_string(),
        summary: String::new(),
        format: "Binary".to_string(),
        file_name: clean_name.clone(),
        byte_size,
        sha256,
        overall_entropy,
        packed_suspected: false,
        arch: None,
        sections: Vec::new(),
        imports: Vec::new(),
        delay_load_imports: Vec::new(),
        exports_count: 0,
        export_dll_name: None,
        security_signals: SecuritySignals::default(),
        archive_entry_count: 0,
        archive_sample: Vec::new(),
        model_meta: None,
        anomalies: Vec::new(),
        next_actions: Vec::new(),
        unknowns: Vec::new(),
    };

    if bytes.is_empty() {
        report.status = "warning".to_string();
        report.format = "Empty".to_string();
        report.summary = format!("{clean_name}: 0 bytes (empty artifact).");
        report.unknowns.push("File has zero bytes; format cannot be identified.".to_string());
        return report;
    }

    if is_pe_magic(bytes) {
        parse_pe_artifact(bytes, &mut report);
    } else if bytes.len() >= 52 && &bytes[0..4] == b"\x7fELF" {
        parse_elf_artifact(bytes, &mut report);
    } else if is_macho_magic(bytes) {
        parse_macho_artifact(bytes, &mut report);
    } else if bytes.len() >= 8 && &bytes[0..4] == b"\0asm" {
        parse_wasm_artifact(bytes, &mut report);
    } else if bytes.len() >= 24 && &bytes[0..4] == b"GGUF" {
        parse_gguf_artifact(bytes, &mut report);
    } else if let Some(sf_header_len) = detect_safetensors_header_len(bytes) {
        parse_safetensors_artifact(bytes, sf_header_len, &mut report);
    } else if bytes.len() >= 16 && &bytes[0..16] == b"SQLite format 3\0" {
        parse_sqlite_artifact(bytes, &mut report);
    } else if is_zip_magic(bytes) {
        parse_zip_artifact(bytes, &clean_name, &mut report);
    } else if is_pyc_magic(bytes, &clean_name) {
        parse_pyc_artifact(bytes, &mut report);
    } else if is_likely_text(bytes, &clean_name) {
        parse_text_web_artifact(bytes, &clean_name, &mut report);
    } else {
        report.format = "Unknown Binary".to_string();
        if overall_entropy >= PACKED_ENTROPY_THRESHOLD && byte_size >= 64 {
            report.packed_suspected = true;
            report.anomalies.push(InspectAnomaly {
                kind: "high_entropy_opaque_payload".to_string(),
                severity: "warning".to_string(),
                message: format!(
                    "Unrecognized binary with high Shannon entropy ({overall_entropy:.3} >= {PACKED_ENTROPY_THRESHOLD}) suggests encryption, compression, or packing."
                ),
                offset: Some(0),
            });
        }
        report.unknowns.push("Magic header did not match PE, ELF, Mach-O, WASM, GGUF, Safetensors, PYC, ZIP, SQLite, or UTF-8 text.".to_string());
    }

    if report.anomalies.iter().any(|a| a.severity == "warning" || a.severity == "critical") {
        report.status = "warning".to_string();
    }
    if report.next_actions.is_empty() {
        report.next_actions.push(format!(
            "Verify SHA-256 ({}...) against expected provenance manifest.",
            &report.sha256[..16.min(report.sha256.len())]
        ));
    }
    if report.summary.is_empty() {
        report.summary = format!(
            "{}: {} ({} bytes, entropy {:.3}, {} anomalies)",
            report.file_name,
            report.format,
            report.byte_size,
            report.overall_entropy,
            report.anomalies.len()
        );
    }

    report
}

// =========================================================================
// Binary Readers (Bounds-Checked LE / BE Helpers)
// =========================================================================

fn le_u16(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off + 2)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

fn le_u32(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn le_u64(b: &[u8], off: usize) -> Option<u64> {
    let s = b.get(off..off + 8)?;
    Some(u64::from_le_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
}

fn be_u16(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off + 2)?;
    Some(u16::from_be_bytes([s[0], s[1]]))
}

fn be_u32(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off + 4)?;
    Some(u32::from_be_bytes([s[0], s[1], s[2], s[3]]))
}

fn be_u64(b: &[u8], off: usize) -> Option<u64> {
    let s = b.get(off..off + 8)?;
    Some(u64::from_be_bytes([s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]]))
}

fn read_c_string(b: &[u8], off: usize, max_len: usize) -> Option<String> {
    if off >= b.len() {
        return None;
    }
    let slice = &b[off..b.len().min(off.saturating_add(max_len))];
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    let s = String::from_utf8_lossy(&slice[..end]).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(redact_inspect_string(&s))
    }
}

// =========================================================================
// 1. PE32 / PE32+ Parser
// =========================================================================

fn is_pe_magic(b: &[u8]) -> bool {
    if b.len() < 64 || &b[0..2] != b"MZ" {
        return false;
    }
    let Some(pe_off) = le_u32(b, 0x3C).map(|v| v as usize) else {
        return false;
    };
    b.get(pe_off..pe_off + 4) == Some(b"PE\0\0")
}

struct PeSectionRaw {
    virtual_address: u32,
    virtual_size: u32,
    raw_ptr: u32,
    raw_size: u32,
}

fn rva_to_offset(rva: u32, sections: &[PeSectionRaw], size_of_headers: u32) -> Option<usize> {
    if rva < size_of_headers {
        return Some(rva as usize);
    }
    for s in sections {
        let span = s.virtual_size.max(s.raw_size);
        if rva >= s.virtual_address && rva < s.virtual_address.saturating_add(span) {
            let delta = rva - s.virtual_address;
            if delta < s.raw_size {
                return s.raw_ptr.checked_add(delta).map(|v| v as usize);
            }
        }
    }
    None
}

fn parse_pe_artifact(b: &[u8], rep: &mut ArtifactInspectReport) {
    let pe_off = le_u32(b, 0x3C).unwrap_or(0) as usize;
    let Some(machine) = le_u16(b, pe_off + 4) else {
        rep.unknowns.push("Truncated PE COFF header.".to_string());
        return;
    };
    let num_sections = le_u16(b, pe_off + 6).unwrap_or(0).min(128) as usize;
    let opt_size = le_u16(b, pe_off + 20).unwrap_or(0) as usize;
    let opt_off = pe_off + 24;

    let arch_lbl = match machine {
        0x014C => "x86".to_string(),
        0x8664 => "x86_64".to_string(),
        0xAA64 => "ARM64".to_string(),
        0x01C4 => "ARMv7".to_string(),
        other => format!("0x{other:04X}"),
    };
    rep.arch = Some(arch_lbl);

    if opt_off + 2 > b.len() || opt_size < 2 {
        rep.format = "PE (Header Only)".to_string();
        rep.unknowns.push("PE optional header is missing or truncated.".to_string());
        return;
    }

    let opt_magic = le_u16(b, opt_off).unwrap_or(0);
    let is_plus = opt_magic == 0x020B;
    rep.format = match opt_magic {
        0x010B => "PE32".to_string(),
        0x020B => "PE32+".to_string(),
        _ => "PE (Unknown Optional Header)".to_string(),
    };

    let size_of_headers = le_u32(b, opt_off + 60).unwrap_or(0);
    let subsystem = le_u16(b, opt_off + 68).unwrap_or(0);
    let dll_chars = le_u16(b, opt_off + 70).unwrap_or(0);
    let image_base: u64 = if is_plus {
        le_u64(b, opt_off + 24).unwrap_or(0)
    } else {
        u64::from(le_u32(b, opt_off + 28).unwrap_or(0))
    };

    let nx_compat = (dll_chars & 0x0100) != 0;
    let aslr = (dll_chars & 0x0040) != 0;
    let high_entropy_va = is_plus && (dll_chars & 0x0020) != 0;
    let cfg = (dll_chars & 0x4000) != 0;

    rep.security_signals.nx_compat = Some(nx_compat);
    rep.security_signals.dynamic_base_aslr = Some(aslr);
    rep.security_signals.high_entropy_va = Some(high_entropy_va);
    rep.security_signals.control_flow_guard = Some(cfg);
    let sub_lbl = match subsystem {
        1 => "Native".to_string(),
        2 => "Windows GUI".to_string(),
        3 => "Windows CUI (Console)".to_string(),
        10 => "EFI Application".to_string(),
        other => format!("0x{other:04X}"),
    };
    rep.security_signals
        .details
        .push(format!("Subsystem: {sub_lbl}"));

    if !aslr {
        rep.anomalies.push(InspectAnomaly {
            kind: "pe_no_aslr".to_string(),
            severity: "warning".to_string(),
            message: "PE image lacks IMAGE_DLLCHARACTERISTICS_DYNAMIC_BASE (ASLR disabled).".to_string(),
            offset: Some(opt_off + 70),
        });
    }
    if !nx_compat {
        rep.anomalies.push(InspectAnomaly {
            kind: "pe_no_nx".to_string(),
            severity: "warning".to_string(),
            message: "PE image lacks IMAGE_DLLCHARACTERISTICS_NX_COMPAT (DEP disabled).".to_string(),
            offset: Some(opt_off + 70),
        });
    }

    let dd_off = if is_plus { opt_off + 112 } else { opt_off + 96 };
    let num_rvas = le_u32(b, dd_off.saturating_sub(4)).unwrap_or(0).min(16) as usize;
    let dir_entry = |idx: usize| -> (u32, u32) {
        if idx >= num_rvas || opt_size < (dd_off - opt_off) + (idx + 1) * 8 {
            return (0, 0);
        }
        let p = dd_off + idx * 8;
        (le_u32(b, p).unwrap_or(0), le_u32(b, p + 4).unwrap_or(0))
    };

    let (exp_rva, exp_sz) = dir_entry(0);
    let (imp_rva, imp_sz) = dir_entry(1);
    let (sec_dir_off, sec_dir_sz) = dir_entry(4);
    let (tls_rva, tls_sz) = dir_entry(9);
    let (lc_rva, lc_sz) = dir_entry(10);
    let (delay_rva, delay_sz) = dir_entry(13);

    rep.security_signals.authenticode_present = sec_dir_off > 0 && sec_dir_sz > 0;
    rep.security_signals.authenticode_size = u64::from(sec_dir_sz);
    rep.security_signals.tls_dir_present = tls_rva > 0 && tls_sz > 0;
    rep.security_signals.load_config_present = lc_rva > 0 && lc_sz > 0;

    if rep.security_signals.authenticode_present {
        rep.security_signals.details.push(format!(
            "Authenticode Security Directory: {} bytes @ 0x{:X}",
            sec_dir_sz, sec_dir_off
        ));
    }
    if rep.security_signals.tls_dir_present {
        rep.security_signals.details.push("TLS Callback Directory present".to_string());
    }
    if rep.security_signals.load_config_present {
        rep.security_signals.details.push("LoadConfig Directory present".to_string());
    }

    // Section Table
    let sec_table_off = opt_off.saturating_add(opt_size);
    let mut raw_sections = Vec::with_capacity(num_sections);
    for idx in 0..num_sections {
        let s_off = sec_table_off + idx * 40;
        if s_off + 40 > b.len() {
            break;
        }
        let sec_name_raw = String::from_utf8_lossy(&b[s_off..s_off + 8])
            .trim_end_matches('\0')
            .trim()
            .to_string();
        let sec_name = redact_inspect_string(&sec_name_raw);
        let virtual_size = le_u32(b, s_off + 8).unwrap_or(0);
        let virtual_address = le_u32(b, s_off + 12).unwrap_or(0);
        let raw_size = le_u32(b, s_off + 16).unwrap_or(0);
        let raw_ptr = le_u32(b, s_off + 20).unwrap_or(0);
        let chars = le_u32(b, s_off + 36).unwrap_or(0);

        let slice_start = (raw_ptr as usize).min(b.len());
        let slice_end = slice_start.saturating_add(raw_size as usize).min(b.len());
        let entropy = compute_shannon_entropy(&b[slice_start..slice_end]);
        let sec_packed = entropy >= PACKED_ENTROPY_THRESHOLD && raw_size >= 64;

        let mut flags = Vec::new();
        if (chars & 0x2000_0000) != 0 {
            flags.push("X");
        }
        if (chars & 0x4000_0000) != 0 {
            flags.push("R");
        }
        if (chars & 0x8000_0000) != 0 {
            flags.push("W");
        }
        let wx = (chars & 0xA000_0000) == 0xA000_0000;
        if wx {
            rep.anomalies.push(InspectAnomaly {
                kind: "pe_wx_section".to_string(),
                severity: "warning".to_string(),
                message: format!("Section '{sec_name}' is simultaneously WRITABLE and EXECUTABLE (W+X)."),
                offset: Some(s_off),
            });
        }
        if sec_packed {
            rep.packed_suspected = true;
            rep.anomalies.push(InspectAnomaly {
                kind: "packed_section".to_string(),
                severity: "warning".to_string(),
                message: format!(
                    "Section '{sec_name}' entropy is {entropy:.3} (>= {PACKED_ENTROPY_THRESHOLD}); packing/encryption suspected."
                ),
                offset: Some(slice_start),
            });
        }
        let lower_n = sec_name.to_ascii_lowercase();
        if matches!(lower_n.as_str(), "upx0" | "upx1" | "upx2" | ".aspack" | ".vmp0" | ".themida") {
            rep.packed_suspected = true;
            rep.anomalies.push(InspectAnomaly {
                kind: "known_packer_section".to_string(),
                severity: "warning".to_string(),
                message: format!("Known packer section signature '{sec_name}' detected."),
                offset: Some(s_off),
            });
        }

        rep.sections.push(SectionReport {
            name: sec_name,
            virtual_size: u64::from(virtual_size),
            raw_size: u64::from(raw_size),
            file_offset: u64::from(raw_ptr),
            entropy,
            packed_suspected: sec_packed,
            characteristics: if flags.is_empty() {
                None
            } else {
                Some(flags.join(""))
            },
        });
        raw_sections.push(PeSectionRaw {
            virtual_address,
            virtual_size,
            raw_ptr,
            raw_size,
        });
    }

    if rep.overall_entropy >= PACKED_ENTROPY_THRESHOLD {
        rep.packed_suspected = true;
    }

    // Standard Imports
    if imp_rva > 0 && imp_sz > 0 {
        if let Some(mut off) = rva_to_offset(imp_rva, &raw_sections, size_of_headers) {
            let mut seen = BTreeSet::new();
            for _ in 0..512 {
                let Some(ilt) = le_u32(b, off) else { break };
                let name_rva = le_u32(b, off + 12).unwrap_or(0);
                let iat = le_u32(b, off + 16).unwrap_or(0);
                if ilt == 0 && name_rva == 0 && iat == 0 {
                    break;
                }
                if let Some(n_off) = rva_to_offset(name_rva, &raw_sections, size_of_headers) {
                    if let Some(dll) = read_c_string(b, n_off, 128) {
                        if seen.insert(dll.to_ascii_lowercase()) {
                            rep.imports.push(dll);
                        }
                    }
                }
                off += 20;
            }
        }
    }

    // Delay-Load Imports (`ImgDelayDescr`)
    if delay_rva > 0 && delay_sz > 0 {
        if let Some(mut off) = rva_to_offset(delay_rva, &raw_sections, size_of_headers) {
            let mut seen = BTreeSet::new();
            for _ in 0..256 {
                let Some(attrs) = le_u32(b, off) else { break };
                let Some(sz_name) = le_u32(b, off + 4) else { break };
                let p_iat = le_u32(b, off + 12).unwrap_or(0);
                if attrs == 0 && sz_name == 0 && p_iat == 0 {
                    break;
                }
                let name_rva = if (attrs & 1) != 0 || u64::from(sz_name) < image_base {
                    sz_name
                } else {
                    (u64::from(sz_name).saturating_sub(image_base)) as u32
                };
                if let Some(n_off) = rva_to_offset(name_rva, &raw_sections, size_of_headers) {
                    if let Some(dll) = read_c_string(b, n_off, 128) {
                        if seen.insert(dll.to_ascii_lowercase()) {
                            if dll.eq_ignore_ascii_case("ws2_32.dll") {
                                rep.anomalies.push(InspectAnomaly {
                                    kind: "delayload_ws2_32_crash_risk".to_string(),
                                    severity: "warning".to_string(),
                                    message: "Delay-loading ws2_32.dll mismatches WS2_32.dll import case in Rust std::net and risks 0xc0000005 in __delayLoadHelper2.".to_string(),
                                    offset: Some(n_off),
                                });
                            }
                            rep.delay_load_imports.push(dll);
                        }
                    }
                }
                off += 32;
            }
        }
    }

    // Exports
    if exp_rva > 0 && exp_sz > 0 {
        if let Some(e_off) = rva_to_offset(exp_rva, &raw_sections, size_of_headers) {
            let name_rva = le_u32(b, e_off + 12).unwrap_or(0);
            let num_funcs = le_u32(b, e_off + 20).unwrap_or(0);
            let num_names = le_u32(b, e_off + 24).unwrap_or(0);
            rep.exports_count = num_names.max(num_funcs) as usize;
            if name_rva > 0 {
                if let Some(n_off) = rva_to_offset(name_rva, &raw_sections, size_of_headers) {
                    rep.export_dll_name = read_c_string(b, n_off, 128);
                }
            }
        }
    }

    rep.next_actions.push("Inspect imports, Authenticode signature, and any packed or W+X sections before deployment.".to_string());
}

// =========================================================================
// 2. ELF32 / ELF64 Parser
// =========================================================================

fn parse_elf_artifact(b: &[u8], rep: &mut ArtifactInspectReport) {
    let class = b[4];
    let data_enc = b[5];
    let is_64 = class == 2;
    let is_le = data_enc != 2;

    let r16 = |off: usize| -> Option<u16> {
        if is_le { le_u16(b, off) } else { be_u16(b, off) }
    };
    let r32 = |off: usize| -> Option<u32> {
        if is_le { le_u32(b, off) } else { be_u32(b, off) }
    };
    let r64 = |off: usize| -> Option<u64> {
        if is_le { le_u64(b, off) } else { be_u64(b, off) }
    };

    let e_type = r16(16).unwrap_or(0);
    let e_machine = r16(18).unwrap_or(0);
    let type_lbl = match e_type {
        1 => "ET_REL",
        2 => "ET_EXEC",
        3 => "ET_DYN",
        4 => "ET_CORE",
        _ => "ET_UNKNOWN",
    };
    let arch_lbl = match e_machine {
        0x03 => "x86",
        0x28 => "ARM",
        0x3E => "x86_64",
        0xB7 => "AArch64",
        0xF3 => "RISC-V",
        _ => "unknown",
    };

    rep.format = format!("{} ({type_lbl})", if is_64 { "ELF64" } else { "ELF32" });
    rep.arch = Some(format!(
        "{arch_lbl} ({})",
        if is_le { "LE" } else { "BE" }
    ));

    let (phoff, shoff, phentsize, phnum, shentsize, shnum, shstrndx) = if is_64 {
        (
            r64(32).unwrap_or(0) as usize,
            r64(40).unwrap_or(0) as usize,
            r16(54).unwrap_or(0) as usize,
            r16(56).unwrap_or(0).min(128) as usize,
            r16(58).unwrap_or(0) as usize,
            r16(60).unwrap_or(0).min(256) as usize,
            r16(62).unwrap_or(0) as usize,
        )
    } else {
        (
            r32(28).unwrap_or(0) as usize,
            r32(32).unwrap_or(0) as usize,
            r16(42).unwrap_or(0) as usize,
            r16(44).unwrap_or(0).min(128) as usize,
            r16(46).unwrap_or(0) as usize,
            r16(48).unwrap_or(0).min(256) as usize,
            r16(50).unwrap_or(0) as usize,
        )
    };

    // Program Headers: check PT_NOTE (4)
    if phoff > 0 && phentsize >= 32 {
        for i in 0..phnum {
            let p = phoff.saturating_add(i * phentsize);
            if p + 4 > b.len() {
                break;
            }
            if r32(p) == Some(4) {
                rep.security_signals.note_present = true;
                rep.security_signals
                    .details
                    .push("ELF PT_NOTE segment present".to_string());
            }
        }
    }

    // Section String Table
    let mut shstr_off = None;
    let mut shstr_len = 0usize;
    if shoff > 0 && shentsize >= (if is_64 { 64 } else { 40 }) && shstrndx < shnum {
        let str_hdr = shoff.saturating_add(shstrndx * shentsize);
        if is_64 && str_hdr + 40 <= b.len() {
            shstr_off = r64(str_hdr + 24).map(|v| v as usize);
            shstr_len = r64(str_hdr + 32).unwrap_or(0) as usize;
        } else if !is_64 && str_hdr + 24 <= b.len() {
            shstr_off = r32(str_hdr + 16).map(|v| v as usize);
            shstr_len = r32(str_hdr + 20).unwrap_or(0) as usize;
        }
    }

    // Section Headers
    if shoff > 0 && shentsize >= (if is_64 { 64 } else { 40 }) {
        for i in 0..shnum {
            let s = shoff.saturating_add(i * shentsize);
            if s + shentsize > b.len() {
                break;
            }
            let sh_name_idx = r32(s).unwrap_or(0) as usize;
            let sh_type = r32(s + 4).unwrap_or(0);
            let (sh_flags, sec_off, sec_size) = if is_64 {
                (
                    r64(s + 8).unwrap_or(0),
                    r64(s + 24).unwrap_or(0),
                    r64(s + 32).unwrap_or(0),
                )
            } else {
                (
                    u64::from(r32(s + 8).unwrap_or(0)),
                    u64::from(r32(s + 16).unwrap_or(0)),
                    u64::from(r32(s + 20).unwrap_or(0)),
                )
            };

            if sh_type == 7 {
                rep.security_signals.note_present = true;
                rep.security_signals
                    .details
                    .push("ELF SHT_NOTE section present".to_string());
            }

            let sec_name = shstr_off
                .and_then(|base| {
                    if sh_name_idx < shstr_len {
                        read_c_string(b, base.saturating_add(sh_name_idx), 64)
                    } else {
                        None
                    }
                })
                .unwrap_or_else(|| format!(".sec{i}"));

            // SHT_NOBITS == 8 occupies 0 bytes in file
            let (entropy, sec_packed) = if sh_type == 8 || sec_size == 0 {
                (0.0, false)
            } else {
                let start = (sec_off as usize).min(b.len());
                let end = start.saturating_add(sec_size as usize).min(b.len());
                let h = compute_shannon_entropy(&b[start..end]);
                (h, h >= PACKED_ENTROPY_THRESHOLD && sec_size >= 64)
            };

            if sec_packed {
                rep.packed_suspected = true;
                rep.anomalies.push(InspectAnomaly {
                    kind: "packed_section".to_string(),
                    severity: "warning".to_string(),
                    message: format!("ELF section '{sec_name}' entropy {entropy:.3} suggests packing."),
                    offset: Some(sec_off as usize),
                });
            }

            let mut fstr = String::new();
            if (sh_flags & 0x1) != 0 {
                fstr.push('W');
            }
            if (sh_flags & 0x2) != 0 {
                fstr.push('A');
            }
            if (sh_flags & 0x4) != 0 {
                fstr.push('X');
            }

            if i > 0 || !sec_name.is_empty() {
                rep.sections.push(SectionReport {
                    name: sec_name,
                    virtual_size: sec_size,
                    raw_size: if sh_type == 8 { 0 } else { sec_size },
                    file_offset: sec_off,
                    entropy,
                    packed_suspected: sec_packed,
                    characteristics: if fstr.is_empty() { None } else { Some(fstr) },
                });
            }
        }
    }
    if rep.overall_entropy >= PACKED_ENTROPY_THRESHOLD {
        rep.packed_suspected = true;
    }
}

// =========================================================================
// 3. Mach-O Parser
// =========================================================================

fn is_macho_magic(b: &[u8]) -> bool {
    if b.len() < 4 {
        return false;
    }
    let m = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
    matches!(
        m,
        0xFEED_FACE | 0xCEFA_EDFE | 0xFEED_FACF | 0xCFFA_EDFE | 0xCAFE_BABE | 0xBEBA_FECA
    )
}

fn parse_macho_artifact(b: &[u8], rep: &mut ArtifactInspectReport) {
    let m = u32::from_be_bytes([b[0], b[1], b[2], b[3]]);
    if m == 0xCAFE_BABE || m == 0xBEBA_FECA {
        let nfat = be_u32(b, 4).unwrap_or(0);
        rep.format = "Mach-O Universal (Fat)".to_string();
        rep.arch = Some(format!("Universal ({nfat} slices)"));
        return;
    }
    let is_64 = m == 0xFEED_FACF || m == 0xCFFA_EDFE;
    let is_le = m == 0xCEFA_EDFE || m == 0xCFFA_EDFE;
    let r32 = |off: usize| -> Option<u32> {
        if is_le { le_u32(b, off) } else { be_u32(b, off) }
    };
    let cputype = r32(4).unwrap_or(0);
    let filetype = r32(12).unwrap_or(0);
    let ncmds = r32(16).unwrap_or(0);
    rep.format = format!(
        "{} ({})",
        if is_64 { "Mach-O 64" } else { "Mach-O 32" },
        match filetype {
            1 => "MH_OBJECT",
            2 => "MH_EXECUTE",
            6 => "MH_DYLIB",
            8 => "MH_BUNDLE",
            _ => "MH_OTHER",
        }
    );
    rep.arch = Some(
        match cputype {
            0x0100_0007 => "x86_64",
            0x0100_000C => "ARM64",
            7 => "x86",
            12 => "ARM",
            _ => "unknown",
        }
        .to_string(),
    );
    rep.security_signals
        .details
        .push(format!("Mach-O load commands: {ncmds}"));
    if rep.overall_entropy >= PACKED_ENTROPY_THRESHOLD {
        rep.packed_suspected = true;
    }
}

// =========================================================================
// 4. WebAssembly Parser
// =========================================================================

fn parse_wasm_artifact(b: &[u8], rep: &mut ArtifactInspectReport) {
    let ver = le_u32(b, 4).unwrap_or(0);
    rep.format = format!("WebAssembly v{ver}");
    rep.arch = Some("wasm32".to_string());

    let mut pos = 8usize;
    let mut guard = 0usize;
    while pos < b.len() && guard < 128 {
        guard += 1;
        let id = b[pos];
        pos += 1;
        // Decode unsigned LEB128 section payload length safely
        let mut size = 0u64;
        let mut shift = 0u32;
        let mut ok = false;
        while pos < b.len() && shift < 35 {
            let byte = b[pos];
            pos += 1;
            size |= u64::from(byte & 0x7F) << shift;
            if (byte & 0x80) == 0 {
                ok = true;
                break;
            }
            shift += 7;
        }
        if !ok {
            break;
        }
        let sec_start = pos;
        let sec_end = pos.saturating_add(size as usize).min(b.len());
        let name = match id {
            0 => "Custom",
            1 => "Type",
            2 => "Import",
            3 => "Function",
            4 => "Table",
            5 => "Memory",
            6 => "Global",
            7 => "Export",
            8 => "Start",
            9 => "Element",
            10 => "Code",
            11 => "Data",
            12 => "DataCount",
            other => {
                rep.sections.push(SectionReport {
                    name: format!("Section({other})"),
                    virtual_size: size,
                    raw_size: size,
                    file_offset: sec_start as u64,
                    entropy: compute_shannon_entropy(&b[sec_start..sec_end]),
                    packed_suspected: false,
                    characteristics: None,
                });
                pos = sec_end;
                continue;
            }
        };
        rep.sections.push(SectionReport {
            name: name.to_string(),
            virtual_size: size,
            raw_size: size,
            file_offset: sec_start as u64,
            entropy: compute_shannon_entropy(&b[sec_start..sec_end]),
            packed_suspected: false,
            characteristics: None,
        });
        if sec_end <= pos && size > 0 {
            break;
        }
        pos = sec_end;
    }
}

// =========================================================================
// 5. GGUF & Safetensors Model Parsers
// =========================================================================

fn parse_gguf_artifact(b: &[u8], rep: &mut ArtifactInspectReport) {
    let ver = le_u32(b, 4).unwrap_or(0);
    let tensor_cnt = le_u64(b, 8).unwrap_or(0);
    let kv_cnt = le_u64(b, 16).unwrap_or(0);
    rep.format = format!("GGUF v{ver}");

    let mut keys = Vec::new();
    let mut pos = 24usize;
    let limit = kv_cnt.min(64);
    for _ in 0..limit {
        let Some(klen) = le_u64(b, pos).map(|v| v as usize) else {
            break;
        };
        pos += 8;
        if klen == 0 || klen > 512 || pos + klen + 4 > b.len() {
            break;
        }
        let key = redact_inspect_string(&String::from_utf8_lossy(&b[pos..pos + klen]));
        keys.push(key);
        pos += klen;
        let Some(vtype) = le_u32(b, pos) else {
            break;
        };
        pos += 4;
        if let Some(next_pos) = skip_gguf_value(b, pos, vtype) {
            pos = next_pos;
        } else {
            break;
        }
    }

    rep.model_meta = Some(ModelInspectMeta {
        kind: "GGUF".to_string(),
        version: Some(ver),
        tensor_count: Some(tensor_cnt),
        kv_count: Some(kv_cnt),
        metadata_keys: keys,
    });
}

fn skip_gguf_value(b: &[u8], pos: usize, vtype: u32) -> Option<usize> {
    match vtype {
        0 | 1 | 7 => pos.checked_add(1).filter(|&p| p <= b.len()),
        2 | 3 => pos.checked_add(2).filter(|&p| p <= b.len()),
        4..=6 => pos.checked_add(4).filter(|&p| p <= b.len()),
        10..=12 => pos.checked_add(8).filter(|&p| p <= b.len()),
        8 => {
            let slen = le_u64(b, pos)? as usize;
            if slen > 1024 * 1024 {
                return None;
            }
            pos.checked_add(8)?.checked_add(slen).filter(|&p| p <= b.len())
        }
        9 => {
            // Array: element_type (u32), count (u64)
            let elem_type = le_u32(b, pos)?;
            let cnt = le_u64(b, pos + 4)? as usize;
            if cnt > 4096 {
                return None;
            }
            let mut cur = pos + 12;
            for _ in 0..cnt {
                cur = skip_gguf_value(b, cur, elem_type)?;
            }
            Some(cur)
        }
        _ => None,
    }
}

fn detect_safetensors_header_len(b: &[u8]) -> Option<usize> {
    if b.len() < 12 {
        return None;
    }
    let len = le_u64(b, 0)? as usize;
    if !(2..=8 * 1024 * 1024).contains(&len) || 8 + len > b.len() {
        return None;
    }
    let slice = &b[8..8 + len];
    if slice.first() == Some(&b'{') && slice.contains(&b'"') {
        Some(len)
    } else {
        None
    }
}

fn parse_safetensors_artifact(b: &[u8], header_len: usize, rep: &mut ArtifactInspectReport) {
    rep.format = "Safetensors".to_string();
    let header_slice = &b[8..8 + header_len];
    if let Ok(serde_json::Value::Object(map)) = serde_json::from_slice::<serde_json::Value>(header_slice) {
        let mut tensor_cnt = 0u64;
        let mut keys = Vec::new();
        for (k, v) in &map {
            if k == "__metadata__" {
                if let Some(meta_obj) = v.as_object() {
                    for mk in meta_obj.keys().take(16) {
                        keys.push(redact_inspect_string(&format!("meta:{mk}")));
                    }
                }
            } else {
                tensor_cnt += 1;
                if keys.len() < 24 {
                    keys.push(redact_inspect_string(k));
                }
            }
        }
        rep.model_meta = Some(ModelInspectMeta {
            kind: "Safetensors".to_string(),
            version: None,
            tensor_count: Some(tensor_cnt),
            kv_count: Some(map.len() as u64),
            metadata_keys: keys,
        });
    }
}

// =========================================================================
// 6. Python .pyc, ZIP / APK / JAR / Office OOXML, SQLite Parsers
// =========================================================================

fn is_pyc_magic(b: &[u8], name: &str) -> bool {
    if b.len() < 16 {
        return false;
    }
    let crlf_sig = b[2] == 0x0D && b[3] == 0x0A;
    let m = le_u16(b, 0).unwrap_or(0);
    crlf_sig && ((3300..=3800).contains(&m) || name.to_ascii_lowercase().ends_with(".pyc"))
}

fn parse_pyc_artifact(b: &[u8], rep: &mut ArtifactInspectReport) {
    let magic = le_u16(b, 0).unwrap_or(0);
    let bitfield = le_u32(b, 4).unwrap_or(0);
    let mode = match bitfield & 0x3 {
        0 => "timestamp-based",
        1 => "hash-based-unchecked",
        3 => "hash-based-checked",
        _ => "custom",
    };
    rep.format = "Python .pyc".to_string();
    rep.model_meta = Some(ModelInspectMeta {
        kind: "CPython Bytecode".to_string(),
        version: Some(u32::from(magic)),
        tensor_count: None,
        kv_count: None,
        metadata_keys: vec![
            format!("magic={magic}"),
            format!("pep552_bitfield=0x{bitfield:08X} ({mode})"),
        ],
    });
}

fn is_zip_magic(b: &[u8]) -> bool {
    b.len() >= 22
        && (b.starts_with(b"PK\x03\x04") || b.starts_with(b"PK\x05\x06"))
}

fn parse_zip_artifact(b: &[u8], clean_name: &str, rep: &mut ArtifactInspectReport) {
    rep.format = "ZIP Archive".to_string();
    let search_start = b.len().saturating_sub(65_557);
    let tail = &b[search_start..];
    let Some(rel_eocd) = tail.windows(4).rposition(|w| w == b"PK\x05\x06") else {
        rep.unknowns.push("ZIP End-of-Central-Directory (EOCD) not found within bounded buffer.".to_string());
        return;
    };
    let eocd = search_start + rel_eocd;
    if eocd + 22 > b.len() {
        return;
    }
    let total_entries = le_u16(b, eocd + 10).unwrap_or(0) as usize;
    let cd_size = le_u32(b, eocd + 12).unwrap_or(0) as usize;
    let cd_off = le_u32(b, eocd + 16).unwrap_or(0) as usize;
    rep.archive_entry_count = total_entries;

    let mut pos = cd_off;
    let cd_end = cd_off.saturating_add(cd_size).min(b.len());
    let mut is_apk = false;
    let mut is_jar = false;
    let mut is_ooxml = false;
    let mut total_uncompressed: u64 = 0;

    let mut idx = 0usize;
    while pos + 46 <= cd_end && idx < 512 {
        if &b[pos..pos + 4] != b"PK\x01\x02" {
            break;
        }
        idx += 1;
        let comp = u64::from(le_u32(b, pos + 20).unwrap_or(0));
        let uncomp = u64::from(le_u32(b, pos + 24).unwrap_or(0));
        let fn_len = le_u16(b, pos + 28).unwrap_or(0) as usize;
        let ex_len = le_u16(b, pos + 30).unwrap_or(0) as usize;
        let cm_len = le_u16(b, pos + 32).unwrap_or(0) as usize;
        let fn_start = pos + 46;
        let fn_end = fn_start.saturating_add(fn_len).min(b.len());
        let member_name = redact_inspect_string(&String::from_utf8_lossy(&b[fn_start..fn_end]));

        if member_name == "AndroidManifest.xml" || member_name == "classes.dex" {
            is_apk = true;
        } else if member_name == "META-INF/MANIFEST.MF" {
            is_jar = true;
        } else if member_name == "[Content_Types].xml" {
            is_ooxml = true;
        }

        total_uncompressed = total_uncompressed.saturating_add(uncomp);
        let ratio = if comp > 0 {
            round3((uncomp as f64) / (comp as f64))
        } else if uncomp > 0 {
            999.0
        } else {
            1.0
        };

        if (ratio >= 100.0 && uncomp >= 1024 * 1024) || total_uncompressed > 2 * 1024 * 1024 * 1024 {
            rep.anomalies.push(InspectAnomaly {
                kind: "zip_bomb_ratio".to_string(),
                severity: "warning".to_string(),
                message: format!(
                    "Archive member '{member_name}' exhibits extreme expansion ratio ({ratio:.1}x, uncompressed {uncomp} B)."
                ),
                offset: Some(pos),
            });
        }
        if member_name.contains("..") {
            rep.anomalies.push(InspectAnomaly {
                kind: "zip_slip_traversal".to_string(),
                severity: "warning".to_string(),
                message: format!("Archive member '{member_name}' contains '..' path traversal."),
                offset: Some(pos),
            });
        }

        if rep.archive_sample.len() < 64 {
            rep.archive_sample.push(ArchiveEntrySample {
                name: member_name,
                compressed_size: comp,
                uncompressed_size: uncomp,
                ratio,
            });
        }
        pos = fn_start
            .saturating_add(fn_len)
            .saturating_add(ex_len)
            .saturating_add(cm_len);
    }

    let lower_n = clean_name.to_ascii_lowercase();
    rep.format = if is_apk || lower_n.ends_with(".apk") {
        "APK Package (ZIP)"
    } else if is_ooxml || lower_n.ends_with(".docx") || lower_n.ends_with(".xlsx") || lower_n.ends_with(".pptx") {
        "Office OOXML (ZIP)"
    } else if is_jar || lower_n.ends_with(".jar") {
        "JAR Archive (ZIP)"
    } else {
        "ZIP Archive"
    }
    .to_string();
}

fn parse_sqlite_artifact(b: &[u8], rep: &mut ArtifactInspectReport) {
    let raw_ps = be_u16(b, 16).unwrap_or(0);
    let page_size: u32 = if raw_ps == 1 { 65_536 } else { u32::from(raw_ps) };
    let write_fmt = b.get(18).copied().unwrap_or(1);
    let read_fmt = b.get(19).copied().unwrap_or(1);
    let wal_mode = write_fmt == 2 || read_fmt == 2;
    rep.format = "SQLite 3 Database".to_string();
    rep.model_meta = Some(ModelInspectMeta {
        kind: "SQLite 3".to_string(),
        version: Some(3),
        tensor_count: None,
        kv_count: None,
        metadata_keys: vec![
            format!("page_size={page_size}"),
            format!("journal_mode={}", if wal_mode { "WAL" } else { "rollback" }),
        ],
    });
}

// =========================================================================
// 7. JS / HTML / Script / Text Static Anomaly & Tracker Scanner
// =========================================================================

fn is_likely_text(b: &[u8], name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let has_text_ext = [
        ".js", ".mjs", ".cjs", ".ts", ".tsx", ".jsx", ".html", ".htm", ".css", ".json", ".toml",
        ".yaml", ".yml", ".md", ".txt", ".ps1", ".sh", ".py", ".rs", ".svg", ".xml", ".sql",
    ]
    .iter()
    .any(|ext| lower.ends_with(ext));
    if has_text_ext && std::str::from_utf8(b).is_ok() {
        return true;
    }
    let sample = &b[..b.len().min(4096)];
    if std::str::from_utf8(sample).is_err() {
        return false;
    }
    let non_ws_ctrl = sample
        .iter()
        .filter(|&&c| c < 32 && !matches!(c, b'\t' | b'\n' | b'\r'))
        .count();
    non_ws_ctrl == 0
}

fn parse_text_web_artifact(b: &[u8], name: &str, rep: &mut ArtifactInspectReport) {
    let lower_name = name.to_ascii_lowercase();
    rep.format = if lower_name.ends_with(".html") || lower_name.ends_with(".htm") {
        "HTML Document"
    } else if lower_name.ends_with(".js") || lower_name.ends_with(".mjs") || lower_name.ends_with(".cjs") {
        "JavaScript Source"
    } else if lower_name.ends_with(".ts") || lower_name.ends_with(".tsx") {
        "TypeScript Source"
    } else if lower_name.ends_with(".ps1") || lower_name.ends_with(".sh") {
        "Shell / PowerShell Script"
    } else if lower_name.ends_with(".py") {
        "Python Script"
    } else if lower_name.ends_with(".json") {
        "JSON Document"
    } else {
        "UTF-8 Text / Source"
    }
    .to_string();

    let text = String::from_utf8_lossy(b);
    let text_lower = text.to_ascii_lowercase();

    // 1. Dynamic eval / code-injection primitives
    for pat in ["eval(", "new function(", "document.write("] {
        if let Some(pos) = text_lower.find(pat) {
            rep.anomalies.push(InspectAnomaly {
                kind: "dynamic_eval_obfuscation".to_string(),
                severity: "warning".to_string(),
                message: format!("Dynamic execution pattern '{pat}' detected in source."),
                offset: Some(pos),
            });
            break;
        }
    }

    // 2. Canvas / WebGL / Audio fingerprinting heuristics
    for pat in [
        "webgl_debug_renderer_info",
        "todataurl(",
        "measuretext(",
        "offlineaudiocontext",
        "audiocontext",
    ] {
        if let Some(pos) = text_lower.find(pat) {
            rep.anomalies.push(InspectAnomaly {
                kind: "browser_fingerprint_probe".to_string(),
                severity: "warning".to_string(),
                message: format!("Browser fingerprinting API pattern '{pat}' detected."),
                offset: Some(pos),
            });
            break;
        }
    }

    // 3. Tracker beacons
    for pat in [
        "navigator.sendbeacon(",
        "google-analytics.com",
        "googletagmanager.com",
        "doubleclick.net",
        "connect.facebook.net",
    ] {
        if let Some(pos) = text_lower.find(pat) {
            rep.anomalies.push(InspectAnomaly {
                kind: "tracker_beacon_pattern".to_string(),
                severity: "info".to_string(),
                message: format!("Telemetry / beacon pattern '{pat}' detected."),
                offset: Some(pos),
            });
            break;
        }
    }

    // 4. Shell / PowerShell obfuscation
    for pat in ["-encodedcommand", "frombase64string", "invoke-expression"] {
        if let Some(pos) = text_lower.find(pat) {
            rep.anomalies.push(InspectAnomaly {
                kind: "script_obfuscation_pattern".to_string(),
                severity: "warning".to_string(),
                message: format!("Shell obfuscation primitive '{pat}' detected."),
                offset: Some(pos),
            });
            break;
        }
    }

    // 5. High-entropy string tokens (>= 64 non-whitespace base64/hex chars with entropy >= 4.6)
    let mut high_ent_cnt = 0usize;
    let mut first_off = None;
    let mut run_start: Option<usize> = None;
    for (idx, ch) in text.char_indices() {
        let is_tok = ch.is_ascii_alphanumeric() || matches!(ch, '+' | '/' | '=' | '_' | '-');
        if is_tok {
            if run_start.is_none() {
                run_start = Some(idx);
            }
        } else if let Some(st) = run_start.take() {
            if idx - st >= 64 {
                let slice = &text.as_bytes()[st..idx];
                if compute_shannon_entropy(slice) >= 4.6 {
                    high_ent_cnt += 1;
                    if first_off.is_none() {
                        first_off = Some(st);
                    }
                }
            }
        }
    }
    if let Some(st) = run_start {
        if text.len() - st >= 64 && compute_shannon_entropy(&text.as_bytes()[st..]) >= 4.6 {
            high_ent_cnt += 1;
            if first_off.is_none() {
                first_off = Some(st);
            }
        }
    }
    if high_ent_cnt > 0 {
        rep.anomalies.push(InspectAnomaly {
            kind: "high_entropy_string_literal".to_string(),
            severity: "info".to_string(),
            message: format!(
                "{high_ent_cnt} high-entropy encoded string token(s) (>= 64 chars) detected."
            ),
            offset: first_off,
        });
    }

    if !rep.anomalies.is_empty() {
        rep.next_actions.push(
            "Review flagged dynamic execution, fingerprinting, or high-entropy string offsets manually before executing."
                .to_string(),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn build_synthetic_pe64() -> Vec<u8> {
        let mut buf = vec![0u8; 0x800];
        // DOS Header + e_lfanew = 0x80
        buf[0] = b'M';
        buf[1] = b'Z';
        buf[0x3C..0x40].copy_from_slice(&0x80u32.to_le_bytes());

        // PE Signature + COFF Header (x86_64, 1 section, opt_size = 240)
        buf[0x80..0x84].copy_from_slice(b"PE\0\0");
        buf[0x84..0x86].copy_from_slice(&0x8664u16.to_le_bytes());
        buf[0x86..0x88].copy_from_slice(&1u16.to_le_bytes());
        buf[0x94..0x96].copy_from_slice(&240u16.to_le_bytes());

        // Optional Header PE32+ (0x020B) @ 0x98
        let opt = 0x98usize;
        buf[opt..opt + 2].copy_from_slice(&0x020Bu16.to_le_bytes());
        buf[opt + 24..opt + 32].copy_from_slice(&0x0001_4000_0000_u64.to_le_bytes());
        buf[opt + 60..opt + 64].copy_from_slice(&0x200u32.to_le_bytes()); // SizeOfHeaders
        buf[opt + 68..opt + 70].copy_from_slice(&3u16.to_le_bytes()); // Console
        buf[opt + 70..opt + 72].copy_from_slice(&0x4160u16.to_le_bytes()); // HighEntropyVA | DynamicBase | NX | CFG
        buf[opt + 108..opt + 112].copy_from_slice(&16u32.to_le_bytes()); // NumberOfRvaAndSizes

        // Import DataDirectory[1] -> RVA 0x1000, size 40
        let dd = opt + 112;
        buf[dd + 8..dd + 12].copy_from_slice(&0x1000u32.to_le_bytes());
        buf[dd + 12..dd + 16].copy_from_slice(&40u32.to_le_bytes());
        // Security Directory[4] -> file_off 0x600, size 128
        buf[dd + 32..dd + 36].copy_from_slice(&0x600u32.to_le_bytes());
        buf[dd + 36..dd + 40].copy_from_slice(&128u32.to_le_bytes());
        // Delay-Load Directory[13] -> RVA 0x1100, size 64
        buf[dd + 104..dd + 108].copy_from_slice(&0x1100u32.to_le_bytes());
        buf[dd + 108..dd + 112].copy_from_slice(&64u32.to_le_bytes());

        // Section ".text" @ 0x188: VA 0x1000, VS 0x400, RawPtr 0x400, RawSize 0x200, RX (0x6000_0020)
        let sec = opt + 240;
        buf[sec..sec + 5].copy_from_slice(b".text");
        buf[sec + 8..sec + 12].copy_from_slice(&0x400u32.to_le_bytes());
        buf[sec + 12..sec + 16].copy_from_slice(&0x1000u32.to_le_bytes());
        buf[sec + 16..sec + 20].copy_from_slice(&0x200u32.to_le_bytes());
        buf[sec + 20..sec + 24].copy_from_slice(&0x400u32.to_le_bytes());
        buf[sec + 36..sec + 40].copy_from_slice(&0x6000_0020u32.to_le_bytes());

        // Import Descriptor @ RVA 0x1000 (file 0x400) pointing to "KERNEL32.dll" @ RVA 0x1040 (file 0x440)
        buf[0x400..0x404].copy_from_slice(&0x1080u32.to_le_bytes());
        buf[0x40C..0x410].copy_from_slice(&0x1040u32.to_le_bytes());
        buf[0x410..0x414].copy_from_slice(&0x1090u32.to_le_bytes());
        buf[0x440..0x44C].copy_from_slice(b"KERNEL32.dll");

        // Delay Import Descriptor @ RVA 0x1100 (file 0x500) -> attrs=1, szName=0x1140 (file 0x540) "WINHTTP.dll"
        buf[0x500..0x504].copy_from_slice(&1u32.to_le_bytes());
        buf[0x504..0x508].copy_from_slice(&0x1140u32.to_le_bytes());
        buf[0x540..0x54B].copy_from_slice(b"WINHTTP.dll");

        buf
    }

    #[test]
    fn supported_formats_and_pe32_plus_parser_extract_imports_delay_and_hardening() {
        let fmts = supported_formats();
        assert!(fmts.len() >= 10);

        let pe = build_synthetic_pe64();
        let rep = inspect_artifact_bytes("synthetic_app.exe", &pe);
        assert_eq!(rep.format, "PE32+");
        assert_eq!(rep.arch.as_deref(), Some("x86_64"));
        assert_eq!(rep.sections.len(), 1);
        assert_eq!(rep.sections[0].name, ".text");
        assert_eq!(rep.imports, vec!["KERNEL32.dll".to_string()]);
        assert_eq!(rep.delay_load_imports, vec!["WINHTTP.dll".to_string()]);
        assert!(rep.security_signals.authenticode_present);
        assert_eq!(rep.security_signals.authenticode_size, 128);
        assert_eq!(rep.security_signals.nx_compat, Some(true));
        assert_eq!(rep.security_signals.dynamic_base_aslr, Some(true));
        assert_eq!(rep.security_signals.control_flow_guard, Some(true));
        assert_eq!(rep.sha256.len(), 64);
    }

    #[test]
    fn elf64_wasm_gguf_safetensors_zip_and_sqlite_parse_cleanly() {
        // 1. Minimal ELF64 + PT_NOTE
        let mut elf = vec![0u8; 128];
        elf[0..4].copy_from_slice(b"\x7fELF");
        elf[4] = 2; // ELF64
        elf[5] = 1; // LE
        elf[16..18].copy_from_slice(&3u16.to_le_bytes()); // ET_DYN
        elf[18..20].copy_from_slice(&0x3Eu16.to_le_bytes()); // x86_64
        elf[32..40].copy_from_slice(&64u64.to_le_bytes()); // phoff = 64
        elf[54..56].copy_from_slice(&56u16.to_le_bytes()); // phentsize
        elf[56..58].copy_from_slice(&1u16.to_le_bytes()); // phnum = 1
        elf[64..68].copy_from_slice(&4u32.to_le_bytes()); // PT_NOTE
        let er = inspect_artifact_bytes("libdemo.so", &elf);
        assert_eq!(er.format, "ELF64 (ET_DYN)");
        assert!(er.security_signals.note_present);

        // 2. WASM module with Type section (id=1, len=2)
        let wasm = vec![b'\0', b'a', b's', b'm', 1, 0, 0, 0, 1, 2, 0x60, 0x00];
        let wr = inspect_artifact_bytes("mod.wasm", &wasm);
        assert_eq!(wr.format, "WebAssembly v1");
        assert_eq!(wr.sections.len(), 1);
        assert_eq!(wr.sections[0].name, "Type");

        // 3. GGUF v3 header with 1 KV ("general.architecture" = "llama")
        let mut gguf = Vec::new();
        gguf.extend_from_slice(b"GGUF");
        gguf.extend_from_slice(&3u32.to_le_bytes());
        gguf.extend_from_slice(&12u64.to_le_bytes()); // tensor_count
        gguf.extend_from_slice(&1u64.to_le_bytes()); // kv_count
        let k = b"general.architecture";
        gguf.extend_from_slice(&(k.len() as u64).to_le_bytes());
        gguf.extend_from_slice(k);
        gguf.extend_from_slice(&8u32.to_le_bytes()); // STRING
        let v = b"llama";
        gguf.extend_from_slice(&(v.len() as u64).to_le_bytes());
        gguf.extend_from_slice(v);
        let gr = inspect_artifact_bytes("model.gguf", &gguf);
        assert_eq!(gr.format, "GGUF v3");
        let mm = gr.model_meta.expect("gguf meta");
        assert_eq!(mm.tensor_count, Some(12));
        assert_eq!(mm.metadata_keys, vec!["general.architecture".to_string()]);

        // 4. Minimal ZIP with EOCD + 1 Central Directory entry "AndroidManifest.xml" (APK + high zip ratio)
        let mut zip = Vec::new();
        zip.extend_from_slice(b"PK\x03\x04");
        zip.resize(30, 0);
        let cd_off = zip.len();
        zip.extend_from_slice(b"PK\x01\x02");
        zip.extend_from_slice(&[0u8; 16]);
        zip.extend_from_slice(&10u32.to_le_bytes()); // compressed = 10
        zip.extend_from_slice(&(2_000_000u32).to_le_bytes()); // uncompressed = 2MB -> ratio > 100x
        let name = b"AndroidManifest.xml";
        zip.extend_from_slice(&(name.len() as u16).to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        zip.extend_from_slice(&[0u8; 12]);
        zip.extend_from_slice(name);
        let cd_sz = zip.len() - cd_off;
        zip.extend_from_slice(b"PK\x05\x06");
        zip.extend_from_slice(&[0u8; 6]);
        zip.extend_from_slice(&1u16.to_le_bytes());
        zip.extend_from_slice(&(cd_sz as u32).to_le_bytes());
        zip.extend_from_slice(&(cd_off as u32).to_le_bytes());
        zip.extend_from_slice(&0u16.to_le_bytes());
        let zr = inspect_artifact_bytes("app.apk", &zip);
        assert_eq!(zr.format, "APK Package (ZIP)");
        assert_eq!(zr.archive_entry_count, 1);
        assert!(zr.anomalies.iter().any(|a| a.kind == "zip_bomb_ratio"));
    }

    #[test]
    fn high_entropy_buffer_js_anomalies_and_path_guards_work() {
        // High-entropy synthetic byte stream (0..=255 repeated => 8.000 bits/byte)
        let mut packed = Vec::with_capacity(512);
        for _ in 0..2 {
            for b in 0u8..=255u8 {
                packed.push(b);
            }
        }
        let pr = inspect_artifact_bytes("packed.bin", &packed);
        assert!(pr.overall_entropy >= 7.9);
        assert!(pr.packed_suspected);
        assert_eq!(pr.status, "warning");

        // JS fingerprinting + eval + beacon detector
        let js = br#"
            const img = canvas.toDataURL();
            navigator.sendBeacon('https://example.test/collect', img);
            const run = eval('1+1');
        "#;
        let jr = inspect_artifact_bytes("telemetry.js", js);
        assert_eq!(jr.format, "JavaScript Source");
        assert!(jr.anomalies.iter().any(|a| a.kind == "dynamic_eval_obfuscation"));
        assert!(jr.anomalies.iter().any(|a| a.kind == "browser_fingerprint_probe"));
        assert!(jr.anomalies.iter().any(|a| a.kind == "tracker_beacon_pattern"));

        // Strict path guards (UNC, device, ADS, sensitive Antigravity/.gemini)
        assert!(inspect_artifact_path(Path::new(r"\\?\UNC\server\share\a.exe"), None).is_err());
        assert!(inspect_artifact_path(Path::new(r"\\.\PhysicalDrive0"), None).is_err());
        assert!(inspect_artifact_path(Path::new("C:\\safe\\dir\\file.txt:ads"), None).is_err());
        assert!(inspect_artifact_path(Path::new("C:\\Users\\demo\\.gemini\\antigravity\\state.pb"), None).is_err());
        assert!(inspect_artifact_path(Path::new("CON"), None).is_err());

        // Safe temp file inspection
        let mut tmp: PathBuf = std::env::temp_dir();
        tmp.push(format!("omnia_inspect_unit_{}.sqlite", std::process::id()));
        let mut sqlite_hdr = b"SQLite format 3\0".to_vec();
        sqlite_hdr.resize(100, 0);
        sqlite_hdr[16..18].copy_from_slice(&4096u16.to_be_bytes());
        sqlite_hdr[18] = 2;
        sqlite_hdr[19] = 2;
        std::fs::write(&tmp, &sqlite_hdr).expect("write temp sqlite");
        let sr = inspect_artifact_path(&tmp, Some(1024)).expect("inspect temp sqlite");
        let _ = std::fs::remove_file(&tmp);
        assert_eq!(sr.format, "SQLite 3 Database");
        let sm = sr.model_meta.expect("sqlite meta");
        assert!(sm.metadata_keys.contains(&"page_size=4096".to_string()));
        assert!(sm.metadata_keys.contains(&"journal_mode=WAL".to_string()));
    }
}
