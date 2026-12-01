---
name: windows-gsudo-elevation
description: >-
  Use on Windows whenever a command requires Administrator privileges (HKLM
  registry edits, Windows services, scheduled tasks, IFEO, system-wide
  installers, or winget machine-scope installs). Always prefer `gsudo` over
  `Start-Process -Verb RunAs` so output streams inline and exit codes are
  preserved.
---

# Windows `gsudo` Elevation

Always check for and use `gsudo` before falling back to `Start-Process -Verb RunAs` on Windows.

## Preflight
1. Verify availability:
   ```powershell
   Get-Command gsudo -ErrorAction SilentlyContinue
   ```
2. Check current elevation and cache state:
   ```powershell
   gsudo status
   ```

## Usage Patterns
- **Single command:**
  ```powershell
  gsudo <command>
  ```
- **PowerShell script block (avoids quoting issues):**
  ```powershell
  gsudo powershell -NoProfile -ExecutionPolicy Bypass -Command "& { ... }"
  ```
- **Script file:**
  ```powershell
  gsudo powershell -NoProfile -ExecutionPolicy Bypass -File "C:\path\to\script.ps1"
  ```
- **Multi-step elevated work (optional session cache):**
  Use `gsudo cache on` only if multiple consecutive elevated calls are needed, or bundle all elevated steps into one script and run it once with `gsudo`.

## Rules
- **Never** use `Start-Process -Verb RunAs` when `gsudo` is available.
- Bundle related HKLM/service/task/installer steps into a single elevated script to minimize UAC prompts.
- Always verify the elevated change afterward (e.g., registry key, service status, or file path) and check `$LASTEXITCODE`.
