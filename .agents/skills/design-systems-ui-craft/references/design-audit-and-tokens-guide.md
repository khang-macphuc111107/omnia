# Design Systems, Anti-Slop & Multi-Breakpoint Verification Guide

## 1. Deterministic Design Audit Commands

```powershell
# Audit CSS/JSON theme tokens via Omnia CLI
omnia design-audit D:\Omnia\ui-v5\src\styles\tokens.css --json
omnia design-audit D:\Omnia\ui\styles\tokens.css --json

# Audit via Studio REST API
Invoke-RestMethod -Method Post http://127.0.0.1:<port>/api/v5/design/audit `
  -ContentType 'application/json' `
  -Body '{"path":"D:\\Omnia\\ui-v5\\src\\styles\\tokens.css"}'

# Check single FG/BG pair deterministically
python -B D:\Omnia\.agents\skills\omni-deterministic-verifiers\scripts\verify_pack.py contrast "#E6EDF3" "#0D1117"
```

## 2. `DESIGN.md` Minimal Machine-Readable Contract (`google-labs-code/design.md` + `awesome-design-md`)

Keep design specs dual-purpose (YAML frontmatter tokens + concise rationale):
```yaml
---
theme: obsidian-kinetic-atelier
wcagTarget: AAA
colors:
  bg: "#0B0D10"
  surface: "#12161C"
  panel: "#171C24"
  fgPrimary: "#EBF0F5"
  fgMuted: "#9BA7B4"
  accent: "#3B82F6"
constraints:
  zeroBackdropFilter: true
  zeroExternalCdn: true
  tabularNums: true
  imeCompositionSafe: true
---
```

## 3. Multi-Breakpoint Browser QA & `Excalidraw` Diagram Flow

1. **Out-of-Source Vite Build & Typecheck:**
   - Install/resolve deps strictly in `D:\OmniaData\build\ui-deps` (zero `D:\Omnia\ui-v5\node_modules`).
   - Build static bundle to `D:\OmniaData\build\ui-dist`, then verify `omnia-studio.exe --features embed-ui`.
2. **Automated CDP Breakpoint Sweep (`1440 / 1024 / 820 / 768 / 390`):**
   - Check `document.documentElement.scrollWidth <= window.innerWidth` at every breakpoint.
   - Assert `0` uncaught `pageerror`, `0` console `error`, `0` failed static asset requests (`4xx`/`5xx`).
   - Test Vietnamese Telex/VNI typing inside Composer/Omnibox by dispatching `compositionstart` -> `input` -> `Enter` (`isComposing: true`) and asserting form did NOT prematurely submit.
3. **Interactive Diagram Canvas (`excalidraw` pattern):**
   - For architecture diagrams inside Studio/Canvas, maintain canonical Mermaid source AND allow conversion into editable vector nodes rather than static raster-only images; cap simultaneous live WebGL contexts (`<= 4`).
