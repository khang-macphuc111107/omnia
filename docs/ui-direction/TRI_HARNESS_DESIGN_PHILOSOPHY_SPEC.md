# Tri-Harness Design Philosophy & Omnia Studio v5.5 Overhaul Specification

- **Document ID:** `OMNIA-TRI-HARNESS-DESIGN-SPEC-20261130`
- **Canonical Repository:** `d:\Omnia` (`branch: omnia-sota-harness`, baseline `HEAD: e3be6c4`, `Omnia v5.5.0`)
- **Primary Target Surface:** `ui-v5/` (`47` files, `40,494` LOC SolidJS + Tailwind + Vite + CodeMirror + `@xterm/xterm` + `@pierre/diffs` + KaTeX + Mermaid) with parity alignment across `rust/omnia-native/src/studio_host.rs` (`OmniaNativeStudioMicaHost`), `rust/omnia-studio/`, `rust/omnia-cli/src/tui.rs` (`8,037` LOC Ratatui TUI), and zero-bundler fallback `ui/` (`73` files, `15,209` LOC).
- **Related Governance & DoD Mapping:** [FLAGSHIP_STUDIO_UI_SPEC.md](./FLAGSHIP_STUDIO_UI_SPEC.md) (§8 amendment) · [DIRECTION_DECISION.md](./DIRECTION_DECISION.md) · [DOD.md](../workspace/DOD.md) (`UI-DOD-01`..`UI-DOD-12`) · [PLAN.md](../workspace/PLAN.md) · [TASKS.md](../workspace/TASKS.md) · [REFS.md](../workspace/REFS.md) · [STATUS.md](../workspace/STATUS.md)

> [!IMPORTANT]
> **Non-Stripping Preservation Rule:** Every redesign requirement below synthesizes the visual discipline, typography, layout clarity, and ergonomics of **Antigravity Desktop**, **OpenAI Codex**, and **Claude Desktop** while preserving **100% of Omnia's 18 Cargo crates, 10 Workbenches, 9 Drawers/Modals, 460 HTTP route match arms, 15 WebSocket channels, 58+8 slash commands, 16 MCP tools, and 22+1,001 skills** without deleting capabilities.

---

## 1. Tri-Harness Reference Provenance & Parity Baseline

*Maps to `UI-DOD-01` (`REFS.md` Wave 5 reference provenance).*

### 1.1 Verified Reference Sources (Read-Only Non-Bypass Inspection)

All external desktop/CLI captures in `D:\OmniaData\qa\ref-capture-20261130\` were collected strictly read-only against isolated profiles/directories (`0` user auth stores modified, `0` security/lockdown gates bypassed):

| Reference Target | Verified Versions & Paths | Evidence Captured | Key Architectural Takeaways |
|---|---|---|---|
| **Antigravity (`agy`)** | `Antigravity.exe` `44.9.1` (`package.json` `2.36.0`), `language_server.exe` CL `1031268331`, `agy.exe` `1.5.20` | [ANTIGRAVITY_CAPTURE_REPORT.md](file:///D:/OmniaData/qa/ref-capture-20261130/agy/ANTIGRAVITY_CAPTURE_REPORT.md), `ui-assets/{jetbox,compiled_tailwind}.css`, CDP Dark/Light + AuxPane (`hub-chat-view-auxpane-dark.png`), `agy-gemini-stream.jsonl` | Onyx inset shell (`--shell` framing `--card` with `8px` gap & `12px` radius + `0.5px` hairline), dual-shell composer (`.surface-composer` `21px` wrapping `.surface-composer-card` `20px`), `worked-for-collapsible` (`32px`) tool traces, AuxPane split docking (`1.5px` `--sash-line`), `0px` overflow across `1440×900` / `1024×700` / `390×844` |
| **Codex (`codex`)** | `OpenAI.Codex` `26.1120.50957` (build `30866`, `1,901` vars, `29` presets), `CodexBeta` `26.727.40816`, `codex.exe` `0.172.0` | [CODEX_CAPTURE_REPORT.md](file:///D:/OmniaData/qa/ref-capture-20261130/codex/CODEX_CAPTURE_REPORT.md), `codex-design-system-compact.json`, Playwright renders (`codex-reference-dark.png`), ConPTY (`codex-tui-conpty-render.png`) | Calibrated neutral `light-dark()` gray scale (`0:#fff/#0d0d0d`, `50:#f9f9f9/#131313`, `100:#ededed/#181818`, `200:#cdcdcd/#212121`), `titleBarStyle: "hidden"` + `44px`/`46px` shell chrome, thread/worktree switcher, `@pierre/diffs` `FileDiff` (`split\|unified`, `13px` mono / `1.8` line-height, sticky `Stage hunk`/`Revert hunk`), `@container/approval-card`, `@xterm/xterm` terminal focus exemption, `ProposedPlan` |
| **Claude (`claude`)** | `Claude_6.28899.6.0` (`@ant/desktop`), `claude.exe` `2.1.332` | [CLAUDE_CAPTURE_REPORT.md](file:///D:/OmniaData/qa/ref-capture-20261130/claude/CLAUDE_CAPTURE_REPORT.md), `tokens.json`, `6` Playwright PNGs (`claude_reference_light_1440x900.png`), PrintWindow (`live_default_claude_16748_0.png`), `claude_cli_stream_run2.jsonl`, ConPTY | Dual-layer HSL + CDS Fizzy Lake v2 tokens, `.dframe-sidebar` floating rail (`288px`) with `[data-collapsed]` hover-peek popover (`280px`), 3-way segmented mode pill (`.df-pills` `Chat / Cowork / Code`), `.dframe-pane-host` (`1px` divider + `12px` keyboard-accessible `Home`/`End` resize sash), Artifact Split (`[Preview \| Code]` + `v1/v2` versions + strict `sandbox="allow-scripts"` CSP), `Thought for Xs` card (`10px`), `tool-status-pill`, `:root:lang(vi)` typography awareness |
| **Omnia (`omnia`)** | `Omnia v5.5.0` (`HEAD e3be6c4`, `18` Cargo crates incl. `omnia-computer`) | [OMNIA_INVENTORY.md](file:///D:/OmniaData/qa/ref-capture-20261130/omnia/OMNIA_INVENTORY.md), [supplementary_report.json](file:///D:/OmniaData/qa/ref-capture-20261130/supplementary/supplementary_report.json), `live_default_omnia_16916_1.png` | `47` `ui-v5` files (`40,494` LOC), `73` legacy `ui/` files (`15,209` LOC), `460` `omnia-studio` HTTP match arms across `14` `routes_*.rs`, `15` WS channels, `58` TUI `SLASH_DEFS` + `10` drawers, `16` MCP tools, `22` repo skills + `1,001` cold-vault catalog |

### 1.2 Tri-Harness Synthesis Matrix (Adopt vs Reject)

| Dimension | Adopted Synthesis in Omnia Studio v5.5 | Explicitly Rejected Anti-Patterns |
|---|---|---|
| **Shell & Elevation** | Antigravity Onyx inset stage (`8px` rail-to-stage margin, `10px` radius, `0.5px–1px` hairlines) + Codex `titleBarOverlay` height discipline + Win32 dynamic DWM theme sync | Antigravity `backdrop-filter: blur(20px/40px)` glassmorphism soup; Electron multi-hundred-MB Chromium overhead; Obsidian surface luminance inversion |
| **Navigation & Rail** | Claude `.dframe-sidebar` hover-peek / click flyout when collapsed (`54px` rail) + Codex project/session grouping + unified `Benchmarks` inside Observatory | `SessionSidebar.tsx:313` `<Show when={!isRail()}>` lockout hiding 4 workbenches; duplicate top-level `Benchmarks` nav slot; unlabelled rainbow subagent pins |
| **Typography & Locale** | Zero-CDN `@fontsource/geist-sans` + `@fontsource/be-vietnam-pro` (Vietnamese diacritics) + `@fontsource/geist-mono` `tabular-nums` + Claude `:root:lang(vi)` sensitivity | Remote Google Fonts CDN (`pzc`), `"Inter"`-first masking `"Geist Sans"`, missing `"Geist Mono"` in prose/IDE/canvas, inline `Georgia,Cambria,serif` hardcodes |
| **Composer & Agent Flow** | Antigravity dual-shell composer + above-box `/` & `@` popovers + Codex Worktree/Local & `ProposedPlan` + Claude `model-selector-dropdown` + Omnia `SOLO YOLO` default & `ADDITIVE_INTAKE` | Unlabelled `data-run-mode` toggle missing `aria-pressed`; dead `27` TUI slash commands in Web UI; `STARTER_PROMPTS` unreachable when `messages.length === 0` |
| **Right Split & Artifacts** | Antigravity AuxPane sash + Claude `.dframe-pane-host` (`Preview \| Code \| Split \| Diff` + `v1/v2` versions + CSP iframe) + Codex `@pierre/diffs` (`13px / 1.8`) + `@xterm/xterm` | Overlapping independent right drawers (`Details`, `Canvas`, `Research`, `Steer`, `BTW`) competing for screen space; clipped status bars outside IDE mode |
| **Observability & Diagnostics** | Codex structured tabular controls + Omnia 10-dimension Observatory + Settings split view + honest `/api/health` (`providerConfigured`) | `3,413`-LOC monolithic `SystemHardwarePanel`; `45` raw `<pre>` JSON payload dumps across `17` files; hardcoded `#RRGGBB` / `bg-black/*` overlays |

---

## 2. Single-Source WCAG 2.2 AA/AAA Design Tokens

*Maps to `UI-DOD-02` (zero gradients, zero `backdrop-filter`, zero luminance inversion, zero hardcoded `#RRGGBB` outside `tokens.css`) and `UI-DOD-04` (WCAG 2.2 AA/AAA contrast).*

### 2.1 Defect Resolution: Canonical Theme Identity & Elimination of 5-Way Drift

1. **Unify Theme Names & IDs Across All Surfaces:** Eliminate the `SettingsView.tsx:29-32` (`Graphite`, `Paper`, `Titanium`, `Slate`) vs `tokens.css` / `CommandPalette.tsx` / `tui.rs` (`Obsidian`, `Alabaster`, `Titanium`, `Blueprint`) naming collision. Canonical IDs and labels across `tokens.css`, `ui-v5/index.html`, `state/studio.ts`, `SettingsView.tsx`, `IdeWorkbench.tsx`, `CommandPalette.tsx`, `tui.rs`, and `studio_host.rs` are strictly:
   - `obsidian` — **Obsidian** (default dark studio)
   - `alabaster` — **Alabaster** (museum-paper daylight)
   - `titanium` — **Titanium** (calibrated graphite dark)
   - `blueprint` — **Blueprint** (aerospace CAD navy)
   - `system` — **System** (resolves via `prefers-color-scheme: light` to `alabaster`, otherwise `obsidian`)
2. **Zero Gradients & Zero `backdrop-filter`:** Remove all `7` gradient definitions currently in [tokens.css](file:///d:/Omnia/ui-v5/src/styles/tokens.css#L59) (`--heading-gradient` at `L59`, `--mica-canvas`, `--mica-sidebar`, `--mica-card`, `--mica-primary-btn`, `--mica-primary-btn-hover` at `L204-209`). All surfaces, buttons, and cards use solid measured color stops and `1px` borders only (`backdrop-filter: none`, `0` `linear-gradient`, `0` `radial-gradient`).
3. **Zero Hardcoded `#RRGGBB` or `bg-black/*` Outside `tokens.css`:** Eliminate all `58` non-token `#RRGGBB` literals currently spread across `7` `ui-v5/src/` files (`SettingsView.tsx` `15`, `IdeWorkbench.tsx` `12`, `ArtifactCanvasDrawer.tsx` `10`, `state/studio.ts` `9`, `SwarmView.tsx` `7`, `SystemHardwarePanel.tsx` `4`, `OmniDriveView.tsx` `1`) and all `6` `bg-black/60..70` backdrop overlays (`SourcePreviewModal`, `CommandPalette`, `RewindPreviewModal`, `AIStudioArenaView`, `AtelierView`, `CloudNotebookLmDrawer`). Pre-paint FOUC prevention in `ui-v5/index.html` reads from the same canonical `--bg-rail` palette, and modal overlays bind exclusively to `--bg-scrim`.
4. **Zero Surface Luminance Inversion:** Replace Obsidian's inverted `--bg-rail: #121214` > `--bg-panel: #0E0E11` > `--bg-canvas: #070709` ordering with a strictly monotonic surface elevation ramp (`--bg-code` < `--bg-rail` < `--bg-canvas` < `--bg-panel` < `--bg-elevated` < `--bg-interactive` for dark themes; `--bg-rail` < `--bg-code` < `--bg-elevated` < `--bg-canvas` = `--bg-panel` for Alabaster daylight).
5. **Restore Distinct Semantic Accents:** End the monochrome collapse in `obsidian`, `titanium`, and `alabaster` (`tokens.css:29-30, 114-115, 180-181`) where `--accent-amber` and `--accent-cyan` were overwritten with neutral zinc. Every theme MUST define distinct, high-contrast `--accent-primary`, `--accent-amber`, and `--accent-cyan` tokens alongside `--status-emerald`, `--status-coral`, `--status-warning`, and `--status-info`.

### 2.2 Single-Source Color & WCAG 2.2 Contrast Token Table (IEEE-754 sRGB Verified)

All contrast ratios below are mathematically verified using IEEE-754 sRGB relative luminance ($L = 0.2126 R_{lin} + 0.7152 G_{lin} + 0.0722 B_{lin}$) across **all 6 surface tiers** (`code`, `rail`, `canvas`, `panel`, `elevated`, `interactive`). Minimum contrast exceeds `>= 4.86:1` across every single pair in default AA+ mode and `>= 7.40:1` across every single pair in `[data-contrast="more"]` AAA mode.

#### Surface & Border Tokens

| Token | `obsidian` | `titanium` | `alabaster` | `blueprint` | `data-contrast="more"` (Dark / Light) |
|---|---|---|---|---|---|
| `--bg-code` | `#08090B` | `#101114` | `#F6F5F1` | `#070B12` | `#000000` / `#F4F2EC` |
| `--bg-rail` (Win32 Frame) | `#0E0F12` | `#15171C` | `#F2F0EA` | `#0B111B` | `#050608` / `#EFECE5` |
| `--bg-canvas` (Inset Stage) | `#121419` | `#191B21` | `#FFFFFF` | `#0F1724` | `#08090C` / `#FFFFFF` |
| `--bg-panel` | `#171920` | `#1F222A` | `#FFFFFF` | `#141F30` | `#0F1117` / `#FFFFFF` |
| `--bg-elevated` | `#1E212B` | `#262A34` | `#F7F6F2` | `#1A283E` | `#161922` / `#F7F5F0` |
| `--bg-interactive` | `#272B38` | `#303542` | `#E7E5DE` | `#223450` | `#1F2430` / `#E3DFD5` |
| `--border-subtle` | `#212530` | `#2B303C` | `#E2DFD7` | `#1E2D45` | `#64748B` / `#52525B` |
| `--border-strong` | `#2F3545` | `#394050` | `#CAC6BC` | `#2C4060` | `#CBD5E1` / `#18181B` |
| `--border-hover` | `#434C62` | `#4E576C` | `#9E9A8E` | `#3F5B85` | `#FFFFFF` / `#000000` |
| `--border-specular` | `rgba(255,255,255,0.06)` | `rgba(255,255,255,0.05)` | `rgba(255,255,255,0.92)` | `rgba(255,255,255,0.06)` | `rgba(255,255,255,0.22)` / `#FFFFFF` |
| `--bg-scrim` | `rgba(0,0,0,0.64)` | `rgba(0,0,0,0.64)` | `rgba(17,20,28,0.32)` | `rgba(4,9,18,0.68)` | `rgba(0,0,0,0.78)` / `rgba(0,0,0,0.45)` |
| `--on-accent` | `#08090B` | `#101114` | `#FFFFFF` | `#070B12` | `#000000` / `#FFFFFF` |

#### Foreground & Semantic Tokens with Verified Minimum WCAG 2.2 Contrast

| Token | `obsidian` (Min Ratio) | `titanium` (Min Ratio) | `alabaster` (Min Ratio) | `blueprint` (Min Ratio) | `data-contrast="more"` Dark / Light (Min Ratio) |
|---|---|---|---|---|---|
| `--ink-primary` | `#F3F5F9` (`12.92:1`) | `#F3F5F9` (`11.23:1`) | `#11141C` (`14.61:1`) | `#EDF5FF` (`11.41:1`) | `#FFFFFF` (`15.52:1`) / `#000000` (`15.78:1`) |
| `--ink-secondary` | `#C2C9D6` (`8.48:1`) | `#C6CCD8` (`7.60:1`) | `#323949` (`9.17:1`) | `#C0D2EB` (`8.15:1`) | `#ECEFF4` (`13.46:1`) / `#181A20` (`13.07:1`) |
| `--ink-muted` | `#9BA4B6` (`5.63:1`) | `#A5AEBE` (`5.48:1`) | `#50596C` (`5.58:1`) | `#93ABC9` (`5.32:1`) | `#CFD6E2` (`10.62:1`) / `#2B303A` (`9.95:1`) |
| `--ink-faint` | `#8F99AC` (`4.92:1`) | `#9DA6B6` (`5.00:1`) | `#596275` (`4.86:1`) | `#8CA5C5` (`4.96:1`) | `#C2CAD8` (`9.41:1`) / `#343A46` (`8.58:1`) |
| `--accent-primary` | `#60A5FA` (`5.55:1`) | `#6BA8FF` (`5.06:1`) | `#1B4DDB` (`5.32:1`) | `#78A9F0` (`5.21:1`) | `#93C5FD` (`8.61:1`) / `#0F37A8` (`7.40:1`) |
| `--accent-amber` | `#F0B44C` (`7.61:1`) | `#F2BA57` (`6.97:1`) | `#8F4F00` (`5.07:1`) | `#F4BE58` (`7.37:1`) | `#FCD34D` (`10.76:1`) / `#663600` (`7.54:1`) |
| `--accent-cyan` | `#38BDF8` (`6.58:1`) | `#4CC9FF` (`6.48:1`) | `#0A5A9E` (`5.61:1`) | `#4CC9FF` (`6.63:1`) | `#7DD3FC` (`9.31:1`) / `#064073` (`7.94:1`) |
| `--status-emerald` | `#34D399` (`7.34:1`) | `#3EE0A6` (`7.25:1`) | `#0B6947` (`5.33:1`) | `#3CE0A6` (`7.41:1`) | `#6EE7B7` (`10.18:1`) / `#054A31` (`7.77:1`) |
| `--status-coral` | `#FB7185` (`5.24:1`) | `#FC8192` (`5.07:1`) | `#B41C38` (`5.27:1`) | `#FF7D90` (`5.13:1`) | `#FDA4AF` (`8.21:1`) / `#870D24` (`7.47:1`) |
| `--status-warning` | `#FBBF24` (`8.45:1`) | `#FCD34D` (`8.50:1`) | `#8F4F00` (`5.07:1`) | `#F4BE58` (`7.37:1`) | `#FDE047` (`11.77:1`) / `#663600` (`7.54:1`) |
| `--status-info` | `#60A5FA` (`5.55:1`) | `#6BA8FF` (`5.06:1`) | `#1D4ED8` (`5.32:1`) | `#78A9F0` (`5.21:1`) | `#93C5FD` (`8.61:1`) / `#0F37A8` (`7.40:1`) |

- **High-Contrast Windows Mode (`@media (forced-colors: active)`):** Preserved via `Canvas` / `CanvasText` / `ButtonFace` / `ButtonText` / `Highlight` / `HighlightText` (`tokens.css:1031-1085`), with `2px solid var(--focus-ring)` focus appearance (`SC 2.4.13`).
- **Tactile Geometry & Motion:** Radii `4px` (badges/kbd), `6px` (buttons), `7px` (nav rows/segmented), `10px` (inset stage/panels/thinking cards), `14px`–`15px` (dual-shell composer); transitions `0ms–180ms` (`cubic-bezier(0.16, 1, 0.3, 1)`), collapsing to `0.01ms` under `[data-motion="reduced"]` or `@media (prefers-reduced-motion: reduce)`.

---

## 3. Zero-CDN Local `@fontsource` Typography

*Maps to `UI-DOD-03` (local `@fontsource` Geist Sans + Be Vietnam Pro + Geist Mono `tabular-nums`, zero CDN requests).*

### 3.1 Bundler & Entrypoint Fixes (`vite.config.ts` & `main.tsx`)

1. **Subpath Alias Repair in [vite.config.ts](file:///d:/Omnia/ui-v5/vite.config.ts#L32):** Replace the single-file `@fontsource/be-vietnam-pro` alias with a subpath regex matching `@fontsource/geist-sans/(.*)`:
   ```ts
   { find: /^@fontsource\/be-vietnam-pro\/(.*)$/, replacement: path.join(DEPS, '@fontsource/be-vietnam-pro/$1') },
   ```
2. **Explicit Multi-Weight Local Imports in [main.tsx](file:///d:/Omnia/ui-v5/src/main.tsx#L1-L13):** Import all required weights from local `D:\OmniaData\build\ui-deps\node_modules\@fontsource\*` (zero remote `<link>` or `@import url(...)` CDN references, zero faux-bold synthesis):
   - `@fontsource/geist-sans/{400,500,600,700}.css`
   - `@fontsource/be-vietnam-pro/{400,500,600,700}.css` (verifying `vietnamese-*.woff2` subsets are present in `D:\OmniaData\build\ui-deps`)
   - `@fontsource/geist-mono/{400,500,600}.css`
   - KaTeX bundled math `.woff2` via `katex/dist/katex.min.css` (`tokens.css:2`)
3. **Runtime Verification Contract:** Under Playwright verification, `document.fonts.ready` MUST confirm `Geist Sans`, `Be Vietnam Pro`, and `Geist Mono` report `status === 'loaded'` with `0` external font requests (`externalRequests: []`).

### 3.2 Canonical Font Stacks & Type Scale (`tokens.css` + `markdown.ts` + `SwarmView` + `IdeWorkbench`)

| Role Token | Canonical Stack | Fixes Applied |
|---|---|---|
| `--font-sans` | `"Geist Sans", "Be Vietnam Pro", -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif` | Moves `"Geist Sans"` ahead of fallback; removes `"Inter"`-first inversion (`tokens.css:406, 418`); ensures Vietnamese glyphs (`ă â đ ê ô ơ ư` + stacked diacritics) render cleanly in `"Be Vietnam Pro"` without OS font fallback jumps |
| `--font-mono` | `"Geist Mono", "Cascadia Code", "JetBrains Mono", Consolas, ui-monospace, monospace` | Prepends `"Geist Mono"` (actually bundled!) in `.omnia-kbd` (`L780`), `.omnia-prose pre` (`L932`), `.omnia-prose code` (`L943`), `.omnia-citation-chip` (`L1094`), `.omnia-math-copy-btn` (`L1121`), `.omnia-code-header` (`L1143`), `SwarmView.tsx:354`, and `IdeWorkbench.tsx:358, 386` |
| `--font-math` | `"KaTeX_Main", "Cambria Math", "STIX Two Math", Georgia, Cambria, serif` | Replaces hardcoded inline `font-family:Georgia,Cambria,serif` in `utils/markdown.ts:290-291` |

- **Tabular Numerals Discipline:** Every `.font-mono-num`, latency/TPS telemetry readout, byte count, SHA-256 digest, line number, diff gutter, quota gauge, and `StatusBar` counter enforces `font-variant-numeric: tabular-nums`.
- **Type Scale (`1rem = 16px`):**

| Token | Size / Line-Height | Weight | Target Usage |
|---|---|---|---|
| `--text-xs` | `11px` / `16px` (`1.45`) | `500` | Badges, `StatusBar`, `omnia-kbd` (`10.5px`), timeline metadata |
| `--text-sm` | `12px` / `17px` (`1.42`) | `400` / `500` | Secondary labels, captions, segmented controls, compact toolbar triggers |
| `--text-ui` | `13px` / `19px` (`1.46`) | `400` (`500` active) | Sidebar nav rows (`30px` height), inspector KV pairs, forms, table cells |
| `--text-body` | `14px` / `21px` (`1.50`) | `400` | Composer textarea, user bubbles, tool disclosure triggers |
| `--text-prose` | `14.5px` / `24px` (`1.65`) | `400` | Assistant Markdown prose (`.omnia-prose`), `66ch–72ch` (`--content-max: 760px`) |
| `--text-mono-code` | `13px` / `20.5px` (`1.58`) | `400` | Code blocks, CodeMirror, `@xterm/xterm`; `@pierre/diffs` uses `13px` / `1.8` (`23.4px`) |
| `--text-heading` | `18px` / `26px` (`1.44`) | `600` | Workbench headers & prose `h2` (`letter-spacing: -0.015em`) |
| `--text-display` | `24px` / `32px` (`1.33`) | `500` | Empty-state Workspace Hero & Display titles (`letter-spacing: -0.022em`) |

---

## 4. Shell Architecture: Inset Frame, Collapsed Rail, TopBar, Global StatusBar & Home Starter Prompts

*Maps to `UI-DOD-05` (Inset Shell, Collapsed Rail Flyout/Drawer unlocking all 10 workbenches & deduping Benchmarks, TopBar, Always-Mounted StatusBar, Reachable Home `STARTER_PROMPTS`).*

### 4.1 Inset Shell & `100dvh` Master Grid

Synthesizing Antigravity's Onyx Inset Canvas (`--shell` framing `--card`) with Omnia's non-clipping `100dvh` layout:
- Outer `.omnia-shell` (`height: 100dvh; overflow: clip; background: var(--bg-rail)`) splits horizontally into:
  1. **Left Navigation & Session Rail (`SessionSidebar`):** Full `100dvh` height, `256px` expanded (resizable `220px–340px`) or `54px` collapsed icon rail (`Ctrl+B`), using `--bg-rail`.
  2. **Main Column (`.omnia-main-col`):** `display: flex; flex-direction: column; min-width: 0; min-height: 0; padding: 0 8px 0 0` (collapsing right padding to `0` when the Right AuxPane is docked open, per Antigravity AuxPane geometry).
     - Row 1: **`TopBar`** (`height: var(--topbar-h)` = `44px`, `40px` in compact density).
     - Row 2: **`.omnia-inset-stage`** (`flex: 1 1 0%; min-height: 0; background: var(--bg-canvas); border: 1px solid var(--border-subtle); border-radius: 10px`) housing the active TopMode stage + optional docked Right AuxPane (`1.5px` resize sash).
     - Row 3: **Always-Mounted `StatusBar`** (`height: 26px; flex: none`).

### 4.2 Collapsed Rail Flyout / Drawer & Benchmark Deduplication

Fixes the two verified `SessionSidebar.tsx` defects (`L61-66, L313`):
1. **Deduplicate `Benchmarks`:** Remove `benchmarks` as a redundant top-level sidebar button (`App.tsx:250` already renders `ObservabilityView` with subtab `'benchmarks'`). Keep `Benchmarks v5` as a first-class subtab inside **Observatory** while preserving `openObservabilityTab('benchmarks')`, `Ctrl+K` (`Benchmark Scoreboard`), and `/benchmarks` navigation compatibility (`WorkbenchTab` `'benchmarks'` still resolves cleanly).
2. **Unlock All 10 Workbenches in Collapsed `54px` Rail Mode:** Remove `<Show when={!isRail()}>` around `SECONDARY_NAV` (`SessionSidebar.tsx:313`). When `isRail()` is `true`:
   - Render icon buttons for **Primary (`5`: Chat, Arena, Agents, Observatory, Knowledge)** + a **Tools / More (`3`: Lifecycle, Atelier, OmniDrive)** group trigger + **Settings (`1`)** + **Theme toggle (`1`)** directly in the `54px` rail.
   - Hovering or activating the collapsed rail's **More / Workbenches** icon (or keyboard `ArrowRight` / `Enter` on rail triggers) opens a Claude-style **Collapsed Rail Flyout Popover** (`width: 264px`, `max-height: 70vh`, `bg: var(--bg-elevated)`, `1px solid var(--border-strong)`, `--shadow-md`) listing all `9` workbench targets (plus `Benchmarks v5` deep-link and pinned/recent threads) with `Esc` close and zero viewport clipping.
3. **Thread Search & Project Grouping (Codex Pattern):** Group threads cleanly under Workspace Project headers with pinned badges and unread/streaming status dots (`status-emerald` / `accent-amber`), keeping inline Rename, Fork, and Delete actions intact.

### 4.3 TopBar & Always-Mounted Global `StatusBar`

- **`TopBar` (`44px` / `40px` compact):**
  - Left: `Chat | IDE | Browser` segmented mode switcher (`[data-testid="primary-mode-switcher"]`, `.omp-segmented`), hairline separator, active Workbench title or Session title + current Git worktree/branch pill.
  - Right: Critical/warning alert counter badge (deep-links to Observatory Telemetry), Theme Quick-Switch (`aria-label="Studio Theme"` accessible control synced with `SettingsView` + `Alt+T`), `EN | VI` locale pill, `Ctrl+K` Command Palette trigger, and AuxPane Inspector toggle (`Ctrl+.`).
- **Always-Mounted `StatusBar` (`26px` across ALL TopModes):**
  - **Fix `App.tsx:297-299`:** Unwrap `<StatusBar />` from `<Show when={topMode() === 'ide'}>` so `[data-testid="studio-status-bar"]` is ALWAYS mounted and visible in `chat`, `ide`, and `browser` modes (`0px` bottom clipping verified at `1440×900`, `1280×720`, `1220×820`, `1024×768`).
  - **Toast & Telemetry Guarantee:** Displays `topMode`, masked `workspace` / `branch`, active `mainModel [mainEffort]`, `globalNotice()` feedback (`Copied`, `Forked`, `Privacy Mask ON/OFF`, `/auto-proceed`, slash errors, `/super-run` confirmation), `MASK ON` pill (`data-testid="status-privacy-pill"`), draft byte count + `sha256` prefix, and `unbounded` (`token_budget: null`).

### 4.4 Reachable Home `STARTER_PROMPTS`

- **Fix `App.tsx:215-236` vs `Transcript.tsx:739-823`:** Currently, when `messages.length === 0`, `App.tsx` renders an empty hero centered `<Composer showContextBar />` and skips `<Transcript />`, stranding `STARTER_PROMPTS` and the keyboard hint strip.
- **Unified Empty Home Stage:** When `messages.length === 0`, mount `<Transcript compact />` (rendering the clean workspace header + 2×2 `STARTER_PROMPTS` grid + keyboard affordances) directly above the centered/docked dual-shell `<Composer showContextBar />` inside a single scrollable flex column (`min-h-0 overflow-y-auto` for hero + starter grid, anchored dual-shell composer below) so `STARTER_PROMPTS` is immediately clickable at `1440×900` down to `1024×768` with zero clipping or vertical overflow.

---

## 5. Composer Dual-Shell, `58+8` Slash Parity, `aria-pressed` Run Mode & IME Focus

*Maps to `UI-DOD-06` (Composer dual-shell, `aria-pressed` on SOLO/run mode, `58+8` slash parity, above-box `/` & `@` popovers, Vietnamese IME safety).*

### 5.1 Dual-Shell Composer Anatomy (Antigravity + Codex + Claude Synthesis)

```
┌────────────────────────────────────────────────────────────────────────────┐ ← .omnia-composer-shell (15px radius, 1px border-strong, halo)
│  [This Computer]  [workspace: Omnia]  [branch: omnia-sota-harness]         │ ← Top context strip (Home / worktree switcher)
│  ┌──────────────────────────────────────────────────────────────────────┐  │ ← .omnia-composer-card (14px radius, bg-panel, inset top rim)
│  │  [Active Override Chips: Lane / Focus / Gem / Research / Think]      │  │
│  │  [Attachment Tray Chips: name · sha256 · ENCRYPTED_UNRESOLVED (0B)]  │  │
│  │  Ask anything, / for commands, @ to mention...                       │  │ ← Vietnamese IME-safe <textarea> (14px / 1.5)
│  │  ──────────────────────────────────────────────────────────────────  │  │
│  │  [+] [Model · Effort v]   [Auto|Builder|Chat] [⚙] [Stop]  [↑ Send]   │  │ ← Clean single-row footer (max 6 visible clusters)
│  └──────────────────────────────────────────────────────────────────────┘  │
└────────────────────────────────────────────────────────────────────────────┘
```

- **Outer Shell (`.omnia-composer-shell`):** `background: var(--bg-rail); border: 1px solid var(--border-subtle); border-radius: 15px; padding: 3px`.
- **Inner Card (`.omnia-composer-card`):** `background: var(--bg-panel); border: 1px solid var(--border-strong); border-radius: 12px; box-shadow: inset 0 1px 0 var(--border-specular)` (`border-color: var(--accent-primary)` on `:focus-within`).
- **4-Lane Dispatch & Additive Queue Preservation:** Preserves `default` | `queue` | `steer` (`ADDITIVE_INTAKE`, `token_budget: null`) | `btw:` side-thread | `discuss` read-only lane, plus Web Speech + Whisper STT, 15 LaTeX templates, pre-send token & 6-decimal USD estimator, and large-paste (`>4 KB`) `Esc` zero-mutation chooser (`Insert inline` vs `Attach card` vs `Cancel`).

### 5.2 Explicit `aria-pressed` on `SOLO` / Run Mode

- **Fix `Composer.tsx:1604-1614` (`playwright_studio_oracle.mjs:251-253`):** Replace the unlabelled single-button cycle with a compact 3-segment `.omp-segmented` run-mode group (`role="group"`, `aria-label="Agent Run Mode"`):
  - `button[data-run-mode="solo"][aria-pressed={agentRunMode() === 'solo'}]` -> **SOLO** (`YOLO · Turbo · Full Access · Auto-Approve`, **default active `aria-pressed="true"`**)
  - `button[data-run-mode="builder"][aria-pressed={agentRunMode() === 'builder'}]` -> **Builder** (`Edit workspace with confirmation on destructive ops`)
  - `button[data-run-mode="chat"][aria-pressed={agentRunMode() === 'chat'}]` -> **Chat** (`Read-only / Q&A`)
- Selecting a mode updates `agentRunMode()`, sends `approvalMode` (`yolo` / `accept-edits` / `read-only`) to `/api/chat/stream`, and keeps `aria-pressed` 100% synchronized.

### 5.3 Full `58 + 8` Slash Command Parity & Above-Box `/` + `@` Popovers

1. **Zero Dead Commands (`66` Total = `58` TUI `SLASH_DEFS` + `8` Web Studio Commands/Aliases):**
   - **Currently Shared (`31` + `1` alias):** `/arena`, `/auto-proceed`, `/blueprint`, `/clear`, `/compact`, `/dod`, `/focus`, `/fork`, `/goal`, `/handoff`, `/learn`, `/lessons`, `/model`, `/net`, `/persona`, `/plan`, `/privacy`, `/progress`, `/rag`, `/research`, `/rewind`, `/skills`, `/sources`, `/spec`, `/speedtest`, `/status`, `/super-plan`, `/super-run`, `/swarm`, `/think`, `/todo`, `/export`.
   - **Web-Only Studio Commands/Aliases (`8`):** `/boost`, `/obs`, `/telemetry`, `/network`, `/btw`, `/steer`, `/queue`, `/canvas`.
   - **26 TUI Commands Missing in `ui-v5` (MUST Be Implemented in `Composer.tsx` + `state/studio.ts`):**
     - *Config & Auth (`8`):* `/model` (inline arg support), `/wire <mode>`, `/effort <level>`, `/thinking <level>`, `/mode <approval>`, `/cd <dir>`, `/key <secret>`, `/base-url <url>`, `/creds`, `/creds-del` -> wired to `Settings` / `RouterLab` / `Vault` / `/api/models/config` & `/api/credentials*`.
     - *Observatory, Kernel & Tools (`14`):* `/router`, `/cache`, `/memory`, `/profile`, `/inspect`, `/calc`, `/search`, `/os`, `/design`, `/bridge`, `/notebook`, `/verify`, `/context`, `/hydrate` -> wired to their exact Observatory sub-panels, Knowledge Vault, Atelier, Continuity Kernel, or `CommandPalette` inline `OmniCalc`.
     - *Shell & Help (`4`):* `/help` (opens Shortcut/Command reference), `/theme [obsidian|alabaster|titanium|blueprint|system]`, `/exit` (closes active AuxPane/modal or resets draft cleanly with confirmation notice).
2. **Above-Box `/` & `@` Popovers:**
   - Ensure parent containers preserve `overflow: visible` when `[data-popover-open="true"]` (`tokens.css:483`) so popovers anchored cleanly *above* `.omnia-composer-shell` never clip inside `StatusBar` or short viewports.
   - Add **`@` Context Mention Popover** alongside `/` Command Popover: typing `@` opens a keyboard-navigable (`↑↓`, `Tab`/`Enter`, `Esc`) picker across `@file` (workspace tree), `@symbol` (Graphify/CST symbols), `@agent` (Peer-Mesh roles), `@source` (Research ledger / Notebook sources), and `@skill` (curated + 1,001 cold-vault skills), inserting structured reference tokens into the draft.
3. **Vietnamese IME Composition Safety:** All global shortcuts (`App.tsx:77-90`) and Composer `onKeyDown` handlers (`Composer.tsx:1511`) MUST guard `isComposing() || e.isComposing || e.keyCode === 229 || e.key === 'Process'` so VNI/Telex/MSCTFIME accent sequences never trigger premature send, `Esc` dismiss, or shortcut capture.

---

## 6. Unified Right AuxPane Split, Artifacts, Versions, Diffs & Terminals

*Maps to `UI-DOD-07` (Unified Right AuxPane Split: Artifact `Preview|Code|Split|Diff` + Versions, Details, Research, Steer, BTW, `@pierre/diffs`, `@xterm/xterm`).*

### 6.1 Unified Right `AuxPaneHost` (Replacing Competing Overlays)

Currently, `App.tsx:265-285` mounts five independent right-side components (`DetailsInspector`, `ArtifactCanvasDrawer`, `QuoteBtwDrawer`, `SteerQueueDrawer`, `ResearchSourceDrawer`) where opening one can overlap or hide another. Synthesize Antigravity's AuxPane + Claude's `.dframe-pane-host` into a single **docked, resizable `AuxPaneHost`**:
- **Header Segmented Tabs (`data-testid="auxpane-tabs"`):** `Artifact` (`Preview | Code | Split | Diff`), `Details`, `Research`, `Steer`, `BTW` — each showing live count badges (e.g., `Steer (N)`, `Research (M)`, `Artifact v2`), plus pin/expand-width/close (`Ctrl+.`) controls.
- **Resize Sash (`.omnia-aux-sash`):** `1.5px` visible `--border-subtle` divider (`--accent-primary` on hover/drag) with `12px` invisible hit target, clamping width `300px..60vw`, and keyboard `Home` / `End` / `ArrowLeft` / `ArrowRight` support. On viewports `<= 1024px`, docks as a clean full-height slide-over sheet using `--bg-scrim`.
- **100% Selector Preservation:** Preserve `[data-testid="artifact-canvas-drawer"]`, `[data-testid="research-source-drawer"]`, `DetailsInspector`, `SteerQueueDrawer`, and `QuoteBtwDrawer` landmarks/attributes when their respective AuxPane tab is active so automated QA scripts and deep-links (`/canvas`, `/sources`, `/steer`, `/btw`) continue working seamlessly.

### 6.2 Artifact Preview (`Preview | Code | Split | Diff`) & Version Scrubber

- Retain `ArtifactCanvasDrawer`'s full capabilities inside the `Artifact` AuxPane tab: `html`, `svg`, `mermaid`, `markdown`, `code`, `csv`, `json` rendering inside strict `OFFLINE_IFRAME_CSP` (`default-src 'none'; style-src 'unsafe-inline'; script-src 'unsafe-inline'; img-src data: blob:;`), `v1..vN · Latest` version switcher dropdown, `Diff` view between versions, and quick refine presets (`Polish layout`, `Fix bugs`, `Add interactivity`, `Simplify`).
- Opening `/canvas` or `CommandPalette -> Artifact Canvas` when `activeCanvasArtifact()` is `null` continues to seed the live `Omnia Live Canvas Playground` artifact cleanly.

### 6.3 Diffs (`@pierre/diffs`), Integrated Terminals (`@xterm/xterm`) & Turn Cards

- **Diffs (`DiffCard.tsx` + `IdeWorkbench.tsx` + `RewindPreviewModal.tsx`):** Standardize on `@pierre/diffs` `FileDiff` (`diffStyle: "split" | "unified"`, `diffIndicators: "bars"`, `hunkSeparators: "line-info"`, `13px` `"Geist Mono"` / `1.8` line-height, sticky footer `Stage hunk` / `Revert hunk` actions, plus BLAKE3 `RewindPreviewModal` diff preview).
- **Multi-ConPTY Terminals (`IdeWorkbench.tsx`):** `@xterm/xterm` + `FitAddon` + WebGL/Canvas fallback bound to `/ws` binary frames (`0x00`/`0x01`), inheriting theme tokens (`tokens.css`) instead of hardcoded hexes, and honoring `.xterm` global keyboard shortcut exemption (`App.tsx:69`).
- **Transcript Turn & Tool Trace Cards (`Transcript.tsx`):** Compact `Worked for Xs` / `Thought for Xs` collapsible disclosure (`10px` radius, `bg: var(--bg-panel)`, `Copy as quote`), `tool-status-pill` timeline steps (`32px–40px` rows with animated writing indicator & `CaretDown` rotation), clickable `[S###]`/`[G###]` citation chips, and `Open in Canvas` / branch switcher (`1/N`) actions.

---

## 7. 100% Feature Retention, `SystemHardwarePanel` Decomposition & `45`-`<pre>` Elimination

*Maps to `UI-DOD-08` (100% Omnia feature retention, systematic decomposition of `3,413`-LOC `SystemHardwarePanel`, elimination of `45` `<pre>` raw JSON dumps).*

### 7.1 Zero-Strip 18-Crate / 10-Workbench / 9-Drawer / 460-Route Retention Contract

Every Omnia backend capability and surface remains active and navigable:
- **Top Modes (`3`):** `Chat` (houses all primary workbenches), `IDE` (Tree, CodeMirror, Git, LSP, DAP, multi-ConPTY), `Browser` (isolated CDP browser, virtual cursor, screenshot/snapshot, OBS, Remote, `omnia-computer` 21 tools).
- **Workbenches (`10`):** `Chat`, `AI Studio Arena` (`compare`, Elo leaderboard, Personas/Gems, JSON schema, Cost Estimator, Get Code), `Mission Lifecycle` (`12` artifacts, Todo/DoD, Handoff, Auto-Learn + Gap Radar + Global Sync, Deep Think falsification/red-team), `Atelier Notebook` (local split panes, Mindmap, Quiz, Flashcards, 2-speaker Podcast + `/btw` host join, Whisper, + `CloudNotebookLmDrawer` 11 artifacts & 4-lane auth), `OmniDrive Pro` (multi-stream downloader, AIMD, HLS/DASH `ffprobe`/`mux`, crawlers, EF2, WAL inspect, Capture Bundles, Jaccard schema drift, Cookie evaluator), `Peer-Mesh Swarm` (`PeerMeshGraph` + `GraphifyIndex` AST/doc bidirectional traversal), `Observatory` (`AI Telemetry`, `Router Lab`, `Network & Speedtest`, `Hardware & WAL`, `Continuity & Verifiers`, `Capabilities & Tools`, `Benchmarks v5`, `Vault, Diffs & Export`), `Knowledge & Extensions` (`Memory`, `RAG`, `1,001-Skill Vault + 4-stage Bilingual DAG`, `MCP/Hooks/Recipes/Cordis/Connectors`), `Benchmarks` (sub-route of Observatory), `Settings`.
- **Drawers / Modals / Palette (`9`):** `DetailsInspector`, `ArtifactCanvasDrawer`, `ResearchSourceDrawer`, `SteerQueueDrawer`, `QuoteBtwDrawer` (unified inside `AuxPaneHost`), `CloudNotebookLmDrawer`, `RewindPreviewModal`, `SourcePreviewModal` (`17` formats + hex + SHA-256), `CommandPalette` (`Ctrl+K`, `11` scopes, `OmniCalc`).

### 7.2 Systematic Decomposition of `SystemHardwarePanel.tsx` (`3,413` LOC -> Modular Sub-Panels)

Split `ui-v5/src/components/workbenches/obs/SystemHardwarePanel.tsx` (`9` bundled tools in one vertical scroll) into focused, lazy-scannable Observatory modules without dropping a single endpoint or `data-testid`:

| Extracted Module | Owned Capabilities (Preserved 1:1) | Observatory Placement |
|---|---|---|
| `HostHardwareWalCard.tsx` | Host CPU/RAM/VRAM/Disks, `omnia-*` process RSS, SQLite WAL rows/leases, listening ports (`/api/v5/system/snapshot`) | **Hardware & WAL** subtab (clean, immediate top-fold telemetry) |
| `ContinuityKernelCard.tsx` | Steer #32 Continuity Kernel (`L0_RAW..L3_CONDENSE` tier SVG, `Hydrate` <= 2.5 KB brief, `Compress`, exact-needle `Search`, CAS `TaskGraph`) | **Continuity & Verifiers** subtab (or dedicated pill inside Observatory) |
| `StaticInspectorVerifierCard.tsx` | Static Artifact Inspector (`PE/ELF/GGUF/ZIP/SQLite/PDF` + Entropy SVG) + 7-Gate Deterministic Verifiers (`/api/v5/inspect/*`, `/api/v5/verify`) | **Continuity & Verifiers** subtab |
| `CapabilityBridgeCard.tsx` | Studio Capability Matrix (`AUD-25`), `omnia-computer` (21 tools) & Super Bridge, Tri-Target Parity Matrix (`Omnia` ↔ `agy-fast` ↔ `Antigravity`) | **Capabilities & Tools** subtab |
| `UtilityToolsModalOrTab.tsx` | `OmniCalc` deterministic evaluator + OS Snapshot & WCAG `DesignAudit` (`score` SVG) | **Capabilities & Tools** subtab + `Ctrl+K` / `/calc` / `/design` triggers |

*(Recommended follow-on modularization for the remaining `>1,200`-LOC monoliths — `AtelierView` `4,463`, `AIStudioArenaView` `2,798`, `CloudNotebookLmDrawer` `2,793`, `OmniDriveView` `2,523`, `NetworkSpeedtestPanel` `1,953`, `MissionLifecycleView` `1,607`, `KnowledgeExtensionsView` `1,503` — splits transport helpers, SVG charts, and modal sub-dialogs cleanly into dedicated child modules.)*

### 7.3 Elimination of `45` Raw `<pre>` Payload Dumps Across `17` Files

Audit confirmed `45` `<pre>` elements across `17` files in `ui-v5/src/`:
- **Keep (`3` intentional code/prose renderers):** `utils/markdown.ts` (`3` `<pre>` tags rendering fenced Markdown code blocks with syntax highlighting & copy/preview tabs), plus explicit code-editor/diff views (`ArtifactCanvasDrawer`, `IdeWorkbench` source viewer, `SourcePreviewModal` source text tab).
- **Replace (`38+` raw JSON / telemetry / state `<pre>` dumps across `14` workbench/drawer files):**
  - `OmniDriveView.tsx` (`9`), `KnowledgeExtensionsView.tsx` (`7`), `MissionLifecycleView.tsx` (`5`), `BrowserWorkbench.tsx` (`3`), `AIStudioArenaView.tsx` (`2`), `BenchmarkScoreboardPanel.tsx` (`2`), `IdeWorkbench.tsx` (non-source raw git/LSP dumps), `SourcePreviewModal.tsx` (metadata JSON dumps), `RouterLabPanel.tsx` (`1`), `SystemHardwarePanel.tsx` (`1`), `VaultDiffExportPanel.tsx` (`1`), `SwarmView.tsx` (`1`), `ResearchSourceDrawer.tsx` (`1`), `Transcript.tsx` (`1` tool trace raw payload), and `state/studio.ts` (`1` HTML export helper).
  - **Replacement Pattern (`StructuredPayloadView` component):**
    1. Render parsed keys/rows as a scannable `<dl class="omnia-kv">` grid or compact sortable table (`tabular-nums`, semantic status badges, copy-value button).
    2. Place raw payload inspection strictly behind a collapsed-by-default `<details class="omnia-raw-disclosure"><summary>Inspect raw JSON</summary><pre class="omnia-raw-pre">...</pre></details>` so primary workbenches exhibit **0 visible raw JSON walls** while power users can still inspect exact bytes on demand.

---

## 8. Runtime EN/VI i18n, Settings Split View, Win32 DWM Sync & Honest `/api/health`

*Maps to `UI-DOD-09` (Runtime EN/VI i18n, Settings split view, Win32 `studio_host.rs` DWM frame sync, honest `/api/health` & `providerConfigured`).*

### 8.1 Settings Split View & Runtime `EN`/`VI` i18n

1. **Settings Split View (`SettingsView.tsx`):** Upgrade the single-column `246`-LOC page into a responsive 2-pane split (`200px` section rail + scrollable detail pane, collapsing cleanly on `< 768px`) with **5 sections**:
   - **Appearance:** Canonical `Obsidian`, `Alabaster`, `Titanium`, `Blueprint`, `System` theme cards (using `--bg-*` tokens, `0` hardcoded `#RRGGBB`), Density (`Comfortable | Compact`), WCAG AAA High Contrast, Reduced Motion.
   - **Language & Typography:** Runtime `Tiếng Việt (vi)` / `English (en)` switcher updating `<html lang="vi|en">`, reactive UI strings (`ui-v5/src/i18n/{index,en,vi}.ts`), and `Intl.DateTimeFormat` / `Intl.NumberFormat` locale formatting (restoring 100% parity with legacy `ui/app/core/i18n.js`).
   - **Models & Providers:** Upstream Runtime URL, Provider Base URL, API Key entry (stored via Win32 Credential Manager `/api/credentials`, masked display), Default Main & Subagent model + 5-level effort (`low..max`), Wire dialect (`auto | chat | responses | messages | gemini`), and Default Run Mode (`SOLO | Builder | Chat`).
   - **Privacy & Shortcuts:** Global Privacy Mask (`P`) toggle + complete keyboard shortcut reference table.
   - **Diagnostics:** Studio HTTP/WS status, Runtime reachability, `providerConfigured` status, Crate/File count, RSS MiB, Git branch, Unbounded `tokenBudget: null` indicator, and `Re-check`.

### 8.2 Win32 `studio_host.rs` Dynamic DWM Theme Sync

- **Fix [studio_host.rs](file:///d:/Omnia/rust/omnia-native/src/studio_host.rs#L64-L68):** Remove the permanent `COLORREF_GRAPHITE_BG` (`#0E0F11`) / `#EDEDEF` / `#2C2E35` lock.
- Define a `ThemePaletteColorref` lookup table matching §2.2 `--bg-rail`, `--ink-primary`, and `--border-strong` for `obsidian`, `alabaster`, `titanium`, and `blueprint` (`0x00BBGGRR` format):
  - `obsidian`: bg `0x0012_0F0E` (`#0E0F12`), text `0x00F9_F5F3` (`#F3F5F9`), border `0x0045_352F` (`#2F3545`), `dark_mode = 1`
  - `titanium`: bg `0x001C_1715` (`#15171C`), text `0x00F9_F5F3` (`#F3F5F9`), border `0x0050_4039` (`#394050`), `dark_mode = 1`
  - `alabaster`: bg `0x00EA_F0F2` (`#F2F0EA`), text `0x001C_1411` (`#11141C`), border `0x00BC_C6CA` (`#CAC6BC`), `dark_mode = 0`
  - `blueprint`: bg `0x001B_110B` (`#0B111B`), text `0x00FF_F5ED` (`#EDF5FF`), border `0x0060_402C` (`#2C4060`), `dark_mode = 1`
- Sync on startup (reading persisted/query theme if provided) and dynamically via WebView2 `window.chrome.webview.postMessage({ type: 'omnia:theme-sync', theme })`: update `DWMWA_USE_IMMERSIVE_DARK_MODE`, `DWMWA_CAPTION_COLOR`, `DWMWA_TEXT_COLOR`, `DWMWA_BORDER_COLOR`, `ICoreWebView2Controller2::put_DefaultBackgroundColor`, and `HostWindowState::bg_brush` for `WM_ERASEBKGND`.

### 8.3 Honest `/api/health` & `providerConfigured` Contract

- **Backend Fix ([routes_legacy.rs:793-827](file:///d:/Omnia/rust/omnia-studio/src/routes_legacy.rs#L793-L827)):** `handle_health` currently omits `providerConfigured` entirely, causing `studio.ts:1505` (`Boolean(d.providerConfigured === true)`) to evaluate `false` and skip `/api/models`. Update `handle_health` to compute and return honestly:
  - `studioOnline: true` (Studio HTTP/WS host alive)
  - `runtimeReachable: state.config.runtime_url.is_some()` (plus non-blocking probe boolean when runtime URL is configured)
  - `providerConfigured: bool` (`true` iff at least one provider in `read_models_config(None)` has a non-empty key or `omnia:provider:<id>` Win32 Credential Manager secret)
  - `configuredProviders: Vec<String>` (provider IDs only, **zero secrets**)
- **Frontend Fix ([studio.ts:1490-1520](file:///d:/Omnia/ui-v5/src/state/studio.ts#L1490-L1520)):** Separate `health.ok` (Studio online), `health.runtimeOnline` (Runtime sidecar reachable), and `health.providerConfigured` (LLM credentials ready) cleanly so standalone Studio never falsely claims an upstream runtime is live, and configured providers always hydrate `/api/models` cleanly.

---

## 9. Verification Harness, 16+ Matrix Playwright Oracle, Build Order & Cleanroom Audits

*Maps to `UI-DOD-10` (16+ matrix zero-overflow Playwright & oracle repair), `UI-DOD-11` (Release Rust + UI + `pwsh` parity build order), and `UI-DOD-12` (hygiene & 3x cleanroom audit streak).*

### 9.1 `playwright_studio_oracle.mjs` Repairs & Extended Assertions

1. **Theme Switcher Alignment (`L209-211`):** Update the oracle to switch themes via the actual UI controls (`TopBar` / `SettingsView` theme buttons `[data-theme-option="${theme}"]` or `select[aria-label="Studio Theme"]` exposed cleanly in TopBar) rather than assuming a missing `<select>`.
2. **Extended Automated Assertions:**
   - **16-Cell 4×4 Matrix under `cpuThrottleRate: 4`:** `4` themes (`obsidian`, `titanium`, `alabaster`, `blueprint`) × `4` viewports (`1440×900`, `1280×720`, `1220×820`, `1024×768`) -> `overflowX === 0`, `statusClipped === false` in **Chat, IDE, and Browser** modes, `totalContrastViolations === 0` (`>= 4.86:1`), `0` `linear-gradient`/`radial-gradient`, `0` `backdrop-filter`.
   - **Font Loading:** `document.fonts.ready` confirms `Geist Sans`, `Be Vietnam Pro`, and `Geist Mono` loaded; `0` external requests.
   - **Collapsed Rail & Home Prompts:** Clicking collapsed rail toggle (`Ctrl+B`) + flyout reaches all `9` workbenches (`Benchmarks` deduplicated under Observatory); empty Chat view renders visible `STARTER_PROMPTS` cards.
   - **Composer & AuxPane:** `button[data-run-mode="solo"][aria-pressed="true"]` by default; `/` & `@` popovers open above composer without clipping; `AuxPaneHost` renders `Artifact` (`Preview|Code|Split|Diff` + version trigger), `Details`, `Research`, `Steer`, `BTW` without overlap.
   - **Hygiene & Parity:** `0` non-disclosure visible raw JSON `<pre>` dumps in workbenches; `EN` <-> `VI` switcher mutates `<html lang>` and visible labels; `/api/health` reports honest `providerConfigured`; `0` console/page/4xx/5xx/external errors.

### 9.2 Canonical Release Build & Verification Order

Because `omnia-studio.exe` embeds `D:\OmniaData\build\ui-dist` at compile time (`rust-embed` under `--features embed-ui`), implementations MUST execute in exact order:
1. Build out-of-source Vite bundle: `cd D:\Omnia\ui-v5 && npx vite build` -> `D:\OmniaData\build\ui-dist` (`0` TypeScript errors via `tsc --noEmit`, `0` CDN URLs).
2. Build Cargo workspace out-of-source (`$env:CARGO_TARGET_DIR = 'D:\OmniaData\build\omnia-rust-workspace'`):
   - `cargo check --workspace --offline --locked`
   - `cargo clippy --workspace --offline --locked`
   - `cargo test --workspace --offline --locked`
   - `cargo build --workspace --release --offline --locked`
   - Standalone lean CLI rebuild: `cargo build -p omnia-cli --release --offline --locked`
   - Studio w/ embedded UI: `cargo build -p omnia-studio --release --features embed-ui --offline --locked`
3. Run all `7` native PowerShell 7 QA suites (`pwsh -NoProfile -File native/qa-*.ps1` outputting strictly under `D:\OmniaData\qa\`).
4. Run `node --check ui/app/*.js`, legacy `ui/tests/*.test.mjs`, and `playwright_studio_oracle.mjs` against live `omnia-studio.exe` (`4×4` 4x-CPU matrix + screenshot pixel inspection).
5. Run Python audits (`python -B tools/omnia-skill-parity/validate_skills.py --strict-all-skills`, `python -B tools/omnia-consolidated-audit/audit.py --secret-scope all --strict --strict-scope full`), `git diff --cached --check`, `git ls-files --eol` (`0` `crlf`), and `3` consecutive zero-finding independent cleanroom audits before closing `UI-DOD-01`..`UI-DOD-12`.

### 9.3 Wave 9–10 Live Desktop & Deep 500+/Harness Interactive Capture Parity Addendum

- **2,695-PNG Multi-Surface Interactive Corpus (`D:\OmniaData\qa\ref-capture-20261130\FULL_INTERACT_CAPTURE_INDEX.md`):** Continuous non-mock interactive captures across all 4 harnesses strictly exceeding `500` real captures per harness even inside `deep-500/` alone (`0` blank non-CLI frames): `Antigravity` (`672` total / `607` `deep-500`: `419` isolated CDP + `188` CLI), `OpenAI Codex` (`587` total / `518` `deep-500`: `355` live `ChatGPT.exe` Desktop incl. completed SVG diagram & Rust code outputs + `163` CLI), `Anthropic Claude` (`605` total / `535` `deep-500`: `375` live `Claude.exe` Desktop incl. Chat/Cowork/`</> Code`/Terminal/all Gateway models + `160` CLI), and `Omnia` (`831` total / `716` `deep-500`: `470` Web Studio + `94` live `omnia-desktop.exe` WebView2 & seeded `omnia-native.exe` Win32 + `152` CLI/TUI).
- **Universal Settings Hotkey & Navigation Polish:** Side-by-side live `WinSta0\Default` desktop automation confirmed all three native desktop apps open Settings on `Ctrl+,` and dismiss dialogs on `Esc`; added IME-guarded `Ctrl+,` Settings toggle and `Esc` return-to-Chat inside `ui-v5/src/App.tsx`, documented bilingual `Ctrl+,` / `Escape` shortcuts inside `ui-v5/src/components/workbenches/SettingsView.tsx`, and widened the Settings section sidebar from `md:w-60` to `md:w-[272px]` after visual and DOM inspection caught slight ellipsis truncation on `"Language & Typography"` and Vietnamese `"Quyền riêng tư & Phím tắt"`.
