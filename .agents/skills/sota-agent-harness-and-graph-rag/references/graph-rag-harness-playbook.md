# SOTA Agent Harness, Bidirectional Graph & Multi-Hop RAG Playbook

## 1. End-to-End Execution Sequence

1. **Hydrate:** `memory_sync(reflect)` + `research_vault(query)` + read `<HOME>/.omnia/user_profile.json`.
2. **Graph Recon:** `omnia:graphify_query` + `agy-fast_fast:quick_outline` + `omnia search` (4-way RRF).
3. **Spec-Oracle (Wave 1):** Write `SPEC.md`, `DOD.md`, and immutable `tests/acceptance/` + `tests/fixtures/*.json`.
4. **Plan Disjoint Wave (Wave 2..N):**
   ```json
   {
     "action": "plan_wave",
     "waveId": "wave-2",
     "name": "Disjoint Core + UI + Docs",
     "cwd": "<workspace>",
     "workers": [
       { "id": "core-a", "ownedPaths": ["rust/omnia-core/src/calc_engine.rs"] },
       { "id": "ui-a", "ownedPaths": ["ui-v5/src/components/shell/CommandPalette.tsx"] }
     ]
   }
   ```
5. **Strike-2 Spectrum RCA Protocol (`AutoCodeRover`):**
   - Collect failing assertion + stack trace + git diff of modified span.
   - Trace callers/callees via `graphify_query` (2 hops) to find state invariant violations.
   - Write minimal failing regression test BEFORE applying surgical patch.
6. **Serialized Integration & Cleanroom Streak:**
   - Merge worktrees -> Vite `ui-dist` -> `cargo clippy --workspace --offline --locked -- -D warnings` -> `cargo test --workspace --offline --locked` -> `validate_skills.py --strict-all-skills` -> `audit.py --secret-scope all`.
   - Record 3+ distinct cleanroom audits via `super_engine(record_audit)` and `memory_sync(receipt)`.
