---
name: ui-exhaustive-interaction
description: >-
  Exhaustively explore, test, reverse-inspect, and verify desktop and web UI
  interactions across all 40 interaction layers (pointer choreography, drag and
  resize, keyboard focus flow, hover peek, live streaming/interrupts, forms,
  grids, trees, tabs, canvases, 3D viewports, timelines, search, multiplayer,
  undo trees, security reveal, OS chrome, A11y, multi-DPI, and predictive sync).
  Use whenever interacting deeply with desktop apps (Antigravity, Codex,
  Claude, Omnia Desktop), inspecting UI behavior/animations, or verifying UI
  completeness (interact UI, desktop app, UI QA, kiem tra giao dien).
metadata:
  short-description: 40-layer exhaustive UI interaction, desktop CDP/UIA & QA
---

# Exhaustive UI Interaction & Desktop App Inspection

Treat UI interaction as a complete behavioral system rather than superficial button clicking. Always verify live structure (`CDP` DOM/`getComputedStyle`/`document.fonts` or native Windows `UIA` + `PrintWindow`), temporal transitions, and edge-case state machines across **all applicable layers of the 40-Dimension UI Interaction Matrix**.

## 1. Standing Windows Execution Defaults

1. **Desktop App Default:** Unless the user explicitly requests CLI tooling, treat **native Windows Desktop Apps** (`Antigravity.exe`, `OpenAI.Codex`, `Claude`, `omnia-desktop.exe`) as the primary target surface. Never launch a bare web tab as a substitute for a desktop app.
2. **Low-Disruption Serialization vs Parallel CDP:**
   - GUI desktop apps require an interactive Windows desktop session (`HWND` / DWM compositing; `--headless` disables Electron window rendering).
   - Run **parallel/background** interaction and style/frame extraction safely over isolated WebSocket **CDP** (`--remote-debugging-port`) without stealing the OS cursor.
   - Serialize foreground Win32/UIA input bursts and immediately restore focus; capture off-focus or overlapped windows cleanly via `PrintWindow` / `DWM`.
3. **Antigravity Multi-Instance & Security Boundaries:**
   - Launch isolated secondary Antigravity Desktop instances with `--user-data-dir <separate_profile_dir>` (and optional `--remote-debugging-port`), or additional shared-profile windows with `--new-window`.
   - Never read auth/cookie stores or bypass Sign-in / CAPTCHA / OS security gates; stop and report honestly (`auth_required` / `captcha_blocked`).

## 2. Five-Phase Exhaustive Interaction Workflow

1. **Surface & Asset Inventory (Before Touching Controls):**
   - Identify active process/window topology, theme (`Dark`/`Light`), DPI scale, and responsive breakpoints.
   - Read live computed CSS and fonts (`document.fonts`, `getComputedStyle`), border strokes, elevation shadows, and transition curves (`cubic-bezier`, `duration`) instead of guessing by eye.
   - Check `@fontsource/*` Vite subpath regex aliases (`@fontsource/<pkg>/(.*)`) whenever weights (`400`/`500`/`600`/`700`) look soft or fall back to faux-bold system fonts.
2. **Static & Micro-Interaction Sweep (Layers 1–9, 13–21, 31):**
   - Hover every sidebar item, message turn, code block, and toolbar icon (measure tooltip delay, hover-reveal controls, hitbox padding, and zero layout shift).
   - Run keyboard-only navigation (`Tab`, `Shift+Tab`, `↑↓`, `←→` roving tabindex, `Ctrl+K`, nested `Esc` LIFO closing with focus return).
   - Exercise pointer choreography (double-click inline rename, middle-click close, right-click per-region context menus, click-outside behavior, splitter snap-to-collapse).
   - Trigger overflow popovers near viewport edges to verify auto-flip collision clamping.
3. **Input, Media, Spatial & Rich Component Exercise (Layers 7–8, 11, 14–17, 24–30, 35–36):**
   - Test Vietnamese IME composition (`compositionstart`/`isComposing`/`keyCode === 229`), `Shift+Enter`, `>`4 KB paste choices, image paste, file drag-and-drop, and two-step chip `Backspace`.
   - Exercise tables (sort/resize/edit/sticky), trees (`←/→`/type-ahead), tabs (`tear-off`, dirty dot, split dock), timelines (`scrubbing`, `J/K/L`), charts (`crosshair`, `Alt+Click` solo, brush zoom), 2D/3D viewports (`zoom-to-cursor`, `Space+drag`, orbit gizmo), and `Ctrl+F` scrollbar match ticks.
4. **Live Stateful Flows, Bursts & Resilience (Layers 5, 10, 12, 22–23, 32–34, 38–40):**
   - Trigger realistic lightweight prompts/jobs and run **burst frame capture (150–250 ms)** across transitions: `Idle -> Thinking/Streaming -> Subagent/Tool Card -> Complete`.
   - Test mid-flight interrupts (`Stop`/`Cancel`, mid-stream `Steer`/`Queue`, reverse-scroll anchoring + `Jump to bottom`, `Pause/Run in background`), concurrent session switching (unread badges + per-session draft/scroll preservation), branching `Undo` tree, offline outbox, re-auth draft preservation, and rapid `Dark <-> Light` toggles.
5. **Visual & Evidence Verification:**
   - Inspect multi-breakpoint screenshots (`1440×900`, `1024×700`, `390×844` Light & Dark) alongside DOM/UIA deltas and console/network error logs. Report strictly observed behaviors and separate `Verified | Partial | Unresolved | Blocked` states.

## 3. Authoritative Deep References

- Complete **40-Dimension UI Interaction Matrix (Layers 1–40)**: [references/40-layer-ui-interaction-matrix.md](references/40-layer-ui-interaction-matrix.md)
- **Windows Desktop App, CDP, UIA, Burst-Capture & Font Diagnostic Playbook**: [references/desktop-app-exploration-playbook.md](references/desktop-app-exploration-playbook.md)
- **CLI/TUI ConPTY Interaction & Lifecycle Edge Matrix**: [references/cli-tui-conpty-interaction.md](references/cli-tui-conpty-interaction.md)
- **Companion Multi-Harness Suite**: Use `$quad-harness-omni-qa` when testing **Omnia, Antigravity, Codex, and Claude** end-to-end across Desktop App, Web, Win32 Native, CLI/TUI, MCP/ACP, and Cross-Surface Parity.
