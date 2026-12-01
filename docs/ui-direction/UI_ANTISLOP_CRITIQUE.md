# Omnia Clean-Slate UI Anti-Slop Critique & Greenfield Rebuild Spec (`Wave 11..13`)

> **Date:** `2026-11-30` | **Backup Provenance:** `D:\OmniaData\backups\pre-ui-clean-slate-20261130\manifest.sha256.json` (`131` files, `2,650,825 B`) | **Reference Corpus:** `D:\OmniaData\qa\ref-capture-20261130\FULL_INTERACT_CAPTURE_INDEX.md` (`2,695` genuine non-mock PNGs across Antigravity `672`, OpenAI Codex `587`, Anthropic Claude `605`, Omnia `831`).

---

## 1. Ruthless Anti-Slop Critique of Retired `ui-v5` (Why Patching Failed)

Direct visual inspection of retired `ui-v5` screenshots (`omnia_deep_desk_045`, `omnia_deep_desk_060`) side-by-side against live Antigravity (`001-hub-home-dark`, `220-settings`), Codex (`codex_deep_001`, `080`, `140`, `220`, `342`, `352`), and Claude (`claude_deep_001`, `020`, `050`, `299`, `316`, `366`) exposed **6 structural AI-slop defects** that incremental patching could never erase:

1. **Navy-Slate Developer Cliché Palette (`#0d1117` / `#10141f`):** Retired `ui-v5` carried a cold blue-tinted dark background paired with generic bright `#3b82f6` accents, whereas both Codex (`#171717` / `#111111`) and Claude (`#191919` / `#212121`) use **pure neutral / warm graphite** with whisper-quiet `rgba(255,255,255,0.075)` hairlines and monochrome high-contrast primary actions (`#ECECEC` dark / `#141414` light).
2. **Card-Inside-Card Soup & Uppercase Micro-Badge Noise:** Every workbench wrapped lists, metrics, and inputs inside 3 nested bordered boxes with `UPPERCASE TRACKING-WIDEST` monospace section banners (`LEASE & DISJOINT WRITE OWNERSHIP MONITOR`, `LIVE DUPLEX BOARD FEED (0)`, `STANDALONE`), creating dense visual static.
3. **Cluttered Top Bar & Permanent Debug Footer:** Retired `TopBar` stacked 7 competing controls (`Chat|IDE|Browser`, title, git pill, theme `<select>`, `EN|VI`, eye, search, inspector) while an unconditional 26px bottom `StatusBar` broadcast raw telemetry (`RT:OFF / KEY:OK`, `0 B token_budget: null (unbounded)`) on every screen. Zero of the three flagship reference apps clutter Chat/Home with a developer status bar.
4. **Flat Unframed Viewport (Missing Native Inset Canvas):** Antigravity (`001-hub-home-dark.png`) and Codex (`codex_deep_001`, `codex_deep_080`, `codex_deep_220`) frame the active workspace inside a **floating inset rounded canvas (`rounded-[12px]`, subtle hairline)** nested inside a calm outer rail — giving unmistakable native desktop poise.
5. **Boxy 2×2 Starter Cards Instead of Calm Editorial Home:** Retired `Transcript` forced 4 bordered boxes above a cramped composer; Antigravity and Codex give the Home canvas generous breathing room, a single centered heading, a **two-tier tucked-shelf rounded-2xl composer**, and quiet text-row starters.
6. **Monolithic Cluttered Workbenches:** Mega-files (`AtelierView.tsx` 195 KB, `CloudNotebookLmDrawer.tsx` 133 KB, `OmniDriveView.tsx` 126 KB, `AIStudioArenaView.tsx` 122 KB) mixed raw debug forms with user workflows instead of progressive disclosure (*"cái chung gom lại, bung từ từ ra cái riêng"*).

---

## 2. Three Candidate Visual Directions (Scored Before Implementation)

| Criterion (Weight) | A: Patched Dark-Navy Dashboard (Retired) | B: Minimal Chat-Only Clone (Drops Omnia Features) | **C: Tri-Harness Calm Flagship Inset Atelier (ADOPTED)** |
| :--- | :---: | :---: | :---: |
| Screenshot Fidelity to Codex + Claude + Antigravity (35%) | 3.5 / 10 | 8.5 / 10 | **9.6 / 10** |
| Anti-Slop Material & Breathing Room (25%) | 3.0 / 10 | 9.0 / 10 | **9.5 / 10** |
| Full 18-Crate Omnia Feature Preservation (25%) | 9.0 / 10 | 2.0 / 10 | **9.5 / 10** |
| WCAG 2.2 AA/AAA, Offline 0-CDN, 4 GB VRAM & VN IME (15%) | 8.0 / 10 | 8.5 / 10 | **9.8 / 10** |
| **Weighted Total** | **5.30** | **7.00** | **9.58 (ADOPTED)** |

---

## 3. Greenfield Architectural Invariants (Clean-Slate `ui-v5/src/`)

- **Preserved Pure Logic/API Plumbing (0 HTML/CSS):** `types.ts`, `api/client.ts` (211 Rust routes), `state/studio.ts` (SolidJS store + WS), `lib/studio.ts`, `i18n/*`, `utils/*`.
- **100% Demolished & Rebuilt From Scratch:** `styles/tokens.css`, `main.tsx`, `App.tsx`, and every file under `components/**`.
- **Shell Geometry:**
  1. **Far-Left `48px` Primary Icon Rail (Codex):** Instant 1-click access to `Chat`, `IDE`, `Browser`, `Arena`, `Atelier`, `Swarm`, `Observatory`, `Knowledge`, `OmniDrive`, `Lifecycle`; bottom pins `Privacy Mask`, `EN/VI`, `Theme`, `Settings (Ctrl+,)`.
  2. **Collapsible `244px` Contextual Sidebar (`Ctrl+B`, Codex + Claude + Antigravity):** Brand header + `+ New thread` + flat utility rows + clean grouped `Threads` list + quiet `Omnia · Local` readiness footer.
  3. **Floating Inset Rounded Canvas (`rounded-[12px]`, `my-1.5 mr-1.5`):** Ultra-calm `44px` header (left: sleek `Chat | </> Code | Browser` pill or section title; right: quiet `Artifact`, `Inspector`, `···` icons), zero noisy bottom debug bar on Chat/Workbenches.
  4. **Two-Tier Floating Composer Capsule:** Tucked upper context tray (`Local · Branch · SOLO/Builder/Chat · Focus · Readiness`) + rounded-2xl main box (`+` menu with files/LaTeX palettes/Personas/URL, inline Codex 5-stop Effort Slider + Claude rich model picker, `/` & `@` popovers above composer, solid monochrome circular Send button).
  5. **Editorial Prose Transcript & Docked `AuxPaneHost`:** Borderless assistant prose (`max-w-[740px]`), horizontal-rule tables, crisp code cards, quiet thinking/tool disclosures, and resizable right split (`Artifact Canvas`, `Details`, `Research`, `Steer`, `BTW`).
  6. **Calm Underline-Tab Workbenches & 2-Column Settings (`Ctrl+,` / `Esc`):** All 18 crates exposed through flat hairline layouts, Claude-style tabular usage metrics, and zero card-soup.
