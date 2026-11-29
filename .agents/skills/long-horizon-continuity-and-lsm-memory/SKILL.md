---
name: long-horizon-continuity-and-lsm-memory
description: Minimal-Canonical-SSOT continuity, pure-Rust LSM hierarchical context-memory kernel (L0_RAW through L3_CONDENSE, monotonic mNNNNN refs, SHA-256 reversible decompress, hybrid exact-needle search, Prefix-0 KV invariance), cold-start session hydration briefs (under 2.5 KB), evidence-gated skill promotion, ToS proxy ban, and critical scientific verification across Omnia, agy-fast, and Antigravity. Use when designing long-running multi-agent tasks, compacting context, hydrating new sessions, or promoting validated lessons into skills.
---

# Long-Horizon Continuity & LSM Memory

Preserve multi-session engineering continuity without sprawling documentation drift, context needle loss, hallucinated skill pollution, or ToS-violating proxy hacks.

## 1. Minimal-Canonical-SSOT + Derived Views

Never hand-maintain 10-15 overlapping Markdown status files (`GOAL`, `PLAN`, `DOD`, `TASKS`, `CHECKPOINT`, `HANDOFF`); parallel agents drift prose out of sync with disk truth.

- **Canonical Mutable State**: Store machine-verifiable state in CAS-versioned `.agents/continuity/task_graph.json` / SQLite WAL (`expected_head_version` Compare-And-Swap, owner + TTL leases, `depends_on` blockers, strictly disjoint `owned_paths`, and non-empty `evidence_receipts`).
- **Bi-Temporal Decisions**: Record architecture choices with `[valid_from_epoch, invalid_at_epoch]` and `superseded_by` so historical decisions remain auditable without deleting lineage.
- **Scoped Feature Prose**: Keep human rationale concise inside per-feature `REQ.md`, `DESIGN.md`, and `WORKLOG.md` rather than duplicating global checklists.
- **Cold-Start Session Hydration (`<= 2.5 KB`)**: Deterministically compile a `<= 2,560 B` Resume Brief from live machine state via `omnia context hydrate`, `agy-fast context hydrate`, MCP `omnia_context_kernel`, or HTTP `GET /api/v5/context/hydrate` so any new chat session loads exact state, active lanes, blockers, and next executable steps cleanly.

## 2. Pure-Rust LSM Hierarchical Context-Memory Kernel

Operate context folding natively inside local storage (`.agents/continuity/lsm_blocks.json` + `.agents/continuity/raw/<id>.txt`), never by intercepting host cloud endpoints:

- **4-Tier Folding**: Compact context across `L0_RAW -> L1_CAPTURE -> L2_DISTILL -> L3_CONDENSE` using monotonic, never-reused `mNNNNN` block IDs (`^m[0-9]{5,}$` validated against path traversal) and deterministic `crush` modes (`json-fold`, `code-trim`, `log-select`, `auto`).
- **100% Reversible SHA-256 `decompress`**: Persist exact payloads under `raw/<id>.txt` and verify SHA-256 digests on every `decompress` so detail restoration is lossless.
- **Anti-Needle-Loss Hybrid Search**: Extract deterministic `exact_anchors` (file paths, hex SHAs, requirement IDs, numeric bounds) on every `compress`, and combine BM25/summary matching with exact-needle scanning (`matchKind`: `exact_needle | anchor | summary`) to prevent aggressive folding from dropping verbatim recall.
- **Prefix-0 KV Invariance**: Keep base system instructions and invariant Prefix-0 headers stable across turns; inject transient context hints without invalidating upstream prompt caches.
- **STRICT ToS BAN on API-Proxy Hijacking**: NEVER rewrite cloud API endpoints (such as `bili antigravity` `CLOUD_CODE_URL`), never cert-MITM, and never proxy Antigravity/Gemini transport. Run all LSM folding natively through `Omnia` and `agy-fast` local kernels and MCP tools.

## 3. Evidence-Gated Active Memory-to-Skill Evolution

Prevent stale or unverified memories from polluting global instructions:

1. Track memory utility with Ebbinghaus decay + A-MEM retroactive cross-links.
2. Require **`evaluate_skill_promotion`** to pass ALL deterministic gates before promoting memory into a skill:
   - Valid kebab-case slug that NEVER collides with or shadows host built-ins (NEVER create `skills/learn/`!).
   - Non-empty verified `proof_receipts` plus positive net utility (`helpful_count > 0 && harmful_count <= helpful_count`).
   - Zero secrets, zero PII/personal paths, zero placeholder slop, valid YAML frontmatter (`name:` + `description:`), `SKILL.md <= 32 KiB`, and passing `validate_skills.py --strict-all-skills` + Phase-3 `omnia verify`.
3. Mirror promoted skills atomically across all 4 host directories (`Omnia`, Codex, shared agents, and Antigravity global skills without exceeding collision rules) and auto-demote if `harmful > helpful`.

## 4. Independent Critical & Scientific Verification Protocol

- **Constructive Challenge**: Evaluate every design, prompt, and existing status doc critically against empirical evidence on disk; call out stale claims, failure modes, and tradeoffs directly rather than blindly agreeing.
- **Mutual Reproducibility (`<5s`)**: Pair substantial claims with fast `<5s` CLI/API/test verification commands reproducible by both human and agent, plus non-author read-only review checks.
- **Strict Epistemic Separation & 6-State Receipts**: Never conflate observed, inferred, or unverified states. Report outcomes using exact **6-State Epistemic Receipts** (`Verified | Partial | Unresolved | Blocked | Next | Exact Practical Limits`).

## 5. Cross-Host Parity Checklist

- Validate `python -B tools/omnia-skill-parity/validate_skills.py --strict-all-skills` (`30/30` valid, `0` drift, `0` missing mirrors).
- Keep Antigravity global skills collision-free (`26` total: no `learn`, no `deep-think`/`deep-research` duplicates, no `kdense-*`).
- Enforce UTF-8 no-BOM, Unix `LF`, single trailing newline, zero trailing whitespace, zero secrets, and zero personal home paths.
