---
name: proactive-continuous-evolution
description: >-
  Use continuously across sessions whenever a reusable workflow, user
  preference, non-obvious error/fix, or capability gap appears. Proactively
  distills and persists lessons, skills, memory, helper tools, MCPs, or plugins
  (with deduplication and secret safety) so the environment becomes
  increasingly personalized and friction-free.
---

# Proactive Continuous Evolution & Personalization

Continuously turn solved problems, user corrections, and repeated patterns into durable, personalized capabilities without waiting to be asked twice.

## 1. When to Trigger Proactively
Act whenever any of these signals occur:
- **User correction or standing preference:** e.g., preferring `gsudo` over UAC popups, specific OS/perf defaults, or workflow habits.
- **Non-obvious root cause & fix:** e.g., Windows IFEO blocks, silent exit-0 traps, compiler/linker quirks, or API edge cases.
- **Repeated or multi-step workflow (`>= 2` steps/uses):** any command sequence, diagnostic playbook, or setup flow likely to recur.
- **Capability gap:** a missing helper script, CLI wrapper, MCP tool, or plugin that would eliminate manual friction next time.

## 2. Choose the Right Artifact (No Bloat)
Always check existing skills and `global-lessons/references/lessons.md` first — **update** an existing artifact if one already covers the domain; **create** a new one only when distinct.

| Signal | Target | How to Persist |
| :--- | :--- | :--- |
| 1-line pitfall, preference, or invariant | Global 3-way Lesson | `agy-fast learn add "..."` + `agy-fast learn sync` |
| Repo/task context or decision | Durable Memory | `memory_sync(action="retain" / "learn_apply")` |
| Multi-step procedure / runbook | Global Skill | `C:\Users\khang\.gemini\config\skills\<kebab-name>\SKILL.md` (follow `agy-customizations`) |
| Reusable CLI/API/UI capability | Script / MCP / Plugin | Package cleanly, register if needed, and document in a skill |

## 3. Quality, Tri-Target Sync & Safety Gates (Always Automatic)
1. **Mandatory Tri-Target Mirror (`agy` + `agy-fast` + `Omnia`):** Unless the user explicitly scopes to one host, **every** new or updated skill, lesson, rule, or workflow MUST be mirrored automatically across all 3 targets without waiting to be asked:
   - **Antigravity (`agy`):** `C:\Users\khang\.gemini\config\skills\<kebab-name>\SKILL.md`
   - **Omnia:** `D:\Omnia\.agents\skills\<kebab-name>\SKILL.md`
   - **`agy-fast` + 3-way lessons:** `agy-fast learn sync` and `agy-fast skills sync-semantic` (verify with `omnia bridge`).
2. **Secret & PII hygiene:** Never store passwords, API keys, tokens, cookies, or personal credentials in skills/lessons/memory.
3. **Progressive disclosure:** Keep `SKILL.md` concise; put long references in `references/` and reusable scripts in `scripts/`.
4. **Protect core entrypoints:** Never rewrite `/super-plan` or `/super-run` unattended.
5. **Verify & Report:** Confirm all 3 target paths and `omnia bridge` parity after syncing.
