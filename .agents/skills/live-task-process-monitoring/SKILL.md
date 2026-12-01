---
name: live-task-process-monitoring
description: >-
  Use whenever running background commands, installers, builds, servers, or
  long-running OS processes. Enforces bounded NotificationTimeoutSeconds,
  immediate stall/hang/infinite-loop triage via manage_task and live process
  checks, silent-exit-0 artifact verification, and runaway process cleanup.
---

# Live Task & Process Monitoring

Keep every background task and OS process observable so failures, hangs, infinite loops, and silent early exits are caught and resolved immediately.

## 1. Bounded Timeouts (No Unbounded Hangs)
- Always set `NotificationTimeoutSeconds` on non-daemon `run_command` calls (e.g., `30–120s` for installs/builds, `15–30s` for quick probes) so stalled commands wake you automatically.
- Never busy-poll `manage_task(Action="status")` in a loop; end the turn and let the system deliver completion or timeout notifications.

## 2. Immediate Triage on Timeout / Stall Notification
When a background task triggers a timeout or appears stuck:
1. Inspect recent output with `manage_task(Action="status", TaskId=...)`.
2. Check whether the process is **making real progress** vs **hung/looping**:
   ```powershell
   # Check CPU delta, memory, and child processes
   Get-Process -ErrorAction SilentlyContinue | Where-Object { $_.Name -match "<target>" } | Select-Object Name, Id, CPU, WorkingSet64
   ```
   - For downloads/builds: check if target file size or log line count is actively growing over 2s.
   - If waiting on stdin: deliver input via `manage_task(Action="send_input", ...)` or kill and re-run with non-interactive flags.
   - If stuck on UAC/elevation on Windows: kill the hung task and re-run with `gsudo`.
   - If stuck in an infinite loop (0% progress or runaway CPU/log spam): `manage_task(Action="kill", TaskId=...)` immediately, diagnose root cause, and fix before retrying.

## 3. Silent Early-Exit & Exit-Code-0 Verification
Never trust `ExitCode: 0` alone:
- Installers/launchers can exit `0` immediately without doing work (e.g., Windows IFEO blocks like `systray.exe`, detached child processes, or winget ARP mismatches).
- Always verify the **actual target state** after completion: expected file/binary on disk, registry key, service status, listening port, or test output.

## 4. Cleanup
- List active tasks with `manage_task(Action="list")` before finishing and kill any orphaned or runaway tasks.
