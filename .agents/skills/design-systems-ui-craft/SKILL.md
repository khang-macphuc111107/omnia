---
name: design-systems-ui-craft
description: Use when building, auditing, or polishing Web App, TUI, Studio, or Flagship UI surfaces for DESIGN.md tokens, WCAG 2.2 AA/AAA contrast, offline zero-CDN SVG/Canvas graphics, low-VRAM performance, anti-slop craft, and Vietnamese IME focus safety.
metadata:
  short-description: WCAG 2.2 contrast audit, DESIGN.md tokens, offline SVG & IME craft
---

# Design Systems, WCAG 2.2 Contrast & Kinetic Atelier UI Craft

Deliver flagship, anti-slop developer interfaces across **Omnia Studio (`ui-v5/`, fallback `ui/`)**, **`agy-fast` WebUI/TUI**, and **`canvas_studio`** — synthesizing `google-labs-code/design.md`, `VoltAgent/awesome-design-md`, `Leonxlnx/taste-skill`, `pbakaus/impeccable`, `ui-ux-pro-max-skill`, `shadcn-ui/ui`, and `excalidraw/excalidraw`.

## Step 1 — Token Architecture (`DESIGN.md` + 4 WCAG Themes)

- Anchor every UI palette in semantic tokens (`--bg*`, `--surface*`, `--panel*`, `--fg*`, `--text*`, `--ink*`, `--accent*`, `--border*`, `--radius*`) across all 4 Omnia themes: **Obsidian Atelier**, **Alabaster Editorial**, **Midnight Blueprint**, and **Titanium**.
- Verify `:focus-visible` keyboard rings on every interactive element, `@media (prefers-reduced-motion: reduce)` fallbacks, and Windows High Contrast `@media (forced-colors: active)` crisp borders/text labels (never color-only state indicators).

## Step 2 — Offline Zero-CDN Graphics & 4 GB VRAM Compositor Safety

- **Zero External CDNs (`default-src 'self'`):** Render all charts, radial gauges, waveforms, heatmaps, and Shannon entropy bars with inline **pure SVG or HTML5 Canvas** (or bundled `echarts`/`mermaid` assets). Never emit external `<link>`/`<script>` tags to `fonts.googleapis.com`, `unpkg.com`, or `jsdelivr.net`.
- **Zero `backdrop-filter` Bloat:** Avoid `backdrop-filter: blur(...)` layers that stall 4 GB VRAM Win32/WebView2 compositors (`dwm.exe`); use layered hairline borders, elevation surfaces, and `font-variant-numeric: tabular-nums`.
- **Safe DOM Construction:** Use SolidJS reactive JSX or `document.createElement` + `textContent`; zero `innerHTML` or `eval` on user/API payloads.
- **Anti-Slop Gate:** Eliminate generic purple/cyan gradient bloat, uniform boxy KPI cards with empty whitespace, and placeholder telemetry; check with `omni_skills({ action: "verify", verifier: "slop" })`.

## Step 3 — Machine-Verified WCAG 2.2 Audit (`omnia design-audit`)

Run deterministic WCAG 2.2 sRGB relative-luminance contrast (`(L1 + 0.05) / (L2 + 0.05)`) across CSS & JSON token files:
- `AAA >= 7.0:1` · `AA >= 4.5:1` · `AA_LARGE_UI >= 3.0:1` · `FAIL < 3.0:1` (fix every `< 3.0` pair before shipping).
- **Commands:** `omnia design-audit <css_or_json_path>` | `POST /api/v5/design/audit` | `python verify_pack.py contrast "#E6EDF3" "#0D1117"`.

## Step 4 — Multi-Breakpoint CDP QA & Vietnamese IME Composition Safety

- **Multi-Breakpoint Visual Check (`taste-skill` + `chrome-devtools-mcp`):** Verify live served UI (`ui-v5` built externally to `D:\OmniaData\build\ui-dist` + `omnia-studio.exe`) via headless Edge / Playwright CDP across desktop and compact widths (`1440px`, `1024px`, `820px`, `768px`, `390px`) checking zero horizontal overflow, zero console/page/4xx-5xx errors, and live font/layout integrity.
- **Vietnamese IME Safety:** Never steal focus, clear drafts, or trigger form submit/re-render on `Enter`/`Space` while `event.isComposing === true` or `keyCode === 229` (`compositionstart` / `compositionend` tracking). Preserve caret offset and selection across telemetry refreshes.

## Deep Playbook & Verification

- Token templates, `Impeccable` steering verbs, `Excalidraw` Mermaid->JSON flow, and CDP script snippets: [references/design-audit-and-tokens-guide.md](references/design-audit-and-tokens-guide.md).
- External TypeScript build check (`D:\OmniaData\build\ui-deps`, `tsc --noEmit`), `omnia design-audit`, and `python -B D:\Omnia\tools\omnia-skill-parity\validate_skills.py --strict-all-skills`.
