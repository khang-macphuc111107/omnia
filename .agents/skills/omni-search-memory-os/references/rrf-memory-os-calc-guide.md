# Omni Search, Temporal Memory, OS Probe & Deterministic Calc Playbook

## 1. Exact Payloads & CLI Recipes

### A. Deterministic Calculator (`calc_engine` & `agy-fast calc`)
```powershell
# Omnia CLI (pure Rust, zero external deps)
omnia calc "vram(8, 4, 32, 15)"
omnia calc "kv_cache(32, 8, 128, 32768, 2)"
omnia calc "let size_gb = 14.5; bw_time(size_gb, 350)"
omnia calc "0xdeadbeef xor 0xff00ff00 to hex"
omnia calc "100 GiB to MB"

# agy-fast CLI + HTTP
agy-fast calc "vram(70, 4, 16, 12)"
Invoke-RestMethod -Method Post http://127.0.0.1:<port>/api/v5/calc/eval -ContentType 'application/json' -Body '{"expression":"vram(7,4,8,10)"}'
```
- **MCP Invocation:** `call_mcp_tool(ServerName="omnia", ToolName="omnia_calc", Arguments={ "expression": "kv_cache(40, 8, 128, 16384, 2)" })`.
- **Fallback Chain:** `omnia:omnia_calc` -> `omnia calc "..."` -> `agy-fast calc "..."` -> `POST /api/v1/calc`.

### B. 4-Way RRF Omni-Search (`omnia search`)
```powershell
# CLI & HTTP
omnia search "StandingUserProfile" --limit 15
Invoke-RestMethod -Method Post http://127.0.0.1:<port>/api/v5/search/omni -ContentType 'application/json' -Body '{"query":"artifact_inspect","limit":20}'
```
- **MCP Combo:** Run `agy-fast_fast:batch_search` (up to 20 packed lexical/BM25/symbol queries) + `omnia:graphify_query` (AST edges) + `omnia:rag_search` (Memory/Vault) concurrently, then merge top hits by `1 / (60 + rank)`.

### C. OS, Desktop & Computer-Use Readiness (`omnia os-probe`)
```powershell
omnia os-probe --json
Invoke-RestMethod -Method Get http://127.0.0.1:<port>/api/v5/os/snapshot
```
- Verify before running Win32 GUI/UIA/WebView2 QA: `uiaServerAvailable == true`, `webview2RuntimePresent == true`, `conptySupported == true`, `dpiAwareManifestPresent == true`, `cargoTargetDirConfigured == true`.

---

## 2. Temporal Ebbinghaus Memory Consolidation Checklist

1. **Capture on Milestone:** `call_mcp_tool("agy-fast_fast", "memory_sync", { "action": "retain", "key": "<slug>", "content": "<concise fact + file://#L>", "cwd": "<ws>" })`.
2. **Distill Reusable Invariant:** `agy-fast learn add --scope global --title "<title>" --body "<root cause + exact fix>"` followed by `agy-fast learn sync` (3-way Antigravity <-> `D:\OmniaData\memory\global_lessons.md` <-> Codex notes).
3. **Prevent Context Bloat (`codegraph` 80% Finding):** Whenever inspecting `>150` lines of graph/search results, summarize into 3–5 exact `path:line` anchors inside working notes and avoid re-embedding raw file dumps across turns.
