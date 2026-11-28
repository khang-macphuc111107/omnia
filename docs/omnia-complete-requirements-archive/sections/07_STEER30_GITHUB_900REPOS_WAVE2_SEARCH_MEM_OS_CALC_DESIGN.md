# Section 07 — Verification Q&A (`/super-plan` & `/super-run` Real-Command Honesty) & Steer #30: Wave-2 GitHub 900-Repo SOTA Synthesis (`30` Keywords), `Omnia v5.4.0` Full-Stack (`Calc`, `Omni-Search RRF`, `OS/Desktop Probe`, `WCAG 2.2 Design Audit`), `25/25` Skills & `agy-fast v0.27.0`

- **Archive Role:** Complete, 100%-fidelity archival record of the post-Steer-#29 user prompts in session `761c8ffe` (`2026-11-29`, `ADDITIVE_INTAKE`, `token_budget = NULL`):
  1. **Verification Q&A Prompt (Real-Command Truthfulness Across `Omnia`, `Antigravity (agy)`, and `agy-fast`)**
  2. **Steer #30 + Additive Steer #30B (`ADDITIVE_INTAKE`)**: Wave-2A (**`30` keywords × `30` repos = `900` real repo slots / `734` unique / `54` flagship READMEs / `0` errors**) + Wave-2B (**`10` keywords × `30` repos = `300` real repo slots / `298` unique / `20` flagship READMEs / `0` errors**, explicitly adding **`artifact`** and **`harness`** plus `eval`, `context`, `orchestrator`, `reasoning`, `telemetry`, `plugin`, `lsp`, `tui`) = **`1,200` Wave-2 evaluated slots (`1,008` unique Wave-2 repos / `74` Wave-2 READMEs)**, expanding Wave 1 (`630` evaluated slots / `46` READMEs) to a **Grand Union of `1,830` total evaluated GitHub repo slots across `61` keywords/cohorts (`1,519` exact deduplicated unique repositories, `120` flagship README evaluations, `0` errors)**, driving full-stack **`Omnia v5.4.0`**, **`25/25` cross-host skills**, and **`agy-fast v0.27.0`**.
- **Pre-Wave Verified Frozen Baseline:**
  - **`Omnia v5.3.0`**: Commit `33b4e8b5b9d5a468191a459d0a6e99435b230525` (tree `76826066c31c756b29b88bb5678adb9476073543`), `18` Rust crates, `766` passed / `0` failed / `1` ignored (`50` suites), `4/4` strict `clippy -D warnings` PASS, `omnia.exe` `13.321 MiB <= 14 MiB` / `9.09 ms <= 15 ms`, `9/9` MCP tools (`<= 403 B`), `23/23` skills `0` drift, `3/3` independent cleanroom audit rounds (`0` findings), CI/CodeQL 100% green, GitHub Release `v5.3.0` live with `7` assets.
  - **`agy-fast v0.26.0`**: Commit `0e76872450ee28053d8a050cbd8f80b1f8c44cbb`, `152/152` offline Rust tests PASS, `20.06 MiB` binary (`11.06 ms` warm `--version`), `11/11` lazy MCP tools, `PreInvocation` Standing User DNA banner active live.
- **Wave-2 Dataset Snapshot Provenance (External, Read-Only):**
  - Wave-2A: `D:\OmniaData\research\github-30kw-900repo-sota-20261129\github_30kw_900repos.json` (`harvested_at_utc: 2026-11-28T20:40:02.306310+00:00`, `30` keywords, `900` slots, `734` unique, `0` errors) + `flagship_readmes_index.json` (`54` READMEs).
  - Wave-2B: `D:\OmniaData\research\github-10kw-300repo-wave2b-20261129\github_10kw_300repos_wave2b.json` (`harvested_at_utc: 2026-11-28T20:54:02.759167+00:00`, `10` keywords, `300` slots, `298` unique, `0` errors) + `flagship_readmes_wave2b_index.json` (`20` READMEs).
- **Companion Research Dossiers:**
  - **Wave 1 (`630` slots / `46` READMEs):** [`../../research/GITHUB_600_REPOS_SOTA_PART1_AGENT_GRAPH_RAG_SUPER.md`](../../research/GITHUB_600_REPOS_SOTA_PART1_AGENT_GRAPH_RAG_SUPER.md) · [`../../research/GITHUB_600_REPOS_SOTA_PART2_UI_MODERN_ANTI_DETECT_REVERSE_ENG.md`](../../research/GITHUB_600_REPOS_SOTA_PART2_UI_MODERN_ANTI_DETECT_REVERSE_ENG.md)
  - **Wave 2A (`900` slots / `734` unique / `54` READMEs):** [`../../research/GITHUB_900_REPOS_WAVE2_PART1_SEARCH_MEMORY_OS_CALC_CODE_BROWSER.md`](../../research/GITHUB_900_REPOS_WAVE2_PART1_SEARCH_MEMORY_OS_CALC_CODE_BROWSER.md) (`177,355` B, `450` slots) · [`../../research/GITHUB_900_REPOS_WAVE2_PART2_DB_VECTOR_LOCALAI_CANVAS_SECURITY_DEVTOOLS.md`](../../research/GITHUB_900_REPOS_WAVE2_PART2_DB_VECTOR_LOCALAI_CANVAS_SECURITY_DEVTOOLS.md) (`186,966` B, `450` slots)
  - **Wave 2B (`300` slots / `298` unique / `20` READMEs):** `docs/research/GITHUB_300_REPOS_WAVE2B_ARTIFACT_HARNESS_EVAL_CONTEXT_ORCH_TUI.md` (`10` keywords, `300` slots)

---

## 1. Prompt #1 — Verification Q&A: Honest Tri-Target Status of `/super-plan` & `/super-run`

- **Verbatim User Prompt (`100%` Preserved):**
  > `"là cái super run vs super plan có thành lệnh thực thụ ở omnia, agy, agy fast lun chưa, hiểu cho đúng nhé, trl đi"`
- **User Intent:** Demand a strictly honest, zero-marketing verification of whether `/super-plan` and `/super-run` are genuine executable commands across **all three targets** (`Omnia`, `Antigravity (agy)`, and `agy-fast`), distinguishing real compiled/runtime commands from passive docs or closed-binary boundaries.
- **Verified Honest Tri-Target Answer & Gap Closure:**

| Target System | Real Command Status | Verified Surface-by-Surface Reality | Honest Practical Limit & Steer #30 Closure |
|---|---|---|---|
| **`Omnia`** (`D:\Omnia`) | **YES — Real Compiled Commands on `5/5` Surfaces** | **CLI:** `omnia super-plan`, `omnia super-run`, `omnia super <plan\|run\|capabilities\|status\|audit\|complete>`; **TUI:** `/super-plan`, `/super-run` dispatching directly into `NativeSuperEngine::run_prompt`; **HTTP API:** `POST /api/v5/super/{plan,run,cancel,proceed,record-audit,complete}` + `GET /api/v5/super/{status,capabilities,profile}`; **Web App (`ui-v5`):** Super Command Center + Standing User DNA Card; **MCP:** `omnia_super_engine`. | Fully native compiled Rust (`18` crates); zero closed-source shell limitations. |
| **`agy-fast`** (`v0.26.0` -> `v0.27.0`) | **YES on CLI / WebUI / HTTP API / MCP / Hooks; TUI Tab `[7]` Upgraded in `v0.27.0`** | **CLI:** `agy-fast super <plan\|run\|status\|capabilities\|proceed\|audit\|complete>`; **WebUI & HTTP API:** Tab `[7]` 1-click triggers + `POST /api/v1/super/{plan,run}` + `GET /api/v1/super/{status,capabilities}`; **MCP:** `agy-fast_fast` `super_engine` (`11/11` lazy); **Hooks:** `PreInvocation`/`PreToolUse`/`Stop` enforcing `engine_state.json`, `/auto-proceed`, and Standing User DNA. | In `v0.26.0`, `agy-fast` TUI Tab `[7]` displayed live Super status read-only; **Steer #30 (`v0.27.0`) closes that exact gap** by adding direct interactive hotkeys in TUI Tab `[7]` (`[L] Super-Plan` — keeping global `[P]` Privacy Mask collision-free — `[R] Super-Run`, `[A] Cycle Auto-Proceed`, `[X] Stop Super`) plus mouse-clickable action pills and multi-root CWD resolution. |
| **`Antigravity (agy)`** | **YES Inside Chat/IDE/Desktop (`/super-plan`, `/super-run` Slash-Skills + Hooks + MCP); NO Binary Patch on Closed `agy.exe`** | Inside Antigravity Chat/IDE/Desktop, `/super-plan` and `/super-run` are real invocable slash-skill commands (`~/.gemini/config/skills/{super-plan,super-run}/SKILL.md`) backed by executable `agy-fast` `PreInvocation`/`PreToolUse`/`Stop` hooks + live `omnia --mcp` & `agy-fast_fast` MCP tools. | Google's proprietary `agy.exe` CLI binary is closed-source and **strictly never binary-patched** (`DO_NOT_ADOPT` / clean-room invariant); standalone terminal invocations run through `omnia super-plan\|super-run` or `agy-fast super plan\|run`. |

---

## 2. Prompt #2 — Steer #30 Verbatim Mandate & Complete `30`-Keyword (`900`-Slot) Corpus Table

- **Verbatim User Prompt (`100%` Preserved):**
  > `"à bạn kiếm cho từ khoá search, memory, OS, computer, desktop, calc, design, code, browser, mem, OS này nọ, brainstorm thêm tht nhiều các từ khoá r làm như nãy ở trên bạn làm tiếp đi nhé"`
- **User Intent:** Expand Wave 1 (`630` evaluated GitHub repo slots) with a second exhaustive GitHub SOTA sweep starting from the user's explicit domains (`search`, `memory`, `OS`, `computer`, `desktop`, `calc`, `design`, `code`, `browser`, `mem`), brainstorming many additional high-leverage systems/AI/developer keywords (`20` extra brainstormed domains = `30` keywords × `30` repos = **`900` repo slots / `734` unique repos / `54` flagship READMEs / `0` errors**), and immediately executing the same end-to-end tri-target synthesis, skill codification, and full-stack engineering upgrade across **`Omnia v5.4.0`**, **`Antigravity (agy)`**, and **`agy-fast v0.27.0`**.

### Complete Wave-2 `30`-Keyword × `30`-Repo Coverage Ledger (`900` Slots / `734` Unique / `54` Flagship READMEs / `0` Errors)

| # | Keyword | Group | GitHub Query | GitHub `total_count` | Fetched | Top-Starred Repository | Top Stars | Wave-2 Dossier |
|---:|---|---|---|---:|---:|---|---:|---|
| 01 | `search` | `user-explicit` | `search` | `1,343,198` | `30` | `firecrawl/firecrawl` | `212,205` | Part 1 (`450` slots) |
| 02 | `memory` | `user-explicit` | `memory` | `519,241` | `30` | `affaan-m/ECC` | `312,405` | Part 1 (`450` slots) |
| 03 | `OS` | `user-explicit` | `OS` | `1,229,291` | `30` | `openclaw/openclaw` | `395,371` | Part 1 (`450` slots) |
| 04 | `computer` | `user-explicit` | `computer` | `746,679` | `30` | `freeCodeCamp/freeCodeCamp` | `459,696` | Part 1 (`450` slots) |
| 05 | `desktop` | `user-explicit` | `desktop` | `574,315` | `30` | `flutter/flutter` | `181,372` | Part 1 (`450` slots) |
| 06 | `calc` | `user-explicit` | `calc` | `2,129,772` | `30` | `microsoft/calculator` | `31,101` | Part 1 (`450` slots) |
| 07 | `design` | `user-explicit` | `design` | `2,696,046` | `30` | `donnemartin/system-design-primer` | `379,600` | Part 1 (`450` slots) |
| 08 | `code` | `user-explicit` | `code` | `7,793,447` | `30` | `freeCodeCamp/freeCodeCamp` | `459,696` | Part 1 (`450` slots) |
| 09 | `browser` | `user-explicit` | `browser` | `719,244` | `30` | `vercel/next.js` | `143,754` | Part 1 (`450` slots) |
| 10 | `mem` | `user-explicit` | `mem` | `646,351` | `30` | `thedotmack/claude-mem` | `120,389` | Part 1 (`450` slots) |
| 11 | `terminal` | `brainstormed` | `terminal` | `358,166` | `30` | `ohmyzsh/ohmyzsh` | `190,852` | Part 1 (`450` slots) |
| 12 | `editor` | `brainstormed` | `editor` | `452,700` | `30` | `microsoft/vscode` | `195,716` | Part 1 (`450` slots) |
| 13 | `workflow` | `brainstormed` | `workflow` | `648,368` | `30` | `n8n-io/n8n` | `212,370` | Part 1 (`450` slots) |
| 14 | `mcp` | `brainstormed` | `mcp` | `556,079` | `30` | `morluto/rea` | `482,073` | Part 1 (`450` slots) |
| 15 | `sandbox` | `brainstormed` | `sandbox` | `273,216` | `30` | `bytedance/deer-flow` | `85,901` | Part 1 (`450` slots) |
| 16 | `database` | `brainstormed` | `database` | `1,307,473` | `30` | `supabase/supabase` | `115,505` | Part 2 (`450` slots) |
| 17 | `vector` | `brainstormed` | `vector` | `219,099` | `30` | `Graphify-Labs/graphify` | `154,561` | Part 2 (`450` slots) |
| 18 | `local-ai` | `brainstormed` | `local ai llm` | `26,309` | `30` | `JuliusBrussee/caveman` | `123,487` | Part 2 (`450` slots) |
| 19 | `voice` | `brainstormed` | `voice` | `452,273` | `30` | `debpalash/VoiceStudio` | `119,751` | Part 2 (`450` slots) |
| 20 | `vision` | `brainstormed` | `vision` | `438,907` | `30` | `Significant-Gravitas/AutoGPT` | `188,204` | Part 2 (`450` slots) |
| 21 | `automation` | `brainstormed` | `automation` | `1,044,870` | `30` | `n8n-io/n8n` | `212,370` | Part 2 (`450` slots) |
| 22 | `notebook` | `brainstormed` | `notebook` | `340,657` | `30` | `mlabonne/llm-course` | `85,312` | Part 2 (`450` slots) |
| 23 | `canvas` | `brainstormed` | `canvas` | `220,648` | `30` | `excalidraw/excalidraw` | `136,457` | Part 2 (`450` slots) |
| 24 | `knowledge` | `brainstormed` | `knowledge` | `384,278` | `30` | `trimstray/the-book-of-secret-knowledge` | `262,097` | Part 2 (`450` slots) |
| 25 | `debug` | `brainstormed` | `debug` | `180,655` | `30` | `x64dbg/x64dbg` | `50,418` | Part 2 (`450` slots) |
| 26 | `profiler` | `brainstormed` | `profiler` | `7,998,884` | `30` | `searxng/searxng` | `39,975` | Part 2 (`450` slots) |
| 27 | `security` | `brainstormed` | `security` | `824,853` | `30` | `morluto/rea` | `482,073` | Part 2 (`450` slots) |
| 28 | `network` | `brainstormed` | `network` | `1,421,629` | `30` | `awesome-selfhosted/awesome-selfhosted` | `341,364` | Part 2 (`450` slots) |
| 29 | `sync` | `brainstormed` | `sync` | `355,358` | `30` | `syncthing/syncthing` | `90,970` | Part 2 (`450` slots) |
| 30 | `devtools` | `brainstormed` | `devtools` | `27,317` | `30` | `ChromeDevTools/chrome-devtools-mcp` | `59,706` | Part 2 (`450` slots) |

- **Combined Wave 1 + Wave 2A Subtotal:** `630` (Wave 1) + `900` (Wave 2A) = `1,530` evaluated slots (`100` flagship READMEs).

### Prompt #2B — Additive Steer #30B Verbatim Mandate & Complete Wave-2B `10`-Keyword (`300`-Slot) Table

- **Verbatim User Additive Prompt (`100%` Preserved — `Steer #30B`, `ADDITIVE_INTAKE`, `token_budget = NULL`):**
  > `"à bạn kiếm cho từ khoá search, memory, OS, computer, desktop, calc, design, code, browser, mem, OS này nọ, brainstorm thêm tht nhiều các từ khoá r làm như nãy ở trên bạn làm tiếp đi nhé, artifact, harness các kiểu nữa lun đi nhé, cứ làm tiếp đi nha"`
- **User Intent:** Explicitly extend Steer #30 additively with **`artifact`** and **`harness`** plus `8` companion brainstormed systems keywords (`eval`, `context`, `orchestrator`, `reasoning`, `telemetry`, `plugin`, `lsp`, `tui` = **`10` keywords × `30` repos = `300` MORE repo slots / `298` unique / `20` flagship READMEs / `0` errors**) without cancelling or dropping any Wave-2A work, documented in `docs/research/GITHUB_300_REPOS_WAVE2B_ARTIFACT_HARNESS_EVAL_CONTEXT_ORCH_TUI.md`.

| # | Keyword | Group | GitHub Query | GitHub `total_count` | Fetched | Top-Starred Repository | Top Stars | Wave-2B Dossier |
|---:|---|---|---|---:|---:|---|---:|---|
| 01 | `artifact` | `user-explicit-steer30b` | `artifact` | `83,884` | `30` | `LibreChat-AI/LibreChat` | `47,622` | Wave-2B (`300` slots) |
| 02 | `harness` | `user-explicit-steer30b` | `agent harness` | `37,240` | `30` | `affaan-m/ECC` | `312,409` | Wave-2B (`300` slots) |
| 03 | `eval` | `brainstormed-wave2b` | `llm agent eval benchmark` | `365` | `30` | `benchflow-ai/awesome-evals` | `1,053` | Wave-2B (`300` slots) |
| 04 | `context` | `brainstormed-wave2b` | `context engineering llm` | `859` | `30` | `ai-boost/awesome-prompts` | `9,339` | Wave-2B (`300` slots) |
| 05 | `orchestrator` | `brainstormed-wave2b` | `agent orchestrator` | `45,299` | `30` | `crewAIInc/crewAI` | `61,339` | Wave-2B (`300` slots) |
| 06 | `reasoning` | `brainstormed-wave2b` | `reasoning llm` | `15,906` | `30` | `VectifyAI/PageIndex` | `40,833` | Wave-2B (`300` slots) |
| 07 | `telemetry` | `brainstormed-wave2b` | `telemetry observability` | `2,674` | `30` | `vectordotdev/vector` | `22,998` | Wave-2B (`300` slots) |
| 08 | `plugin` | `brainstormed-wave2b` | `plugin architecture` | `3,820` | `30` | `draft-js-plugins/draft-js-plugins` | `4,083` | Wave-2B (`300` slots) |
| 09 | `lsp` | `brainstormed-wave2b` | `language server protocol lsp` | `759` | `30` | `dense-analysis/ale` | `14,029` | Wave-2B (`300` slots) |
| 10 | `tui` | `brainstormed-wave2b` | `terminal ui tui` | `2,604` | `30` | `gitui-org/gitui` | `22,694` | Wave-2B (`300` slots) |

- **Exact Grand Union Across All 3 Waves (Wave 1 + Wave 2A + Wave 2B):**
  - **Evaluated Slots:** `630` (Wave 1) + `900` (Wave 2A) + `300` (Wave 2B) = **`1,830` total evaluated GitHub repository slots** across **`61` keywords/cohorts** (`1,200` Wave-2 slots across `40` keywords).
  - **Exact Deduplicated Unique Repositories:** Wave 1 = `614` (case-insensitive unique), Wave 2A = `734`, Wave 2B = `298`, Wave 2 (2A + 2B) = **`1,008`**, **Grand Union (Wave 1 ∪ Wave 2A ∪ Wave 2B) = `1,519` unique repositories**.
  - **Flagship README Deep-Reads:** `46` (Wave 1) + `54` (Wave 2A) + `20` (Wave 2B) = **`120` deep-read README evaluations**, with `0` API errors and `0` skipped entries.

---

## 3. Tri-System Steer #30 Implementation Matrix (`Omnia v5.4.0` + `Antigravity` + `agy-fast v0.27.0`)

| Capability Pillar | `Omnia v5.4.0` (`D:\Omnia`) | `Antigravity (agy)` (`25/25` Skills) | `agy-fast v0.27.0` |
|---|---|---|---|
| **1. Deterministic Scientific, Unit, Programmer & LLM VRAM Calculator (`calc`)** | Zero-dep, `0`-unsafe `omnia_core::calc_engine` (Pratt parser, `+ - * / ^ %`, unary, factorial `!`, implicit mul, `let` bindings, `0x`/`0b`/`0o` bitwise + `to hex\|bin\|oct\|dec`, physical/data/bandwidth/temp/angle units, `vram(params_b, quant_bits, ctx_k, overhead_pct)`, `kv_cache(...)`, `shannon_entropy(...)`, `bw_time(...)`, depth/len safety caps); Studio `POST /api/v5/calc/eval`; CLI `omnia calc`; TUI `/calc`; **10th MCP tool `omnia_calc` (`<= 350 B`)**; `ui-v5` inline Calc Widget inside `CommandPalette.tsx`. | Direct MCP call via `omnia_calc` + skill `omni-search-memory-os` + `/super-plan`/`/super-run` workflows. | `native/src/calc.rs` (`agy-fast calc`, `POST /api/v1/calc`, `GET /api/v1/calc/capabilities`, WebUI Tab `[7]` `#calcStudioCard` with VRAM/KV-cache/unit/hex presets). |
| **2. 4-Way RRF Omni-Search & Ebbinghaus Temporal Memory Decay (`search` / `memory` / `mem`)** | Studio `POST /api/v5/search/omni` unifying `GraphifyIndex`, `MemoryGraph`, `ProactiveRag`/`ResearchVault`, and `SkillRegistry` via Reciprocal Rank Fusion (RRF); CLI `omnia search`; TUI `/search`; `ui-v5` `CommandPalette.tsx` Omni-Search RRF score/source badges. | New cross-host skill **`omni-search-memory-os`** mirrored across all `4` host skill roots (`25/25` validated, `0` drift). | Ebbinghaus temporal memory decay & consolidation in `memory*`, multi-root CWD fix, and `batch_search` parity. |
| **3. Lawful Read-Only OS, Desktop, Browser & Computer-Use Readiness Probe (`OS` / `computer` / `desktop` / `browser`)** | Zero-unsafe `omnia_workspace_ops::os_desktop_probe::probe_os_desktop_snapshot` (OS/arch/cores/page-size, safe `PATH` shell tool probe without spawning, read-only standard browser install detection without reading user profiles/cookies, computer-use readiness & explicit safety boundaries `no_captcha_bypass` / `no_oauth_read` / `no_keylogging`); Studio `GET /api/v5/os/snapshot`; CLI `omnia os-probe`; TUI `/os`; `ui-v5` `SystemHardwarePanel.tsx` OS Readiness card. | Documented lawful grounding & safety boundaries codified in `omni-search-memory-os` skill. | Bound-port & strict path/OAuth isolation preserved in `guard.rs`/`webui.rs`/`inspect.rs`. |
| **4. WCAG 2.2 AA/AAA Design System & Token Auditor (`design` / `code`)** | `omnia_workspace_ops::os_desktop_probe::{audit_design_tokens_str, audit_design_tokens_path}` (CSS custom properties + JSON tokens, exact sRGB gamma WCAG 2.2 relative luminance & contrast ratios `AAA >= 7.0` / `AA >= 4.5` / `AA_LARGE_UI >= 3.0` / `FAIL < 3.0`, `backdrop-filter` low-VRAM warning, offline CSP external CDN warning, `prefers-reduced-motion` & `:focus-visible` checks, `design_score 0..100`, strict UNC/device/`.env`/OAuth denial); Studio `POST /api/v5/design/audit`; CLI `omnia design-audit`; TUI `/design`; `ui-v5` `SystemHardwarePanel.tsx` Design/WCAG Auditor card. | New cross-host skill **`design-systems-ui-craft`** mirrored across all `4` host skill roots (`25/25` validated, `0` drift). | Strict zero-CDN / zero-`backdrop-filter` CSP WebUI + Vietnamese IME focus preservation enforced. |
| **5. Direct TUI `/super-plan` & `/super-run` Ergonomics & Manifest Parity** | Already real on `5/5` surfaces (CLI, TUI, HTTP API, Web App, MCP). | Real slash-skills `/super-plan` & `/super-run` + `PreInvocation`/`PreToolUse`/`Stop` hooks + `user-standing-profile` + `25/25` skills (`0` drift). | **TUI Tab `[7]` Direct Interactive Hotkeys (`[L] Super-Plan` [collision-free with `[P]` Privacy Mask], `[R] Super-Run`, `[A] Cycle Auto-Proceed`, `[X] Stop Super`)** + mouse pills, `package.json`/`plugin.json` `0.27.0`, and `rules/AGENTS.md <= 18 KB` byte-identical across repo & installed plugin. |

---

## 4. Cross-Links to Canonical Archive & Workspace Traceability

- **Archive Entry Points:** [`../README.md`](../README.md) · [`../MASTER_USER_REQUIREMENTS.md`](../MASTER_USER_REQUIREMENTS.md) · [`../SOURCE_PROVENANCE_INDEX.md`](../SOURCE_PROVENANCE_INDEX.md) · [`../MANIFEST_DOWNLOADS_OMNIA.md`](../MANIFEST_DOWNLOADS_OMNIA.md)
- **Prior Archive Sections:** [`01`](01_ANTIGRAVITY_C_BRAIN_AND_ACTIVE_SESSIONS.md) · [`02`](02_ANTIGRAVITY_E_BRAIN_AND_GEMINI_SHARES.md) · [`03`](03_HISTORICAL_CODEX_ALL_THREADS.md) · [`04`](04_HISTORICAL_CLAUDE_ALL_SESSIONS.md) · [`05`](05_DOWNLOADS_CHATGPT_KM_OMNIA_AND_DOCS_SPECS.md) · [`06`](06_STEER29_GITHUB_600REPOS_AND_PERSONALIZED_DNA.md)
- **Synchronized Workspace Traceability:** [`../../handoff/USER_PROMPT_REQUIREMENTS_MATRIX.md`](../../handoff/USER_PROMPT_REQUIREMENTS_MATRIX.md) (`REQ-V5-20`) · [`../../workspace/STEER_QUEUE.md`](../../workspace/STEER_QUEUE.md) (`Steer #30`) · [`../../workspace/PROMPTS.md`](../../workspace/PROMPTS.md)
- **Wave 1 & Wave 2 Cross-Host Skills (`25/25` Valid, `0` Drift):** [`user-standing-profile`](../../../.agents/skills/user-standing-profile/SKILL.md) · [`omni-search-memory-os`](../../../.agents/skills/omni-search-memory-os/SKILL.md) · [`design-systems-ui-craft`](../../../.agents/skills/design-systems-ui-craft/SKILL.md)
