# Desktop App UI Exploration, CDP & Win32 UIA Playbook

Use this playbook when testing, reverse-inspecting, or verifying Windows desktop apps (`Antigravity.exe`, `OpenAI.Codex`, `Claude`, `omnia-desktop.exe`) alongside WebView2/Electron builds.

## 1. Desktop App Process & Instance Launch Patterns (Windows 11)

- **Antigravity Desktop (Isolated Multi-Instance + Optional CDP):**
  - Default launches hit Electron's single-instance lock and focus the existing window.
  - Spawn an isolated second desktop instance without disturbing the active session:
    ```powershell
    & "$env:LOCALAPPDATA\Programs\antigravity\Antigravity.exe" `
      --user-data-dir "$env:APPDATA\AntigravityInspect" `
      --remote-debugging-port=9235
    ```
  - Open another workspace window sharing the active profile (no separate `--user-data-dir`):
    ```powershell
    & "$env:LOCALAPPDATA\Programs\antigravity\Antigravity.exe" --new-window "D:\Path\To\Project"
    ```
- **MSIX Desktop Apps (`OpenAI.Codex`, `Claude`):**
  - Launch cleanly via `explorer.exe shell:AppsFolder\<PackageFamilyName>!<AppId>` discovered from `Get-StartApps` / `Get-AppxPackage`.
- **Omnia Desktop (`omnia-desktop.exe`):**
  - Spawn GUI binaries via `explorer.exe "D:\OmniaData\build\omnia-rust-native-release\omnia-desktop.exe"` so `run_command` JobObjects do not kill the desktop window when the shell exits.
  - For rapid UI-only edits inside `ui-v5/`, rebuild only `vite build` -> `D:\OmniaData\build\ui-dist` (`omnia-studio.exe` serves `ui-dist` live before embedded fallback; press `Ctrl+R`/`F5` in the running desktop window without rebuilding Rust binaries unless requested).

## 2. CDP Inspection & Burst Capture (Zero Cursor Hijack)

Prefer Chromium/WebView2 CDP (`http://127.0.0.1:<port>/json`) whenever inspecting rendered Electron/WebView2 surfaces:

1. **Extract Exact Ground-Truth Design Metrics (Never Guess Fonts):**
   ```javascript
   const el = document.querySelector('h1, body, textarea, .omnia-nav-item');
   const cs = getComputedStyle(el);
   JSON.stringify({
     fontFamily: cs.fontFamily,
     fontSize: cs.fontSize,
     fontWeight: cs.fontWeight,
     letterSpacing: cs.letterSpacing,
     fontSmoothing: cs.webkitFontSmoothing,
     color: cs.color,
     bg: cs.backgroundColor,
     border: cs.border,
     loadedFonts: [...document.fonts].filter(f => f.status === 'loaded').map(f => `${f.family}:${f.weight}`)
   });
   ```
2. **Avoid Headless Timeout Traps:** Never pass `--virtual-time-budget` to Chromium when inspecting apps with WebSocket heartbeats or polling timers (`omnia-studio`); wait explicitly on DOM readiness (`waitMs` + selector checks).
3. **Burst Frame Capture During Live Flows:** Sample PNG frames every `150–250 ms` while sending a minimal read-only prompt (e.g., short thinking + 1 lightweight read-only subagent + compact Markdown table + code snippet) to capture streaming states, shimmer pulses, accordion expand/collapse, and scroll anchoring.
4. **Always Verify Both Themes & Key Widths:** Capture `1440×900` (desktop full), `1024×700` (compact desktop), and `390×844` (narrow pane) across both **Dark** and **Light** themes, checking `scrollWidth <= innerWidth` and contrast parity on scrollbars, borders, and syntax blocks.

## 3. Native Win32 UIA & `PrintWindow` Fallback (Non-CDP Apps)

For packaged apps without a debug port or pure Win32/Direct2D surfaces:
- Enumerate real top-level HWNDs filtering out Windows 11 IME overlays (`UAC_InputIndicatorOverlayWnd`, `IME`, `MSCTFIME UI`).
- Capture non-occluded window frames via `PrintWindow(hwnd, dc, PW_RENDERFULLCONTENT)` and restore `SetThreadDpiAwarenessContext` inside `finally`.
- Inspect control roles (`Edit` vs `Document`, buttons, trees, tabs) via server-side Windows UI Automation (`IValueProvider`, `IInvokeProvider`, `SelectionPattern`) before resorting to OCR.

## 4. Common UI & Build Root-Cause Checklists

- **Soft / Blurry Font Root Cause in Vite (`@fontsource`):** Aliasing only `@fontsource/<name>$ -> index.css` bundles ONLY weight `400` and forces synthetic bold/system font fallback (`Segoe UI` / `Plus Jakarta`) on `500/600/700`. Add subpath regex aliases:
  ```ts
  { find: /^@fontsource\/geist-sans\/(.*)$/, replacement: path.join(DEPS, '@fontsource/geist-sans/$1') }
  ```
  and verify all imported `.woff2` weights appear in `dist/assets/` AND `document.fonts` reports `status === 'loaded'`.
- **Antigravity / Linear / Vercel Sharp Typography Calibration:**
  - Combine thin `400`-weight `"Inter", "Geist Sans"` with `-webkit-font-smoothing: antialiased` and `text-rendering: geometricPrecision` on dark/light obsidian-zinc surfaces (`#070709`/`#121214` dark, `#FFFFFF`/`#F5F6F9` light) rather than heavy `500/600` subpixel-blurred type or boxed starter-card grids.
- **No Auth/Profile Violation:** If an isolated instance opens on a Sign-in or CAPTCHA gate, record the boundary cleanly (`auth_required` / `captcha_blocked`) and ask the user to authenticate interactively.
