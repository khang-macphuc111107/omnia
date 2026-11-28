---
name: sota-binary-and-supplychain-inspector
description: Use when inspecting PE/ELF/Mach-O/WASM binaries, GGUF/Safetensors ML models, ZIP/APK/JAR archives, SQLite databases, Python bytecode, JS/HTML bundles, PDF streams, or agent skill/MCP supply-chain artifacts via Omnia and agy-fast static inspection engines.
metadata:
  short-description: Static binary, model, entropy & supply-chain inspector
---

# SOTA Static Binary, Model & Supply-Chain Inspector

Unifies architectural patterns from `morluto/rea`, `Altumptic/paranoia`, `horsicq/Detect-It-Easy`, `uxmal/reko`, `Zfinix/eleven`, `arsbr/Veritensor`, `NVIDIA/SkillSpector`, `firecrawl/pdf-inspector`, `gitleaks/gitleaks`, and `aquasecurity/trivy` across **Omnia (`v5.3.0+`)**, **Antigravity (`agy`)**, and **`agy-fast` (`v0.26.0+`)**.

## Step 1 — Run Native Rust Static Inspection Across All 5 OVTK Surfaces

- **CLI:** `omnia inspect <path> [--formats] [--json]` | `agy-fast inspect <path> [--json]`
- **MCP:** `call_mcp_tool("omnia", "omnia_artifact_inspect", { "path": "<file>", "maxBytes": 33554432 })`
- **HTTP API:** `POST /api/v5/inspect/artifact` | `GET /api/v5/inspect/formats` | `POST /api/v1/inspect`
- **Web App / TUI:** Studio `SystemHardwarePanel` (`artifact-inspector-card`), TUI `/inspect <path>`, `agy-fast` WebUI Tab `[7]` Inspector Card.

Supported formats (`omnia_workspace_ops::artifact_inspect`):
1. **Native Binaries:** `PE32` / `PE32+` (machine arch, subsystem, section entropy, imports, delay-load imports flagging `ws2_32.dll` case-mismatch crash risk, exports, Authenticode, ASLR/NX/CFG), `ELF32` / `ELF64`, `Mach-O` / Universal, `WebAssembly` (`.wasm`).
2. **ML Models & Bytecode:** `GGUF` (version, tensor count, KV count, metadata keys), `Safetensors` (JSON header tensor inventory), `.pyc` (PEP 552 magic/bitfield).
3. **Archives, Databases & Web/Text:** `ZIP`/`APK`/`JAR`/`OOXML` (EOCD Central Directory scan with zero decompression + compression-ratio zip-bomb detection), `SQLite 3` (page size, WAL format flags), `JS`/`TS`/`HTML`/scripts (`eval`/obfuscation markers, Canvas/WebGL fingerprint probes, beacon signatures, high-entropy strings).

## Step 2 — Shannon Entropy & Packing Triage (`0.0..=8.0` bits/byte)

- Compute overall + per-section Shannon entropy (`PACKED_ENTROPY_THRESHOLD = 7.2`).
- Sections `>= 7.2` indicate compressed, encrypted, or packed payloads (`packedSuspected: true`).
- Inspect `securitySignals` (`authenticodePresent`, `nxCompat`, `dynamicBaseAslr`, `highEntropyVa`, `controlFlowGuard`) and `anomalies[]` before trusting any third-party binary.
- Practical limits: default read cap `32 MiB`, hard cap `64 MiB` per stream, `4 MiB` per section for sub-millisecond bounded responses.

## Step 3 — AI Supply-Chain, Skill & Document Triage (`SkillSpector` + `Veritensor` + `pdf-inspector`)

1. **Skill & MCP Audit (`SkillSpector` `LP1–LP4` / `TP1–TP4` + `AgentShield`):**
   - Run `python -B D:\Omnia\tools\omnia-skill-parity\validate_skills.py --strict-all-skills`, `call_mcp_tool("agy-fast_fast", "omni_skills", { "action": "verify", "verifier": "skill-doctor" })`, and `call_mcp_tool("agy-fast_fast", "workspace_health", { "checks": ["audit", "git"], "cwd": "<ws>" })`.
   - Flag unexpected command-exec hooks, base64-encoded payloads, hidden CSS instructions (`font-size:0`, `color:white` in HTML/RAG docs), or magic-byte vs file-extension mismatches before ingesting untrusted docs.
2. **Secret & Entropy Gates (`gitleaks` + `audit.py`):**
   - Run `python -B D:\Omnia\tools\omnia-consolidated-audit\audit.py --secret-scope all` to catch high-entropy strings, API keys, and credential URLs before commit.
3. **PDF Stream Classification (`pdf-inspector`):**
   - Distinguish text-stream PDFs from image-only/scanned PDFs prior to parsing so OCR runs selectively only on scanned pages.

## Deep Playbook & Verification

- Complete command matrix, JSON response schema, and binary/ASAR/model triage steps: [references/binary-model-supplychain-playbook.md](references/binary-model-supplychain-playbook.md).
