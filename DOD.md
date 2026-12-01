# Definition of Done (Quantitative Runtime Gates)

> Strictly separate **UNPROVEN -> ACQUIRED -> READ -> SYNTHESIZED -> REVIEWED -> RUNTIME_VERIFIED -> PUBLISHED** and **Inspected** vs **Modified** vs **Runtime-Verified**. Never equate clean `git status`, green subset, or mocks with completion.
> Any source change, failed check, drifted hash, or finding resets the affected row and `auditStreak` to `0`.

- **Last Updated**: `2026-11-30 23:57:54 +07:00` | **Frozen-Snapshot Audit Streak**: `3/3`

| ID | State | Definition | Required Evidence | Reviewer | Next / Limitations |
| :--- | :--- | :--- | :--- | :--- | :--- |
| `DOD-01` | `PASS` | Build & strict static checks exit 0 with zero new warnings | Build/lint command exit 0 + snapshot commit/tree SHA | `` | Run baseline build and static analysis |
| `DOD-02` | `PASS` | Full unit, acceptance, and boundary test suites pass (100%, zero weakened assertions) | Test command exit 0 + case counts + RCPT-### receipt | `` | Run full positive and negative regression suites |
| `DOD-03` | `PASS` | Security, secret-redaction, preservation (LF/no-BOM/no-control-bytes), and ToS audit reports 0 critical/high findings | workspace_health + secrets/preservation verifier exit 0 | `` | Run workspace_health and preservation/secret scans |
| `DOD-04` | `PASS` | Live runtime/UI/handoff evidence bound with SHA-256 receipts and cross-file ledger consistency | RECEIPTS.json + EVIDENCE_LEDGER.md + TRANSFER_CONTRACT.md agreement | `` | Bind runtime receipts and check doc links |
| `DOD-05` | `PASS` | Triple-Audit Streak: >= 3 consecutive zero-finding independent audits on one frozen snapshot (non-self-mutating receipts) | 3 distinct-reviewer audit rounds with errors=0, warnings=0 on identical commit/tree SHA | `` | Freeze snapshot and execute 3 independent audit rounds |

## Frozen-Snapshot Independent Audit Protocol
- Whole-goal completion requires all mandatory `DOD-*` rows in `PASS` plus `>= 3` (or `5` when risk-gated) consecutive zero-finding (`errors = 0, warnings = 0`) independent audits on **one immutable commit/tree snapshot**.
- Write audit receipts outside tracked repository files (e.g. `.agents/super/audit_rounds.jsonl` or external QA dir) so audit evidence never self-mutates tracked hashes.
