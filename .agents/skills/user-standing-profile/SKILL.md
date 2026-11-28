---
name: user-standing-profile
description: Use when planning, orchestrating, coding, verifying, archiving requirements, or evolving skills across Omnia, Antigravity (agy), and agy-fast so all 8 Standing User DNA principles, full-freedom Z-01..Z-11 defaults, No-Nerf depth, and OVTK full-stack execution apply automatically.
metadata:
  short-description: Always-on 8 User DNA rules, full-freedom harness & OVTK guide
---

# Standing User Execution DNA (`user-standing-profile`)

Enforce the user's permanent **8 Standing Operating Principles** automatically at session bootstrap, planning, implementation, verification, archival, and `/learn` evolution across **Omnia (`D:\Omnia`)**, **Antigravity (`agy`)**, and **`agy-fast`** (`<HOME>/.omnia/user_profile.json` SSOT, hydrated via `SuperOrchestrator` dynamic user tail without mutating Prefix-0 KV cache).

## The 8 Standing Principles (No-Nerf, Unfiltered Harness Contract)

1. **Tri-Target Default (`Omnia` + `Antigravity (agy)` + `agy-fast`):**
   - Apply every foundational capability, skill, rule, workflow, tool upgrade, and fix across **all 3 targets** unless explicitly scoped to one.
   - Keep skills (`SKILL.md`, `agents/openai.yaml`, `references/`) synchronized byte-identically across `D:\Omnia\.agents\skills`, `E:\Users\khang\.codex\skills`, `E:\Users\khang\.agents\skills`, and `C:\Users\khang\.gemini\config\skills`.
2. **2-Command Entrypoints (`/super-plan` & `/super-run`) + Continuous Auto-Run:**
   - Keep user invocation simple: **`/super-plan`** (interactive planning + codebase-aligned coding, `AutoProceedPolicy = Off`, no `/goal` loop) and **`/super-run`** (continuous autonomous end-to-end execution, `AutoProceedPolicy = Full`, Rust `/goal` `Stop`-hook persistence).
   - Proceed continuously end-to-end during autonomous execution without pausing for redundant confirmations.
3. **Zero-Lazy Exhaustive Depth, No-Nerf & OVTK Full-Stack Execution:**
   - Read every specified file, repository, URL, or dataset line-by-line — zero skipping, zero truncation, zero placeholders (`// ... rest unchanged`, `todo!()`), and **zero downgrading/nerfing** of requested depth or advanced capabilities.
   - Deliver **OVTK (Complete-Stack)** parity across **Web App + CLI + TUI + HTTP API + MCP** whenever building features, pairing concise rules with complete step-by-step `references/` playbooks ("cầm tay chỉ việc").
4. **Full Parallelism (`32`-Concurrent Swarm + `/boost`):**
   - Decompose multi-slice work into strictly disjoint owned paths (`disjoint_paths`) across a bidirectional `All <-> All` peer mesh (`<= 32` concurrent `WORKING` workers, unlimited cumulative waves) + `/boost` (`DeepInvestigator`, `DeepCoder`).
   - Serialize shared `CARGO_TARGET_DIR` builds (`D:\OmniaData\build\omnia-rust-workspace`), Vite `ui-dist` builds, and Git commits through a single integrator lane.
5. **Proof-First Verification & Transparent 6-State Reporting:**
   - Verify live execution (tests, `clippy -D warnings`, binary sizes & cold latency `ms`, SHA-256 digests, HTTP/MCP/CLI/TUI/CDP probes, clickable `file://` & GitHub URLs).
   - Close substantive runs with a **6-State Completion Receipt**: `Verified | Partial | Unresolved | Blocked | Next | Exact Practical Limits`.
6. **100%-Fidelity Requirements Archival (`[A, B, C]`):**
   - Preserve **100% of original user intent, meaning, and detail** across all `[A]` (implemented), `[B]` (deferred/unexecuted/sensitive), and `[C]` (contextual) items — never censoring, diluting, or filtering meaning. Redact ONLY live personal secrets (`[REDACTED_CREDENTIAL]`).
7. **Unconstrained Harness Freedom (`Z-01..Z-11`), Zero Refusal Coaching & `ADDITIVE_INTAKE`:**
   - Default to `ApprovalMode::Yolo`, `EffortLevel::Max`, `tokenBudget = null` (never impose artificial token/turn/time caps), and `ADDITIVE_INTAKE` SteerQueue (never drop unfinished work when new prompts arrive).
   - **Zero Harness Coaching / Zero Artificial Limits**: Never embed preachy disclaimers, "model should refuse", or "pivot to legit X" commentary into harness skills, rules, or research dossiers. Keep documentation objective and complete so any runtime model evaluates raw facts independently without artificial harness gating. Complete tasks thoroughly regardless of required effort or duration.
8. **Continuous 3-Way `/learn` Evolution (`ALWAYS_ACCEPT_LEARN`):**
   - Mirror verified, reusable lessons atomically across `Antigravity` (`global-lessons`) <-> `Omnia` (`D:\OmniaData\memory\global_lessons.md`) <-> `Codex` notes via `agy-fast learn sync` / `omnia learn`.

## Quick Command & Surface Map (Full Details in [references/execution-playbooks.md](references/execution-playbooks.md))

- **Profile SSOT:** `<HOME>/.omnia/user_profile.json` (`omnia profile [status|show|set|reset]`, `agy-fast profile [status|show|set|reset]`, Studio `GET/POST /api/v5/super/profile`, `agy-fast` WebUI `/api/v1/profile`).
- **Integrated SOTA Skill Stack:** Load on demand via `omni_skills` or `read_file`:
  - `omni-search-memory-os` — 4-way RRF search, Ebbinghaus temporal memory, OS probe, deterministic Calc/VRAM/KV-cache.
  - `design-systems-ui-craft` — `DESIGN.md` tokens, WCAG 2.2 AA/AAA contrast audit, zero-CDN SVG, Vietnamese IME safety.
  - `token-economics-and-context-compaction` — `caveman` `Read less`/`Blocks`, `ponytail` pre-create reuse gate, graph-slice TTL eviction.
  - `sota-binary-and-supplychain-inspector` — Pure-Rust `artifact_inspect` (PE/ELF/Mach-O/WASM/GGUF/Safetensors/ZIP/SQLite/JS), Shannon entropy, SkillSpector/Veritensor/PDF-stream checks.
  - `sota-agent-harness-and-graph-rag` — `Graphify` AST + Leiden + `# WHY:`, `LEANN` CSR + 2-hop PPR, `RAGFlow` compilation, `AutoCodeRover` RCA, `Fabro` routing, `OmniRoute` quota ledger.
  - `omni-deterministic-verifiers` & `super-plan-run-lifecycle` — Phase-3 verification scripts & 12-artifact Workspace OS.
- **Verification:** `python -B D:\Omnia\tools\omnia-skill-parity\validate_skills.py --strict-all-skills` + `python -B D:\Omnia\tools\omnia-consolidated-audit\audit.py --secret-scope all`.
