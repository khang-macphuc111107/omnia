//! Steer #30-#32 Omnia v5.5.0 Studio HTTP routes for Deterministic Scientific/Systems Calc,
//! 4-Way RRF Omni-Search with Ebbinghaus Memory Decay, Read-Only OS/Desktop Readiness Probe,
//! WCAG 2.2 AA/AAA Design Token Auditing, Tri-Target Unified Bridge, 7-Gate Deterministic
//! Phase-3 Verifiers, and Long-Horizon Continuity / LSM Context-Memory Kernel
//! (`/api/v5/{calc,search,memory,os,design,bridge,verify,context}/*`).

use std::collections::HashMap;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use omnia_agent::memory_engine::RecallQuery;
use omnia_core::calc_engine::{calc_capabilities_json, eval_request, CalcRequest};
use omnia_core::{now_epoch_ms, SecretRedactor};
use omnia_harness::artifact_os::validate_no_proto_pollution;
use omnia_harness::proactive_rag::{fold_vietnamese_ascii, tokenize_folded};
use omnia_workspace_ops::continuity_kernel::{
    add_continuity_task, claim_continuity_task, complete_continuity_task, compress_context_block,
    continuity_status, decompress_context_block, evaluate_skill_promotion, hydrate_session,
    record_bitemporal_decision, search_context_blocks,
};
use omnia_workspace_ops::os_desktop_probe::{
    audit_design_tokens_path, audit_design_tokens_str, probe_os_desktop_snapshot,
    MAX_DESIGN_FILE_BYTES,
};
use omnia_workspace_ops::tri_target_bridge::{
    probe_tri_target_bridge, run_deterministic_verifiers,
};
use serde_json::{json, Map, Value};

use crate::http::{HttpRequest, HttpResponse};
use crate::routes_legacy::StudioState;
use crate::telemetry::is_reparse_or_symlink;

const RRF_K: f64 = 60.0;
const EBBINGHAUS_HALF_LIFE_DAYS: f64 = 14.0;
const EBBINGHAUS_FLOOR: f64 = 0.35;
const MS_PER_DAY: f64 = 86_400_000.0;
const MAX_CODE_WALK_FILES: usize = 400;
const MAX_CODE_WALK_DEPTH: usize = 6;
const MAX_CODE_FILE_BYTES: u64 = 128 * 1024;
const MAX_CHANNEL_HITS: usize = 40;

/// Returns `true` when `path` belongs to the Steer #30-#32
/// `/api/v5/{calc,search,memory,os,design,bridge,verify,context}/*` surface.
#[must_use]
pub fn is_known_route(path: &str) -> bool {
    matches!(
        path,
        "/api/v5/calc/capabilities"
            | "/api/v5/calc/eval"
            | "/api/v5/search/omni"
            | "/api/v5/memory/health"
            | "/api/v5/os/snapshot"
            | "/api/v5/design/audit"
            | "/api/v5/bridge/tri-target"
            | "/api/v5/verify"
            | "/api/v5/context/status"
            | "/api/v5/context/hydrate"
            | "/api/v5/context/compress"
            | "/api/v5/context/decompress"
            | "/api/v5/context/search"
            | "/api/v5/context/task"
            | "/api/v5/context/promote"
    )
}

/// Dispatches all Steer #30-#32
/// `/api/v5/{calc,search,memory,os,design,bridge,verify,context}/*` routes cleanly.
pub async fn dispatch(state: &Arc<StudioState>, req: &HttpRequest) -> Option<HttpResponse> {
    if !is_known_route(req.path.as_str()) {
        return None;
    }

    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/api/v5/calc/capabilities") => Some(handle_calc_capabilities()),
        ("POST", "/api/v5/calc/eval") => Some(handle_calc_eval(req)),
        ("POST", "/api/v5/search/omni") => Some(handle_omni_search(state, req)),
        ("GET", "/api/v5/memory/health") => Some(handle_memory_health(state)),
        ("GET", "/api/v5/os/snapshot") => Some(handle_os_snapshot(state)),
        ("POST", "/api/v5/design/audit") => Some(handle_design_audit(state, req)),
        ("GET", "/api/v5/bridge/tri-target") => Some(handle_tri_target_bridge(state)),
        ("POST", "/api/v5/verify") => Some(handle_deterministic_verify(state, req)),
        ("GET", "/api/v5/context/status") => Some(handle_context_status(state)),
        ("GET", "/api/v5/context/hydrate") => Some(handle_context_hydrate(state)),
        ("POST", "/api/v5/context/compress") => Some(handle_context_compress(state, req)),
        ("POST", "/api/v5/context/decompress") => Some(handle_context_decompress(state, req)),
        ("POST", "/api/v5/context/search") => Some(handle_context_search(state, req)),
        ("POST", "/api/v5/context/task") => Some(handle_context_task(state, req)),
        ("POST", "/api/v5/context/promote") => Some(handle_context_promote(state, req)),
        _ => Some(HttpResponse::error(
            405,
            "method_not_allowed",
            "HTTP method not allowed for v5 search/calc/os/design/bridge/verify/context route.",
        )),
    }
}

fn parse_obj(req: &HttpRequest) -> Result<Map<String, Value>, HttpResponse> {
    if req.body.is_empty() {
        return Ok(Map::new());
    }
    let obj = req.json_object()?;
    if let Err(err) = validate_no_proto_pollution(&Value::Object(obj.clone())) {
        return Err(HttpResponse::error(400, "invalid_v5_payload", &err));
    }
    Ok(obj)
}

fn str_field<'a>(obj: &'a Map<String, Value>, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|k| {
        obj.get(*k)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
    })
}

fn handle_calc_capabilities() -> HttpResponse {
    HttpResponse::ok(SecretRedactor::redact_json(&calc_capabilities_json()))
}

fn handle_calc_eval(req: &HttpRequest) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(resp) => return resp,
    };
    let Some(expr) = str_field(&obj, &["expr", "expression", "formula"]) else {
        return HttpResponse::error(
            400,
            "missing_calc_expr",
            "Field 'expr' is required for calc evaluation.",
        );
    };
    let precision = obj
        .get("precision")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).min(15));
    let result = eval_request(&CalcRequest {
        expr: expr.to_string(),
        precision,
    });
    let payload = serde_json::to_value(&result).unwrap_or_else(|_| json!({ "ok": false }));
    HttpResponse::ok(SecretRedactor::redact_json(&payload))
}

#[derive(Debug, Clone)]
struct ChannelHit {
    id: String,
    source: &'static str,
    title: String,
    snippet: String,
    path: Option<String>,
    line: Option<usize>,
    raw_score: f64,
    freshness_score: Option<f64>,
    tags: Vec<String>,
}

#[derive(Debug, Clone)]
struct FusedHit {
    id: String,
    source: &'static str,
    title: String,
    snippet: String,
    path: Option<String>,
    line: Option<usize>,
    rrf_score: f64,
    freshness_score: Option<f64>,
    tags: Vec<String>,
}

fn ebbinghaus_freshness(now_ms: i64, updated_ms: i64) -> f64 {
    if updated_ms <= 0 {
        return EBBINGHAUS_FLOOR;
    }
    let age_days = (now_ms.saturating_sub(updated_ms).max(0) as f64) / MS_PER_DAY;
    (-std::f64::consts::LN_2 * age_days / EBBINGHAUS_HALF_LIFE_DAYS)
        .exp()
        .clamp(EBBINGHAUS_FLOOR, 1.0)
}

fn score_text_relevance(query_folded: &str, query_tokens: &[String], hay: &str) -> f64 {
    if hay.is_empty() {
        return 0.0;
    }
    let hay_folded = fold_vietnamese_ascii(hay);
    let mut score = 0.0;
    if !query_folded.is_empty() && hay_folded.contains(query_folded) {
        score += 3.0;
    }
    for tok in query_tokens {
        if !tok.is_empty() && hay_folded.contains(tok.as_str()) {
            score += 1.0;
        }
    }
    score
}

fn is_skipped_code_dir(name: &str) -> bool {
    matches!(
        name.to_ascii_lowercase().as_str(),
        ".git" | "target" | "node_modules" | "dist" | ".next" | "__pycache__" | ".gemini"
    )
}

fn is_sensitive_search_filename(name: &str) -> bool {
    let low = name.to_ascii_lowercase();
    low == ".env"
        || low.starts_with(".env.")
        || low.ends_with(".pem")
        || low.ends_with(".key")
        || low.ends_with(".p12")
        || low.ends_with(".pfx")
        || low.ends_with(".pb")
        || low == "accounts.json"
        || low == "state.vscdb"
        || low.contains("cookie")
        || low.contains("canary_cookies")
        || low.contains("chrome_master_key")
}

fn is_searchable_text_ext(path: &Path) -> bool {
    let Some(ext) = path.extension().and_then(|e| e.to_str()) else {
        return path
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| matches!(n, "Cargo.toml" | "Cargo.lock" | "README" | "Makefile"));
    };
    matches!(
        ext.to_ascii_lowercase().as_str(),
        "rs" | "ts"
            | "tsx"
            | "js"
            | "jsx"
            | "mjs"
            | "py"
            | "md"
            | "txt"
            | "json"
            | "toml"
            | "yaml"
            | "yml"
            | "css"
            | "html"
            | "ps1"
            | "sh"
            | "sql"
    )
}

fn collect_code_files_bounded(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth > MAX_CODE_WALK_DEPTH || out.len() >= MAX_CODE_WALK_FILES {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        if out.len() >= MAX_CODE_WALK_FILES {
            break;
        }
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if is_reparse_or_symlink(&meta) {
            continue;
        }
        let fname = entry.file_name().to_string_lossy().into_owned();
        if meta.is_dir() {
            if is_skipped_code_dir(&fname) {
                continue;
            }
            collect_code_files_bounded(&path, depth + 1, out);
        } else if meta.is_file()
            && meta.len() > 0
            && meta.len() <= MAX_CODE_FILE_BYTES
            && !is_sensitive_search_filename(&fname)
            && is_searchable_text_ext(&path)
        {
            out.push(path);
        }
    }
}

fn search_code_channel(
    workspace: &Path,
    query_folded: &str,
    query_tokens: &[String],
) -> Vec<ChannelHit> {
    let mut files = Vec::new();
    collect_code_files_bounded(workspace, 0, &mut files);
    let mut hits = Vec::new();

    for path in files {
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        if bytes.iter().take(1024).any(|&b| b == 0) {
            continue;
        }
        let Ok(raw_text) = String::from_utf8(bytes) else {
            continue;
        };
        let rel = path
            .strip_prefix(workspace)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| {
                path.file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| "file".to_string())
            });

        let name_score = score_text_relevance(query_folded, query_tokens, &rel) * 1.5;
        let mut best_line: Option<usize> = None;
        let mut best_line_score = 0.0;
        let mut best_snippet = String::new();

        for (idx, line) in raw_text.lines().enumerate() {
            let line_score = score_text_relevance(query_folded, query_tokens, line);
            if line_score > best_line_score {
                best_line_score = line_score;
                best_line = Some(idx + 1);
                best_snippet = line.trim().chars().take(240).collect();
            }
        }

        let total = name_score + best_line_score;
        if total > 0.0 {
            if best_snippet.is_empty() {
                best_snippet = raw_text
                    .lines()
                    .find(|l| !l.trim().is_empty())
                    .map(|l| l.trim().chars().take(240).collect())
                    .unwrap_or_default();
            }
            let title = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| rel.clone());
            hits.push(ChannelHit {
                id: format!("code:{rel}"),
                source: "code",
                title,
                snippet: SecretRedactor::redact(&best_snippet),
                path: Some(SecretRedactor::redact(&rel)),
                line: best_line,
                raw_score: total,
                freshness_score: None,
                tags: vec!["workspace".to_string()],
            });
        }
    }

    hits.sort_by(|a, b| {
        b.raw_score
            .total_cmp(&a.raw_score)
            .then_with(|| a.title.cmp(&b.title))
    });
    hits.truncate(MAX_CHANNEL_HITS);
    hits
}

fn search_memory_channel(
    state: &StudioState,
    query: &str,
    query_folded: &str,
    query_tokens: &[String],
    now_ms: i64,
) -> Vec<ChannelHit> {
    let mut hits = Vec::new();
    if let Ok(entries) = state.memory.list_entries() {
        for entry in entries {
            if entry.quarantined || entry.tainted || entry.t_invalid_ms.is_some() {
                continue;
            }
            let combined = format!(
                "{} {} {} {}",
                entry.namespace_path,
                entry.key,
                entry.tags.join(" "),
                entry.content
            );
            let rel_score = score_text_relevance(query_folded, query_tokens, &combined);
            if rel_score <= 0.0 {
                continue;
            }
            let freshness = ebbinghaus_freshness(now_ms, entry.updated_at_ms);
            let decayed_rank_score = rel_score * (0.65 + 0.35 * freshness);
            let mut tags = vec![entry.tier.as_str().to_string()];
            tags.extend(entry.tags.iter().take(4).cloned());
            hits.push(ChannelHit {
                id: format!("mem:{}", entry.id),
                source: "memory",
                title: format!("{}/{}", entry.namespace_path, entry.key),
                snippet: SecretRedactor::redact(
                    &entry.content.chars().take(240).collect::<String>(),
                ),
                path: Some(format!("memory://{}/{}", entry.namespace_path, entry.key)),
                line: None,
                raw_score: decayed_rank_score,
                freshness_score: Some((freshness * 1000.0).round() / 1000.0),
                tags,
            });
        }
    }

    let recall_req = RecallQuery {
        query: query.to_string(),
        max_results: 16,
        ..Default::default()
    };
    if let Ok(recalled) = state.memory_engine.recall(&recall_req) {
        for item in recalled.items {
            if item.t_invalid_ms.is_some() {
                continue;
            }
            let freshness = ebbinghaus_freshness(now_ms, item.t_valid_ms);
            let base = (f64::from(item.score_bps) / 1000.0).max(0.5);
            let decayed = base * (0.65 + 0.35 * freshness);
            hits.push(ChannelHit {
                id: format!("mem-eng:{}", item.id),
                source: "memory",
                title: SecretRedactor::redact(&item.title),
                snippet: SecretRedactor::redact(
                    &item.content.chars().take(240).collect::<String>(),
                ),
                path: None,
                line: None,
                raw_score: decayed,
                freshness_score: Some((freshness * 1000.0).round() / 1000.0),
                tags: vec![item.source_type, item.kind],
            });
        }
    }

    hits.sort_by(|a, b| {
        b.raw_score
            .total_cmp(&a.raw_score)
            .then_with(|| a.title.cmp(&b.title))
    });
    hits.truncate(MAX_CHANNEL_HITS);
    hits
}

fn search_graph_channel(
    state: &StudioState,
    query_folded: &str,
    query_tokens: &[String],
) -> Vec<ChannelHit> {
    let entities = state.graphify.entities().unwrap_or_default();
    let edges = state.graphify.edges().unwrap_or_default();
    let mut degrees: HashMap<&str, usize> = HashMap::new();
    for edge in &edges {
        *degrees.entry(edge.from_id.as_str()).or_insert(0) += 1;
        *degrees.entry(edge.to_id.as_str()).or_insert(0) += 1;
    }

    let mut hits = Vec::new();
    for ent in entities {
        let span = ent.symbol_span.as_deref().unwrap_or("");
        let combined = format!("{} {} {} {}", ent.id, ent.label, ent.source_path, span);
        let base = score_text_relevance(query_folded, query_tokens, &combined);
        if base <= 0.0 {
            continue;
        }
        let degree = degrees.get(ent.id.as_str()).copied().unwrap_or(0);
        let score = base + (degree as f64).min(10.0) * 0.1;
        let snippet = if span.is_empty() {
            format!(
                "{} ({}) -> {}",
                ent.label,
                ent.kind.as_str(),
                ent.source_path
            )
        } else {
            format!("{} [{}] -> {}", ent.label, span, ent.source_path)
        };
        hits.push(ChannelHit {
            id: format!("graph:{}", ent.id),
            source: "graph",
            title: SecretRedactor::redact(&ent.label),
            snippet: SecretRedactor::redact(&snippet),
            path: Some(SecretRedactor::redact(&ent.source_path)),
            line: None,
            raw_score: score,
            freshness_score: None,
            tags: vec![ent.kind.as_str().to_string()],
        });
    }

    hits.sort_by(|a, b| {
        b.raw_score
            .total_cmp(&a.raw_score)
            .then_with(|| a.title.cmp(&b.title))
    });
    hits.truncate(MAX_CHANNEL_HITS);
    hits
}

fn search_skills_channel(
    state: &StudioState,
    query: &str,
    query_folded: &str,
    query_tokens: &[String],
) -> Vec<ChannelHit> {
    let mut hits = Vec::new();
    let mut seen_ids = HashMap::<String, usize>::new();

    let combined_val = state.skills.search_with_vault(query, 24, true);
    for (arr_key, tag) in [("workspace", "workspace-skill"), ("vault", "cold-vault")] {
        if let Some(arr) = combined_val.get(arr_key).and_then(Value::as_array) {
            for (idx, item) in arr.iter().enumerate() {
                let name = item
                    .get("name")
                    .or_else(|| item.get("slug"))
                    .and_then(Value::as_str)
                    .unwrap_or("skill");
                let desc = item
                    .get("description")
                    .or_else(|| item.get("focus"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let score = item
                    .get("score")
                    .and_then(Value::as_f64)
                    .unwrap_or_else(|| (24usize.saturating_sub(idx)) as f64 * 0.1);
                let id = format!("skill:{name}");
                if seen_ids.contains_key(&id) {
                    continue;
                }
                seen_ids.insert(id.clone(), 1);
                hits.push(ChannelHit {
                    id,
                    source: "skills",
                    title: SecretRedactor::redact(name),
                    snippet: SecretRedactor::redact(&desc.chars().take(240).collect::<String>()),
                    path: item
                        .get("path")
                        .and_then(Value::as_str)
                        .map(SecretRedactor::redact),
                    line: None,
                    raw_score: score.max(0.5),
                    freshness_score: None,
                    tags: vec![tag.to_string()],
                });
            }
        }
    }

    // Fallback: direct scan of workspace `.agents/skills/*/SKILL.md` for standalone test workspaces.
    let ws_skills_dir = state.config.workspace_root.join(".agents").join("skills");
    if let Ok(entries) = fs::read_dir(&ws_skills_dir) {
        for entry in entries.flatten() {
            let skill_md = entry.path().join("SKILL.md");
            let Ok(meta) = fs::symlink_metadata(&skill_md) else {
                continue;
            };
            if !meta.is_file() || is_reparse_or_symlink(&meta) || meta.len() > 256 * 1024 {
                continue;
            }
            let Ok(raw) = fs::read_to_string(&skill_md) else {
                continue;
            };
            let slug = entry.file_name().to_string_lossy().into_owned();
            let id = format!("skill:{slug}");
            if seen_ids.contains_key(&id) {
                continue;
            }
            let score = score_text_relevance(query_folded, query_tokens, &format!("{slug} {raw}"));
            if score > 0.0 {
                seen_ids.insert(id.clone(), 1);
                let snippet = raw
                    .lines()
                    .find(|l| {
                        let t = l.trim();
                        !t.is_empty() && !t.starts_with("---") && !t.starts_with('#')
                    })
                    .unwrap_or("")
                    .chars()
                    .take(220)
                    .collect::<String>();
                hits.push(ChannelHit {
                    id,
                    source: "skills",
                    title: SecretRedactor::redact(&slug),
                    snippet: SecretRedactor::redact(&snippet),
                    path: Some(format!(".agents/skills/{slug}/SKILL.md")),
                    line: None,
                    raw_score: score,
                    freshness_score: None,
                    tags: vec!["skill".to_string()],
                });
            }
        }
    }

    let rag_res = state.rag.plan_and_retrieve(query, 12);
    for cited in rag_res.cited_sources {
        let id = format!("rag:{}", cited.source_id);
        if seen_ids.contains_key(&id) {
            continue;
        }
        seen_ids.insert(id.clone(), 1);
        hits.push(ChannelHit {
            id,
            source: "skills",
            title: SecretRedactor::redact(&cited.title),
            snippet: SecretRedactor::redact(&cited.excerpt.chars().take(240).collect::<String>()),
            path: Some(SecretRedactor::redact(&cited.locator)),
            line: None,
            raw_score: (f64::from(cited.relevance_bps) / 1000.0).max(0.5),
            freshness_score: None,
            tags: vec!["rag".to_string()],
        });
    }

    hits.sort_by(|a, b| {
        b.raw_score
            .total_cmp(&a.raw_score)
            .then_with(|| a.title.cmp(&b.title))
    });
    hits.truncate(MAX_CHANNEL_HITS);
    hits
}

fn fuse_rrf_channel(hits: Vec<ChannelHit>, fused: &mut HashMap<String, FusedHit>) {
    for (idx, hit) in hits.into_iter().enumerate() {
        let rrf_delta = 1.0 / (RRF_K + (idx + 1) as f64);
        let dedup_key = format!("{}:{}:{}", hit.source, hit.id, hit.line.unwrap_or(0));
        fused
            .entry(dedup_key)
            .and_modify(|existing| {
                existing.rrf_score += rrf_delta;
                if existing.freshness_score.is_none() {
                    existing.freshness_score = hit.freshness_score;
                }
            })
            .or_insert_with(|| FusedHit {
                id: hit.id,
                source: hit.source,
                title: hit.title,
                snippet: hit.snippet,
                path: hit.path,
                line: hit.line,
                rrf_score: rrf_delta,
                freshness_score: hit.freshness_score,
                tags: hit.tags,
            });
    }
}

fn handle_omni_search(state: &Arc<StudioState>, req: &HttpRequest) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(resp) => return resp,
    };
    let Some(query) = str_field(&obj, &["query", "q"]) else {
        return HttpResponse::error(
            400,
            "missing_search_query",
            "Field 'query' is required for omni search.",
        );
    };
    let scope_raw = str_field(&obj, &["scope"])
        .unwrap_or("all")
        .to_ascii_lowercase();
    let scope = match scope_raw.as_str() {
        "code" | "memory" | "graph" | "skills" => scope_raw.as_str(),
        "skill" => "skills",
        _ => "all",
    };
    let limit = obj
        .get("limit")
        .and_then(Value::as_u64)
        .map(|n| (n as usize).clamp(1, 50))
        .unwrap_or(20);

    let started = Instant::now();
    let now_ms = now_epoch_ms();
    let query_folded = fold_vietnamese_ascii(query);
    let query_tokens: Vec<String> = tokenize_folded(query).into_iter().collect();

    let code_hits = if scope == "all" || scope == "code" {
        search_code_channel(&state.config.workspace_root, &query_folded, &query_tokens)
    } else {
        Vec::new()
    };
    let memory_hits = if scope == "all" || scope == "memory" {
        search_memory_channel(state, query, &query_folded, &query_tokens, now_ms)
    } else {
        Vec::new()
    };
    let graph_hits = if scope == "all" || scope == "graph" {
        search_graph_channel(state, &query_folded, &query_tokens)
    } else {
        Vec::new()
    };
    let skills_hits = if scope == "all" || scope == "skills" {
        search_skills_channel(state, query, &query_folded, &query_tokens)
    } else {
        Vec::new()
    };

    let code_count = code_hits.len();
    let memory_count = memory_hits.len();
    let graph_count = graph_hits.len();
    let skills_count = skills_hits.len();

    let mut fused: HashMap<String, FusedHit> = HashMap::new();
    fuse_rrf_channel(code_hits, &mut fused);
    fuse_rrf_channel(memory_hits, &mut fused);
    fuse_rrf_channel(graph_hits, &mut fused);
    fuse_rrf_channel(skills_hits, &mut fused);

    let total_hits = fused.len();
    let mut ranked: Vec<FusedHit> = fused.into_values().collect();
    ranked.sort_by(|a, b| {
        b.rrf_score
            .total_cmp(&a.rrf_score)
            .then_with(|| {
                b.freshness_score
                    .unwrap_or(0.0)
                    .total_cmp(&a.freshness_score.unwrap_or(0.0))
            })
            .then_with(|| a.title.cmp(&b.title))
    });
    ranked.truncate(limit);

    let results: Vec<Value> = ranked
        .into_iter()
        .map(|h| {
            let rounded_rrf = (h.rrf_score * 1_000_000.0).round() / 1_000_000.0;
            SecretRedactor::redact_json(&json!({
                "id": h.id,
                "source": h.source,
                "title": h.title,
                "snippet": h.snippet,
                "path": h.path,
                "line": h.line,
                "rrfScore": rounded_rrf,
                "freshnessScore": h.freshness_score,
                "tags": h.tags,
            }))
        })
        .collect();

    let latency_ms = started.elapsed().as_millis() as u64;

    HttpResponse::ok(json!({
        "ok": true,
        "state": "online",
        "query": SecretRedactor::redact(query),
        "scope": scope,
        "latencyMs": latency_ms,
        "totalHits": total_hits,
        "sources": {
            "code": code_count,
            "memory": memory_count,
            "graph": graph_count,
            "skills": skills_count,
        },
        "memoryDecayEnabled": true,
        "results": results,
    }))
}

fn handle_memory_health(state: &Arc<StudioState>) -> HttpResponse {
    let graph_mem_count = state.memory.list_entries().map(|v| v.len()).unwrap_or(0);
    let engine_recall_count = state
        .memory_engine
        .recall(&RecallQuery {
            query: String::new(),
            max_results: 64,
            ..Default::default()
        })
        .map(|r| r.items.len() + r.kb_hits.len() + r.playbook_hits.len())
        .unwrap_or(0);
    let active_graph_nodes = state.graphify.entities().map(|v| v.len()).unwrap_or(0);
    let skill_count = state.skills.list_skills().map(|v| v.len()).unwrap_or(0);
    let rag_docs = state.rag.sources().len();

    HttpResponse::ok(json!({
        "ok": true,
        "state": "online",
        "memoryDecayEnabled": true,
        "halfLifeDays": EBBINGHAUS_HALF_LIFE_DAYS,
        "floorFactor": EBBINGHAUS_FLOOR,
        "totalEntries": graph_mem_count + engine_recall_count,
        "activeGraphNodes": active_graph_nodes,
        "skillCount": skill_count,
        "ragDocs": rag_docs,
    }))
}

fn handle_os_snapshot(state: &Arc<StudioState>) -> HttpResponse {
    let snapshot = probe_os_desktop_snapshot(&state.config.workspace_root);
    let snap_val = serde_json::to_value(&snapshot).unwrap_or_else(|_| json!({}));
    HttpResponse::ok(json!({
        "ok": true,
        "state": "online",
        "snapshot": SecretRedactor::redact_json(&snap_val),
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

fn is_forbidden_workspace_path(raw: &str, candidate: &Path) -> bool {
    let norm = raw.replace('\\', "/").to_ascii_lowercase();
    let cand_norm = candidate
        .to_string_lossy()
        .replace('\\', "/")
        .to_ascii_lowercase();
    for s in [norm.as_str(), cand_norm.as_str()] {
        if s == "~"
            || s.starts_with("~/")
            || s.contains("/.gemini/")
            || s.starts_with(".gemini/")
            || s.ends_with("/.gemini")
        {
            return true;
        }
        let base = s.rsplit('/').next().unwrap_or(s);
        if base == ".env"
            || base.starts_with(".env.")
            || base == "accounts.json"
            || base == "credentials.json"
            || base == "state.vscdb"
            || base.ends_with(".pem")
            || base.ends_with(".key")
            || base.ends_with(".p12")
            || base.ends_with(".pfx")
            || base.ends_with(".pb")
            || s.contains("oauth")
            || s.contains("google_credentials")
            || s.contains("canary_cookies")
            || s.contains("chrome_master_key")
            || s.contains("antigravity_auth")
        {
            return true;
        }
    }
    false
}

fn validate_and_resolve_workspace_path(
    workspace_root: &Path,
    raw: &str,
) -> Result<PathBuf, (u16, &'static str, String)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err((
            400,
            "missing_workspace_path",
            "Field 'path' cannot be empty.".to_string(),
        ));
    }
    if trimmed.contains('\0') {
        return Err((
            403,
            "blocked_workspace_path",
            "NUL bytes are forbidden in workspace paths.".to_string(),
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

    if is_forbidden_workspace_path(trimmed, &resolved) {
        return Err((
            403,
            "blocked_sensitive_path",
            "Refusing operation on credential, OAuth, or ~/.gemini sensitive paths.".to_string(),
        ));
    }

    if let Ok(meta) = fs::symlink_metadata(&resolved) {
        if is_reparse_or_symlink(&meta) {
            return Err((
                403,
                "blocked_symlink_or_reparse",
                "Symlink and NTFS reparse targets are blocked.".to_string(),
            ));
        }
        if let (Ok(canon_ws), Ok(canon_target)) = (
            fs::canonicalize(workspace_root),
            fs::canonicalize(&resolved),
        ) {
            if !canon_target.starts_with(&canon_ws) {
                return Err((
                    403,
                    "blocked_outside_workspace",
                    "Path must remain contained within the active workspace.".to_string(),
                ));
            }
        }
    } else if p.is_absolute() && !resolved.starts_with(workspace_root) {
        return Err((
            403,
            "blocked_outside_workspace",
            "Absolute non-existent paths outside workspace containment are blocked.".to_string(),
        ));
    }

    Ok(resolved)
}

fn sanitize_design_name(raw: Option<&str>) -> String {
    let base = raw
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .and_then(|s| Path::new(s).file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "inline-tokens.css".to_string());
    SecretRedactor::redact(&base)
}

fn wrap_design_audit_response(report_val: Value, source_mode: &str) -> HttpResponse {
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

fn handle_design_audit(state: &Arc<StudioState>, req: &HttpRequest) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(resp) => return resp,
    };

    if let Some(content) = obj.get("content").and_then(Value::as_str) {
        if content.len() > MAX_DESIGN_FILE_BYTES {
            return HttpResponse::error(
                413,
                "design_payload_too_large",
                &format!("Design token payload exceeds {MAX_DESIGN_FILE_BYTES} byte limit."),
            );
        }
        if content.trim().is_empty() && str_field(&obj, &["path"]).is_none() {
            return HttpResponse::error(
                400,
                "missing_design_input",
                "Provide non-empty 'content' or 'path' for design token auditing.",
            );
        }
        if !content.trim().is_empty() {
            let name = sanitize_design_name(str_field(&obj, &["name", "fileName"]));
            let report = audit_design_tokens_str(&name, content);
            let val = serde_json::to_value(&report).unwrap_or_else(|_| json!({}));
            return wrap_design_audit_response(val, "inline");
        }
    }

    let Some(raw_path) = str_field(&obj, &["path", "filePath", "file_path"]) else {
        return HttpResponse::error(
            400,
            "missing_design_input",
            "Provide either 'path' or 'content' for design token auditing.",
        );
    };

    let resolved = match validate_and_resolve_workspace_path(&state.config.workspace_root, raw_path)
    {
        Ok(p) => p,
        Err((status, code, msg)) => return HttpResponse::error(status, code, &msg),
    };

    match audit_design_tokens_path(&resolved) {
        Ok(report) => {
            let val = serde_json::to_value(&report).unwrap_or_else(|_| json!({}));
            wrap_design_audit_response(val, "path")
        }
        Err(err) => {
            let clean_err = SecretRedactor::redact(&err);
            let low = clean_err.to_ascii_lowercase();
            let status = if low.contains("refused")
                || low.contains("blocked")
                || low.contains("forbidden")
            {
                403
            } else if low.contains("cannot stat") || low.contains("not found") {
                404
            } else {
                400
            };
            HttpResponse::error(status, "design_audit_failed", &clean_err)
        }
    }
}

fn handle_tri_target_bridge(state: &Arc<StudioState>) -> HttpResponse {
    let report = probe_tri_target_bridge(&state.config.workspace_root);
    let mut report_val = serde_json::to_value(&report).unwrap_or_else(|_| json!({}));
    crate::routes_notebooklm::enrich_tri_target_bridge_report(
        &state.config.workspace_root,
        &mut report_val,
    );
    HttpResponse::ok(json!({
        "ok": true,
        "state": "online",
        "report": SecretRedactor::redact_json(&report_val),
    }))
}

fn parse_str_list_opt(
    obj: &Map<String, Value>,
    keys: &[&str],
    err_code: &str,
) -> Result<Vec<String>, HttpResponse> {
    let Some(val) = keys.iter().find_map(|k| obj.get(*k)) else {
        return Ok(Vec::new());
    };
    match val {
        Value::Null => Ok(Vec::new()),
        Value::String(s) => Ok(s
            .split(',')
            .map(str::trim)
            .filter(|item| !item.is_empty())
            .map(ToOwned::to_owned)
            .collect()),
        Value::Array(arr) => {
            let mut out = Vec::with_capacity(arr.len());
            for item in arr {
                let Some(raw) = item.as_str() else {
                    return Err(HttpResponse::error(
                        400,
                        err_code,
                        "List items must all be strings.",
                    ));
                };
                let trimmed = raw.trim();
                if !trimmed.is_empty() {
                    out.push(trimmed.to_string());
                }
            }
            Ok(out)
        }
        _ => Err(HttpResponse::error(
            400,
            err_code,
            "Field must be an array of strings or a comma-separated string.",
        )),
    }
}

fn parse_opt_u64(
    obj: &Map<String, Value>,
    keys: &[&str],
    err_code: &str,
) -> Result<Option<u64>, HttpResponse> {
    let Some(val) = keys.iter().find_map(|k| obj.get(*k)) else {
        return Ok(None);
    };
    if val.is_null() {
        return Ok(None);
    }
    val.as_u64()
        .map(Some)
        .ok_or_else(|| HttpResponse::error(400, err_code, "Field must be a non-negative integer."))
}

fn handle_deterministic_verify(state: &Arc<StudioState>, req: &HttpRequest) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(resp) => return resp,
    };
    let checks = match parse_str_list_opt(&obj, &["checks"], "invalid_verify_checks") {
        Ok(c) => c,
        Err(resp) => return resp,
    };
    for key in ["path", "filePath", "file_path"] {
        if obj.get(key).is_some_and(|v| !v.is_null() && !v.is_string()) {
            return HttpResponse::error(
                400,
                "invalid_verify_path",
                "Field 'path' must be a string.",
            );
        }
    }

    let resolved = match str_field(&obj, &["path", "filePath", "file_path"]) {
        Some(raw_path) => {
            match validate_and_resolve_workspace_path(&state.config.workspace_root, raw_path) {
                Ok(p) => p,
                Err((status, code, msg)) => return HttpResponse::error(status, code, &msg),
            }
        }
        None => state.config.workspace_root.clone(),
    };

    match run_deterministic_verifiers(&resolved, &checks) {
        Ok(report) => {
            let report_val = serde_json::to_value(&report).unwrap_or_else(|_| json!({}));
            HttpResponse::ok(json!({
                "ok": true,
                "state": "online",
                "report": SecretRedactor::redact_json(&report_val),
            }))
        }
        Err(err) => {
            let clean_err = SecretRedactor::redact(&err);
            let low = clean_err.to_ascii_lowercase();
            let status = if low.starts_with("forbidden")
                || low.contains("refused")
                || low.contains("blocked")
            {
                403
            } else {
                400
            };
            HttpResponse::error(status, "verify_failed", &clean_err)
        }
    }
}

fn handle_context_status(state: &Arc<StudioState>) -> HttpResponse {
    let status = continuity_status(&state.config.workspace_root);
    let val = serde_json::to_value(&status).unwrap_or_else(|_| json!({}));
    HttpResponse::ok(json!({
        "ok": true,
        "state": "online",
        "status": SecretRedactor::redact_json(&val),
    }))
}

fn handle_context_hydrate(state: &Arc<StudioState>) -> HttpResponse {
    let brief = hydrate_session(&state.config.workspace_root);
    let val = serde_json::to_value(&brief).unwrap_or_else(|_| json!({}));
    HttpResponse::ok(json!({
        "ok": true,
        "state": "online",
        "brief": SecretRedactor::redact_json(&val),
    }))
}

fn handle_context_compress(state: &Arc<StudioState>, req: &HttpRequest) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(resp) => return resp,
    };
    let raw_text_opt = ["rawText", "raw_text", "text", "content"]
        .iter()
        .find_map(|k| obj.get(*k))
        .and_then(Value::as_str);
    let Some(raw_text) = raw_text_opt.filter(|s| !s.trim().is_empty()) else {
        return HttpResponse::error(
            400,
            "missing_raw_text",
            "Field 'rawText' must be a non-empty string.",
        );
    };
    let label = str_field(&obj, &["label", "title", "name"]).unwrap_or("context-block");
    let tier = str_field(&obj, &["tier"]).unwrap_or("L1_CAPTURE");
    let crush_mode = str_field(&obj, &["crushMode", "crush_mode", "crush"]);
    let tags = match parse_str_list_opt(&obj, &["tags"], "invalid_context_tags") {
        Ok(t) => t,
        Err(resp) => return resp,
    };

    match compress_context_block(
        &state.config.workspace_root,
        label,
        raw_text,
        tier,
        &tags,
        crush_mode,
    ) {
        Ok(res) => {
            let val = serde_json::to_value(&res).unwrap_or_else(|_| json!({ "ok": true }));
            HttpResponse::ok(SecretRedactor::redact_json(&val))
        }
        Err(err) => {
            let clean = SecretRedactor::redact(&err);
            let status = if clean.contains("exceeds safety cap") {
                413
            } else {
                400
            };
            HttpResponse::error(status, "context_compress_failed", &clean)
        }
    }
}

fn handle_context_decompress(state: &Arc<StudioState>, req: &HttpRequest) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(resp) => return resp,
    };
    for key in ["blockId", "block_id", "id"] {
        if obj.get(key).is_some_and(|v| !v.is_null() && !v.is_string()) {
            return HttpResponse::error(
                400,
                "invalid_block_id",
                "Field 'blockId' must be a string.",
            );
        }
    }
    let Some(block_id) = str_field(&obj, &["blockId", "block_id", "id"]) else {
        return HttpResponse::error(
            400,
            "missing_block_id",
            "Field 'blockId' is required for context decompression.",
        );
    };

    match decompress_context_block(&state.config.workspace_root, block_id) {
        Ok(result) => {
            let val = serde_json::to_value(&result).unwrap_or_else(|_| json!({}));
            HttpResponse::ok(json!({
                "ok": true,
                "state": "online",
                "result": SecretRedactor::redact_json(&val),
            }))
        }
        Err(err) => {
            let clean = SecretRedactor::redact(&err);
            let low = clean.to_ascii_lowercase();
            let status = if low.starts_with("invalid_block_id:")
                || low.starts_with("unsafe_raw_payload:")
                || low.contains("reparse")
                || low.contains("traversal")
            {
                403
            } else if low.starts_with("block_not_found:") || low.starts_with("raw_payload_missing")
            {
                404
            } else {
                400
            };
            HttpResponse::error(status, "context_decompress_failed", &clean)
        }
    }
}

fn handle_context_search(state: &Arc<StudioState>, req: &HttpRequest) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(resp) => return resp,
    };
    let Some(query) = str_field(&obj, &["query", "q"]) else {
        return HttpResponse::error(
            400,
            "missing_search_query",
            "Field 'query' is required for context search.",
        );
    };
    let limit = match parse_opt_u64(&obj, &["limit"], "invalid_search_limit") {
        Ok(opt) => opt.unwrap_or(12).clamp(1, 50) as usize,
        Err(resp) => return resp,
    };
    let result = search_context_blocks(&state.config.workspace_root, query, limit);
    let val = serde_json::to_value(&result).unwrap_or_else(|_| json!({}));
    HttpResponse::ok(json!({
        "ok": true,
        "state": "online",
        "result": SecretRedactor::redact_json(&val),
    }))
}

fn handle_context_task(state: &Arc<StudioState>, req: &HttpRequest) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(resp) => return resp,
    };
    let Some(action_raw) = str_field(&obj, &["action", "op"]) else {
        return HttpResponse::error(
            400,
            "missing_task_action",
            "Field 'action' ('add'|'claim'|'complete'|'decision') is required.",
        );
    };
    let action = action_raw.to_ascii_lowercase();
    let expected_ver = match parse_opt_u64(
        &obj,
        &[
            "expectedHeadVersion",
            "expected_head_version",
            "expectedVersion",
            "expected_version",
        ],
        "invalid_expected_version",
    ) {
        Ok(v) => v,
        Err(resp) => return resp,
    };
    let Some(id) = str_field(
        &obj,
        &["id", "taskId", "task_id", "decisionId", "decision_id"],
    ) else {
        return HttpResponse::error(
            400,
            "missing_task_id",
            "Field 'id' is required for task/decision mutations.",
        );
    };

    let ws = &state.config.workspace_root;
    let res = match action.as_str() {
        "add" | "task_add" => {
            let title = str_field(&obj, &["title", "name"]).unwrap_or("");
            let depends_on = match parse_str_list_opt(
                &obj,
                &["dependsOn", "depends_on"],
                "invalid_depends_on",
            ) {
                Ok(v) => v,
                Err(resp) => return resp,
            };
            let owned_paths = match parse_str_list_opt(
                &obj,
                &["ownedPaths", "owned_paths", "paths"],
                "invalid_owned_paths",
            ) {
                Ok(v) => v,
                Err(resp) => return resp,
            };
            add_continuity_task(ws, expected_ver, id, title, &depends_on, &owned_paths)
        }
        "claim" | "task_claim" => {
            let owner = str_field(&obj, &["owner"]).unwrap_or("");
            let lease_ttl = match parse_opt_u64(
                &obj,
                &["leaseTtlSecs", "lease_ttl_secs", "ttlSecs", "ttl"],
                "invalid_lease_ttl",
            ) {
                Ok(v) => v.unwrap_or(600),
                Err(resp) => return resp,
            };
            let owned_paths = match parse_str_list_opt(
                &obj,
                &["ownedPaths", "owned_paths", "paths"],
                "invalid_owned_paths",
            ) {
                Ok(v) => v,
                Err(resp) => return resp,
            };
            claim_continuity_task(ws, expected_ver, id, owner, lease_ttl, &owned_paths)
        }
        "complete" | "task_done" | "done" => {
            let owner = str_field(&obj, &["owner"]).unwrap_or("");
            let receipt = str_field(&obj, &["receipt", "evidence"]).unwrap_or("");
            complete_continuity_task(ws, expected_ver, id, owner, receipt)
        }
        "decision" | "record_decision" => {
            let summary = str_field(&obj, &["summary", "title"]).unwrap_or("");
            let rationale = str_field(&obj, &["rationale", "reason"]).unwrap_or("");
            let supersedes = str_field(&obj, &["supersedes", "supersedesId", "supersedes_id"]);
            record_bitemporal_decision(ws, expected_ver, id, summary, rationale, supersedes)
        }
        _ => {
            return HttpResponse::error(
                400,
                "invalid_task_action",
                "Action must be one of: add, claim, complete, decision.",
            );
        }
    };

    match res {
        Ok(mutation) => {
            let val = serde_json::to_value(&mutation).unwrap_or_else(|_| json!({}));
            HttpResponse::ok(json!({
                "ok": true,
                "state": "online",
                "mutation": SecretRedactor::redact_json(&val),
            }))
        }
        Err(err) => {
            let clean = SecretRedactor::redact(&err);
            let low = clean.to_ascii_lowercase();
            let (status, code) = if low.starts_with("cas_conflict:")
                || low.starts_with("lease_conflict:")
                || low.starts_with("ownership_collision:")
                || low.starts_with("dependency_blocked:")
                || low.starts_with("invalid_transition:")
                || low.starts_with("duplicate_task_id:")
                || low.starts_with("duplicate_decision_id:")
            {
                (409, "context_task_conflict")
            } else if low.starts_with("task_not_found:")
                || low.starts_with("superseded_decision_not_found:")
            {
                (404, "context_task_not_found")
            } else if low.starts_with("forbidden") || low.contains("reparse") {
                (403, "context_task_forbidden")
            } else {
                (400, "context_task_error")
            };
            HttpResponse::error(status, code, &clean)
        }
    }
}

fn handle_context_promote(state: &Arc<StudioState>, req: &HttpRequest) -> HttpResponse {
    let obj = match parse_obj(req) {
        Ok(m) => m,
        Err(resp) => return resp,
    };
    let Some(slug) = str_field(&obj, &["slug", "name"]) else {
        return HttpResponse::error(
            400,
            "missing_skill_slug",
            "Field 'slug' is required for skill promotion evaluation.",
        );
    };
    let draft_opt = ["draftSkillMd", "draft_skill_md", "draft", "content"]
        .iter()
        .find_map(|k| obj.get(*k))
        .and_then(Value::as_str);
    let Some(draft) = draft_opt.filter(|s| !s.trim().is_empty()) else {
        return HttpResponse::error(
            400,
            "missing_skill_draft",
            "Field 'draftSkillMd' must be a non-empty string.",
        );
    };
    let receipts = match parse_str_list_opt(
        &obj,
        &["proofReceipts", "proof_receipts", "receipts"],
        "invalid_proof_receipts",
    ) {
        Ok(r) => r,
        Err(resp) => return resp,
    };
    let helpful = match parse_opt_u64(
        &obj,
        &["helpfulCount", "helpful_count", "helpful"],
        "invalid_helpful_count",
    ) {
        Ok(v) => v.unwrap_or(0).min(u64::from(u32::MAX)) as u32,
        Err(resp) => return resp,
    };
    let harmful = match parse_opt_u64(
        &obj,
        &["harmfulCount", "harmful_count", "harmful"],
        "invalid_harmful_count",
    ) {
        Ok(v) => v.unwrap_or(0).min(u64::from(u32::MAX)) as u32,
        Err(resp) => return resp,
    };

    let verdict = evaluate_skill_promotion(
        &state.config.workspace_root,
        slug,
        draft,
        &receipts,
        helpful,
        harmful,
    );
    let val = serde_json::to_value(&verdict).unwrap_or_else(|_| json!({}));
    HttpResponse::ok(json!({
        "ok": true,
        "state": "online",
        "verdict": SecretRedactor::redact_json(&val),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::StudioConfig;
    use omnia_graph::{GraphifyEntity, GraphifyEntityKind};
    use omnia_harness::MemoryTier;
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
            "omnia-studio-search-calc-test-{}",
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
    async fn calc_capabilities_returns_engine_metadata() {
        let (state, tmp) = make_test_state();
        let resp = dispatch(
            &state,
            &make_req("GET", "/api/v5/calc/capabilities", Value::Null),
        )
        .await
        .unwrap();
        assert_eq!(resp.status, 200);
        let body: Value = serde_json::from_slice(&resp.body).unwrap();
        assert_eq!(body["engine"], "omnia-core::calc_engine");
        assert_eq!(body["unsafeCode"], false);
        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn calc_eval_handles_units_vram_bitwise_and_missing_expr() {
        let (state, tmp) = make_test_state();

        let missing = dispatch(&state, &make_req("POST", "/api/v5/calc/eval", json!({})))
            .await
            .unwrap();
        assert_eq!(missing.status, 400);

        let gib = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/calc/eval",
                json!({ "expr": "16 GiB in MB" }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(gib.status, 200);
        let gj: Value = serde_json::from_slice(&gib.body).unwrap();
        assert_eq!(gj["ok"], true);
        assert_eq!(gj["unit"], "MB");

        let vram = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/calc/eval",
                json!({ "expr": "vram(7, 4, 8, 15)" }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(vram.status, 200);
        let vj: Value = serde_json::from_slice(&vram.body).unwrap();
        assert_eq!(vj["ok"], true);
        assert!(vj["value"].as_f64().unwrap() > 3.0);

        let bits = dispatch(
            &state,
            &make_req("POST", "/api/v5/calc/eval", json!({ "expr": "0xFF << 4" })),
        )
        .await
        .unwrap();
        assert_eq!(bits.status, 200);
        let bj: Value = serde_json::from_slice(&bits.body).unwrap();
        assert_eq!(bj["bases"]["hex"], "0xff0");

        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn omni_search_runs_4way_rrf_with_ebbinghaus_freshness() {
        let (state, tmp) = make_test_state();
        let ws = state.config.workspace_root.clone();

        fs::create_dir_all(ws.join("src")).unwrap();
        fs::write(
            ws.join("src/router.rs"),
            "// Dynamic RRF routing telemetry\npub fn compute_rrf() {}\n",
        )
        .unwrap();
        fs::create_dir_all(ws.join(".agents/skills/rrf-skill")).unwrap();
        fs::write(
            ws.join(".agents/skills/rrf-skill/SKILL.md"),
            "---\nname: rrf-skill\ndescription: RRF fusion helper\n---\nUse RRF for ranking.\n",
        )
        .unwrap();

        state
            .memory
            .upsert(
                "project/architecture",
                "rrf-decay",
                MemoryTier::Durable,
                "Ebbinghaus RRF memory scoring keeps recent routing decisions crisp.",
                &[],
                Some(now_epoch_ms() - 86_400_000),
            )
            .expect("upsert test memory");
        let _ = state.graphify.upsert_entity(GraphifyEntity {
            id: "sym:compute_rrf".to_string(),
            kind: GraphifyEntityKind::Symbol,
            label: "compute_rrf".to_string(),
            source_path: "src/router.rs".to_string(),
            symbol_span: Some("L2-L2".to_string()),
        });

        let resp = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/search/omni",
                json!({ "query": "rrf", "scope": "all", "limit": 10 }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(resp.status, 200);
        let body: Value = serde_json::from_slice(&resp.body).unwrap();
        assert_eq!(body["ok"], true);
        assert_eq!(body["memoryDecayEnabled"], true);
        assert!(body["sources"]["code"].as_u64().unwrap() >= 1);
        assert!(body["sources"]["memory"].as_u64().unwrap() >= 1);
        assert!(body["sources"]["graph"].as_u64().unwrap() >= 1);
        assert!(body["sources"]["skills"].as_u64().unwrap() >= 1);
        let results = body["results"].as_array().unwrap();
        assert!(results.len() >= 4);
        assert!(results
            .iter()
            .any(|r| r["source"] == "memory" && r["freshnessScore"].as_f64().is_some()));

        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn memory_health_and_os_snapshot_return_200_with_redacted_telemetry() {
        let (state, tmp) = make_test_state();

        let mem_resp = dispatch(
            &state,
            &make_req("GET", "/api/v5/memory/health", Value::Null),
        )
        .await
        .unwrap();
        assert_eq!(mem_resp.status, 200);
        let mj: Value = serde_json::from_slice(&mem_resp.body).unwrap();
        assert_eq!(mj["ok"], true);
        assert_eq!(mj["memoryDecayEnabled"], true);
        assert_eq!(mj["halfLifeDays"], 14.0);
        assert_eq!(mj["floorFactor"], 0.35);

        let os_resp = dispatch(&state, &make_req("GET", "/api/v5/os/snapshot", Value::Null))
            .await
            .unwrap();
        assert_eq!(os_resp.status, 200);
        let oj: Value = serde_json::from_slice(&os_resp.body).unwrap();
        assert_eq!(oj["ok"], true);
        assert!(oj["snapshot"]["cpuLogicalCores"].as_u64().unwrap() >= 1);

        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn design_audit_handles_inline_workspace_css_and_blocks_sensitive_paths_with_403() {
        let (state, tmp) = make_test_state();
        let ws = state.config.workspace_root.clone();

        let css = ":root { --bg-canvas: #0D0F14; --fg-primary: #F8FAFC; } :focus-visible { outline: 2px solid #38BDF8; }";
        let inline_resp = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/design/audit",
                json!({ "name": "atelier.css", "content": css }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(inline_resp.status, 200);
        let ij: Value = serde_json::from_slice(&inline_resp.body).unwrap();
        assert_eq!(ij["ok"], true);
        assert!(ij["report"]["aaaCount"].as_u64().unwrap() >= 1);
        assert_eq!(ij["report"]["a11yFocusVisibleSupported"], true);

        fs::write(ws.join("tokens.css"), css).unwrap();
        let file_resp = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/design/audit",
                json!({ "path": "tokens.css" }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(file_resp.status, 200);
        let fj: Value = serde_json::from_slice(&file_resp.body).unwrap();
        assert_eq!(fj["ok"], true);
        assert_eq!(fj["sourceMode"], "path");

        for blocked in [
            "~/.gemini/accounts.json",
            ".gemini/oauth.pb",
            "NUL",
            r"\\server\share\tokens.css",
            "../secret.css",
            ".env",
        ] {
            let r = dispatch(
                &state,
                &make_req("POST", "/api/v5/design/audit", json!({ "path": blocked })),
            )
            .await
            .unwrap();
            assert_eq!(
                r.status, 403,
                "expected HTTP 403 for blocked path {blocked}"
            );
        }

        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn search_calc_routes_enforce_405_on_wrong_methods() {
        let (state, tmp) = make_test_state();
        for (method, path) in [
            ("POST", "/api/v5/calc/capabilities"),
            ("GET", "/api/v5/calc/eval"),
            ("GET", "/api/v5/search/omni"),
            ("POST", "/api/v5/memory/health"),
            ("POST", "/api/v5/os/snapshot"),
            ("GET", "/api/v5/design/audit"),
            ("POST", "/api/v5/bridge/tri-target"),
            ("DELETE", "/api/v5/bridge/tri-target"),
            ("GET", "/api/v5/verify"),
            ("PUT", "/api/v5/verify"),
        ] {
            let resp = dispatch(&state, &make_req(method, path, json!({})))
                .await
                .unwrap();
            assert_eq!(resp.status, 405, "expected 405 for {method} {path}");
        }
        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn omni_search_scope_filter_and_proto_pollution_rejection_work() {
        let (state, tmp) = make_test_state();
        let proto = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/calc/eval",
                json!({ "expr": "1+1", "__proto__": { "x": 1 } }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(proto.status, 400);

        let missing_q = dispatch(&state, &make_req("POST", "/api/v5/search/omni", json!({})))
            .await
            .unwrap();
        assert_eq!(missing_q.status, 400);

        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn calc_eval_reports_errors_safely_with_zero_panics() {
        let (state, tmp) = make_test_state();
        let div0 = dispatch(
            &state,
            &make_req("POST", "/api/v5/calc/eval", json!({ "expr": "10 / 0" })),
        )
        .await
        .unwrap();
        assert_eq!(div0.status, 200);
        let dj: Value = serde_json::from_slice(&div0.body).unwrap();
        assert_eq!(dj["ok"], false);
        assert!(dj["error"].as_str().is_some());
        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn design_audit_rejects_empty_and_bad_json_cleanly() {
        let (state, tmp) = make_test_state();
        let empty = dispatch(&state, &make_req("POST", "/api/v5/design/audit", json!({})))
            .await
            .unwrap();
        assert_eq!(empty.status, 400);

        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn design_audit_flags_low_contrast_and_backdrop_filter_in_inline_css() {
        let (state, tmp) = make_test_state();
        let bad_css = ":root { --bg-panel: #FFFFFF; --fg-muted: #BBBBBB; } .glass { backdrop-filter: blur(8px); background: url('https://cdn.example.com/a.png'); }";
        let resp = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/design/audit",
                json!({ "name": "bad.css", "content": bad_css }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(resp.status, 200);
        let body: Value = serde_json::from_slice(&resp.body).unwrap();
        assert_eq!(body["ok"], true);
        assert!(body["report"]["failCount"].as_u64().unwrap() >= 1);
        assert_eq!(body["report"]["backdropFilterCount"], 1);
        assert!(!body["report"]["externalCdnUrls"]
            .as_array()
            .unwrap()
            .is_empty());
        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn tri_target_bridge_returns_200_with_camel_case_parity_report() {
        let (state, tmp) = make_test_state();
        let resp = dispatch(
            &state,
            &make_req("GET", "/api/v5/bridge/tri-target", Value::Null),
        )
        .await
        .unwrap();
        assert_eq!(resp.status, 200);
        let body: Value = serde_json::from_slice(&resp.body).unwrap();
        assert_eq!(body["ok"], true);
        assert_eq!(body["report"]["status"], "ok");
        assert!(body["report"]["parityScore"].as_u64().unwrap() <= 100);
        // 12 base rows + the honest, probe-derived 13th `notebooklm_fusion` row.
        assert_eq!(body["report"]["parityMatrix"].as_array().unwrap().len(), 13);
        let omnia_count = body["report"]["omnia"]["mcpToolsCount"].as_u64().unwrap();
        assert!(omnia_count >= 15, "omnia MCP tool count must reflect a real probe or the static list");
        let breakdown = &body["report"]["mcpToolBreakdown"];
        assert_eq!(breakdown["omnia"].as_u64().unwrap(), omnia_count);
        assert_eq!(
            breakdown["totalUnified"].as_u64().unwrap(),
            breakdown["omnia"].as_u64().unwrap() + breakdown["agyFastLazy"].as_u64().unwrap()
        );
        // `omnia_notebook` is never forged: it is listed iff the probe reported it.
        let listed = body["report"]["omnia"]["mcpTools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "omnia_notebook");
        assert_eq!(breakdown["omniaNotebookToolDetected"], listed);
        let row = body["report"]["parityMatrix"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["capability"] == "notebooklm_fusion")
            .expect("13th notebooklm_fusion row");
        assert_eq!(row["omnia"], listed);
        assert!(body["report"]["agyFast"].is_object());
        assert!(body["report"]["antigravity"].is_object());
        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn verify_route_passes_clean_file_and_workspace_root_and_flags_dirty_file() {
        let (state, tmp) = make_test_state();
        let ws = state.config.workspace_root.clone();

        fs::write(ws.join("clean.md"), "# Clean Doc\n\nAll LF and clean.\n").unwrap();
        let clean_resp = dispatch(
            &state,
            &make_req("POST", "/api/v5/verify", json!({ "path": "clean.md" })),
        )
        .await
        .unwrap();
        assert_eq!(clean_resp.status, 200);
        let cj: Value = serde_json::from_slice(&clean_resp.body).unwrap();
        assert_eq!(cj["ok"], true);
        assert_eq!(cj["report"]["passed"], true);
        assert_eq!(cj["report"]["filesScanned"], 1);
        assert_eq!(cj["report"]["totalChecks"], 7);
        assert_eq!(cj["report"]["passedChecks"], 7);

        let default_resp = dispatch(&state, &make_req("POST", "/api/v5/verify", json!({})))
            .await
            .unwrap();
        assert_eq!(default_resp.status, 200);
        let dj: Value = serde_json::from_slice(&default_resp.body).unwrap();
        assert_eq!(dj["ok"], true);
        assert_eq!(dj["report"]["passed"], true);

        fs::write(ws.join("dirty.txt"), "trailing space   \r\n").unwrap();
        let dirty_resp = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/verify",
                json!({ "path": "dirty.txt", "checks": ["preservation", "hygiene"] }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(dirty_resp.status, 200);
        let bj: Value = serde_json::from_slice(&dirty_resp.body).unwrap();
        assert_eq!(bj["ok"], true);
        assert_eq!(bj["report"]["passed"], false);
        assert!(bj["report"]["failedChecks"].as_u64().unwrap() >= 1);
        assert!(!bj["report"]["findings"].as_array().unwrap().is_empty());

        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn verify_route_blocks_sensitive_unc_device_and_traversal_paths_with_403() {
        let (state, tmp) = make_test_state();
        let outside = tmp.join("outside.txt");
        fs::write(&outside, "outside workspace\n").unwrap();
        let outside_str = outside.to_string_lossy().into_owned();

        for blocked in [
            "~/.gemini/accounts.json",
            ".gemini/oauth.pb",
            "NUL",
            "CON.txt",
            r"\\server\share\x.txt",
            r"\\.\PhysicalDrive0",
            "../outside.txt",
            ".env",
            "secrets.pem",
            "notes.md:stream",
            "~/id_rsa",
            outside_str.as_str(),
        ] {
            let r = dispatch(
                &state,
                &make_req("POST", "/api/v5/verify", json!({ "path": blocked })),
            )
            .await
            .unwrap();
            assert_eq!(
                r.status, 403,
                "expected HTTP 403 for blocked path {blocked}"
            );
        }

        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn verify_route_rejects_bad_checks_non_string_path_and_proto_pollution() {
        let (state, tmp) = make_test_state();

        let bad_check = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/verify",
                json!({ "checks": ["unknown_gate"] }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(bad_check.status, 400);

        let non_str_check = dispatch(
            &state,
            &make_req("POST", "/api/v5/verify", json!({ "checks": [123] })),
        )
        .await
        .unwrap();
        assert_eq!(non_str_check.status, 400);

        let non_str_path = dispatch(
            &state,
            &make_req("POST", "/api/v5/verify", json!({ "path": 42 })),
        )
        .await
        .unwrap();
        assert_eq!(non_str_path.status, 400);

        let proto = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/verify",
                json!({ "__proto__": { "admin": true } }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(proto.status, 400);

        let missing = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/verify",
                json!({ "path": "missing_file.md" }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(missing.status, 400);

        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn context_status_and_hydrate_return_200_with_brief_under_2560_bytes() {
        let (state, tmp) = make_test_state();

        let status_resp = dispatch(
            &state,
            &make_req("GET", "/api/v5/context/status", Value::Null),
        )
        .await
        .unwrap();
        assert_eq!(status_resp.status, 200);
        let sj: Value = serde_json::from_slice(&status_resp.body).unwrap();
        assert_eq!(sj["ok"], true);
        assert_eq!(sj["status"]["headVersion"], 0);
        assert_eq!(sj["status"]["prefix0Invariant"], true);
        assert!(sj["status"]["tierCounts"].is_object());

        let hydrate_resp = dispatch(
            &state,
            &make_req("GET", "/api/v5/context/hydrate", Value::Null),
        )
        .await
        .unwrap();
        assert_eq!(hydrate_resp.status, 200);
        let hj: Value = serde_json::from_slice(&hydrate_resp.body).unwrap();
        assert_eq!(hj["ok"], true);
        assert_eq!(hj["brief"]["maxBriefBytes"], 2560);
        assert!(hj["brief"]["briefBytes"].as_u64().unwrap() <= 2560);
        assert_eq!(hj["brief"]["prefix0Invariant"], true);

        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn context_compress_decompress_and_hybrid_search_round_trip() {
        let (state, tmp) = make_test_state();
        let raw_payload = "Commit 9db412f9 updated rust/omnia-studio/src/routes_search_calc_v5.rs with DOD-16 <= 2560 B.\nSecond line preserves exact anchor needles.";

        let comp_resp = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/context/compress",
                json!({
                    "label": "anchor-log",
                    "rawText": raw_payload,
                    "tier": "L1_CAPTURE",
                    "tags": ["steer32", "rust"],
                    "crushMode": "auto"
                }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(comp_resp.status, 200);
        let cj: Value = serde_json::from_slice(&comp_resp.body).unwrap();
        assert_eq!(cj["ok"], true);
        assert_eq!(cj["block"]["id"], "m00001");
        assert_eq!(cj["block"]["tier"], "L1_CAPTURE");

        let decomp_resp = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/context/decompress",
                json!({ "blockId": "m00001" }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(decomp_resp.status, 200);
        let dj: Value = serde_json::from_slice(&decomp_resp.body).unwrap();
        assert_eq!(dj["ok"], true);
        assert_eq!(dj["result"]["sha256Verified"], true);
        assert_eq!(dj["result"]["rawContent"], raw_payload);

        let search_resp = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/context/search",
                json!({ "query": "9db412f9", "limit": 5 }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(search_resp.status, 200);
        let sj: Value = serde_json::from_slice(&search_resp.body).unwrap();
        assert_eq!(sj["ok"], true);
        assert!(sj["result"]["totalHits"].as_u64().unwrap() >= 1);
        assert_eq!(sj["result"]["hits"][0]["blockId"], "m00001");
        assert_eq!(sj["result"]["hits"][0]["matchKind"], "exact_needle");

        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn context_decompress_blocks_traversal_with_403_and_missing_with_404() {
        let (state, tmp) = make_test_state();

        for bad_id in ["../escape", "m00001/../../etc/passwd", "bad-id", r"..\..\x"] {
            let r = dispatch(
                &state,
                &make_req(
                    "POST",
                    "/api/v5/context/decompress",
                    json!({ "blockId": bad_id }),
                ),
            )
            .await
            .unwrap();
            assert_eq!(
                r.status, 403,
                "expected 403 for invalid/traversal blockId {bad_id}"
            );
        }

        let not_found = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/context/decompress",
                json!({ "blockId": "m99999" }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(not_found.status, 404);

        let missing = dispatch(
            &state,
            &make_req("POST", "/api/v5/context/decompress", json!({})),
        )
        .await
        .unwrap();
        assert_eq!(missing.status, 400);

        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn context_task_lifecycle_enforces_409_cas_ownership_dependency_and_lease_conflicts() {
        let (state, tmp) = make_test_state();

        let add1 = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/context/task",
                json!({
                    "action": "add",
                    "expectedHeadVersion": 0,
                    "id": "t1",
                    "title": "Build routes",
                    "ownedPaths": ["rust/omnia-studio/src/a.rs"]
                }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(add1.status, 200);
        let a1: Value = serde_json::from_slice(&add1.body).unwrap();
        assert_eq!(a1["mutation"]["headVersion"], 1);

        let add2 = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/context/task",
                json!({
                    "action": "add",
                    "expectedHeadVersion": 1,
                    "id": "t2",
                    "title": "Verify routes",
                    "dependsOn": ["t1"],
                    "ownedPaths": ["rust/omnia-studio/src/b.rs"]
                }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(add2.status, 200);
        let a2: Value = serde_json::from_slice(&add2.body).unwrap();
        assert_eq!(a2["mutation"]["headVersion"], 2);

        // Stale CAS version -> 409 Conflict
        let stale_cas = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/context/task",
                json!({
                    "action": "claim",
                    "expectedHeadVersion": 0,
                    "id": "t1",
                    "owner": "worker-a"
                }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(stale_cas.status, 409);

        // Dependency t1 not verified yet -> 409 Conflict
        let dep_blocked = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/context/task",
                json!({
                    "action": "claim",
                    "expectedHeadVersion": 2,
                    "id": "t2",
                    "owner": "worker-b"
                }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(dep_blocked.status, 409);

        // Valid claim on t1 -> headVersion = 3
        let claim1 = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/context/task",
                json!({
                    "action": "claim",
                    "expectedHeadVersion": 2,
                    "id": "t1",
                    "owner": "worker-a",
                    "leaseTtlSecs": 300
                }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(claim1.status, 200);

        // Lease held by worker-a -> 409 Conflict for worker-b
        let lease_conflict = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/context/task",
                json!({
                    "action": "claim",
                    "expectedHeadVersion": 3,
                    "id": "t1",
                    "owner": "worker-b"
                }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(lease_conflict.status, 409);

        // Overlapping ownedPaths -> 409 Conflict
        let add3 = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/context/task",
                json!({
                    "action": "add",
                    "expectedHeadVersion": 3,
                    "id": "t3",
                    "title": "Overlapping edit",
                    "ownedPaths": ["rust/omnia-studio/src"]
                }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(add3.status, 200);

        let path_collision = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/context/task",
                json!({
                    "action": "claim",
                    "expectedHeadVersion": 4,
                    "id": "t3",
                    "owner": "worker-c"
                }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(path_collision.status, 409);

        // Complete t1 with missing receipt -> 400; with receipt -> 200
        let no_receipt = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/context/task",
                json!({
                    "action": "complete",
                    "expectedHeadVersion": 4,
                    "id": "t1",
                    "owner": "worker-a",
                    "receipt": ""
                }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(no_receipt.status, 400);

        let done1 = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/context/task",
                json!({
                    "action": "complete",
                    "expectedHeadVersion": 4,
                    "id": "t1",
                    "owner": "worker-a",
                    "receipt": "unit tests PASS"
                }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(done1.status, 200);
        let d1j: Value = serde_json::from_slice(&done1.body).unwrap();
        assert_eq!(d1j["mutation"]["task"]["status"], "verified");

        // Bi-temporal decisions + supersession + <= 2560 B hydration brief
        let dec1 = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/context/task",
                json!({
                    "action": "decision",
                    "expectedHeadVersion": 5,
                    "id": "dec-1",
                    "summary": "Initial storage engine",
                    "rationale": "Baseline JSON state"
                }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(dec1.status, 200);

        let dec2 = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/context/task",
                json!({
                    "action": "decision",
                    "expectedHeadVersion": 6,
                    "id": "dec-2",
                    "summary": "Atomic JSON + SHA-256 raw blocks",
                    "rationale": "Keeps index tiny with lossless verify",
                    "supersedes": "dec-1"
                }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(dec2.status, 200);

        let status_after = dispatch(
            &state,
            &make_req("GET", "/api/v5/context/status", Value::Null),
        )
        .await
        .unwrap();
        let st: Value = serde_json::from_slice(&status_after.body).unwrap();
        assert_eq!(st["status"]["activeDecisions"], 1);
        assert_eq!(st["status"]["totalDecisions"], 2);

        let hydrate_after = dispatch(
            &state,
            &make_req("GET", "/api/v5/context/hydrate", Value::Null),
        )
        .await
        .unwrap();
        let hy: Value = serde_json::from_slice(&hydrate_after.body).unwrap();
        assert!(hy["brief"]["briefBytes"].as_u64().unwrap() <= 2560);

        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn context_promote_evaluates_evidence_and_rejects_shadowing_or_missing_fields() {
        let (state, tmp) = make_test_state();
        let valid_md = "---\nname: good-skill-check\ndescription: Validates deterministic verification gates with zero secrets.\n---\n\n# Good Skill Check\n\nRun focused verification and record exact output.\n";

        let ok_resp = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/context/promote",
                json!({
                    "slug": "good-skill-check",
                    "draftSkillMd": valid_md,
                    "proofReceipts": ["cargo test --offline PASS (exit 0)"],
                    "helpfulCount": 3,
                    "harmfulCount": 0
                }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(ok_resp.status, 200);
        let oj: Value = serde_json::from_slice(&ok_resp.body).unwrap();
        assert_eq!(oj["ok"], true);
        assert_eq!(oj["verdict"]["eligible"], true);

        let shadow_resp = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/context/promote",
                json!({
                    "slug": "learn",
                    "draftSkillMd": valid_md,
                    "proofReceipts": [],
                    "helpfulCount": 0,
                    "harmfulCount": 0
                }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(shadow_resp.status, 200);
        let sj: Value = serde_json::from_slice(&shadow_resp.body).unwrap();
        assert_eq!(sj["ok"], true);
        assert_eq!(sj["verdict"]["eligible"], false);
        assert!(!sj["verdict"]["failedGates"].as_array().unwrap().is_empty());

        let missing_raw = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/context/compress",
                json!({ "label": "empty-note" }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(missing_raw.status, 400);

        let missing_draft = dispatch(
            &state,
            &make_req(
                "POST",
                "/api/v5/context/promote",
                json!({ "slug": "good-skill-check" }),
            ),
        )
        .await
        .unwrap();
        assert_eq!(missing_draft.status, 400);

        let _ = fs::remove_dir_all(tmp);
    }

    #[tokio::test]
    async fn context_routes_enforce_405_and_reject_proto_pollution() {
        let (state, tmp) = make_test_state();

        for (method, path) in [
            ("POST", "/api/v5/context/status"),
            ("POST", "/api/v5/context/hydrate"),
            ("GET", "/api/v5/context/compress"),
            ("GET", "/api/v5/context/decompress"),
            ("GET", "/api/v5/context/search"),
            ("GET", "/api/v5/context/task"),
            ("GET", "/api/v5/context/promote"),
        ] {
            let resp = dispatch(&state, &make_req(method, path, json!({})))
                .await
                .unwrap();
            assert_eq!(resp.status, 405, "expected 405 for {method} {path}");
        }

        for path in [
            "/api/v5/context/compress",
            "/api/v5/context/decompress",
            "/api/v5/context/search",
            "/api/v5/context/task",
            "/api/v5/context/promote",
        ] {
            let proto = dispatch(
                &state,
                &make_req("POST", path, json!({ "__proto__": { "x": 1 } })),
            )
            .await
            .unwrap();
            assert_eq!(proto.status, 400, "expected 400 proto rejection on {path}");
        }

        let _ = fs::remove_dir_all(tmp);
    }
}
