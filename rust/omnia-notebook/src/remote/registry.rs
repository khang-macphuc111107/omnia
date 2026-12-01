//! Shared Curated Notebook Library Registry (`<HOME>/.omnia/notebooklm/registry.json`),
//! UUID fast-path alias resolver (zero disk I/O for UUIDs), Reciprocal Rank Fusion (RRF)
//! keyword smart scoring, and MCP Tool Profile filtering (`Minimal` / `Standard` / `Full`).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use omnia_harness::fold_vietnamese_ascii;
use serde::{Deserialize, Serialize};

use crate::error::NotebookError;
use crate::remote::constants::{resolve_notebooklm_home, PERSONAL_BASE_URL};
use crate::remote::crypto::{atomic_write_bytes, reject_symlink_or_reparse};

/// Current schema version for `<HOME>/.omnia/notebooklm/registry.json`.
pub const REGISTRY_SCHEMA_VERSION: &str = "1.0.0";

/// Environment variable overriding the active MCP tool profile (`minimal|standard|full`).
pub const ENV_TOOL_PROFILE: &str = "NOTEBOOKLM_PROFILE";
/// Environment variable disabling specific comma-separated tool/action names.
pub const ENV_DISABLED_TOOLS: &str = "NOTEBOOKLM_DISABLED_TOOLS";

/// Curated notebook library entry shared across Omnia, `agy-fast`, and Antigravity.
///
/// Writes ONE canonical snake_case schema; reads leniently accept camelCase aliases and
/// missing optional fields so files written by any Tri-Target writer round-trip cleanly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryEntry {
    pub id: String,
    #[serde(default, alias = "remoteId", skip_serializing_if = "Option::is_none")]
    pub remote_id: Option<String>,
    #[serde(
        default,
        alias = "localNotebookId",
        skip_serializing_if = "Option::is_none"
    )]
    pub local_notebook_id: Option<String>,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub topics: Vec<String>,
    #[serde(default, alias = "useCases")]
    pub use_cases: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(
        default = "default_profile_slug",
        alias = "accountProfile",
        alias = "profile"
    )]
    pub account_profile: String,
    #[serde(default, alias = "useCount")]
    pub use_count: u64,
    #[serde(default = "default_timestamp", alias = "addedAt")]
    pub added_at: String,
    #[serde(default = "default_timestamp", alias = "lastUsed")]
    pub last_used: String,
    #[serde(
        default,
        alias = "syncWatermark",
        skip_serializing_if = "Option::is_none"
    )]
    pub sync_watermark: Option<String>,
}

fn default_profile_slug() -> String {
    "default".to_string()
}

fn default_timestamp() -> String {
    Utc::now().to_rfc3339()
}

fn default_registry_version() -> String {
    REGISTRY_SCHEMA_VERSION.to_string()
}

/// Accept `"1.0.0"`, `1`, `1.0`, or `null` for the registry `version` field.
fn deserialize_lenient_version<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let raw = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(match raw {
        Some(serde_json::Value::String(s)) if !s.trim().is_empty() => s,
        Some(serde_json::Value::Number(n)) => n.to_string(),
        _ => REGISTRY_SCHEMA_VERSION.to_string(),
    })
}

/// On-disk JSON document persisted at `<home>/registry.json`.
///
/// Canonical write shape: `version`, `active_id`, `entries`, `last_modified` (snake_case).
/// Read aliases: `schemaVersion`, `activeId`, `active_notebook_id`, `activeNotebookId`,
/// `notebooks`, `updatedAt`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RegistryDocument {
    #[serde(
        default = "default_registry_version",
        alias = "schemaVersion",
        alias = "schema_version",
        deserialize_with = "deserialize_lenient_version"
    )]
    pub version: String,
    #[serde(
        default,
        alias = "activeId",
        alias = "active_notebook_id",
        alias = "activeNotebookId",
        skip_serializing_if = "Option::is_none"
    )]
    pub active_id: Option<String>,
    #[serde(
        default = "default_timestamp",
        alias = "lastModified",
        alias = "updatedAt",
        alias = "updated_at"
    )]
    pub last_modified: String,
    #[serde(default, alias = "notebooks")]
    pub entries: Vec<RegistryEntry>,
}

impl Default for RegistryDocument {
    fn default() -> Self {
        Self {
            version: REGISTRY_SCHEMA_VERSION.to_string(),
            active_id: None,
            last_modified: Utc::now().to_rfc3339(),
            entries: Vec::new(),
        }
    }
}

/// Input payload to register a new notebook in the curated library.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AddRegistryEntryInput {
    pub id: Option<String>,
    pub remote_id: Option<String>,
    pub local_notebook_id: Option<String>,
    pub url: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub topics: Vec<String>,
    #[serde(default)]
    pub use_cases: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub aliases: Vec<String>,
    pub account_profile: Option<String>,
}

/// Partial update payload for an existing curated registry entry.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct UpdateRegistryEntryInput {
    pub id: String,
    pub remote_id: Option<String>,
    pub local_notebook_id: Option<String>,
    pub url: Option<String>,
    pub name: Option<String>,
    pub description: Option<String>,
    pub topics: Option<Vec<String>>,
    pub use_cases: Option<Vec<String>>,
    pub tags: Option<Vec<String>>,
    pub aliases: Option<Vec<String>>,
    pub account_profile: Option<String>,
    pub sync_watermark: Option<String>,
}

/// Ranked search hit returned by [`CuratedRegistry::search_registry`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegistrySearchHit {
    pub entry: RegistryEntry,
    pub score: f64,
    pub matched_terms: Vec<String>,
}

/// Fast zero-allocation UUID validator (`8-4-4-4-12` hex) used to skip alias disk reads.
#[must_use]
pub fn is_uuid_fast(candidate: &str) -> bool {
    let b = candidate.trim().as_bytes();
    if b.len() != 36 {
        return false;
    }
    for (idx, &ch) in b.iter().enumerate() {
        match idx {
            8 | 13 | 18 | 23 => {
                if ch != b'-' {
                    return false;
                }
            }
            _ => {
                if !ch.is_ascii_hexdigit() {
                    return false;
                }
            }
        }
    }
    true
}

/// Persistent curated notebook registry manager (`<home>/registry.json`).
#[derive(Debug, Clone)]
pub struct CuratedRegistry {
    path: PathBuf,
}

impl CuratedRegistry {
    /// Open registry under `<HOME>/.omnia/notebooklm/registry.json` (or `override_home`).
    #[must_use]
    pub fn open(home_override: Option<&Path>) -> Self {
        let home = resolve_notebooklm_home(home_override);
        Self {
            path: home.join("registry.json"),
        }
    }

    #[must_use]
    pub fn from_path(path: PathBuf) -> Self {
        Self { path }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Load registry document from disk (returns empty default document if absent).
    pub fn load(&self) -> Result<RegistryDocument, NotebookError> {
        if !self.path.exists() {
            return Ok(RegistryDocument::default());
        }
        reject_symlink_or_reparse(&self.path)?;
        let raw = fs::read_to_string(&self.path)
            .map_err(|e| NotebookError::Io(format!("read {}: {e}", self.path.display())))?;
        let doc: RegistryDocument = serde_json::from_str(&raw)?;
        Ok(doc)
    }

    /// Atomically persist registry document to disk.
    pub fn save(&self, doc: &mut RegistryDocument) -> Result<(), NotebookError> {
        if let Some(parent) = self.path.parent() {
            reject_symlink_or_reparse(parent)?;
        }
        reject_symlink_or_reparse(&self.path)?;
        doc.last_modified = Utc::now().to_rfc3339();
        let body = serde_json::to_string_pretty(doc)? + "\n";
        atomic_write_bytes(&self.path, body.as_bytes())
    }

    /// Resolve a user-supplied notebook reference:
    /// - **UUID fast-path**: immediately returns `input` WITHOUT reading `registry.json` from disk!
    /// - Otherwise loads `registry.json` and matches by exact `id`, `alias`, or case-insensitive `name`,
    ///   returning `remote_id` if bound (or `entry.id` otherwise).
    pub fn resolve_id_or_alias(&self, input: &str) -> Result<String, NotebookError> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(NotebookError::InvalidInput(
                "notebook reference cannot be empty".to_string(),
            ));
        }
        // FAST PATH: UUID bypasses disk read completely!
        if is_uuid_fast(trimmed) {
            return Ok(trimmed.to_ascii_lowercase());
        }

        let doc = self.load()?;
        let lower = trimmed.to_ascii_lowercase();
        for entry in &doc.entries {
            if entry.id.eq_ignore_ascii_case(&lower)
                || entry.aliases.iter().any(|a| a.eq_ignore_ascii_case(&lower))
                || entry.name.eq_ignore_ascii_case(&lower)
            {
                return Ok(entry
                    .remote_id
                    .clone()
                    .unwrap_or_else(|| entry.id.clone()));
            }
        }
        Err(NotebookError::NotFound {
            entity: "registry_alias",
            id: trimmed.to_string(),
        })
    }

    /// Add a new curated notebook entry with automatic unique slug generation.
    pub fn add_entry(&self, input: AddRegistryEntryInput) -> Result<RegistryEntry, NotebookError> {
        let name = input.name.trim();
        if name.is_empty() {
            return Err(NotebookError::InvalidInput(
                "registry entry name cannot be empty".to_string(),
            ));
        }
        let mut doc = self.load()?;
        let id = match input.id.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            Some(explicit) => {
                if doc.entries.iter().any(|e| e.id.eq_ignore_ascii_case(explicit)) {
                    return Err(NotebookError::InvalidInput(format!(
                        "registry entry '{explicit}' already exists"
                    )));
                }
                explicit.to_string()
            }
            None => generate_unique_slug(name, &doc.entries),
        };
        let now = Utc::now().to_rfc3339();
        let url = input
            .url
            .filter(|u| !u.trim().is_empty())
            .or_else(|| {
                input
                    .remote_id
                    .as_deref()
                    .map(|rid| format!("{PERSONAL_BASE_URL}/notebook/{rid}"))
            })
            .unwrap_or_else(|| format!("{PERSONAL_BASE_URL}/notebook/{id}"));

        let entry = RegistryEntry {
            id: id.clone(),
            remote_id: input.remote_id,
            local_notebook_id: input.local_notebook_id,
            url,
            name: name.to_string(),
            description: input.description,
            topics: input.topics,
            use_cases: input.use_cases,
            tags: input.tags,
            aliases: input.aliases,
            account_profile: input
                .account_profile
                .filter(|p| !p.trim().is_empty())
                .unwrap_or_else(default_profile_slug),
            use_count: 0,
            added_at: now.clone(),
            last_used: now,
            sync_watermark: None,
        };
        doc.entries.push(entry.clone());
        if doc.active_id.is_none() {
            doc.active_id = Some(id);
        }
        self.save(&mut doc)?;
        Ok(entry)
    }

    /// Update fields on an existing registry entry.
    pub fn update_entry(
        &self,
        input: UpdateRegistryEntryInput,
    ) -> Result<RegistryEntry, NotebookError> {
        let mut doc = self.load()?;
        let entry = doc
            .entries
            .iter_mut()
            .find(|e| e.id == input.id)
            .ok_or_else(|| NotebookError::NotFound {
                entity: "registry_entry",
                id: input.id.clone(),
            })?;
        if let Some(v) = input.remote_id {
            entry.remote_id = Some(v);
        }
        if let Some(v) = input.local_notebook_id {
            entry.local_notebook_id = Some(v);
        }
        if let Some(v) = input.url {
            entry.url = v;
        }
        if let Some(v) = input.name {
            entry.name = v;
        }
        if let Some(v) = input.description {
            entry.description = v;
        }
        if let Some(v) = input.topics {
            entry.topics = v;
        }
        if let Some(v) = input.use_cases {
            entry.use_cases = v;
        }
        if let Some(v) = input.tags {
            entry.tags = v;
        }
        if let Some(v) = input.aliases {
            entry.aliases = v;
        }
        if let Some(v) = input.account_profile {
            entry.account_profile = v;
        }
        if let Some(v) = input.sync_watermark {
            entry.sync_watermark = Some(v);
        }
        let cloned = entry.clone();
        self.save(&mut doc)?;
        Ok(cloned)
    }

    /// Upsert a sync binding between a local Atelier notebook and a remote NotebookLM ID.
    pub fn upsert_sync_binding(
        &self,
        remote_id: &str,
        local_notebook_id: &str,
        name: &str,
        account_profile: &str,
        sync_watermark: &str,
    ) -> Result<RegistryEntry, NotebookError> {
        let mut doc = self.load()?;
        let now = Utc::now().to_rfc3339();
        if let Some(existing) = doc.entries.iter_mut().find(|e| {
            e.remote_id.as_deref() == Some(remote_id)
                || e.local_notebook_id.as_deref() == Some(local_notebook_id)
        }) {
            existing.remote_id = Some(remote_id.to_string());
            existing.local_notebook_id = Some(local_notebook_id.to_string());
            existing.sync_watermark = Some(sync_watermark.to_string());
            existing.last_used = now;
            let cloned = existing.clone();
            self.save(&mut doc)?;
            return Ok(cloned);
        }
        let id = generate_unique_slug(name, &doc.entries);
        let entry = RegistryEntry {
            id: id.clone(),
            remote_id: Some(remote_id.to_string()),
            local_notebook_id: Some(local_notebook_id.to_string()),
            url: format!("{PERSONAL_BASE_URL}/notebook/{remote_id}"),
            name: name.to_string(),
            description: String::new(),
            topics: Vec::new(),
            use_cases: Vec::new(),
            tags: vec!["synced".to_string()],
            aliases: Vec::new(),
            account_profile: account_profile.to_string(),
            use_count: 1,
            added_at: now.clone(),
            last_used: now,
            sync_watermark: Some(sync_watermark.to_string()),
        };
        doc.entries.push(entry.clone());
        if doc.active_id.is_none() {
            doc.active_id = Some(id);
        }
        self.save(&mut doc)?;
        Ok(entry)
    }

    /// Remove an entry by ID.
    pub fn remove_entry(&self, id: &str) -> Result<bool, NotebookError> {
        let mut doc = self.load()?;
        let before = doc.entries.len();
        doc.entries.retain(|e| e.id != id);
        if doc.entries.len() == before {
            return Ok(false);
        }
        if doc.active_id.as_deref() == Some(id) {
            doc.active_id = doc.entries.first().map(|e| e.id.clone());
        }
        self.save(&mut doc)?;
        Ok(true)
    }

    /// Select an entry as the active notebook and bump its `last_used` timestamp.
    pub fn select_active(&self, id: &str) -> Result<RegistryEntry, NotebookError> {
        let mut doc = self.load()?;
        let now = Utc::now().to_rfc3339();
        let entry = doc
            .entries
            .iter_mut()
            .find(|e| e.id == id || e.aliases.iter().any(|a| a.eq_ignore_ascii_case(id)))
            .ok_or_else(|| NotebookError::NotFound {
                entity: "registry_entry",
                id: id.to_string(),
            })?;
        entry.last_used = now;
        let active_id = entry.id.clone();
        let cloned = entry.clone();
        doc.active_id = Some(active_id);
        self.save(&mut doc)?;
        Ok(cloned)
    }

    /// Increment `use_count` and update `last_used`.
    pub fn record_use(&self, id: &str) -> Result<Option<RegistryEntry>, NotebookError> {
        let mut doc = self.load()?;
        let Some(entry) = doc.entries.iter_mut().find(|e| {
            e.id == id || e.remote_id.as_deref() == Some(id)
        }) else {
            return Ok(None);
        };
        entry.use_count = entry.use_count.saturating_add(1);
        entry.last_used = Utc::now().to_rfc3339();
        let cloned = entry.clone();
        self.save(&mut doc)?;
        Ok(Some(cloned))
    }

    /// Add or assign a human-friendly alias to an entry.
    pub fn set_alias(&self, id: &str, alias: &str) -> Result<RegistryEntry, NotebookError> {
        let clean = alias.trim();
        if clean.is_empty() {
            return Err(NotebookError::InvalidInput(
                "alias cannot be empty".to_string(),
            ));
        }
        let mut doc = self.load()?;
        // Remove conflicting alias from other entries
        for e in &mut doc.entries {
            if e.id != id {
                e.aliases.retain(|a| !a.eq_ignore_ascii_case(clean));
            }
        }
        let entry = doc
            .entries
            .iter_mut()
            .find(|e| e.id == id || e.remote_id.as_deref() == Some(id))
            .ok_or_else(|| NotebookError::NotFound {
                entity: "registry_entry",
                id: id.to_string(),
            })?;
        if !entry.aliases.iter().any(|a| a.eq_ignore_ascii_case(clean)) {
            entry.aliases.push(clean.to_string());
        }
        let cloned = entry.clone();
        self.save(&mut doc)?;
        Ok(cloned)
    }

    /// Smart Reciprocal Rank Fusion (RRF) + weighted bilingual Vietnamese/English keyword search
    /// across `id`, `aliases`, `name`, `topics`, `tags`, `use_cases`, and `description`.
    pub fn search_registry(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<RegistrySearchHit>, NotebookError> {
        let doc = self.load()?;
        Ok(search_registry_entries(&doc.entries, query, limit))
    }
}

/// Pure RRF + weighted keyword scoring function over a slice of [`RegistryEntry`].
#[must_use]
pub fn search_registry_entries(
    entries: &[RegistryEntry],
    query: &str,
    limit: usize,
) -> Vec<RegistrySearchHit> {
    if entries.is_empty() || limit == 0 {
        return Vec::new();
    }
    let folded_q = fold_vietnamese_ascii(query.trim()).to_ascii_lowercase();
    let tokens: Vec<String> = folded_q
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect();

    if tokens.is_empty() {
        let mut by_usage: Vec<RegistrySearchHit> = entries
            .iter()
            .map(|e| RegistrySearchHit {
                entry: e.clone(),
                score: e.use_count as f64,
                matched_terms: Vec::new(),
            })
            .collect();
        by_usage.sort_by(|a, b| {
            b.entry
                .use_count
                .cmp(&a.entry.use_count)
                .then_with(|| b.entry.last_used.cmp(&a.entry.last_used))
        });
        by_usage.truncate(limit);
        return by_usage;
    }

    // Signal 1: Weighted field keyword score
    let mut lexical: Vec<(usize, f64, Vec<String>)> = Vec::new();
    for (idx, entry) in entries.iter().enumerate() {
        let id_f = fold_vietnamese_ascii(&entry.id).to_ascii_lowercase();
        let name_f = fold_vietnamese_ascii(&entry.name).to_ascii_lowercase();
        let desc_f = fold_vietnamese_ascii(&entry.description).to_ascii_lowercase();
        let topics_f: Vec<String> = entry
            .topics
            .iter()
            .map(|s| fold_vietnamese_ascii(s).to_ascii_lowercase())
            .collect();
        let tags_f: Vec<String> = entry
            .tags
            .iter()
            .map(|s| fold_vietnamese_ascii(s).to_ascii_lowercase())
            .collect();
        let aliases_f: Vec<String> = entry
            .aliases
            .iter()
            .map(|s| fold_vietnamese_ascii(s).to_ascii_lowercase())
            .collect();
        let cases_f: Vec<String> = entry
            .use_cases
            .iter()
            .map(|s| fold_vietnamese_ascii(s).to_ascii_lowercase())
            .collect();

        let mut kw_score = 0.0_f64;
        let mut matched = BTreeSet::new();

        // Exact phrase/alias bonus
        if id_f == folded_q || aliases_f.iter().any(|a| a == &folded_q) || name_f == folded_q {
            kw_score += 20.0;
            matched.insert(folded_q.clone());
        }

        for tok in &tokens {
            let mut hit = false;
            if id_f.contains(tok) || aliases_f.iter().any(|a| a.contains(tok)) {
                kw_score += 6.0;
                hit = true;
            }
            if name_f.contains(tok) {
                kw_score += 5.0;
                hit = true;
            }
            if topics_f.iter().any(|t| t.contains(tok)) {
                kw_score += 4.0;
                hit = true;
            }
            if tags_f.iter().any(|t| t.contains(tok)) {
                kw_score += 3.5;
                hit = true;
            }
            if cases_f.iter().any(|c| c.contains(tok)) {
                kw_score += 2.5;
                hit = true;
            }
            if desc_f.contains(tok) {
                kw_score += 1.5;
                hit = true;
            }
            if hit {
                matched.insert(tok.clone());
            }
        }

        if kw_score > 0.0 {
            lexical.push((idx, kw_score, matched.into_iter().collect()));
        }
    }

    if lexical.is_empty() {
        return Vec::new();
    }

    lexical.sort_by(|a, b| b.1.total_cmp(&a.1));

    // Signal 2: Usage frequency + recency rank among matching candidates
    let mut usage_order: Vec<usize> = lexical.iter().map(|(idx, _, _)| *idx).collect();
    usage_order.sort_by(|&a, &b| {
        entries[b]
            .use_count
            .cmp(&entries[a].use_count)
            .then_with(|| entries[b].last_used.cmp(&entries[a].last_used))
    });

    // RRF blend (`k = 60`, lexical weighted 0.8 + usage recency 0.2, plus direct score tie-break)
    let mut rrf_scores: BTreeMap<usize, f64> = BTreeMap::new();
    let mut matched_map: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for (rank, (idx, kw_score, terms)) in lexical.into_iter().enumerate() {
        let rrf = 0.8 / (60.0 + (rank as f64) + 1.0) + (kw_score / 1000.0);
        *rrf_scores.entry(idx).or_insert(0.0) += rrf;
        matched_map.insert(idx, terms);
    }
    for (rank, idx) in usage_order.into_iter().enumerate() {
        let rrf = 0.2 / (60.0 + (rank as f64) + 1.0);
        *rrf_scores.entry(idx).or_insert(0.0) += rrf;
    }

    let mut results: Vec<RegistrySearchHit> = rrf_scores
        .into_iter()
        .map(|(idx, score)| RegistrySearchHit {
            entry: entries[idx].clone(),
            score,
            matched_terms: matched_map.remove(&idx).unwrap_or_default(),
        })
        .collect();
    results.sort_by(|a, b| b.score.total_cmp(&a.score));
    results.truncate(limit);
    results
}

fn generate_unique_slug(name: &str, existing: &[RegistryEntry]) -> String {
    let folded = fold_vietnamese_ascii(name).to_ascii_lowercase();
    let mut slug = String::new();
    let mut prev_dash = true;
    for ch in folded.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch);
            prev_dash = false;
        } else if !prev_dash {
            slug.push('-');
            prev_dash = true;
        }
        if slug.len() >= 30 {
            break;
        }
    }
    let base = slug.trim_matches('-');
    let base = if base.is_empty() { "notebook" } else { base };
    let mut candidate = base.to_string();
    let mut counter = 1u32;
    while existing.iter().any(|e| e.id.eq_ignore_ascii_case(&candidate)) {
        candidate = format!("{base}-{counter}");
        counter += 1;
    }
    candidate
}

// =============================================================================
// MCP Tool Profile Filtering (`Minimal` / `Standard` / `Full`)
// =============================================================================

/// Context-budget profile controlling which NotebookLM actions/tools are exposed & executable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolProfile {
    Minimal,
    Standard,
    #[default]
    Full,
}

impl ToolProfile {
    pub fn parse_strict(raw: &str) -> Result<Self, NotebookError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "minimal" => Ok(Self::Minimal),
            "standard" => Ok(Self::Standard),
            "full" => Ok(Self::Full),
            other => Err(NotebookError::InvalidInput(format!(
                "invalid tool profile '{other}'; expected minimal, standard, or full"
            ))),
        }
    }

    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Minimal => "minimal",
            Self::Standard => "standard",
            Self::Full => "full",
        }
    }
}

/// Canonical Unified allowlist of read-only / core actions permitted under `ToolProfile::Minimal`.
pub const MINIMAL_PROFILE_ACTIONS: &[&str] = &[
    "status",
    "get_health",
    "doctor",
    "auth_doctor",
    "quota",
    "usage",
    "profile",
    "profiles",
    "ask",
    "ask_question",
    "query",
    "notebook_query",
    "list",
    "notebook_list",
    "list_notebooks",
    "get",
    "notebook_get",
    "get_notebook",
    "registry",
    "registry_list",
    "registry_select",
    "select_notebook",
    "alias_resolve",
    "search",
    "registry_search",
    "source_search",
    "rpc_catalog",
    "import_to_vault",
    "sync_vault",
    "dossier",
    "render_dossier",
];

/// Canonical Unified allowlist of actions permitted under `ToolProfile::Standard`
/// (Minimal + interactive auth + local registry/alias/override + all cloud read-inspection;
/// cloud writes, studio/research mutations, sync push/pull, batch/pipeline, sharing mutations,
/// and deletes remain `ToolProfile::Full`-only).
pub const STANDARD_PROFILE_ACTIONS: &[&str] = &[
    // All Minimal actions
    "status",
    "get_health",
    "doctor",
    "auth_doctor",
    "quota",
    "usage",
    "profile",
    "profiles",
    "ask",
    "ask_question",
    "query",
    "notebook_query",
    "list",
    "notebook_list",
    "list_notebooks",
    "get",
    "notebook_get",
    "get_notebook",
    "registry",
    "registry_list",
    "registry_select",
    "select_notebook",
    "alias_resolve",
    "search",
    "registry_search",
    "source_search",
    "rpc_catalog",
    "import_to_vault",
    "sync_vault",
    "dossier",
    "render_dossier",
    // Standard additions
    "auth",
    "auth_status",
    "auth_login",
    "setup_auth",
    "auth_refresh",
    "notebook_describe",
    "registry_add",
    "registry_upsert",
    "registry_update",
    "registry_remove",
    "registry_delete",
    "alias_set",
    "search_notebooks",
    "sources",
    "source_list",
    "source_get",
    "source_list_drive",
    "source_content",
    "source_fulltext",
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
];

/// Policy evaluator filtering MCP tools/actions consistently at both discovery and execution time.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolProfileFilter {
    pub profile: ToolProfile,
    pub disabled_actions: BTreeSet<String>,
}

impl ToolProfileFilter {
    #[must_use]
    pub fn new(profile: ToolProfile, disabled: impl IntoIterator<Item = String>) -> Self {
        Self {
            profile,
            disabled_actions: disabled
                .into_iter()
                .map(|s| s.trim().to_ascii_lowercase())
                .filter(|s| !s.is_empty())
                .collect(),
        }
    }

    /// Resolve effective filter from `NOTEBOOKLM_PROFILE` and `NOTEBOOKLM_DISABLED_TOOLS` env vars.
    #[must_use]
    pub fn from_env() -> Self {
        let profile = std::env::var(ENV_TOOL_PROFILE)
            .ok()
            .and_then(|v| ToolProfile::parse_strict(&v).ok())
            .unwrap_or(ToolProfile::Full);
        let disabled = std::env::var(ENV_DISABLED_TOOLS)
            .ok()
            .map(|raw| {
                raw.split(',')
                    .map(|s| s.trim().to_ascii_lowercase())
                    .filter(|s| !s.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        Self {
            profile,
            disabled_actions: disabled,
        }
    }

    /// Returns `true` if `action` is permitted under this profile and not explicitly disabled.
    #[must_use]
    pub fn allows(&self, action: &str) -> bool {
        let norm = action.trim().to_ascii_lowercase();
        if norm.is_empty() || self.disabled_actions.contains(&norm) {
            return false;
        }
        match self.profile {
            ToolProfile::Full => true,
            ToolProfile::Minimal => MINIMAL_PROFILE_ACTIONS.contains(&norm.as_str()),
            ToolProfile::Standard => STANDARD_PROFILE_ACTIONS.contains(&norm.as_str()),
        }
    }

    /// Enforce profile authorization at execution time, returning `TOOL_PROFILE_BLOCKED` on denial.
    pub fn require_allowed(&self, action: &str) -> Result<(), NotebookError> {
        if self.allows(action) {
            return Ok(());
        }
        Err(NotebookError::PolicyBlocked {
            code: "TOOL_PROFILE_BLOCKED",
            reason: format!(
                "action '{action}' is blocked by active tool profile '{}' or disabled list",
                self.profile.as_str()
            ),
        })
    }

    /// Filter a list of candidate action/tool names.
    #[must_use]
    pub fn filter_names<'a>(&self, names: &'a [&'a str]) -> Vec<&'a str> {
        names.iter().copied().filter(|n| self.allows(n)).collect()
    }
}
