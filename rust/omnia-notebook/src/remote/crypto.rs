//! Zero-plaintext pure-Rust (`#![forbid(unsafe_code)]`) encrypted credential vault for
//! `omnia-notebook::remote`.
//!
//! - Stores per-profile 256-bit Data Encryption Keys (DEKs) in Windows Credential Manager
//!   via `omnia_core::CredentialStore` under target `omnia:notebooklm:dek:<profile>`
//!   (with an injectable [`InMemoryKeyProvider`] so tests NEVER touch real OS CredMan).
//! - Encrypts `{ cookies, csrf_token, session_id }` with **AES-256-CBC + HMAC-SHA256**
//!   (Encrypt-then-MAC) binding AAD `"{version}:{revision}:{profile}"` and persists
//!   atomically to `<home>/profiles/<profile>/credentials.enc`.
//! - Stores strictly non-secret metadata (`email`, `build_label`, `base_host`,
//!   `browser_backend`, `last_validated`) in `<home>/profiles/<profile>/meta.json`.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use aes::Aes256;
use cbc::cipher::{generic_array::GenericArray, BlockDecryptMut, BlockEncryptMut, KeyIvInit};
use chrono::Utc;
use omnia_core::CredentialStore;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::error::NotebookError;
use crate::remote::constants::resolve_notebooklm_home;

/// Current encrypted envelope schema version.
pub const CREDENTIAL_ENVELOPE_VERSION: u32 = 1;
/// Cipher suite identifier embedded in `credentials.enc`.
pub const CREDENTIAL_CIPHER_SUITE: &str = "aes-256-cbc-hmac-sha256";
/// Maximum permitted on-disk `credentials.enc` size (1 MiB bound).
pub const MAX_CREDENTIAL_ENVELOPE_BYTES: usize = 1024 * 1024;
/// Windows Credential Manager target prefix for per-profile NotebookLM DEKs.
pub const DEK_CREDENTIAL_TARGET_PREFIX: &str = "omnia:notebooklm:dek:";

/// Validate a profile slug (`1..=64` ASCII alphanumeric, `-`, `_`; rejects path traversal).
pub fn validate_profile_slug(profile: &str) -> Result<String, NotebookError> {
    let trimmed = profile.trim();
    if trimmed.is_empty() || trimmed.len() > 64 {
        return Err(NotebookError::InvalidInput(
            "profile name must be 1..=64 characters".to_string(),
        ));
    }
    if trimmed == "." || trimmed == ".." {
        return Err(NotebookError::SecurityRejected {
            code: "INVALID_PROFILE_SLUG",
            reason: format!("unsafe profile slug '{trimmed}'"),
        });
    }
    if !trimmed
        .bytes()
        .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(NotebookError::SecurityRejected {
            code: "INVALID_PROFILE_SLUG",
            reason: format!(
                "profile slug '{trimmed}' may only contain ASCII letters, digits, '-' or '_'"
            ),
        });
    }
    Ok(trimmed.to_string())
}

/// Build the canonical Windows Credential Manager target name for a profile's DEK.
pub fn dek_target_name(profile: &str) -> Result<String, NotebookError> {
    let slug = validate_profile_slug(profile)?;
    Ok(format!("{DEK_CREDENTIAL_TARGET_PREFIX}{slug}"))
}

/// Fail closed if `path` or any existing ancestor is a symlink or Windows reparse point/junction.
pub fn reject_symlink_or_reparse(path: &Path) -> Result<(), NotebookError> {
    let mut cursor = Some(path);
    while let Some(node) = cursor {
        if let Ok(meta) = fs::symlink_metadata(node) {
            if meta.file_type().is_symlink() || is_windows_reparse_point(&meta) {
                return Err(NotebookError::SecurityRejected {
                    code: "SYMLINK_OR_REPARSE_REJECTED",
                    reason: format!(
                        "refusing symlink or junction path '{}'",
                        node.display()
                    ),
                });
            }
        }
        cursor = node.parent();
    }
    Ok(())
}

#[cfg(windows)]
fn is_windows_reparse_point(meta: &fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;
    (meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT) != 0
}

#[cfg(not(windows))]
fn is_windows_reparse_point(_meta: &fs::Metadata) -> bool {
    false
}

/// Key provider abstraction for 256-bit per-profile DEKs.
pub trait DekKeyProvider: Send + Sync + std::fmt::Debug {
    fn load_dek(&self, target: &str) -> Result<Option<[u8; 32]>, NotebookError>;
    fn store_dek(&self, target: &str, dek: &[u8; 32]) -> Result<(), NotebookError>;
    fn delete_dek(&self, target: &str) -> Result<bool, NotebookError>;
}

/// Production Windows Credential Manager DEK provider backed by `omnia-core::CredentialStore`.
#[derive(Debug, Default, Clone, Copy)]
pub struct OsCredManKeyProvider;

impl DekKeyProvider for OsCredManKeyProvider {
    fn load_dek(&self, target: &str) -> Result<Option<[u8; 32]>, NotebookError> {
        let secret_opt = CredentialStore::resolve_secret(target).map_err(|e| {
            NotebookError::SecurityRejected {
                code: "CREDENTIAL_STORE_READ_FAILED",
                reason: format!("failed to read DEK '{target}' from OS Credential Manager: {e}"),
            }
        })?;
        let Some(secret) = secret_opt else {
            return Ok(None);
        };
        let hex_str = secret
            .expose_for_wire()
            .map_err(|e| NotebookError::SecurityRejected {
                code: "CREDENTIAL_STORE_CORRUPT",
                reason: format!("stored DEK '{target}' is not UTF-8: {e}"),
            })?;
        let bytes = hex_decode(hex_str.trim())?;
        let dek: [u8; 32] = bytes.try_into().map_err(|_| NotebookError::SecurityRejected {
            code: "CREDENTIAL_STORE_CORRUPT",
            reason: format!("stored DEK '{target}' does not decode to 32 bytes"),
        })?;
        Ok(Some(dek))
    }

    fn store_dek(&self, target: &str, dek: &[u8; 32]) -> Result<(), NotebookError> {
        let hex = hex_encode(dek);
        CredentialStore::set_secret(target, "notebooklm_dek", target, &hex).map_err(|e| {
            NotebookError::SecurityRejected {
                code: "CREDENTIAL_STORE_WRITE_FAILED",
                reason: format!("failed to persist DEK '{target}' to OS Credential Manager: {e}"),
            }
        })?;
        Ok(())
    }

    fn delete_dek(&self, target: &str) -> Result<bool, NotebookError> {
        CredentialStore::delete_secret(target).map_err(|e| NotebookError::SecurityRejected {
            code: "CREDENTIAL_STORE_DELETE_FAILED",
            reason: format!("failed to delete DEK '{target}' from OS Credential Manager: {e}"),
        })
    }
}

/// Isolated in-memory DEK provider for unit/integration tests (NEVER writes to OS CredMan).
#[derive(Debug, Default, Clone)]
pub struct InMemoryKeyProvider {
    keys: Arc<Mutex<BTreeMap<String, [u8; 32]>>>,
}

impl InMemoryKeyProvider {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    #[must_use]
    pub fn with_fixed_key(target: &str, key: [u8; 32]) -> Self {
        let p = Self::new();
        p.keys.lock().insert(target.to_string(), key);
        p
    }
}

impl DekKeyProvider for InMemoryKeyProvider {
    fn load_dek(&self, target: &str) -> Result<Option<[u8; 32]>, NotebookError> {
        Ok(self.keys.lock().get(target).copied())
    }

    fn store_dek(&self, target: &str, dek: &[u8; 32]) -> Result<(), NotebookError> {
        self.keys.lock().insert(target.to_string(), *dek);
        Ok(())
    }

    fn delete_dek(&self, target: &str) -> Result<bool, NotebookError> {
        Ok(self.keys.lock().remove(target).is_some())
    }
}

/// Non-secret profile metadata stored in `<home>/profiles/<profile>/meta.json`.
/// Strictly excludes cookies, `csrf_token`, and `session_id`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProfileMetadata {
    pub profile: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub email: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub build_label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_host: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser_backend: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_validated: Option<String>,
    pub updated_at: String,
}

/// Encrypted envelope persisted in `<home>/profiles/<profile>/credentials.enc`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncryptedEnvelope {
    pub version: u32,
    pub cipher: String,
    pub profile: String,
    pub revision: String,
    pub iv: String,
    pub ciphertext: String,
    pub mac: String,
    pub updated_at: String,
}

/// Secret payload encrypted inside `credentials.enc`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncryptedSecretPayload {
    pub cookies: serde_json::Value,
    pub csrf_token: String,
    pub session_id: String,
    pub extracted_at_ms: i64,
}

/// Combined decrypted profile record returned by [`CredentialVault::load_profile`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedVaultProfile {
    pub profile: String,
    pub revision: String,
    pub secrets: EncryptedSecretPayload,
    pub meta: ProfileMetadata,
}

/// Zero-plaintext encrypted credential vault under `<home>/profiles/<profile>/`.
#[derive(Debug, Clone)]
pub struct CredentialVault {
    home_dir: PathBuf,
    key_provider: Arc<dyn DekKeyProvider>,
}

impl CredentialVault {
    /// Open production vault backed by Windows Credential Manager (`omnia:notebooklm:dek:<profile>`).
    #[must_use]
    pub fn open_default(home_override: Option<&Path>) -> Self {
        Self {
            home_dir: resolve_notebooklm_home(home_override),
            key_provider: Arc::new(OsCredManKeyProvider),
        }
    }

    /// Open a vault with a custom [`DekKeyProvider`] (e.g., [`InMemoryKeyProvider`] in tests).
    #[must_use]
    pub fn with_key_provider(home_dir: PathBuf, key_provider: Arc<dyn DekKeyProvider>) -> Self {
        Self {
            home_dir,
            key_provider,
        }
    }

    #[must_use]
    pub fn home_dir(&self) -> &Path {
        &self.home_dir
    }

    pub fn profile_dir(&self, profile: &str) -> Result<PathBuf, NotebookError> {
        let slug = validate_profile_slug(profile)?;
        Ok(self.home_dir.join("profiles").join(slug))
    }

    pub fn credentials_path(&self, profile: &str) -> Result<PathBuf, NotebookError> {
        Ok(self.profile_dir(profile)?.join("credentials.enc"))
    }

    pub fn meta_path(&self, profile: &str) -> Result<PathBuf, NotebookError> {
        Ok(self.profile_dir(profile)?.join("meta.json"))
    }

    /// Returns `true` if `credentials.enc` exists for `profile`.
    pub fn profile_exists(&self, profile: &str) -> Result<bool, NotebookError> {
        let path = self.credentials_path(profile)?;
        Ok(path.is_file())
    }

    /// Read the unencrypted revision ID from `credentials.enc` without touching the DEK.
    pub fn read_revision(&self, profile: &str) -> Result<Option<String>, NotebookError> {
        let path = self.credentials_path(profile)?;
        if !path.exists() {
            return Ok(None);
        }
        reject_symlink_or_reparse(&path)?;
        let raw = fs::read_to_string(&path)
            .map_err(|e| NotebookError::Io(format!("read {}: {e}", path.display())))?;
        if raw.len() > MAX_CREDENTIAL_ENVELOPE_BYTES {
            return Err(NotebookError::SecurityRejected {
                code: "CREDENTIAL_ENVELOPE_OVERSIZED",
                reason: "credentials.enc exceeds 1 MiB limit".to_string(),
            });
        }
        let env: EncryptedEnvelope = serde_json::from_str(&raw)?;
        if env.version != CREDENTIAL_ENVELOPE_VERSION {
            return Err(NotebookError::SecurityRejected {
                code: "CREDENTIAL_ENVELOPE_UNSUPPORTED_VERSION",
                reason: format!("unsupported credentials.enc version {}", env.version),
            });
        }
        Ok(Some(env.revision))
    }

    /// Read non-secret `meta.json` without touching the OS Credential Manager.
    pub fn read_metadata(&self, profile: &str) -> Result<Option<ProfileMetadata>, NotebookError> {
        let path = self.meta_path(profile)?;
        if !path.exists() {
            return Ok(None);
        }
        reject_symlink_or_reparse(&path)?;
        let raw = fs::read_to_string(&path)
            .map_err(|e| NotebookError::Io(format!("read {}: {e}", path.display())))?;
        let meta: ProfileMetadata = serde_json::from_str(&raw)?;
        Ok(Some(meta))
    }

    /// List all stored profile slugs with their non-secret metadata (zero secret exposure).
    pub fn list_profiles(&self) -> Result<Vec<ProfileMetadata>, NotebookError> {
        let profiles_root = self.home_dir.join("profiles");
        if !profiles_root.exists() {
            return Ok(Vec::new());
        }
        reject_symlink_or_reparse(&profiles_root)?;
        let mut out = Vec::new();
        let entries = fs::read_dir(&profiles_root)
            .map_err(|e| NotebookError::Io(format!("read_dir {}: {e}", profiles_root.display())))?;
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if validate_profile_slug(name).is_err() {
                continue;
            }
            if !path.join("credentials.enc").is_file() {
                continue;
            }
            let meta = self.read_metadata(name)?.unwrap_or(ProfileMetadata {
                profile: name.to_string(),
                email: None,
                build_label: None,
                base_host: None,
                browser_backend: None,
                last_validated: None,
                updated_at: String::new(),
            });
            out.push(meta);
        }
        out.sort_by(|a, b| a.profile.cmp(&b.profile));
        Ok(out)
    }

    /// Encrypt and atomically save `secrets` + non-secret `meta` for `profile`.
    /// Enforces `expected_revision` optimistic concurrency when supplied.
    pub fn save_profile(
        &self,
        profile: &str,
        secrets: &EncryptedSecretPayload,
        mut meta: ProfileMetadata,
        expected_revision: Option<&str>,
    ) -> Result<String, NotebookError> {
        let slug = validate_profile_slug(profile)?;
        let dir = self.profile_dir(&slug)?;
        reject_symlink_or_reparse(&self.home_dir)?;
        fs::create_dir_all(&dir)
            .map_err(|e| NotebookError::Io(format!("create_dir_all {}: {e}", dir.display())))?;
        reject_symlink_or_reparse(&dir)?;

        let enc_path = dir.join("credentials.enc");
        let meta_path = dir.join("meta.json");
        reject_symlink_or_reparse(&enc_path)?;
        reject_symlink_or_reparse(&meta_path)?;

        if let Some(expected) = expected_revision {
            let current = self.read_revision(&slug)?;
            if current.as_deref() != Some(expected) {
                return Err(NotebookError::InvalidInput(format!(
                    "stale credential revision for profile '{slug}': expected '{expected}', found '{current:?}'"
                )));
            }
        }

        let target = dek_target_name(&slug)?;
        let dek = match self.key_provider.load_dek(&target)? {
            Some(existing) => existing,
            None => {
                let fresh = generate_random_dek()?;
                self.key_provider.store_dek(&target, &fresh)?;
                fresh
            }
        };

        let revision = Uuid::new_v4().to_string();
        let plaintext = serde_json::to_vec(secrets)?;
        let envelope = encrypt_envelope(&dek, &slug, &revision, &plaintext)?;
        let env_json = serde_json::to_string_pretty(&envelope)? + "\n";
        atomic_write_bytes(&enc_path, env_json.as_bytes())?;

        meta.profile = slug;
        meta.updated_at = Utc::now().to_rfc3339();
        let meta_json = serde_json::to_string_pretty(&meta)? + "\n";
        atomic_write_bytes(&meta_path, meta_json.as_bytes())?;

        // Scrub any legacy plaintext cookie file if present in profile dir.
        for legacy in ["cookies.json", "auth.json"] {
            let legacy_path = dir.join(legacy);
            if legacy_path.is_file() {
                let _ = fs::remove_file(legacy_path);
            }
        }

        Ok(revision)
    }

    /// Decrypt and authenticate `credentials.enc` + load `meta.json` for `profile`.
    pub fn load_profile(&self, profile: &str) -> Result<Option<LoadedVaultProfile>, NotebookError> {
        let slug = validate_profile_slug(profile)?;
        let enc_path = self.credentials_path(&slug)?;
        if !enc_path.exists() {
            return Ok(None);
        }
        reject_symlink_or_reparse(&enc_path)?;
        let raw = fs::read_to_string(&enc_path)
            .map_err(|e| NotebookError::Io(format!("read {}: {e}", enc_path.display())))?;
        if raw.len() > MAX_CREDENTIAL_ENVELOPE_BYTES {
            return Err(NotebookError::SecurityRejected {
                code: "CREDENTIAL_ENVELOPE_OVERSIZED",
                reason: "credentials.enc exceeds 1 MiB limit".to_string(),
            });
        }
        let envelope: EncryptedEnvelope = serde_json::from_str(&raw)?;
        if envelope.profile != slug {
            return Err(NotebookError::SecurityRejected {
                code: "CREDENTIAL_PROFILE_MISMATCH",
                reason: format!(
                    "envelope profile '{}' does not match requested profile '{slug}'",
                    envelope.profile
                ),
            });
        }

        let target = dek_target_name(&slug)?;
        let dek = self
            .key_provider
            .load_dek(&target)?
            .ok_or_else(|| NotebookError::SecurityRejected {
                code: "CREDENTIAL_DEK_MISSING",
                reason: format!(
                    "encryption key '{target}' missing from Credential Manager; re-authenticate"
                ),
            })?;

        let plaintext = decrypt_envelope(&dek, &envelope)?;
        let secrets: EncryptedSecretPayload = serde_json::from_slice(&plaintext).map_err(|e| {
            NotebookError::SecurityRejected {
                code: "CREDENTIAL_PAYLOAD_CORRUPT",
                reason: format!("decrypted payload is not valid JSON: {e}"),
            }
        })?;

        let meta = self.read_metadata(&slug)?.unwrap_or(ProfileMetadata {
            profile: slug.clone(),
            email: None,
            build_label: None,
            base_host: None,
            browser_backend: None,
            last_validated: None,
            updated_at: envelope.updated_at.clone(),
        });

        Ok(Some(LoadedVaultProfile {
            profile: slug,
            revision: envelope.revision,
            secrets,
            meta,
        }))
    }

    /// Delete a profile's encrypted files and its CredMan DEK.
    pub fn delete_profile(&self, profile: &str) -> Result<bool, NotebookError> {
        let slug = validate_profile_slug(profile)?;
        let dir = self.profile_dir(&slug)?;
        let mut removed = false;
        if dir.exists() {
            reject_symlink_or_reparse(&dir)?;
            fs::remove_dir_all(&dir)
                .map_err(|e| NotebookError::Io(format!("remove_dir_all {}: {e}", dir.display())))?;
            removed = true;
        }
        let target = dek_target_name(&slug)?;
        if self.key_provider.delete_dek(&target)? {
            removed = true;
        }
        Ok(removed)
    }
}

// =============================================================================
// AES-256-CBC + HMAC-SHA256 (Encrypt-then-MAC) + AAD Primitives
// =============================================================================

/// Derive independent 32-byte encryption and MAC keys from a 32-byte DEK via domain-separated SHA-256.
fn derive_subkeys(dek: &[u8; 32]) -> ([u8; 32], [u8; 32]) {
    let mut enc_hasher = Sha256::new();
    enc_hasher.update(b"omnia:notebooklm:aes256cbc:enc:v1:");
    enc_hasher.update(dek);
    let enc_key: [u8; 32] = enc_hasher.finalize().into();

    let mut mac_hasher = Sha256::new();
    mac_hasher.update(b"omnia:notebooklm:hmacsha256:mac:v1:");
    mac_hasher.update(dek);
    let mac_key: [u8; 32] = mac_hasher.finalize().into();

    (enc_key, mac_key)
}

/// Build canonical AAD bytes `"{version}:{revision}:{profile}"`.
#[must_use]
pub fn build_envelope_aad(version: u32, revision: &str, profile: &str) -> Vec<u8> {
    format!("{version}:{revision}:{profile}").into_bytes()
}

/// Encrypt `plaintext` with AES-256-CBC + PKCS#7 and authenticate `AAD || IV || ciphertext`
/// using HMAC-SHA256 (Encrypt-then-MAC).
pub fn encrypt_envelope(
    dek: &[u8; 32],
    profile: &str,
    revision: &str,
    plaintext: &[u8],
) -> Result<EncryptedEnvelope, NotebookError> {
    let (enc_key, mac_key) = derive_subkeys(dek);
    let iv = generate_random_iv()?;

    let mut buffer = pkcs7_pad(plaintext, 16);
    let mut encryptor = cbc::Encryptor::<Aes256>::new_from_slices(&enc_key, &iv).map_err(|e| {
        NotebookError::SecurityRejected {
            code: "CRYPTO_INIT_FAILED",
            reason: format!("AES-256-CBC init failed: {e}"),
        }
    })?;
    for chunk in buffer.as_chunks_mut::<16>().0 {
        let block = GenericArray::from_mut_slice(chunk);
        encryptor.encrypt_block_mut(block);
    }

    let aad = build_envelope_aad(CREDENTIAL_ENVELOPE_VERSION, revision, profile);
    let tag = compute_envelope_mac(&mac_key, &aad, &iv, &buffer);

    Ok(EncryptedEnvelope {
        version: CREDENTIAL_ENVELOPE_VERSION,
        cipher: CREDENTIAL_CIPHER_SUITE.to_string(),
        profile: profile.to_string(),
        revision: revision.to_string(),
        iv: base64_encode(&iv),
        ciphertext: base64_encode(&buffer),
        mac: base64_encode(&tag),
        updated_at: Utc::now().to_rfc3339(),
    })
}

/// Verify HMAC-SHA256 in constant time (over AAD + IV + ciphertext) BEFORE decrypting AES-256-CBC.
pub fn decrypt_envelope(
    dek: &[u8; 32],
    envelope: &EncryptedEnvelope,
) -> Result<Vec<u8>, NotebookError> {
    if envelope.version != CREDENTIAL_ENVELOPE_VERSION {
        return Err(NotebookError::SecurityRejected {
            code: "CREDENTIAL_ENVELOPE_UNSUPPORTED_VERSION",
            reason: format!("unsupported envelope version {}", envelope.version),
        });
    }
    if envelope.cipher != CREDENTIAL_CIPHER_SUITE {
        return Err(NotebookError::SecurityRejected {
            code: "CREDENTIAL_CIPHER_UNSUPPORTED",
            reason: format!("unsupported cipher '{}'", envelope.cipher),
        });
    }

    let iv_vec = base64_decode(&envelope.iv)?;
    let iv: [u8; 16] = iv_vec
        .try_into()
        .map_err(|_| NotebookError::SecurityRejected {
            code: "CREDENTIAL_TAMPERED",
            reason: "invalid IV length".to_string(),
        })?;
    let mut ciphertext = base64_decode(&envelope.ciphertext)?;
    if ciphertext.is_empty() || !ciphertext.len().is_multiple_of(16) {
        return Err(NotebookError::SecurityRejected {
            code: "CREDENTIAL_TAMPERED",
            reason: "ciphertext length is not a non-zero multiple of AES block size".to_string(),
        });
    }
    let expected_mac_vec = base64_decode(&envelope.mac)?;
    let expected_mac: [u8; 32] =
        expected_mac_vec
            .try_into()
            .map_err(|_| NotebookError::SecurityRejected {
                code: "CREDENTIAL_TAMPERED",
                reason: "invalid MAC length".to_string(),
            })?;

    let (enc_key, mac_key) = derive_subkeys(dek);
    let aad = build_envelope_aad(envelope.version, &envelope.revision, &envelope.profile);
    let actual_mac = compute_envelope_mac(&mac_key, &aad, &iv, &ciphertext);

    if !constant_time_eq(&actual_mac, &expected_mac) {
        return Err(NotebookError::SecurityRejected {
            code: "CREDENTIAL_TAMPERED",
            reason: "HMAC-SHA256 authentication failed (ciphertext, IV, or AAD tampered)"
                .to_string(),
        });
    }

    let mut decryptor = cbc::Decryptor::<Aes256>::new_from_slices(&enc_key, &iv).map_err(|e| {
        NotebookError::SecurityRejected {
            code: "CRYPTO_INIT_FAILED",
            reason: format!("AES-256-CBC decrypt init failed: {e}"),
        }
    })?;
    for chunk in ciphertext.as_chunks_mut::<16>().0 {
        let block = GenericArray::from_mut_slice(chunk);
        decryptor.decrypt_block_mut(block);
    }

    pkcs7_unpad(&ciphertext, 16)
}

fn compute_envelope_mac(mac_key: &[u8; 32], aad: &[u8], iv: &[u8; 16], ciphertext: &[u8]) -> [u8; 32] {
    let aad_len = (aad.len() as u64).to_be_bytes();
    let mut msg = Vec::with_capacity(8 + aad.len() + iv.len() + ciphertext.len());
    msg.extend_from_slice(&aad_len);
    msg.extend_from_slice(aad);
    msg.extend_from_slice(iv);
    msg.extend_from_slice(ciphertext);
    hmac_sha256(mac_key, &msg)
}

/// Pure-Rust RFC 2104 HMAC-SHA256 using `sha2::Sha256`.
#[must_use]
pub fn hmac_sha256(key: &[u8], data: &[u8]) -> [u8; 32] {
    const BLOCK_SIZE: usize = 64;
    let mut key_block = [0u8; BLOCK_SIZE];
    if key.len() > BLOCK_SIZE {
        let digest = Sha256::digest(key);
        key_block[..32].copy_from_slice(&digest);
    } else {
        key_block[..key.len()].copy_from_slice(key);
    }

    let mut o_key_pad = [0x5cu8; BLOCK_SIZE];
    let mut i_key_pad = [0x36u8; BLOCK_SIZE];
    for i in 0..BLOCK_SIZE {
        o_key_pad[i] ^= key_block[i];
        i_key_pad[i] ^= key_block[i];
    }

    let mut inner = Sha256::new();
    inner.update(i_key_pad);
    inner.update(data);
    let inner_hash = inner.finalize();

    let mut outer = Sha256::new();
    outer.update(o_key_pad);
    outer.update(inner_hash);
    outer.finalize().into()
}

/// Constant-time byte-slice equality (XOR accumulator with zero early exit).
#[must_use]
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

fn pkcs7_pad(data: &[u8], block_size: usize) -> Vec<u8> {
    let rem = data.len() % block_size;
    let pad_len = block_size - rem;
    let mut out = Vec::with_capacity(data.len() + pad_len);
    out.extend_from_slice(data);
    out.resize(data.len() + pad_len, pad_len as u8);
    out
}

fn pkcs7_unpad(data: &[u8], block_size: usize) -> Result<Vec<u8>, NotebookError> {
    if data.is_empty() || !data.len().is_multiple_of(block_size) {
        return Err(NotebookError::SecurityRejected {
            code: "CREDENTIAL_TAMPERED",
            reason: "invalid padded block length".to_string(),
        });
    }
    let pad_len = *data.last().unwrap_or(&0) as usize;
    if pad_len == 0 || pad_len > block_size || pad_len > data.len() {
        return Err(NotebookError::SecurityRejected {
            code: "CREDENTIAL_TAMPERED",
            reason: "invalid PKCS#7 padding byte".to_string(),
        });
    }
    let mut bad = 0u8;
    for &b in &data[data.len() - pad_len..] {
        bad |= b ^ (pad_len as u8);
    }
    if bad != 0 {
        return Err(NotebookError::SecurityRejected {
            code: "CREDENTIAL_TAMPERED",
            reason: "invalid PKCS#7 padding sequence".to_string(),
        });
    }
    Ok(data[..data.len() - pad_len].to_vec())
}

fn csprng_u64() -> Result<[u8; 8], NotebookError> {
    getrandom::u64()
        .map(u64::to_ne_bytes)
        .map_err(|e| NotebookError::SecurityRejected {
            code: "CSPRNG_FAILED",
            reason: format!("OS CSPRNG failed: {e}"),
        })
}

fn generate_random_iv() -> Result<[u8; 16], NotebookError> {
    let a = csprng_u64()?;
    let b = csprng_u64()?;
    Ok([
        a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], b[0], b[1], b[2], b[3], b[4], b[5], b[6],
        b[7],
    ])
}

fn generate_random_dek() -> Result<[u8; 32], NotebookError> {
    let a = csprng_u64()?;
    let b = csprng_u64()?;
    let c = csprng_u64()?;
    let d = csprng_u64()?;
    Ok([
        a[0], a[1], a[2], a[3], a[4], a[5], a[6], a[7], b[0], b[1], b[2], b[3], b[4], b[5], b[6],
        b[7], c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7], d[0], d[1], d[2], d[3], d[4], d[5],
        d[6], d[7],
    ])
}

/// Fill `dest` with cryptographically secure random bytes from OS CSPRNG (`getrandom`).
pub fn fill_random_bytes(dest: &mut [u8]) -> Result<(), NotebookError> {
    getrandom::fill(dest).map_err(|e| NotebookError::SecurityRejected {
        code: "CSPRNG_FAILED",
        reason: format!("OS CSPRNG failure: {e}"),
    })
}

/// Atomic file write via exclusive temp file + sync + rename (with Windows transient retry).
pub fn atomic_write_bytes(target: &Path, bytes: &[u8]) -> Result<(), NotebookError> {
    let parent = target.parent().ok_or_else(|| {
        NotebookError::Io(format!("target '{}' has no parent directory", target.display()))
    })?;
    fs::create_dir_all(parent)
        .map_err(|e| NotebookError::Io(format!("create_dir_all {}: {e}", parent.display())))?;
    let tmp_name = format!(
        ".{}.{}.tmp",
        target
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("omnia"),
        Uuid::new_v4().simple()
    );
    let tmp_path = parent.join(tmp_name);
    let write_res = (|| -> Result<(), NotebookError> {
        let mut f = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp_path)
            .map_err(|e| NotebookError::Io(format!("open temp {}: {e}", tmp_path.display())))?;
        f.write_all(bytes)
            .map_err(|e| NotebookError::Io(format!("write temp {}: {e}", tmp_path.display())))?;
        f.sync_all()
            .map_err(|e| NotebookError::Io(format!("sync temp {}: {e}", tmp_path.display())))?;
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_file(&tmp_path);
        return Err(err);
    }

    for attempt in 0..8usize {
        match fs::rename(&tmp_path, target) {
            Ok(()) => return Ok(()),
            Err(e) if attempt < 7 => {
                // On Windows, fs::rename may fail if target exists or transient sharing violation.
                let _ = fs::remove_file(target);
                std::thread::sleep(std::time::Duration::from_millis(10 * (attempt as u64 + 1)));
                if attempt == 6 {
                    let _ = e;
                }
            }
            Err(e) => {
                let _ = fs::remove_file(&tmp_path);
                return Err(NotebookError::Io(format!(
                    "atomic rename {} -> {}: {e}",
                    tmp_path.display(),
                    target.display()
                )));
            }
        }
    }
    let _ = fs::remove_file(&tmp_path);
    Err(NotebookError::Io(format!(
        "atomic rename failed for {}",
        target.display()
    )))
}

// =============================================================================
// Pure-Rust Base64 & Hex Encoding Helpers (Zero Extra Crates)
// =============================================================================

#[must_use]
pub fn hex_encode(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn hex_decode(raw: &str) -> Result<Vec<u8>, NotebookError> {
    let s = raw.trim();
    if !s.len().is_multiple_of(2) {
        return Err(NotebookError::InvalidInput("hex string has odd length".to_string()));
    }
    let mut out = Vec::with_capacity(s.len() / 2);
    let bytes = s.as_bytes();
    for pair in bytes.as_chunks::<2>().0 {
        let hi = hex_nibble(pair[0])?;
        let lo = hex_nibble(pair[1])?;
        out.push((hi << 4) | lo);
    }
    Ok(out)
}

fn hex_nibble(b: u8) -> Result<u8, NotebookError> {
    match b {
        b'0'..=b'9' => Ok(b - b'0'),
        b'a'..=b'f' => Ok(b - b'a' + 10),
        b'A'..=b'F' => Ok(b - b'A' + 10),
        _ => Err(NotebookError::InvalidInput(format!(
            "invalid hex byte 0x{b:02x}"
        ))),
    }
}

/// Pure-Rust standard RFC 4648 Base64 encoder.
#[must_use]
pub fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = u32::from(chunk[0]);
        let b1 = if chunk.len() > 1 { u32::from(chunk[1]) } else { 0 };
        let b2 = if chunk.len() > 2 { u32::from(chunk[2]) } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Pure-Rust standard RFC 4648 Base64 decoder.
pub fn base64_decode(input: &str) -> Result<Vec<u8>, NotebookError> {
    let clean: Vec<u8> = input
        .bytes()
        .filter(|b| !b.is_ascii_whitespace())
        .collect();
    if !clean.len().is_multiple_of(4) {
        return Err(NotebookError::SecurityRejected {
            code: "CREDENTIAL_TAMPERED",
            reason: "invalid base64 length".to_string(),
        });
    }
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for chunk in clean.as_chunks::<4>().0 {
        let v0 = b64_val(chunk[0])?;
        let v1 = b64_val(chunk[1])?;
        let pad2 = chunk[2] == b'=';
        let pad3 = chunk[3] == b'=';
        let v2 = if pad2 { 0 } else { b64_val(chunk[2])? };
        let v3 = if pad3 { 0 } else { b64_val(chunk[3])? };
        if pad2 && !pad3 {
            return Err(NotebookError::SecurityRejected {
                code: "CREDENTIAL_TAMPERED",
                reason: "malformed base64 padding".to_string(),
            });
        }
        out.push((v0 << 2) | (v1 >> 4));
        if !pad2 {
            out.push((v1 << 4) | (v2 >> 2));
        }
        if !pad3 {
            out.push((v2 << 6) | v3);
        }
    }
    Ok(out)
}

fn b64_val(b: u8) -> Result<u8, NotebookError> {
    match b {
        b'A'..=b'Z' => Ok(b - b'A'),
        b'a'..=b'z' => Ok(b - b'a' + 26),
        b'0'..=b'9' => Ok(b - b'0' + 52),
        b'+' => Ok(62),
        b'/' => Ok(63),
        _ => Err(NotebookError::SecurityRejected {
            code: "CREDENTIAL_TAMPERED",
            reason: format!("invalid base64 character 0x{b:02x}"),
        }),
    }
}
