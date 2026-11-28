---
name: user-standing-profile
description: Use when planning, orchestrating, coding, verifying, archiving requirements, or evolving skills across Omnia, Antigravity (agy), and agy-fast so all 8 Standing User DNA principles apply automatically.
metadata:
  short-description: Always-on 8 User DNA rules across Omnia, agy, agy-fast
---

# User Standing Profile — 8 Execution DNA Principles

Enforce the user's standing cross-host operating profile automatically at session bootstrap, planning, execution, verification, archival, and `/learn` distillation—backed by `<HOME>/.omnia/user_profile.json` and `SuperOrchestrator` dynamic tail hydration (never mutating static Prefix-0 KV cache).

## The 8 Standing User DNA Principles

1. **Tri-Target Default (`Omnia` + `Antigravity (agy)` + `agy-fast`)**
   - Propagate every foundational capability, guardrail, skill upgrade, or reliability fix cleanly across all three targets (`D:\Omnia`, Antigravity `agy` rules/skills, and `agy-fast` plugin/CLI/TUI/WebUI) unless explicitly scoped to a subset.
   - Keep `SKILL.md` / `agents/openai.yaml` mirrors byte-identical across `D:\Omnia\.agents\skills`, `~/.codex/skills`, and `~/.agents/skills`.

2. **Two-Command Entrypoint (`/super-plan` & `/super-run`) + Continuous Auto-Run**
   - Treat `/super-plan` and `/super-run` as complete full-stack entrypoints binding `omnia --mcp`, `agy-fast_fast`, installed Antigravity plugins, local skills/Cold Vault, `/swarm`, `/boost`, `/teamwork`, `/goal`, `/learn`, and `/auto-proceed`.
   - Execute end-to-end continuously during `/super-run` / `/goal` (`AutoProceedPolicy::Full`), reserving clarification prompts solely for interactive planning (`AutoProceedPolicy::Off`).

3. **Zero-Lazy Exhaustive Depth & OVTK Full-Stack Brainstorming**
   - Inspect every specified source line-by-line with zero silent skipping, zero `[TODO:...]` placeholders, and zero wrapper-only mocks or fabricated telemetry.
   - Brainstorm SOTA metrics and expose cohesive parity across **Web App + CLI + TUI + HTTP API + MCP** surfaces (`profile` and static `inspect` workflows included).

4. **Full Parallelism (`32`-Concurrent Swarm + `/boost`)**
   - Decompose multi-slice work into strictly disjoint owned paths (`disjoint_paths`) across a bidirectional `All <-> All` peer mesh (`DeepInvestigator`/`DeepCoder` + up to `32` concurrently executing workers across unlimited cumulative waves).
   - Serialize Git mutations and shared out-of-source `CARGO_TARGET_DIR` builds (`D:\OmniaData\build\omnia-rust-workspace`) to eliminate lock contention.

5. **Proof-First Verification & Transparent 6-State Reporting**
   - Never equate compilation with correctness: verify via focused unit/integration tests, `cargo clippy -- -D warnings`, binary size/latency checks, SHA-256 digests, and live HTTP/MCP/UI probes.
   - Explain root causes transparently with clickable `file://` links and classify outcomes strictly across 6 buckets: `Verified | Partial | Unresolved | Blocked | Next | Exact Practical Limits`.

6. **100%-Fidelity Requirements Archival (`[B]` Clause Preservation)**
   - When compiling, summarizing, or archiving user specifications (`A, B, C`), preserve 100% of original user intent, nuance, scope, and detail—including deferred, unexecuted, unsupported, or sensitive `[B]` requirements—never filtering or softening meaning.
   - Redact ONLY live personal credentials (passwords, API keys, cookies, tokens, 2FA, private login emails/handles) as `[REDACTED_CREDENTIAL]` while preserving security boundaries at runtime.

7. **Full-Freedom Harness Default (`Z-01..Z-11`) & Additive Steer Queue**
   - Default harness parameters to `ApprovalMode::Yolo`, `EffortLevel::Max`, and `tokenBudget = null` (never impose artificial goal token/turn caps).
   - Handle mid-run user steers as `ADDITIVE_INTAKE` (`SteerQueue`): never drop, cancel, or prematurely close unfinished goals/backlog items when a new prompt arrives.

8. **Continuous 3-Way `/learn` Evolution (`ALWAYS_ACCEPT_LEARN`)**
   - Distill verified reusable pitfalls and architectural invariants atomically across Antigravity ↔ Omnia (`D:\OmniaData\memory\global_lessons.md`) ↔ Codex (`~/.codex/` & `~/.agents/`) after major milestones without weakening host security, authentication, or anti-abuse boundaries.

## Activation & Parity Checklist

- Inspect/update `<HOME>/.omnia/user_profile.json` dynamically (`USERPROFILE`/`HOME`, never hardcoded user paths).
- Run `python -B D:\Omnia\tools\omnia-skill-parity\validate_skills.py --strict-all-skills` (`0` invalid, `0` cross-host drift) and `python -B D:\Omnia\tools\omnia-consolidated-audit\audit.py --secret-scope all` (`0` secrets, UTF-8 LF, `0` trailing whitespace) after skill updates.
