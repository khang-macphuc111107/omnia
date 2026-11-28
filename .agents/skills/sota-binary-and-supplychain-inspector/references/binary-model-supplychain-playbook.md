# Static Binary, Model & Supply-Chain Inspection Playbook

## 1. Hands-On CLI, API & MCP Invocation

```powershell
# List all supported static formats
omnia inspect --formats

# Inspect a Windows binary, model header, archive, or script
omnia inspect D:\OmniaData\build\omnia-rust-native-release\omnia.exe --json
agy-fast inspect C:\Users\khang\.gemini\config\plugins\agy-fast\bin\agy-fast.exe --json

# HTTP API (Omnia Studio & agy-fast WebUI)
Invoke-RestMethod -Method Post http://127.0.0.1:<port>/api/v5/inspect/artifact `
  -ContentType 'application/json' -Body '{"path":"<target_file>","maxBytes":33554432}'
```
- **MCP Invocation:** `call_mcp_tool("omnia", "omnia_artifact_inspect", { "path": "<target_file>" })`.
- **Fallback Chain:** `omnia:omnia_artifact_inspect` -> `omnia inspect <path>` -> `agy-fast inspect <path>` -> `POST /api/v5/inspect/artifact`.

## 2. Interpreting Output Envelope (`ArtifactInspectReport`)

| Field | What to Check | Diagnostic Meaning |
|---|---|---|
| `overallEntropy` / `sections[].entropy` | `>= 7.2` (`packedSuspected`) | Indicates compressed/encrypted payload, packed binary, or obfuscated blob |
| `delayLoadImports` | `ws2_32.dll` / `WS2_32.dll` | Case-mixed delay-load crash hazard in Windows Rust binaries (`__delayLoadHelper2`) |
| `securitySignals` | `authenticodePresent`, `nxCompat`, `dynamicBaseAslr`, `controlFlowGuard` | Binary hardening posture and signature presence |
| `archiveSample[]` | `ratio` (`uncompressedSize / compressedSize`) | High expansion ratio without extraction flags archive zip-bomb anomalies |
| `modelMeta` | `kind` (`GGUF`/`Safetensors`), `tensorCount`, `metadataKeys` | Verifies tensor table & architecture keys safely without loading multi-GB tensors into RAM |
| `anomalies[]` | `kind`, `severity`, `offset` | Surfaces `eval`/obfuscation markers, fingerprint probes, tracker beacons, or format header mismatches |

## 3. Pre-Ingestion Supply-Chain Checklist (`SkillSpector` + `Veritensor`)

1. Inspect `magic` bytes vs extension (`omnia inspect <doc_or_archive>`).
2. Scan skill/MCP trees via `validate_skills.py --strict-all-skills` and `audit.py --secret-scope all`.
3. Run `agy-fast_fast:workspace_health` (`["audit", "tos", "git"]`) and `omni_skills({ action: "verify", verifier: "slop" })` prior to commit.
