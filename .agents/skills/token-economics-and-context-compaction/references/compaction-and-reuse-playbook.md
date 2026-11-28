# Token Economics, Reuse Discipline & Context Compaction Playbook

## 1. Pre-Create Lookup Checklist (`ponytail`)

```powershell
# Step A: Map symbols before writing new helpers
# MCP: quick_outline(paths=["D:\\Omnia\\rust\\omnia-core\\src"], cwd="D:\\Omnia")
# MCP: batch_search(queries=[{"kind":"symbol","pattern":"StandingUserProfile"}], cwd="D:\\Omnia")
# CLI fallback:
omnia search "TargetSymbol" --limit 10
```

## 2. Deterministic Log / JSON / Test Compaction Patterns (`caveman` + `headroom`)

```powershell
# Compact pytest/cargo output to failure lines + final summary while logging raw output externally
cargo test --workspace --offline --locked 2>&1 | Tee-Object -FilePath D:\OmniaData\qa\last-cargo-test.log | Select-String -Pattern "error|FAILED|test result:|running \d+ test"

# Compact JSON inspection without dumping multi-MB payloads
python -B -c "import json,pathlib; d=json.loads(pathlib.Path('file.json').read_text(encoding='utf-8')); print(list(d.keys()), len(d))"
```

## 3. Prefix-0 KV-Cache & Residual-Context Discipline

1. **Static Prefix Rule:** Never inject timestamps, random UUIDs, live token counts, or mutable `user_profile` fields into `BASE_SYSTEM_PROMPT`. Append dynamic metadata strictly at the user-turn boundary.
2. **Graph-Slice Fold Rule:** Once an edit lands on `file.rs`, replace raw 200-line context blocks in scratch notes with `{ "node": "file.rs#fn_name", "lines": "10-42", "verified": true }`.
3. **Reversible Terse Mode (Opt-In):** When summarizing large diffs/tables, omit filler prose while keeping every file path, CLI command, SHA-256, numerical metric, and negation (`not` / `never`) 100% verbatim.
