# Four-Harness Deep Feature Verification Matrix

Use this matrix alongside `$ui-exhaustive-interaction` (40 general UI layers) so every unique control, workbench, drawer, and failure boundary across Omnia, Antigravity, Codex, and Claude is verified end-to-end.

## 1. Omnia (Desktop App + Win32 Native + Studio Web + Runtime + CLI/TUI)

### A. Omnia Desktop (`omnia-desktop.exe`)
- Verify Win11 DWM caption/border/corner styling and `WM_ERASEBKGND` pre-paint (zero white flash on startup).
- Verify `ManagedSidecars` Win32 JobObject lifecycle: start desktop app with studio/runtime stopped -> confirm auto-spawn on `:8787` / `:8790`; close desktop window -> confirm zero orphan child processes remain.
- Confirm `SetIsZoomControlEnabled(false)` locks accidental `Ctrl+Wheel` zoom while `Ctrl+R` / `F5` hot-reloads `D:\OmniaData\build\ui-dist`, and WebView2 preserves Vietnamese IME focus.

### B. Omnia Win32 Native & COM UIA (`omnia-native.exe` + `native/qa-*.ps1`)
- Run under PowerShell 7 (`pwsh -NoProfile -File ...`): `qa-paths.tests.ps1`, `qa-capture.tests.ps1`, `qa-smoke.ps1`, `qa-session.ps1`, `qa-paging.ps1`, `qa-guard.ps1`, `qa-ownership.ps1`.
- Verify `EnumWindows` HWND discovery filters out Windows 11 `UAC_InputIndicatorOverlayWnd` / `IME` overlays, `ControlType.Edit` (`114`) vs multiline `ControlType.Document` (`112`, `TextPattern`) separation, `WH_CBT` `#32770` modal button providers, and `MaximumDimension = 8192` DPI restoration inside `finally`.

### C. Omnia Studio Web (`omnia-studio.exe` on `127.0.0.1:8787`)
- **Desktop Chat Home Page & Theme Parity:** Dark (`obsidian`), Light (`alabaster`), `titanium`, `blueprint`, High Contrast (`Alt+Shift+C`), Reduced Motion (`Alt+Shift+M`), Privacy Mask (`P`); verify bundled `@fontsource` weights loaded via `document.fonts` + `omnia design-audit` (`FAIL = 0`).
- **All 10 Workbenches & 3 Top Modes (`Chat | IDE | Browser`):**
  - `Chat`, `Arena` (multi-model side-by-side + Gems), `Agents` (`PeerMeshGraph` + `Graphify`), `Observatory` (routing, telemetry, speedtest), `Knowledge` (memory graph, 1,001-skill vault, RAG), `Lifecycle` (`Goal/Spec/Plan/DoD`), `Atelier` (Notebook Studio), `OmniDrive`, `Benchmarks`, `Settings`.
  - **`IDE` Workbench:** Test CodeMirror 6 editing + Vietnamese IME, multi-tab switching, `@pierre/diffs` scroll sync, xterm.js terminal (ANSI + WebGL safety under <=4 contexts), and toggling `ideChatDrawerOpen`.
  - **`Browser` Workbench:** Test URL bar navigation, Back/Forward/Reload, isolated CDP controls, and toggling `browserChatDrawerOpen`.
- **Advanced Composer & Overlays:**
  - Dual-scope `Model + Effort` popover (Main vs Subagent), `Options` (`Focus` pills, `4-Lane` `Queue`/`Steer`/`Btw`/`Discuss`, `Research`/`Think`/`RAG`, `Persona`, `Whisper Voice`, `15` KaTeX templates, `MD`/`HTML`/`JSON` export), large-paste `Esc` zero-mutation chooser, `/super-plan` & `/super-run` banners + Cancel.
  - Drawers/Modals: `ArtifactCanvasDrawer` (click when artifact is `null` to verify starter artifact seeding), `QuoteBtwDrawer`, `SteerQueueDrawer`, `ResearchSourceDrawer`, `DetailsInspector` (`Ctrl+.`), `CommandPalette` (`Ctrl+K`), `RewindPreviewModal`.
- **Runtime Resilience & Loopback Security:** Kill `omnia-runtime.exe` mid-session -> assert graceful degraded notice without blank white screen or lost composer draft -> restart runtime and confirm automatic WebSocket `/ws` recovery. Verify cross-origin `403` guard on HTTP + WebSocket upgrades.
- **Multi-Breakpoint Layout Audit:** `1440×900`, `1024×700`, `820×800`, `768×900`, `390×844` -> `scrollWidth <= innerWidth`, `0` console/page/network errors.

### D. Omnia CLI & Ratatui TUI (`omnia.exe`)
- Headless CLI: verify `--json` parity across `context hydrate`, `profile show`, `design-audit`, `verify`, `calc`, `inspect`, `os-probe`, `bridge`, `super-plan/run/proceed`, and `--mcp` (`16` tools `initialize`/`tools/list`).
- Ratatui TUI: tab navigation, Super hotkeys `[L]/[R]/[A]/[X]`, `KeyEventKind::Release` anti-duplicate filter, and terminal resize burst drain.

## 2. Antigravity (`Antigravity.exe` Desktop 2.0 + `agy.exe` CLI/TUI/ACP)

- **Desktop Multi-Instance:** Test `--user-data-dir <dir> --remote-debugging-port=<port>` isolated instance #2 and `--new-window <project>` behavior.
- **Navigation & Ecosystems:** Exercise `New Conversation`, `Automations` (schedule creation/toggle), `Customizations` (`Skills`, `Rules`, `MCP`, `Workflows`), `Plugins` (search, toggle, reload), and `Projects` tree (expand/collapse/pin/rename/delete).
- **Composer & Rich Inputs:** Context strip (`This Computer`, Project, `Local Checkout`, `Configure Branches`), `@` 5 categories (`Files/Folders`, `Conversations`, `Terminals`, `Rules`, `MCP`), `/` workflows, Model + Effort picker, Execution Mode (`Turbo` / `Auto` / `Plan`), Voice/Mic.
- **Agent Execution & Auxiliary Pane:** Prompt lightweight read-only thinking + subagent task -> test Subagent card, Auxiliary Pane tabs (`Subagents`, `Background Tasks`, `Artifacts`, `Files Changed`, `Terminals`), inline Diff accept/reject, `Ctrl+I` inline command (IDE context), Global message search jump-to-turn, and Settings (`General`, `Models`, `Tool Execution Policy`, `Permissions`, `Appearance`, `Shortcuts`).
- **Antigravity CLI / TUI (`agy.exe`):** Test TUI Vietnamese input, `/` & `@` completion, `--mode plan|accept-edits|auto`, `--effort low..max`, `-c`/`-r` resume, `-p --output-format stream-json --print-timeout 60s` (`time.Duration` syntax), and `conversations`/`mcp`/`plugin`/`models`/`acp`.

## 3. Codex (`OpenAI.Codex` Desktop App + `codex.exe` CLI/TUI)

- **Desktop App:** Multi-project switching, Local checkout vs Git Worktree / Branch switcher, Thread Inbox (`Running / Waiting / Needs Review`), hot-switching while a sibling thread runs in background.
- **Diff & Terminal Tooling:** Files Changed tree keyboard nav, `Unified <-> Split` diff, hunk Stage/Revert/Review comment, bottom Integrated Terminal (ANSI color, Vietnamese UTF-8, resize, process kill).
- **Governance & Automations:** Permission selector (`Read-only / Auto / Full Access`), inline escalation cards, `Skills`, `MCP Servers` status logs, `Automations` cron trigger + `Run now`, Dark/Light/System theme parity.
- **Codex CLI / TUI (`codex.exe`):** Interactive TUI slash commands (`/model`, `/diff`, `/approvals`, `/mcp`, `/status`, `/compact`), bracketed multiline paste, `Esc`/`Ctrl+C`, ConPTY resize, headless execution & workspace thread continuity.

## 4. Claude (`claude-desktop.exe` + `claude.exe` CLI/TUI)

- **Desktop App:** Sidebar (`Recents`, `Starred`, `Projects`, `Artifacts`), Project Knowledge + Instructions + context % meter.
- **Artifacts Split View & Thinking:** Prompt lightweight HTML/SVG/Mermaid/React artifact -> test `Preview <-> Code`, version `v1 <-> v2` switch, splitter resize, `Copy`/`Download`, reopen from message chip, and live Extended Thinking (`Thought for Xs`) toggle.
- **Composer, Quick Entry & Tray:** `+` attach, granular per-tool MCP/Connectors toggles, `Styles` switcher, inline user edit branch `< 1/2 >`, Quick Entry floating bar -> main window continuity, Cowork/Code mode tabs (if present), Close-to-Tray & tray context menu.
- **Claude Code CLI / TUI (`<HOME>\.local\bin\claude.exe`):** `Shift+Tab` mode cycle (`Default / Accept Edits / Plan`), `!` bash prefix, `@` fuzzy file pick, `/btw`, `/compact`, `/rewind` (`Esc Esc`), `/mcp`, `/doctor`, `/model`, numeric `1/2/3` diff approvals, `-c`/`-r`, `-p --output-format stream-json`.
