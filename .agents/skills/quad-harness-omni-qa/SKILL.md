---
name: quad-harness-omni-qa
description: >-
  Run omnipotent multi-surface UI, CLI, TUI, and cross-surface parity QA across
  Omnia (Desktop App, Win32 Native UIA, Studio Web, IDE/Browser, Ratatui TUI,
  headless CLI, MCP), Antigravity (Desktop 2.0 multi-instance, IDE inline, agy
  CLI/TUI/ACP), Codex (OpenAI.Codex Desktop, codex.exe CLI/TUI), and Claude
  (Claude Desktop, claude.exe CLI/TUI). Covers 10 GUI axes, 8 ConPTY CLI/TUI
  axes, embedded workbenches, runtime disconnect survival, and golden baseline
  telemetry (test omnia, agy, codex, claude, app, web, cli, tui parity).
metadata:
  short-description: Test Omnia, AGY, Codex & Claude across App, Web & CLI/TUI
---

# Quad-Harness Omnipotent QA (`Omnia` + `Antigravity` + `Codex` + `Claude`)

Verify all four installed agent ecosystems across **every surface** (`Desktop App`, `Win32 Native + UIA`, `Web Studio`, `Interactive TUI`, `Headless CLI`, `MCP/ACP`, and `Cross-Surface Parity`). Keep the user's standing preference (**Windows Desktop App default**) in normal work; invoke this full cross-surface matrix whenever verifying all 4 harnesses end-to-end.

## 1. Verified Surface Inventory (Never Guess Endpoints or Binaries)

| Harness | GUI Desktop / Native / Web Surfaces | CLI / TUI / Protocol Surfaces |
| :--- | :--- | :--- |
| **Omnia** | `D:\OmniaData\build\omnia-rust-native-release\omnia-desktop.exe` (WebView2 + DWM + `ManagedSidecars`), `omnia-native.exe` + `omnia_qa_seed.exe` (`native/qa-*.ps1`), `omnia-studio.exe` Web (`http://127.0.0.1:8787`, `ui-v5` + `ui/` fallback, `/ws`), `omnia-runtime.exe` (`:8790`) | `D:\OmniaData\build\omnia-rust-workspace\release\omnia.exe` (Ratatui TUI, headless CLI subcommands, `--mcp` 16 tools) |
| **Antigravity** | `$env:LOCALAPPDATA\Programs\antigravity\Antigravity.exe` (`electron.app.Antigravity`, multi-instance via `--user-data-dir` / `--new-window` / `--remote-debugging-port`) | `$env:LOCALAPPDATA\agy\bin\agy.exe` (TUI, `--mode`, `--effort`, `--print`, `--print-timeout 60s`, `acp`, `mcp`, `plugin`, `conversations`) |
| **Codex** | `OpenAI.Codex` MSIX Desktop (`d:\CodexBetaPatched`) | `D:\CodexBetaPatched\app\resources\codex.exe` / `codex.console.exe` (TUI & headless CLI) |
| **Claude** | `Claude_pzs8sxrjxfjjc!Claude` (`claude-desktop.exe`) | `<HOME>\.local\bin\claude.exe` (Claude Code TUI & CLI) |

## 2. Five-Stage Omnipotent QA Protocol

1. **Preflight & Honest Non-Bypass Boundary:**
   - Launch GUI apps concurrently in an active Windows desktop session (`explorer.exe` for native apps, `--user-data-dir` for isolated Antigravity #2, `shell:AppsFolder` for MSIX packages); isolate CDP/font inspection over `--remote-debugging-port` where supported.
   - Serialize foreground Win32/UIA bursts and restore OS focus immediately. Never read auth tokens or bypass Sign-in / CAPTCHA / OS security prompts; log `auth_required` / `captcha_blocked` honestly.
2. **Parallel Desktop App + Web Sweep (10 Shared GUI Axes + Lifecycle Edges):**
   - Run the shared Desktop/Web axes across all 4 apps (`$ui-exhaustive-interaction`): Frameless DWM/Mica Active vs Inactive + Snap Layouts + Multi-DPI, Computed CSS/Font forensics (`document.fonts` + `200%` crop), Dark/Light hot-toggle, Sidebar rail/snap/unread background concurrency, Vietnamese IME + Popover flip, `150–250ms` Streaming burst + Zero-CLS, Interrupt/Steer/Branch, Selection toolbar + Diff/Code/Canvas/Mermaid/LaTeX zoom, Keyboard-only focus trap/roving tabindex, and Tray/Close-to-Tray/Deep-links/Zero-vs-Scale edge cases.
3. **Harness-Specific Deep Feature Matrix:**
   - Exercise every signature surface per ecosystem using [references/four-harness-matrix.md](references/four-harness-matrix.md) (Omnia's 10 Workbenches + `IDE`/`Browser` + `ManagedSidecars` + `7` `qa-*.ps1` suites + `runtime` kill/reconnect; Antigravity's `Automations`/`Customizations`/`Plugins`/Auxiliary Pane/`Ctrl+I`; Codex's Worktrees/Thread Inbox/Hunk staging/Integrated Terminal/Approvals; Claude's Projects/Artifact Split `Preview-Code`/`v1-v2`/Thinking/Connectors/Quick Entry).
4. **ConPTY CLI & TUI Sweep + Cross-Surface Parity (`App <-> Web <-> CLI <-> MCP`):**
   - Exercise all 8 CLI/TUI ConPTY axes (`Release` key filter, bracketed paste, slash/`@` Tab completion, rapid resize storm, Shift+Drag selection vs mouse capture, Ctrl+C/Esc cleanup, inline ANSI approval diffs, non-TTY `--json` pipes), `omnia --mcp` / `agy acp` wire handshakes, and live SQLite/WS/session state sync per [references/cli-tui-and-parity-playbook.md](references/cli-tui-and-parity-playbook.md).
5. **Golden Baseline & 6-State Proof Receipt:**
   - Save baseline screenshots (`1440×900`, `1024×700`, `390×844` Dark/Light + 200% font crops), computed style/font telemetry, latency/RSS metrics, and exit codes externally under `D:\OmniaData\qa\` (never pollute `D:\Omnia`). Close with a strict **6-State Receipt** (`Verified | Partial | Unresolved | Blocked | Next | Exact Practical Limits`).
