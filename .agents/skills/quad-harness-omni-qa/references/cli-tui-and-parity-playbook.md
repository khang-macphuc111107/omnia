# CLI/TUI ConPTY Playbook, Cross-Surface Parity & Golden Visual Baselines

## 1. Eight Universal ConPTY CLI & TUI Interaction Tests

Run these 8 checks on `omnia.exe`, `agy.exe`, `codex.exe`, and `claude.exe` on Windows:

1. **ConPTY Unicode & Anti-Double-Key (`KeyEventKind`):** Type Vietnamese Telex/VNI with diacritics + Backspace; verify no doubled characters caused by processing `KeyEventKind::Release`.
2. **Bracketed Paste & Multiline Safety:** Paste a 50-line snippet from clipboard -> must stay intact inside composer or collapse into a `[Pasted N lines]` token rather than executing line-by-line on embedded newlines; test `Shift+Enter` / `Alt+Enter` newline insertion.
3. **Interactive Completions (`/`, `@`, `Tab`):** Trigger slash commands and file/resource mentions; verify `↑↓` selection, `Tab` completion, and `Esc` dismisses only the popup without killing the session.
4. **Live ConPTY Resize Storm:** Rapidly drag/resize terminal viewport (`140×40 -> 80×24 -> 60×18`) both when idle and mid-stream -> assert zero line-ghosting, corrupted box-drawing frames, or deadlocked event loops.
5. **Scrollback vs Mouse Selection:** Verify scroll wheel / `PgUp`/`PgDn` history scrolling works cleanly while `Shift+Drag` still highlights text for clipboard copy when mouse capture is active.
6. **Clean Interrupt & Terminal Restoration:** `Esc` / single `Ctrl+C` aborts active generation or clears draft; double `Ctrl+C` / `Ctrl+D` exits cleanly restoring cursor visibility, raw mode, and host PowerShell prompt with `0` orphan processes.
7. **Inline Diff & Approval Cards:** Inspect ANSI color readability across both dark and light terminal backgrounds, shortcut hints (`1/2/3`, `y/n`), and error visibility.
8. **Non-TTY Pipe, Machine Output & Exit Hygiene:** Test stdin piping, `--json` / `--output-format stream-json` streaming validity, explicit duration flags (e.g., `agy --print-timeout 60s`), and reliable non-zero exit codes on bad args.

## 2. Cross-Surface State Parity (`App <-> Web <-> CLI <-> MCP`)

- **Session Round-Trip:** Create, rename, or send a lightweight message in CLI (or Studio Web) -> verify Desktop App reflects the exact session/turn without overwriting or stale caches (SQLite WAL / WS / filesystem watcher), and vice versa.
- **Config, Theme & Ecosystem Sync:** Toggle workspace settings, default models/profile (`Always-on DNA`), or MCP/Skill state on one surface and verify peer surfaces pick up the canonical state cleanly.
- **MCP / ACP Protocol Parity:** Send JSON-RPC `initialize` and `tools/list` to `omnia --mcp` (`16` tools) and `agy acp` (plus `agy-fast`), checking tool names/schemas match UI and CLI behavior identically.

## 3. Golden Visual Baselines, Font Forensics & Telemetry Bounds

- **Golden Image & Telemetry Artifact Set (stored under `D:\OmniaData\qa\`):**
  - Full `1440×900` & `1024×700` PNGs (Dark & Light) for each active Desktop App / Web view.
  - `200%` zoomed crops over critical text & edge zones: H1 hero, Sidebar nav (`13 px`), Badges/Chips (`11 px`), Composer placeholder, Monospace code block, Thinking accordion.
  - Computed style & font manifest (`getComputedStyle` + `document.fonts` loaded weights) comparing Omnia directly against Antigravity, Codex, and Claude.
- **Runtime Metrics Recorded:** Cold startup `ms`, first-token UI echo latency `ms`, RSS / Working Set bytes before and after 10 workbench switches, console/page/network error count (`0` target), and clean shutdown check (`0` lingering background processes).
