# Step-by-Step Execution Playbooks Across Omnia, Antigravity & agy-fast

Actionable "hands-on" execution paths, payloads, and fallback chains for every Standing DNA principle.

---

## 1. Session Bootstrap & Multi-Root CWD Resolution

1. **Resolve Profile & Governance State:**
   - Inspect `<HOME>/.omnia/user_profile.json` (`USERPROFILE` on Windows, e.g. `C:\Users\<user>\.omnia\user_profile.json`, or `OMNIA_USER_PROFILE_PATH`).
   - Run `call_mcp_tool("agy-fast_fast", "memory_sync", { "action": "reflect", "cwd": "<workspace>" })` and `call_mcp_tool("agy-fast_fast", "research_vault", { "action": "query", "query": "<task>", "scope": "all", "cwd": "<workspace>" })`.
   - When operating across multiple open workspace roots (e.g. `D:\CodexBetaPatched` + `D:\Omnia`), pass explicit `"cwd": "D:\\Omnia"` (or target project root) in every MCP/CLI call instead of assuming primary process CWD.
2. **Initialize / Resume Super Engine:**
   - Interactive planning: `call_mcp_tool("agy-fast_fast", "super_engine", { "action": "init", "mode": "super_plan", "lifecyclePhase": "discuss", "cwd": "<ws>" })` (or `omnia super-plan` / `agy-fast super plan`).
   - Autonomous continuous run: `call_mcp_tool("agy-fast_fast", "super_engine", { "action": "init", "mode": "super_run", "lifecyclePhase": "execute", "cwd": "<ws>" })` (or `omnia super-run` / `agy-fast super run`).
   - CLI fallback if MCP daemon is stale: `& "$HOME/.gemini/config/plugins/agy-fast/bin/agy-fast.exe" super status --cwd "<ws>"` or `omnia super status --workspace "<ws>"`.

---

## 2. Tri-Target OVTK Surface Dispatch Matrix

| Capability | Web App (`ui-v5` & `agy-fast ui`) | CLI (`omnia` & `agy-fast`) | TUI (`omnia tui` & `agy-fast`) | HTTP API (`omnia-studio` & `agy-fast`) | MCP (`omnia --mcp` & `agy-fast_fast`) |
|---|---|---|---|---|---|
| **Standing Profile** | `MissionLifecycleView` DNA Card · `agy-fast` Tab `[7]` | `omnia profile` · `agy-fast profile` | `/profile` · Tab `[7]` DNA line | `GET/POST /api/v5/super/profile` · `/api/v1/profile` | `omnia_super_engine` (`profile`) |
| **Super Plan / Run** | Studio Super Command Center · Tab `[7]` buttons | `omnia super-plan\|super-run` · `agy-fast super` | `/super-plan`, `/super-run` · Tab `[7]` `[L]`/`[R]`/`[A]`/`[X]` | `POST /api/v5/super/{plan,run,cancel}` · `/api/v1/super/*` | `agy-fast_fast:super_engine` · `omnia:omnia_super_engine` |
| **Static Artifact Inspect** | `SystemHardwarePanel` Entropy Card · Tab `[7]` Inspector | `omnia inspect <path>` · `agy-fast inspect <path>` | `/inspect <path>` | `GET/POST /api/v5/inspect/{formats,artifact}` · `/api/v1/inspect` | `omnia:omnia_artifact_inspect` |
| **Deterministic Calc** | `CommandPalette` Calc Widget · Tab `[7]` Calc Studio | `omnia calc "<expr>"` · `agy-fast calc "<expr>"` | `/calc <expr>` | `POST /api/v5/calc/eval` · `POST /api/v1/calc` | `omnia:omnia_calc` |
| **4-Way RRF Search** | `CommandPalette` RRF badges | `omnia search "<q>"` | `/search <q>` | `POST /api/v5/search/omni` | `omnia:rag_search` · `agy-fast_fast:batch_search` |
| **OS & Design Audit** | `SystemHardwarePanel` OS & WCAG Cards | `omnia os-probe` · `omnia design-audit <path>` | `/os` · `/design` | `GET /api/v5/os/snapshot` · `POST /api/v5/design/audit` | `omnia:omnia_computer_status` |

---

## 3. 32-Concurrent Disjoint Swarm & Build Serialization Recipe

1. **Wave 1 (Spec-Oracle Lock):** Freeze interfaces + create `tests/acceptance/` + `tests/fixtures/*.json` BEFORE spawning implementation authors.
2. **Wave 2..N (`<= 32` Live Concurrent `WORKING` Workers):**
   - Call `super_engine({ "action": "plan_wave", "waveId": "wave-2", "workers": [...] })` with disjoint `ownedPaths` arrays.
   - Tier concurrency cleanly: `4–8` coupled Rust core crates, `8–16` disjoint UI/test/doc lanes, up to `32` read-only scan/research lanes.
   - Balance provider pools via `swarm({ "action": "models", "all": true })` (`Gemini` for research/browser/wide scans vs `Claude & GPT` for coupled coding/verification). Pivot `waiting` workers with `swarm({ "action": "model", ... })` — never `kill` + `add`.
   - **Fallback:** If `swarm` is not active, run the identical disjoint wave graph via `run_workflow` or parallel `invoke_subagent` calls.
3. **Serialized Integrator Gate:**
   - Never run two concurrent `cargo` builds against `CARGO_TARGET_DIR=D:\OmniaData\build\omnia-rust-workspace`.
   - Build sequence for Omnia:
     1. Build UI bundle (`ui-v5` into `D:\OmniaData\build\ui-dist` using `D:\OmniaData\build\ui-deps`).
     2. Run `cargo clippy --workspace --offline --locked -- -D warnings`.
     3. Run `cargo test --workspace --offline --locked`.
     4. Run `cargo build --workspace --release --offline --locked`, then rebuild lean `cargo build -p omnia-cli --release --offline --locked` (verifying `<= 14 MiB` size & `< 15 ms` startup).

---

## 4. Complete Profile & Fallback Commands

```powershell
# Inspect or update Standing User Profile via CLI
omnia profile show --json
agy-fast profile show --json
agy-fast profile set --always-on true --max-concurrent 32 --add-note "Zero-nerf OVTK mode"

# Validate skills across ALL 4 host roots (Omnia, Codex, ~/.agents, Antigravity)
python -B D:\Omnia\tools\omnia-skill-parity\validate_skills.py --strict-all-skills
python -B D:\Omnia\tools\omnia-consolidated-audit\audit.py --secret-scope all
```
