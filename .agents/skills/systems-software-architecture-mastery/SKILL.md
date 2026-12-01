---
name: systems-software-architecture-mastery
description: >-
  Production systems & software architecture mastery synthesized from Simon Brown C4 Model, Eric Evans Strategic/Tactical DDD (full-stack-skills/ddd-skills), Clean/Hexagonal/Modular Monolith boundaries, Big Tech RFCs/ADRs, STRIDE Threat Modeling, Neal Ford Evolutionary Fitness Functions, Kleppmann DDIA Storage Internals & Local-First CRDTs, Distributed Resilience & OpenTelemetry SLOs, Systems Performance Profiling, and SOTA AI Agent Harness + Calibrated Hybrid Retrieval architecture. Use for system design, software architecture, C4 diagrams, DDD, RFCs, distributed systems, storage engines, resilience, and AI/RAG engineering (kiến trúc hệ thống, thiết kế hệ thống, kiến trúc phần mềm, C4, DDD, hệ thống phân tán, tối ưu hiệu năng).
---

# Systems & Software Architecture Mastery

## Architecture Decision & Engineering Discipline
1. **Ground in Constraints First**: Quantify workload (QPS, data size, read:write ratio, p99 latency, durability RPO/RTO, failure domains, team boundaries) before drawing boxes.
2. **Multi-Option Tradeoff Rigor (RFC/ADR)**: Always evaluate >=3 genuine architectural alternatives with explicit Non-Goals, rejection rationale, and reversible rollout/rollback gates.
3. **Explicit Boundaries & Fitness Functions**: Model via C4 (Context/Container/Component), enforce DDD Bounded Contexts & Hexagonal/Modular-Monolith dependency rules automatically via CI fitness tests, and audit every trust boundary with STRIDE.
4. **Data, Resilience & Performance from First Principles**: Apply DDIA storage mechanics (B-Tree/LSM/MVCC/WAL), Expand-Contract zero-downtime migrations, bounded timeouts/jitter/idempotency/bulkheads, OpenTelemetry trace-correlated SLOs, and profile-first p99 optimization.
5. **Modern AI & Hybrid IR Architecture**: Calibrated Dense+Sparse fusion (`[0,1]` Z-score + sigmoid + cross-modal agreement + dynamic elbow cutoff + OOD gate) and progressive-disclosure sandboxed agent harnesses.

## Companion Deep Vault Skills (Cat `05` — 28 Skills in `omni-vault`)
- Modeling & Boundaries: `deep-arch-c4-model-diagrams`, `deep-arch-ddd-strategic-tactical`, `deep-arch-clean-hexagonal-ports`, `deep-arch-modular-monolith-boundaries`, `deep-arch-rfc-design-doc`, `deep-arch-evolutionary-fitness`, `deep-arch-stride-threat-modeling`
- Data & Distributed Systems: `deep-arch-storage-engine-internals`, `deep-arch-zero-downtime-migration`, `deep-arch-resilience-fault-tolerance`, `deep-arch-observability-otel-slo`, `deep-arch-local-first-crdt-sync`, `deep-arch-perf-budget-profiling`
- AI & Retrieval Architecture: `deep-arch-ai-agent-harness-design`, `deep-arch-rag-hybrid-retrieval`
