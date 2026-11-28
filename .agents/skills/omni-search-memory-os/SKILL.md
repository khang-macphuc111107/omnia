---
name: omni-search-memory-os
description: Use when running 4-way RRF search, temporal Ebbinghaus memory sync and graph-slice compaction, read-only OS/desktop/browser readiness probing, or deterministic scientific, unit, bitwise, VRAM, and KV-cache math across Omnia and agy-fast.
metadata:
  short-description: 4-way RRF search, Ebbinghaus memory, OS probe & calc math
---

# Omni Search, Temporal Memory, OS Grounding & Deterministic Calc

Complete step-by-step operational guide fusing SOTA patterns from `firecrawl`, `Understand-Anything`, `claude-mem`, `mem0`, `Graphify`, `codegraph`, `openclaw`, `Codewhale`, `trycua/cua`, `osquery`, `chrome-devtools-mcp`, `microsoft/calculator`, and `IronCalc` across **Omnia (`D:\Omnia`)**, **Antigravity (`agy`)**, and **`agy-fast`**.

---

## Step 1 — Four-Way RRF Omni-Search (`omnia search` / `/api/v5/search/omni` / `batch_search`)

Fuse four complementary retrieval legs using Reciprocal Rank Fusion (`RRF_score(d) = sum_i 1 / (60 + rank_i(d))`):
1. **Exact Lexicon & Symbols (`BM25 + Ripgrep/Graphify`)**: Exact symbol, crate, file path, and bidirectional AST provenance (`EXTRACTED` > `INFERRED` > `AMBIGUOUS`).
2. **Dense Semantic Vector (`Model2Vec`)**: Multilingual EN/VN skill, doc, and Cold Vault recall (`potion-multilingual-128M` 256D int8 seek `<2ms`).
3. **Episodic MemoryGraph**: Bi-temporal `WorldFact`, `Experience`, `Observation`, and `MentalModel` records filtered by workspace.
4. **Pinned Governance & 2-Tier Lessons**: `GOAL.md`, `DOD.md`, `CHECKPOINT.md`, `.agents/memory/lessons.md`, and `D:\OmniaData\memory\global_lessons.md`.

- **Execution Order:**
  - In Antigravity: call `call_mcp_tool("omnia", "graphify_query", ...)` + `call_mcp_tool("agy-fast_fast", "batch_search", ...)` + `call_mcp_tool("omnia", "rag_search", ...)` in parallel.
  - Via CLI / API: `omnia search "<query>"` or `POST /api/v5/search/omni` (`{ "query": "...", "limit": 20 }`).
  - Keep retrieved chunks bounded under `5,000` tokens (`read_slices` / `read_file` with targeted line spans).

## Step 2 — Ebbinghaus Temporal Memory & Residual-Context Eviction

- **Single-Pass ADD-Only Capture (`mem0` / `claude-mem`):** Record verified observations with provenance locators rather than overwriting history destructively; apply Ebbinghaus retention `R = strength * exp(-age / stability)`, boosting `stability` on verified reuse.
- **3-Step Progressive Disclosure:** Query compact observation index first -> inspect surrounding timeline -> read targeted raw spans.
- **Residual-Context Graph Eviction (`codegraph` 80% Bloat Fix):** After resolving an edit from a large code-graph query, fold verbose AST/file dumps back to compact node IDs (`file#symbol`) so residual context never fills with stale slices.
- **Sync 2-Tier Lessons:** `agy-fast learn add|sync` and `omnia learn` mirror lessons atomically across Antigravity <-> `D:\OmniaData\memory\global_lessons.md` <-> Codex notes.

## Step 3 — Read-Only OS, Desktop, Browser & Computer-Use Readiness (`omnia os-probe`)

- **Command / API:** `omnia os-probe --json` or `GET /api/v5/os/snapshot` (`omnia_workspace_ops::os_desktop_probe`).
- **Telemetry Collected (`0` unsafe, `0` subprocess spawns):** `os_family`, `os_arch`, logical CPU cores, page size, `PATH` developer tools (`pwsh`, `git`, `cargo`, `rustc`, `node`, `python`, `gh`), system browser installs (`Edge`/`Chrome`/`Firefox`/`Brave`), Win32 `UIA` / `WebView2` / `ConPTY` / DPI-manifest readiness, and `CARGO_TARGET_DIR` isolation check.
- **Pre-Syscall Path Hygiene:** `os_desktop_probe` uses `is_reparse_point_metadata` and filters UNC shares (`\\`), device prefixes (`\\.\`), reserved DOS names (`CON`/`NUL`), and alternate data streams (`:`) so directory/drive probes stay fast and crash-free on Windows.

## Step 4 — Deterministic Scientific, Bitwise, Unit, VRAM & KV-Cache Math (`calc_engine`)

Never eyeball hex bitmasks, unit conversions, Shannon entropy, LLM memory footprints, or KV-cache sizing in prose — evaluate deterministically:
- **CLI:** `omnia calc "<expr>"` | `agy-fast calc "<expr>"`
- **MCP:** `call_mcp_tool("omnia", "omnia_calc", { "expression": "<expr>" })`
- **HTTP:** `POST /api/v5/calc/eval` (`{ "expression": "..." }`) | `POST /api/v1/calc` (`{ "expr": "..." }`)
- **Supported Primitives:** Pratt AST (`+ - * / ^ %`, unary, `!`, implicit mul, `let x = 16; ...`), constants (`pi`, `e`, `tau`, `phi`, `c`, `G`, `h`, `kB`, `NA`), trig/log/stats (`mean`, `median`, `std`, `var`, `shannon_entropy`), bases (`0xFF`, `0b1010`, `0o755`, `&`, `|`, `xor`, `<<`, `>>`, `to hex|bin|oct|dec`), units (`GiB <-> MB`, `Gbps <-> MB/s`, `deg <-> rad`, `C <-> F`), and AI systems functions: `vram(params_b, quant_bits, ctx_k, overhead_pct)`, `kv_cache(layers, heads, head_dim, ctx_tokens, bytes_per_elem)`, `bw_time(size_gb, mbps)`.

## Deep Playbook & Verification

- Full payload examples, fallback routes, and tuning formulas: [references/rrf-memory-os-calc-guide.md](references/rrf-memory-os-calc-guide.md).
- Parity & hygiene check: `python -B D:\Omnia\tools\omnia-skill-parity\validate_skills.py --strict-all-skills` and `python -B D:\Omnia\tools\omnia-consolidated-audit\audit.py --secret-scope all`.
