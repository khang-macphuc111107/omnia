---
name: tri-target-unified-bridge
description: Unified 3x3 cross-integration matrix, 25-tool MCP router (14 Omnia + 11 agy-fast_fast), CLI/TUI/WebUI API parity map, 7-gate deterministic verification, ToS boundaries, and zero-collision cross-host skill mirror protocol across Omnia, Antigravity (agy), and agy-fast. Use when coordinating multi-surface workflows, checking capability equivalence, selecting MCP tools, or auditing Antigravity global skill and plugin layouts.
---

# Tri-Target Unified Bridge (Omnia <-> agy <-> agy-fast)

Operate **Omnia v5.5.0**, **agy-fast v0.28.0**, and **Antigravity (`agy`)** as one coherent 3-target engineering fabric. Every foundational capability, CLI command, API route, MCP tool, and verification gate maps deterministically across all three targets without shadowing native host built-ins.

## 1. 3x3 Cross-Integration Capability Matrix

| Capability Domain | Omnia (`v5.5.0`) | `agy-fast` (`v0.28.0`) | Antigravity (`agy`) |
| --- | --- | --- | --- |
| **Super Plan & Continuous Run** | `omnia super-plan` / `omnia super-run`; Studio `POST /api/v5/super/{plan,run,cancel}` | `agy-fast super plan|run`; MCP `super_engine`; TUI Tab `[7]` `[L]` Plan / `[R]` Run | Native `/super-plan`, `/super-run` workflows + `super-plan`, `super-run` skills |
| **Auto-Proceed & Mode Flags** | Studio `POST /api/v5/super/proceed`; additive steer queue (`tokenBudget = null`) | `agy-fast proceed [status\|on\|off\|standard\|full\|audit]`; TUI `[A]` Cycle / `[X]` Cancel | `/auto-proceed` command + `auto-proceed` skill + PreToolUse `RequestFeedback` guard |
| **Standing User Profile** | `omnia profile`; TUI `/profile`; Studio `POST /api/v5/super/profile` (`Z-01..Z-11`) | `agy-fast profile`; WebUI `GET/POST /api/v1/profile` | Global `user-standing-profile` skill + `GEMINI.md` Section 0 DNA |
| **Tri-Target Bridge Matrix** | `omnia bridge`; TUI `/bridge`; Studio `GET /api/v5/bridge/tri-target`; MCP `omnia_tri_bridge` | `agy-fast bridge`; WebUI `GET /api/v1/bridge`; TUI Tab `[7]` `tri_bridge_line` | `tri-target-unified-bridge` cross-host skill parity contract |
| **Deterministic 7-Gate Verify** | `omnia verify`; TUI `/verify`; Studio `POST /api/v5/verify` | `agy-fast verify` (7 deterministic gates) + MCP `run_checks` | `omni-deterministic-verifiers` (`scripts/verify_pack.py`) |
| **Deterministic Scientific Calc** | `omnia calc`; TUI `/calc`; Studio `POST /api/v5/calc/eval`; MCP `omnia_calc` | `agy-fast calc`; WebUI `GET /api/v1/calc/capabilities`, `POST /api/v1/calc` | Paired with `omni-search-memory-os` deterministic math rules |
| **Binary & Supply-Chain Inspect** | `omnia inspect`; TUI `/inspect`; Studio `/api/v5/inspect/{formats,artifact}`; MCP `omnia_artifact_inspect` | `agy-fast inspect`; WebUI `POST /api/v1/inspect` | `sota-binary-and-supplychain-inspector` global skill |
| **4-Way RRF Omni-Search** | `omnia search`; TUI `/search`; Studio `POST /api/v5/search/omni`; MCP `omnia_omni_search` | `agy-fast omni-search`; WebUI `POST /api/v1/search/omni`; MCP `batch_search`/`research_vault` | `omni-search-memory-os` + `deep-research` + `rag_search` |
| **Read-Only OS/Browser Probe** | `omnia os-probe`; TUI `/os`; Studio `GET /api/v5/os/snapshot`; MCP `omnia_os_probe` | `agy-fast os-probe`; WebUI `GET /api/v1/os-probe`; MCP `workspace_health` | OS probe via read-only tools only (never probe undocumented IPC) |
| **Design System & WCAG Audit** | `omnia design-audit`; TUI `/design`; Studio `POST /api/v5/design/audit`; MCP `omnia_design_audit` | `agy-fast design-audit`; WebUI `POST /api/v1/design-audit`; MCP `canvas_studio` | `design-systems-ui-craft` global skill (`87/87` WCAG tokens) |
| **Learn & Memory Continuity** | `omnia learn` / `memory` crate + `D:\OmniaData\memory\global_lessons.md` | `agy-fast learn [add\|mine\|sync\|list\|audit]`; MCP `memory_sync` | Built-in `/learn` (NEVER shadow!) + `global-lessons` references |
| **Net / Speedtest Diagnostics** | `omnia net`; Studio `/api/v5/network/*`; MCP `omnia_net_lab` | `agy-fast net` / network probes via `workspace_health` | Delegated through Omnia or `agy-fast` probes |

### 7-Gate Verification Scope (`POST /api/v5/verify` & CLI `verify`)

Run `all` or select individual deterministic scopes:
`preservation` | `contrast` | `tokens` | `secrets` | `skill-doctor` | `slop` | `hygiene`

## 2. Complete 25-Tool Unified MCP Inventory

Both MCP servers expose non-overlapping complementary toolsets (`14 + 11 = 25` tools total):

### Omnia MCP Server (`omnia --mcp`, 14 Tools)
- **Core Skills, Graph & RAG (`4`)**: `omni_search_skills`, `omni_load_skill`, `graphify_query`, `rag_search`
- **Super-Harness, Reasoning, Network & Studio (`4`)**: `omnia_super_engine`, `omnia_deep_think`, `omnia_net_lab`, `omnia_studio_bridge`
- **Inspector & Math (`2`)**: `omnia_artifact_inspect`, `omnia_calc`
- **Steer #31 Unified Parity (`4`)**: `omnia_omni_search`, `omnia_os_probe`, `omnia_design_audit`, `omnia_tri_bridge`

### `agy-fast` Fast MCP Server (`agy-fast_fast`, 11 Lazy Tools)
- **Code Navigation & Edits (`5`)**: `batch_search`, `apply_edits`, `read_slices`, `quick_outline`, `run_checks`
- **Memory, Health, Vault & Skills (`4`)**: `memory_sync`, `workspace_health`, `research_vault`, `omni_skills`
- **Orchestration & Canvas (`2`)**: `super_engine`, `canvas_studio`

### Routing Heuristic
1. Use **`agy-fast_fast`** for fast indexed file search (`batch_search`), exact line slicing (`read_slices`), symbol outlines (`quick_outline`), batch verification (`run_checks`), 3-way lesson sync (`memory_sync`), and `agy-fast` Super state (`super_engine`).
2. Use **`omnia --mcp`** for Graphify bidirectional AST/doc queries (`graphify_query`), workspace/cross-target RAG (`rag_search`, `omnia_omni_search`), deterministic artifact/UI/OS inspection (`omnia_artifact_inspect`, `omnia_design_audit`, `omnia_os_probe`), scientific math (`omnia_calc`), network diagnostics (`omnia_net_lab`), and live tri-target bridge state (`omnia_tri_bridge`).
3. Use **native `agy` slash commands** (`/plan`, `/goal`, `/learn`, `/compact`, `/schedule`, `/grill-me`) directly when operating inside Antigravity chat sessions.

## 3. Antigravity Global Skills & Plugin Layout

Maintain strict zero-collision placement across all 4 synced hosts (`[OMNIA_ROOT]\.agents\skills`, `[HOME]\.codex\skills`, `[HOME]\.agents\skills`, and `[GEMINI_CONFIG]\skills`):

- **Exact `25` Global Antigravity Skills (`[GEMINI_CONFIG]\skills\`)**:
  - `8` prior global host/workflow skills (`auto-proceed`, `design-systems-ui-craft`, `global-lessons`, `omni-deterministic-verifiers`, `omni-search-memory-os`, `sota-agent-harness-and-graph-rag`, `sota-binary-and-supplychain-inspector`, `super-plan`, `super-run`, `token-economics-and-context-compaction`, `user-standing-profile`, `vietnamese-typo-intent-inference` — comprising `8` non-Omnia host skills + `4` mirrored Omnia flagships).
  - `+12` remaining non-colliding Omnia flagship skills (`additive-steer-queue`, `autonomous-power-continuity`, `codex-mcp-namespace-diagnostics`, `deep-clean`, `deep-cpp-native`, `deep-general-graph-orchestration`, `deep-proposal`, `deep-steer`, `goal-plan-loop-dod`, `omni-bilingual-skill-router`, `omnia-session-governance-handoff`, `super-plan-run-lifecycle`) -> `16` mirrored Omnia flagships total.
  - `+1` **`tri-target-unified-bridge`** (`25` total in `[GEMINI_CONFIG]\skills\`).
- **Strict Non-Collision Exclusions (NEVER copy into `[GEMINI_CONFIG]\skills\`)**:
  - NEVER create `[GEMINI_CONFIG]\skills\learn\` — shadows Antigravity's built-in `/learn` command.
  - DO NOT copy `deep-think` or `deep-research` — already provided globally by the installed `agy-fast` Antigravity plugin.
  - DO NOT dump `kdense-*` research projections into `[GEMINI_CONFIG]\skills\` — keep those workspace-scoped in Omnia / Codex / `[HOME]\.agents\skills`.
- **Antigravity Plugins Inventory (`25` Directories under `[GEMINI_CONFIG]\plugins\`)**:
  - `22` enabled plugins (including `agy-fast`) + **`3` disabled plugins**: `figma`, `postman`, `google-developer-knowledge`. Inform users rather than calling unavailable tools from those 3 disabled plugins until enabled via Antigravity Plugins Manager.

## 4. Security, Privacy & ToS Boundaries

1. **Loopback Host/Origin Enforcement**: Studio and WebUI bridges accept strictly bound loopback `Host`/`Origin` headers matching the active listener port. Reject DNS rebinding or non-loopback origins.
2. **SSRF & Redirect Guards**: Resolve DNS and block private/loopback/link-local/IMDS IPs before outbound web fetches, validating every HTTP redirect hop.
3. **Auth / CAPTCHA / ToS Non-Bypass**: Never bypass OAuth gates, login walls, paywalls, rate limits, or CAPTCHAs; stop cleanly and report `auth_required` or `captcha_blocked`. Never inspect undocumented local IPC endpoints or tamper with permissions/hooks.
4. **Zero-Secret & Zero-Personal-Path Hygiene**: Shared skills and fixtures must contain `0` real credentials/tokens/cookies (use unmistakable RFC-2606 hosts and `dummy`/`synthetic`/`example` markers), `0` user-specific home paths, pure UTF-8 without BOM, Unix `LF`, and `0` trailing whitespace.
5. **Cross-Host Parity Gate**: Validate every skill change with `python -B tools/omnia-skill-parity/validate_skills.py --strict-all-skills` (`0` invalid, `0` drift, `0` missing mirrors) and `python -B tools/omnia-consolidated-audit/audit.py --secret-scope all`.
