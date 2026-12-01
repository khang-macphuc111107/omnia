# CLI/TUI ConPTY Interaction & Lifecycle Edge Matrix

Complement the 40 GUI layers in [40-layer-ui-interaction-matrix.md](40-layer-ui-interaction-matrix.md) with these CLI/TUI terminal checks and OS lifecycle boundary cases.

## 1. Eight CLI / TUI ConPTY Interaction Checks (Windows)

1. **KeyEventKind & IME Filtering:** Type Vietnamese diacritics via Telex/VNI plus rapid Backspace; confirm `KeyEventKind::Release` events are ignored so characters never double.
2. **Bracketed Paste Containment:** Paste multi-line code or URLs -> input stays buffered inside composer / paste-token instead of auto-submitting on embedded newlines.
3. **Slash & Mention Navigation:** Open `/` and `@` overlays, cycle `↑↓`, `Tab`-complete, and press `Esc` verifying focus stays in composer rather than exiting TUI.
4. **ConPTY Resize Drain:** Continuously resize terminal width/height (`140×40 <-> 60×18`) during live output streaming without ghost wraps or UI freeze.
5. **Scroll vs Clipboard Copy:** Verify terminal scrollback works alongside `Shift+Drag` text copy even when mouse capture is enabled.
6. **Graceful Interrupt & Cursor Restore:** Single `Esc`/`Ctrl+C` cancels turn/draft; clean exit restores terminal cursor visibility, raw mode, and parent shell cleanly with zero orphan child PIDs.
7. **Inline Diff & Keyboard Approval:** Verify diff contrast and single-key approvals (`1/2/3`, `y/n`) under dark and light terminal themes.
8. **Non-TTY Pipe & Clean Machine Streams:** Verify stdin piping, `--json` / `stream-json` formatting, duration-suffixed timeout args, and clean exit codes.

## 2. Three Desktop Lifecycle Boundary Cases

1. **Empty vs Scaled Workspace (`Zero vs 100+`):** Contrast a brand-new folder (no git repo, zero chats) against a dense multi-worktree workspace with dozens of saved threads and large diffs (skeleton states, virtualizer smoothness, truncation).
2. **Close Window vs System Tray Lifecycle:** Test `X` close button and `Alt+F4` to verify quit vs minimize-to-tray behavior, tray right-click menu controls, and clean process termination.
3. **OS Protocol Deep Links (`app://`):** Trigger external URI/file links verifying correct window focus routing and explicit confirmation dialogs before mutating MCP/extension/workspace state.
