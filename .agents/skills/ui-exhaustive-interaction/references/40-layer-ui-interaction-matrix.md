# 40-Dimension Universal UI Interaction Matrix

Use this canonical checklist as the yardstick whenever auditing, cloning, designing, or interactively exploring any Desktop, Web, IDE, Spatial, Media, or Agent UI. Skip only dimensions genuinely absent from the target application class, and log why.

## Part A — Core Pointer, Drag, Focus & Feedback Mechanics (1–12)

1. **Pointer Choreography:** Double-click (inline rename, reset splitter width, select word/token) and middle-click (close tab, open in split); forgiving interactive hitboxes (`>= 28×28 px` around small `16 px` icons); hover intent (~80–120 ms) preventing accidental menu flicker; click-outside dismissal (absorb click vs pass-through); per-region right-click context menus (sidebar row, message, code block, tab, input).
2. **Direct Manipulation & Drag-and-Drop:** Resizer splitters with snap-to-collapse thresholds and hover rail highlights; multi-target file/folder Drag-and-Drop dropzones (composer attach vs editor open vs sidebar workspace open); smooth cross-block text selection spanning prose, code blocks, and tables.
3. **Keyboard & Focus Flow:** Modal focus traps (`Tab`/`Shift+Tab` stay inside) with exact focus restoration (including caret offset) upon `Esc`; empty-composer `↑` recall of prior prompts; shortcut precedence isolation inside embedded terminals/editors vs outer app chrome.
4. **Click-to-Reveal & Hover Peek:** Non-destructive hover peek cards on file refs (`file:line`), citations, or git badges; click-to-reveal side drawers preserving reading context instead of navigating away.
5. **State Transitions & Micro-Feedback:** Empty-to-active layout transition continuity; inline on-button confirmation (`Copy` -> tick for ~1.5 s); non-blocking skeleton/progressive loaders on large views.
6. **Frameless Native Window Chrome:** Reliable drag regions vs interactive TopBar controls (drag vs button click disambiguation, double-click maximize/restore); Windows 11 Snap Assist hover on Maximize; active vs inactive window focus shading/Mica transitions.
7. **Scroll & Wheel Physics:** Horizontal wheel (`Shift+Wheel` / two-finger swipe) on wide tables and code cards; drag-to-scroll proportional speed when selecting past viewport edges; disabled accidental `Ctrl+Wheel` zoom on desktop shells (`SetIsZoomControlEnabled(false)`).
8. **Smart Text/Chip Selection & Type-ahead:** Token-aware double-click (paths, `snake_case`) and triple-click paragraph/line selection; two-step `Backspace` highlighting `@mention`/attachment chips before deletion plus atomic `←/→` cursor skips; direct type-ahead filtering inside open dropdowns.
9. **Popover Collision & Auto-Flip:** Dynamic upward/downward flipping and viewport-edge clamping when opening slash menus, pickers, or tooltips near window boundaries.
10. **Agentic Execution UX:** Inline/sticky permission queues with keyboard approve/deny; drill-down into live subagent cards/trees; diff-backed Rewind safety previews before reverting files.
11. **Voice & Media Interaction:** Real-time audio waveform/level feedback, toggle vs Push-to-Talk, offline transcription fallback; click-to-lightbox image zoom/pan/copy/`Esc` close.
12. **Optimistic UI & Scroll Anchoring:** Zero-latency optimistic echo on `Enter`; sticky scroll lock releasing cleanly when user scrolls upward during streaming + floating `"Jump to bottom"` badge.

## Part B — Zero-CLS, Structured Views, Forms, Data Viz & Resilience (13–34)

13. **Forms, Validation & Input Scrubbing:** `onBlur` error reveal with instant `onInput` error clear; hold-to-accelerate numeric steppers and label scrubbing; conditional `×` clear button; password peek; multi-field `Ctrl+Z` undo.
14. **Data Grid & TreeView Mechanics:** Column drag-reorder, drag-resize, `Shift+Click` multi-sort, sticky headers/first columns, inline cell edit (`Enter`/`Esc`/`Tab`); TreeView `←/→` expand/collapse/parent jump and type-to-select.
15. **Multi-Tab, History & Split Docking:** `Mouse 4/5` and `Alt+←/→` back/forward history; tab pinning, overflow scrolling, unsaved `•` dirty confirmation; 4-edge drag-to-dock split panes.
16. **Notifications & Destructive Guardrails:** Hover-to-pause toast auto-dismiss timers + inline `Undo`; tiered confirmation (light undo toast vs typed-name blocking modal for irreversible deletes).
17. **2D Canvas & Spatial Diagrams:** `Space+Drag` pan, cursor-centered `Ctrl+Wheel` zoom, marquee box selection, smart alignment snap guides, corner mini-map, `Shift+1` fit-to-screen.
18. **OS & Filesystem Integration:** Drag-out files/images directly to Windows Explorer/Desktop; OS notification click focusing exact window/tab/line; external file modification watch + reload/merge prompt.
19. **Accessibility (A11y) Primitives:** Roving `tabindex` (`←/→/↑/↓` inside toolbars/radiogroups); keyboard-triggered tooltips; `aria-live` status announcements; `forced-colors: active` and `prefers-reduced-motion` fidelity.
20. **Touch, Pen & Multi-DPI Scaling:** Long-press context menus; hoverless touch/keyboard fallbacks for every hover-revealed button; crisp per-monitor DPI transitions (`100% <-> 150%`) without blurred text or shifted popovers.
21. **Onboarding & Progressive Disclosure:** Always-skippable contextual coachmarks; 1-click empty-state actions; persistent open/closed state on `Advanced` disclosures.
22. **Timing, Debounce & Anti-Accident Guardrails:** Search input debounce (`150–250 ms`); instant submit lock preventing double-posts; `4 px` drag threshold; brief undo grace period.
23. **Multiplayer Presence & Conflict UI:** Live peer/agent cursors, Follow/Spectator mode auto-cancelling on local input, inline conflict resolution (`Accept Theirs / Keep Mine / Compare`).
24. **Timeline & Media Scrubber Mechanics:** Hover preview thumbnails/timestamps along scrub bar; `Space`, `J/K/L` frame step, draggable `A–B` loop handles, timeline track zoom.
25. **In-Page Search, Replace & Filter Chips (`Ctrl+F`):** Highlight ticks rendered along scrollbar track; `F3`/`Shift+F3` stepping with live `N / Total` count; clickable interactive filter chips + saved views.
26. **Precision Controls (Sliders, Color, Date):** `Shift`/`Alt` hold for 5–10x fine-grained slider/knob tuning; click number to type exact value; OS screen-wide Eyedropper color sampler; drag-sweep calendar date ranges + natural-language parse preview.
27. **Tear-Off Windows & Always-on-Top PiP:** Dragging tabs outside main window spawns independent window (and snaps back cleanly on re-dock); Always-on-Top mini HUD / Picture-in-Picture mode.
28. **Stateful Multi-Step Wizards & Auto-Save:** Non-destructive `Back` navigation preserving steps 2–3; branch-conflict warnings before clearing conditional state; subtle `"Saving... / Saved"` status + `beforeunload` guard.
29. **Workspace Personalization & Zen Mode:** Distraction-free toggle hiding chrome until top-edge hover; saved layout presets; Before/After split comparison slider.
30. **Interactive Data Visualization:** Synchronized vertical crosshair & tooltips across stacked charts; legend toggle + `Alt+Click` isolate single series; drag-brush time range zoom.
31. **Hierarchical Outline, Folding & RTL/BiDi:** Scrollspy TOC sync; recursive depth collapse (`Collapse to Level N`) on JSON/XML/code trees; clean LTR/RTL mirroring.
32. **Async Background Job Manager:** Determinate `% + speed + ETA` vs indeterminate spinner; `"Run in background"` minimization freeing main UI; interactive `Pause / Resume / Cancel`.
33. **Seamless Re-Auth, Offline Outbox & Crash Recovery:** Expired auth triggers non-destructive overlay login preserving 100% in-progress drafts underneath; offline send queuing; 1-click crash/freeze tab recovery.
34. **Print & Export Live Preview:** Real-time page break lines, zoom, margin/header/background toggles inside export preview before generating PDF/output.

## Part C — Advanced Editing, 3D, Alternative Inputs & Perceived Performance (35–40)

35. **Multi-Cursor & Structural Code Editing:** `Alt+Click` parallel carets, `Shift+Alt+Drag` column box selection, `Ctrl+D` incremental match selection, bracket-pair jump, semantic expand/shrink selection.
36. **3D / Spatial Viewport & Gizmo Controls:** Orbit (`Left Drag`), Pan (`Right/Middle Drag`), Dolly Zoom, click object to re-center pivot; clickable `X/Y/Z` View Cube snapping orthogonal Top/Front/Side camera transitions.
37. **2D Spatial Navigation & Alternative Inputs:** Geometric D-Pad/Arrow 2D focus routing based on screen bounding boxes; Voice numeric label overlays (`"Click 14"`) on all visible controls; cross-surface continuity.
38. **Non-Linear Undo Tree & Snapshot Bookmarks:** Visual branching history preserving discarded redo branches after edits; 1-click pin/compare checkpoints inside a working session.
39. **Privacy & Sensitive Security Reveal UX:** Default masking (`••••`) with click/hold-to-reveal auto-relock timer (~15 s) or focus-loss auto-hide; blind copy without plaintext render; in-place Windows Hello/PIN escalation gates.
40. **Predictive Pre-Fetch & Non-Disruptive SWR Sync:** 60–100 ms hover pre-fetch yielding `0 ms` click transitions; background revalidation allowing uninterrupted editing on cached state without jumping focus or caret position.
