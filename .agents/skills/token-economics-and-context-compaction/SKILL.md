---
name: token-economics-and-context-compaction
description: Use when optimizing context windows, compacting verbose tool logs/CSV/JSON outputs, enforcing pre-create reuse lookups before writing new modules, preserving Prefix-0 BLAKE3 KV-cache invariance, or applying reversible token-efficient communication across Omnia, agy, and agy-fast.
metadata:
  short-description: Token compaction, Blocks reuse, pre-create lookup & KV cache
---

# Token Economics, Reuse Discipline & Context Compaction

Operationalize empirical efficiency breakthroughs from `JuliusBrussee/caveman` (33.2%–99.1% input/output token savings, JetBrains `p = 0.82` parity), `DietrichGebert/ponytail` (-53% code, -41% time, 98% risky-logic coverage), `mksglu/context-mode` (SQLite FTS5 99% context-byte reduction), `headroomlabs-ai/headroom`, `colbymchenry/codegraph` (80% residual-occupancy warning), and `vllm-project/vllm` (PagedAttention prefix caching).

## Step 1 — Pre-Create Reuse Lookup Gate (`ponytail` Discipline)

Before authoring any new helper file, module, or utility:
1. Run `call_mcp_tool("agy-fast_fast", "quick_outline", { "paths": ["<target_dir>"], "cwd": "<ws>" })` and `call_mcp_tool("omnia", "graphify_query", { ... })` (or `batch_search` / `omnia search`).
2. Reuse existing workspace primitives, base traits, and helpers rather than duplicating logic.
3. Require targeted tests on any newly written auth, parser, state-machine, SQLite, or concurrency logic before marking complete.

## Step 2 — Lossless Disk + Compact Context (`Read less` + `context-mode`)

1. **Never Rewrite User Prompts:** Preserve verbatim user prompts, code, paths, flags, URLs, numbers, negations (`not`/`never`), and requirements 100% intact.
2. **Compact Bulky Tool Outputs Before Injection:**
   - For large CSV/logs/JSON/YAML/test suites, filter or aggregate with targeted `rg -n`, `Select-Object`, `jq`/Python slices, or `omnia_workspace_ops::shell_compactor` while keeping raw originals safely on disk (`steps/*/output.txt` or `D:\OmniaData\`).
   - Treat raw HTML carefully: extract visible structural landmarks/tables rather than dumping boilerplate DOM trees (`caveman` query-mode rule).
3. **Bound Slice Reads:** Read `< 200` lines per targeted `read_file` span and cap search results under `5,000` tokens.

## Step 3 — Persistent `Blocks` Verification Scripts (`397 -> 76` Tokens)

Instead of re-inventing verbose multi-line shell verification pipelines on every wave:
1. Store repeatable validation scripts inside `.agents/` or `tools/` (e.g., `validate_skills.py`, `audit.py`, `native/qa-*.ps1`).
2. Invoke them via concise 1-line commands (`python -B ...`) returning compact structured JSON receipts.

## Step 4 — Graph-Slice Residual Eviction (`codegraph` 80% Bloat Fix)

- Returning full symbol/AST spans repeatedly inflates residual context occupancy (~80% bloat over long sessions).
- After committing or resolving an edit from a graph/search trace, fold verbose excerpts down to lightweight node IDs (`path#symbol:Lstart-Lend`) in working notes.

## Step 5 — Prefix-0 BLAKE3 KV-Cache Invariance (`vLLM` + `Omnia`)

- Keep Tier-0 `BASE_SYSTEM_PROMPT` and tool definitions 100% static across turns so KV-cache prefix hits remain `>= 85%`.
- Hydrate dynamic session state (`<HOME>/.omnia/user_profile.json`, active wave, steers, lessons) strictly in the dynamic user tail (`<workspace_context>` / `<omnia_user_dna>`).

## Deep Playbook & Verification

- Concrete compaction recipes, script templates, and KV-cache audit checks: [references/compaction-and-reuse-playbook.md](references/compaction-and-reuse-playbook.md).
- Verify skill & workspace hygiene via `python -B D:\Omnia\tools\omnia-skill-parity\validate_skills.py --strict-all-skills`.
