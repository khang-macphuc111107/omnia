# Omnia Studio UI — PR#1-MAIN Merge Architecture (`STEER-006`)

- **Authority Hierarchy (Explicit MAIN vs SUB):**
  - **MAIN (`Bản chính`)**: **PR#1 (`origin/pr-1`, commit `04899e684fd53b3c2621fe51f3d4177ff1411eeb`, "Omnia Studio — UI Rebuild")** — owns the visual identity, color system, luminance hierarchy, typography, 3-pane desktop frame, component craft, restrained-luxury micro-interactions, and core artboard layouts (`Chat`, `Agents`, `Routing`, `Knowledge`, `Settings`).
  - **SUB / REFERENCE (`Bản phụ / Tham khảo`)**: Wave 11–12 greenfield `ui-v5` (backed up with SHA-256 manifest at `D:\OmniaData\backups\pre-pr1-merge-v6-20261130\manifest.sha256.json`) + the `2,695`-PNG Antigravity / Codex / Claude capture corpus — referenced selectively to supply real live streaming Chat, full 18-crate Rust workbenches, IDE/Browser modes, unified model/effort/mode controls, calm empty Home starters, local bundled fonts, and Vietnamese IME protection **strictly inside PR#1's visual & structural system**.

## 1. Non-Negotiable PR#1 MAIN Visual Invariants

1. **Palette & Signature Warm Amber Identity**:
   - **Obsidian Dark (Default)**: `--bg: #0E0F11`, `--surface-1: #131417`, `--surface-2: #18191D`, `--surface-3: #1F2025`, `--surface-4: #26282E`, `--line-1: #222328`, `--line-2: #2B2D33`, `--line-3: #3A3C44`, `--text-1: #EDEDEF`, `--text-2: #B6B7BE`, `--text-3: #8C8E97`, `--accent: #F2A93B` (hover `#F7B858`, press `#E2982A`, on-accent `#1B1203`, soft `rgba(242,169,59,0.13)`, glow `rgba(242,169,59,0.34)`).
   - **Alabaster Light (PR#1 Warm Paper)**: `--bg: #F6F5F2`, `--surface-1: #EFEEEA`, `--surface-2: #FFFFFF`, `--surface-3: #F4F3EF`, `--surface-4: #E8E6E0`, `--line-1: #E6E4DE`, `--line-2: #DAD7CF`, `--text-1: #17171A`, `--text-2: #45464D`, `--text-3: #5F6068`, `--accent: #8F5000` (hover `#7A4400`, on-accent `#FFFFFF`, soft `rgba(143,80,0,0.09)`).
   - **Warm Amber Data Viz Ramp**: `--viz-1..5` (`#F8D99E`, `#F2A93B`, `#D7862C`, `#B6B7BE`, `#7E818B`) — restrained, never rainbow.
2. **PR#1 Unified 3-Pane Frame (Zero Double-Sidebar, Zero Bottom Debug Bar)**:
   - **Single Left Sidebar (`256px` expanded ↔ `60px` icon-only rail via `Ctrl+B`, drawer `< 1100px`)**: PR#1 `[◇] Omnia Studio` amber diamond emblem + collapse toggle, full-width `+ New session` button, slim `3px` vertical amber active marker beside active nav items + hover `Alt 1..N` keycaps, `Recent sessions` search filter + thread list, footer with `Settings` + live green pulsing `● Connected · <host>` dot + quick theme toggle.
   - **Center Main Column (`flex: 1`)**: `52px` `.topbar` with crisp view title, amber-underlined tabs (or PR#1 `.seg` `Chat | </> Code | Browser` switcher on Chat), right-aligned quiet `Commands [Ctrl K]` + Inspector toggle `[◫]` (`Ctrl+.`).
   - **Right Details / Inspector Panel (`340px–360px`, collapsible via `Ctrl+.`, overlay `< 1280px`)**: PR#1 `Details` header (`52px`) + `<details class="disclosure">` sections (`Latest routing`, `Steer queue`, `Attachments`) + integrated tabs for `Artifact Canvas`, `Research`, and `Quote / BTW`.
3. **PR#1 Restrained-Luxury Micro-Interactions**:
   - `1px` specular top highlight (`inset 0 1px 0 var(--highlight)`), button hover lift & press spring, primary amber button glow + single sweeping hover light sheen (`omnia-sheen`), slim `3px` amber nav marker spring, animated `2px` amber tab underline, springy stretching switch thumb with amber glow, warm amber composer focus halo, zero static surface gradients, zero `backdrop-filter` blur, all collapsing to `0ms` under reduced motion.

## 2. Features Referenced from SUB (Absorbed Into PR#1)

| PR#1 MAIN Surface | Capabilities Absorbed from SUB (Styled 100% in PR#1) |
| :--- | :--- |
| **Chat** (`Alt 1`) | Real streaming LLM replies, Thinking accordion, ToolCall DiffCard, Branch/Regenerate, Rewind, Artifact Canvas, Quote/BTW, calm empty Home starters, unified Model + 5-stop Effort + Mode (`Chat/Builder/SOLO`) + Focus/Research/Think controls inside PR#1's rich Markdown/LaTeX/Formula/Attachment Composer, plus `Chat \| </> Code \| Browser` `.seg` mode switch in `.topbar` unlocking full **IDE Workbench** (CodeMirror 6 + bottom ConPTY `xterm.js` Terminal + Git) and **Isolated Browser Workbench** (CDP + `[ref=eN]` + GIF). |
| **Agents** (`Alt 2`) | PR#1 `Peer mesh` + `Code graph` (Graphify) + **Mission Lifecycle** (`GOAL/PLAN/DOD/CHECKPOINT/HANDOFF`) tab. |
| **Routing** (`Alt 3`) | PR#1 iconic `Routing` screen (4 summary tiles, Providers table, Score Stackbars, right `360px` Routing Simulation panel) as the default lead tab + `Telemetry`, `Network Lab`, `Hardware & Tools` (LSM Continuity, Static Inspector, Calc, 7-Gate Verifier, Tri-Target Bridge), `Benchmarks`, `Vault & Exports`. |
| **Knowledge** (`Alt 4`) | PR#1 `Memory` (3-col namespace tree + cards + Erasure receipts + form), `Skills` (live search + 1,001 Cold Vault), `RAG planner`, `Extensions` (MCP/Plugins/Hooks). |
| **Atelier / Arena / OmniDrive** (`Alt 5..7`) | NotebookLM++ 3-column Atelier (11 Studio Artifacts + SVG Mind Map + Cloud NotebookLM), AI Studio Arena (Compare/Leaderboard/Gems), OmniDrive Pro — all re-skinned 100% in PR#1 `.topbar`/`.tabs`/`.card`/`.seg`/`.btn--primary`/`.table`. |
| **Settings** (`Ctrl+,`) | PR#1 centered `820px` stacked `.card` layout with miniature window-preview Theme cards (`Dark`, `Light`, `System`, `Titanium`, `Blueprint`), Density/Contrast/Motion controls, `Tiếng Việt \| English` language switch, Models & API Providers, PR#1 Keyboard Shortcuts `.kbd` table, 4-col Diagnostics `.settings-kv`, Local Data & Privacy. |
