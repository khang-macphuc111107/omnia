---
name: sota-agent-harness-and-graph-rag
description: Use when orchestrating complex multi-agent engineering waves, traversing Graphify bidirectional AST/doc knowledge graphs, running LEANN/HippoRAG/RAGFlow multi-hop retrieval, applying AutoCodeRover Strike-2 spectrum RCA, or balancing OmniRoute provider quota pools across Omnia, agy, and agy-fast.
metadata:
  short-description: Graphify, LEANN, HippoRAG, ECC, Fabro & OmniRoute harness
---

# SOTA Agent Harness, Bidirectional Graph & Multi-Hop RAG

Merges SOTA engineering loops from `Graphify-Labs/graphify`, `StarTrail-org/LEANN`, `OSU-NLP-Group/HippoRAG`, `infiniflow/ragflow`, `HKUDS/LightRAG`, `affaan-m/ECC`, `obra/superpowers`, `bytedance/deer-flow`, `fabro-sh/fabro`, `AutoCodeRoverSG/auto-code-rover`, `1jehuang/jcode`, `herdrdev/herdr`, `cheaper-inference/OmniRoute`, `stablyai/orca`, and `codewhale-hq/Codewhale`.

## Step 1 — Graph-First Discovery (`Graphify` + `quick_outline` + `CodeGraph`)

1. Query structural topology BEFORE running broad grep dumps:
   - `call_mcp_tool("omnia", "graphify_query", { ... })` + `call_mcp_tool("agy-fast_fast", "quick_outline", { "paths": [...], "cwd": "<ws>" })`.
2. Distinguish edge provenance explicitly: `EXTRACTED` (deterministic AST/schema/link) vs `INFERRED` (co-occurrence/semantic) vs `AMBIGUOUS`.
3. Prioritize `# NOTE:` / `# WHY:` architectural rationale nodes, **god-node** high-degree hubs, and Leiden subsystem clusters to map impact radii in `< 2` turns.
4. Fold verbose graph dumps back to compact node IDs after each edit (`token-economics-and-context-compaction`).

## Step 2 — Multi-Hop Retrieval & Knowledge Compilation (`LEANN` + `HippoRAG` + `RAGFlow`)

- **Selective Recomputation & 2-Hop PPR:** Combine 4-way RRF (`omnia search`) with entity/symbol spreading (`HippoRAG` Personalized PageRank) and citation-verified evidence extraction (`research_vault(fetch|quote|verify_citations|cite)`).
- **Compiled Knowledge Outputs (`omnia-notebook`):** Structure complex corpora into outlines (`PageIndex`), wikis, timelines, mind maps, and traceable source tables anchored to `file://#L` and `#:~:text=` spans.

## Step 3 — Bidirectional Peer-Mesh Swarm, Spec-Oracle & Escalation Ladder

1. **Wave 1 Immutable Spec-Oracle:** Lock contracts, `tests/acceptance/`, and `tests/fixtures/*.json` BEFORE launching implementation authors.
2. **Wave 2..N (`<= 32` Concurrent `WORKING`, `All <-> All` Peer Mesh):**
   - Validate disjoint file paths via `super_engine({ "action": "plan_wave", ... })`.
   - Track pane/worker liveness (`working | blocked | idle`) cleanly (`herdr` pattern) and separate isolated `workspace:"share"` worktrees per author (`orca` pattern).
3. **2-Strike / 3-Strike Spectrum RCA (`AutoCodeRover`):**
   - **Strike 1:** Fix directly from minimal repro + failing test.
   - **Strike 2:** Halt blind edits; invoke `DeepInvestigator` + `deep-think` using AST call-graph + failing test spectrum localization to isolate exact root cause before `DeepCoder` patches.
   - **Strike 3:** Competing worktrees judged strictly by immutable acceptance tests & cleanest diff.
4. **Per-Stage Model Routing & Quota Ledger (`Fabro` + `OmniRoute`):**
   - Route wide scans/browser QA on `Gemini` pool vs coupled architecture/verification on `Claude & GPT` pool (`swarm({ "action": "models", "all": true })`); pivot waiting workers via `swarm({ "action": "model" })` without killing history.

## Step 4 — 3x/5x Cleanroom Verification & Step-Replay Audit

- Freeze snapshot (`git rev-parse HEAD` & `HEAD^{tree}`), run full serialized build/clippy/test/audit gates, record 3–5 distinct-reviewer clean passes via `super_engine({ "action": "record_audit", ... })`, and emit a 6-State Completion Receipt.

## Deep Playbook & Verification

- Complete wave orchestration recipes, graph queries, and Strike-2 RCA templates: [references/graph-rag-harness-playbook.md](references/graph-rag-harness-playbook.md).
