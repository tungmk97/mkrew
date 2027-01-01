# Inbox — bugs, enhancements, features

Write one line per item under **Items**: `- [ ] <what is wrong / what you want>`.
Optional tag at the start: `[bug]`, `[enh]`, `[feat]` (the skill guesses if missing).
Indented lines under an item are part of it (steps to reproduce, screenshots, ideas).

Then run the `mkrew-inbox` skill. It only reads `[ ]` items.

Markers: `[ ]` new · `[~]` planned (skill adds `→ plan: <file>`) · `[x]` done · `[-]` dropped.

## Items

- [x] In the git commit box: cannot Ctrl+A to select all to remove → plan: docs/superpowers/plans/2026-10-08-inbox-keys-fonts-view-rail.md Task 1
- [~] Add a feature to config font style, font size... for the app and for the terminal → plan: docs/superpowers/plans/2026-10-08-inbox-keys-fonts-view-rail.md Task 4, 5
- [~] I want more view on the main content, so the top bar (Board, Terminal...) should move somewhere else — I'm thinking the right bar. The Run button can move inline with the History, + Agent bar. So we clean up the top bar and get more space → plan: docs/superpowers/plans/2026-10-08-inbox-keys-fonts-view-rail.md Task 6
- [~] In terminal, Ctrl+C now cannot be used to copy text, please fix → plan: docs/superpowers/plans/2026-10-08-inbox-keys-fonts-view-rail.md Task 2
- [~] In terminal when typing e.g in OMP cannot Ctrl + Backspace to delete a text now just delete by character. And cannot Ctrl + A to select all to remove → plan: docs/superpowers/plans/2026-10-08-inbox-keys-fonts-view-rail.md Task 3
- [~] Should have icon the the agent that showing when agent inprogress, iddle, done, or ask me → plan: docs/superpowers/plans/2026-10-08-inbox-dots-drop-paste-redesign.md Task 1
- [~] Check if we don't have feature to drag drop a file into the terminal chat if not need to add in → plan: docs/superpowers/plans/2026-10-08-inbox-dots-drop-paste-redesign.md Task 2
- [x] Check if we can Ctrl+V to paste text or image into the terminal chat, if not need to add in → plan: docs/superpowers/plans/2026-10-08-inbox-dots-drop-paste-redesign.md Task 3
- [x] For the agent in the workspace do we have icon for each agent, if not yet then need to add in for better view → plan: docs/superpowers/plans/2026-10-08-inbox-dots-drop-paste-redesign.md Task 4
- [x] In case agent running, we're shoing circle loop icon, but I dont like that, I like dot rather than circle, can think a bout multiple dot aninamtion look beautifull → plan: docs/superpowers/plans/2026-10-08-inbox-dots-drop-paste-redesign.md Task 1
- [~] [feat] Use the new Mkrew logo everywhere (source: `icon/mkrew-1-lanes/`, picked `tile-dark.svg`) → plan: docs/superpowers/plans/2026-10-08-inbox-dots-drop-paste-redesign.md Task 11
  - Done: `mkrew.exe` icon (Explorer, window, taskbar, Alt+Tab) embedded via `crates/mkrew-ui/build.rs` + `resources/windows/mkrew.ico` (16–256 px).
  - Left: installer icon (`SetupIconFile=` in `packaging/mkrew.iss`, `.wxs` icon); `mk.exe` / `mkrew-daemon.exe` icons if wanted; logo (glyph) in the app (sidebar header / About); lockup in `README.md`.
  - Regenerate the `.ico` whenever the SVG changes (render 16,20,24,32,40,48,64,256 px).
- [x] Terminal and inside agent: add Shift + Enter for wrting in the new line → plan: docs/superpowers/plans/2026-10-09-inbox-editor-git-repos-keys.md Task 1
- [x] Files module: when viewing a file need to have a short cut for find and replace content: can follow to vscode style if needed, and also need short cut for find, replate replace all action → plan: docs/superpowers/plans/2026-10-09-inbox-editor-git-repos-keys.md Task 7
- [x] Files Module: I expected I can edit information there not just read → plan: docs/superpowers/plans/2026-10-09-inbox-editor-git-repos-keys.md Task 3, 4, 5, 6
- [x] Git module: also need support a case where I open an Root folter container FE and BE, then git shold dected there are 2 diffreence git repo and also need to support in this case → plan: docs/superpowers/plans/2026-10-09-inbox-editor-git-repos-keys.md Task 8, 9
- [x] Support F11 to view full screen → plan: docs/superpowers/plans/2026-10-09-inbox-editor-git-repos-keys.md Task 2
- [x] Add a short cut to rename pain, good if we can also auto rename base on what I'm working, if this feature is not too big → plan: docs/superpowers/plans/2026-10-09-inbox-editor-git-repos-keys.md Task 13, 14
- [x] in terminal agent, sometime I cannot scroll on top over 1 page showing in the screen, please fix → plan: docs/superpowers/plans/2026-10-09-inbox-editor-git-repos-keys.md Task 10
- [x] Add short cut for '+ Agent' which is open new agent by split current tab now → plan: docs/superpowers/plans/2026-10-09-inbox-editor-git-repos-keys.md Task 11
- [x] Add short cut for '+ Shell' and user must to select default shell user want to use same as agent concept → plan: docs/superpowers/plans/2026-10-09-inbox-editor-git-repos-keys.md Task 11, 12
- [x] Check all input field in this app should suppport Ctrl A, Ctrl Backspace... same as standard for input field so that can easy to update the value.... → plan: docs/superpowers/plans/2026-10-09-inbox-editor-git-repos-keys.md Task 15
- [x] Running command, when a server user click stop: should remove this terminal, user click restart: don't create new one stop exisitng terminal then start again → plan: docs/superpowers/plans/2026-10-09-inbox-editor-git-repos-keys.md Task 16
- [x] when a shell or agent is stopped, it still showing in the sidebar cannot clickable can just remove, so need auto clean up the workspace also, there're no meaning when juz show to remove because cannot click able anymore juz to close → plan: docs/superpowers/plans/2026-10-09-inbox-editor-git-repos-keys.md Task 17
- [x] **1. Title bar + toolbar redesign** [feat] (redesign A1, A2, A3, A4; merged: "Run toolbar colors") → plan: docs/superpowers/plans/2026-10-10-inbox-redesign.md Task 1, 2, 3
  - Source: `docs/superpowers/specs/2026-10-10-ui-redesign-options.md` (all redesign IDs below point there). Keep the current background colors.
  - One custom title bar replaces the OS title bar and the 44 px toolbar: Mkrew logo (see the logo item above), workspace name ▾ (switcher dropdown), git branch, views Board / Terminals / Docs / Files / Git, then History, + Agent, + Shell, Run, and drawn ─ □ ✕ window controls.
  - Windows: drag area, double-click to maximize, Win11 Snap Layouts on □, resize edges. macOS/Linux keep working. Needs an ADR (amends ADR 0027) and a SPEC §10 update.
  - Git branch + `Git N` badge on the Git view (N = changed files). Must work for a workspace with 1 repo AND a folder holding N repos (ADR 0029 child repos, the root may have no `.git`): 1 repo → `⎇ master`; N repos → `⎇ N repos`, hover/menu lists each repo's branch; badge = changed files summed over all repos. Never blank just because the root has no `.git`.
  - Run button colors: Stop red, Restart amber/orange, Run/Start green — same colors on the icons and hover states, in the title bar and in the ▾ dropdown.
  - Perf: `git.status` only for the shown workspace, on switch and on `git.changed`; no polling, nothing for hidden workspaces.

- [x] **2. Usage data: omp usage, cache split, model** [feat] (redesign B6, B8, B9) → plan: docs/superpowers/plans/2026-10-10-inbox-redesign.md Task 4, 5
  - omp sessions get token usage like Claude/Codex: a new `[usage] format` for omp's session file (check the current omp format, record fixtures from a real file) and `[usage]` in `agents/omp.toml`. Then `ctx %` and token totals show for omp panes.
  - Split cache tokens (read / write) out of `input` in `session.usage`, for every format that has them.
  - Read the model name of the newest message (Claude `message.model`, Codex/omp equivalent) and send it with `session.usage`.
  - Protocol bump + SPEC §20E.3 update. Still no cost/$ (SPEC: no money estimate).
  - Perf: same incremental read at turn end as today; no file watching, no mid-turn reads.

- [x] **3. Status bar + hide sidebar** [feat] (redesign A13, A12 status part, C1 sidebar part; after item 2) → plan: docs/superpowers/plans/2026-10-10-inbox-redesign.md Task 6
  - Thin bar at the window bottom: sidebar toggle button, inbox state (`Inbox clear` / `N need you`; click = jump to the next one, like Ctrl+Shift+I), git HEAD short hash; for the focused agent pane: context % bar, in/out tokens, cache, model, elapsed time; right end: right-panel toggle (wired in item 7).
  - Git: 1 repo → short hash; N repos → `N repos`, hover lists each repo's branch + hash. A root without `.git` still shows its child repos.
  - Only real data: no $, no tok/s. A field with no data is hidden, not shown as 0.
  - Toggle sidebar: palette command + keymap default (SPEC §13).
  - Perf: re-render only on `session.usage`, focus change, inbox change, `git.changed`.

- [x] **4. Workspace sidebar redesign + cleanup** [enh] (redesign A5, A6, A7, A8, A9 second line, A12 card removal; after item 3) → plan: docs/superpowers/plans/2026-10-10-inbox-redesign.md Task 7, 8, 9
  - Filter box "Filter sessions…" at the top (matches workspace, agent, title).
  - Chips `All N` / `Working N` / `Needs you N` under it; "Needs you" counts needs_input and done-not-yet-viewed sessions (what the Inbox lists today).
  - Remove the Inbox card at the sidebar bottom (the chips + status bar replace it; peek on hover stays).
  - Header: + add workspace and a collapse/expand-all button.
  - Workspace row: summary text `1 working` / `2 idle` instead of the token total.
  - Session row: only the time on the right (e.g. `17m`), no "idle" word — the status icon (working, asking, idle) already shows it. The selected row gets a second line with the session/task title.
  - After right-click → Change color on a project, stay on the current view instead of navigating to that project.
  - Replace the project color palette with 8–10 clearly distinct hues that are readable in both light and dark themes.
  - Perf: filter and counts on the client, O(sessions) per render.

- [x] **5. Terminal tabs + pane header** [enh] (redesign A10, A11; merged: "Pane improvements") → plan: docs/superpowers/plans/2026-10-10-inbox-redesign.md Task 10, 11, 12
  - Tab strip: icon per tab type (agent badge / shell `>_`), status dot, title; on the right `+` (new tab), a split button and a `⋯` menu (split right/down, rename, close).
  - Pane header: breadcrumb `<workspace> › <folder> › <agent>` + one status pill `Working · 1h 25m` on the left. Remove the status/time text from the pane's top-right bar (the pill replaces it, so status shows once). Follow in Zed and Turns stay on the right.
    - Open question: keep the pill (mockup A11) or no status in the pane at all (older note "already shown elsewhere")? Default: one pill on the left.
  - Right-click menu on panes:
    - "Rename" (inline edit, Enter to save, Esc to cancel)
    - "Change color" (same palette as projects, item 4)

- [x] **6. Pin feature** (after items 4 and 5) → plan: docs/superpowers/plans/2026-10-10-inbox-redesign.md Task 13, 14
  - Add Pin/Unpin to the right-click menu for:
    - Workspace → Project
    - Workspace → Project → Terminal / Agent
    - Terminal → Terminal tab
  - Pinned items move to the top of their list (or the left, for tabs) and show a pin icon.
  - Pin state persists across app restarts.

- [x] **7. Right panel (session inspector)** [feat] (redesign B1, B2, B3, C1 panel part; after items 2 and 3) → plan: docs/superpowers/plans/2026-10-10-inbox-redesign.md Task 15, 16
  - Panel on the right of Terminals, closed by default; toggled by the status bar button + a key (SPEC §13); width resizable and remembered. Shows the focused pane's session.
  - Session card: agent, title, state + time, usage from item 2 (ctx %, tokens, model); buttons "Open transcript" (the agent's transcript file, paths already located by the usage reader) and "Stop" (asks first, like closing a running pane).
  - Changes card: `M 23 ?3` + "Review diff" → opens the Git view on that repo. 1 or N repos: one line per repo with changes; a root without `.git` still lists its child repos.
  - Not included (dropped in the review): cost, subagent card, tool calls, "Rules in effect".
  - Perf: the terminal loses ~300 px of columns while open (agent TUI reflows once); git data shared with item 1.

- [x] **8. Plan checklist in the right panel** [feat] (redesign B4, A9 progress bar; after item 7) → plan: docs/superpowers/plans/2026-10-10-inbox-redesign.md Task 17, 18
  - Link a plan `.md` to a session (default: pick the file from the panel; remembered per session across restarts).
  - Panel shows `Plan <name> 6/20`, a progress bar and the checklist from `- [ ]` / `- [x]` lines (first unchecked highlighted, "N more" collapsed). The selected sidebar session row shows the same progress bar.
  - Live: the daemon watches only the linked file (debounced) and sends the counts. No "Setup/Tasks/Finish" phase bar.
  - Perf: one file watcher per linked plan; parsing is tiny.

- [x] **9. File navigation & Markdown preview** (merged: redesign B16) → plan: docs/superpowers/plans/2026-10-10-inbox-redesign.md Task 19, 20, 21
  - Add "Open in File Explorer", "Open In Zed" item to the right-click menu on files in the file view and on workspace/project folders and the Files module. It opens the OS file explorer at that location (Explorer, Finder, or the Linux file manager).
  - In terminal panes (agent conversations and shells), detect file paths (relative or absolute, optionally with `:line`) and URLs. Ctrl+Click (Cmd+Click on macOS) opens a file in the Files view at the line, a URL in the browser. Show an underline/pointer while Ctrl/Cmd is held.
  - When opening a `.md` file in Files, show a rendered preview by default with a toggle for raw/source mode. Render ` ```mermaid ` blocks as diagrams. Use clean typography for headings, lists, tables, and code blocks, and support light/dark themes.
  - Perf: detect links only on the hovered row while Ctrl/Cmd is held; never in the terminal render/parse path.

- [x] **10. Git module: diff view modes** → plan: docs/superpowers/plans/2026-10-10-inbox-redesign.md Task 22
  - In the file changes view, add a toggle to switch between:
    - **Unified (1 pane)**: additions and deletions inline in a single view
    - **Split (2 pane)**: original on the left, modified on the right, with synced scrolling
  - Highlight added, removed, and modified lines with clear colors in both modes.
  - Remember the selected mode across files and app restarts.
  - Works for every repo of the workspace (1 or N repos, ADR 0029 repo chooser).

- [~] **11. Perf: stop whole-app re-renders in the UI** [enh] (perf B1, B2, B3, B4, B8, B11, A6) → plan: docs/superpowers/plans/2026-10-10-inbox-perf.md Task 1, 2, 3, 4, 5, 6
  - Source: `docs/PERF_REVIEW.md` (all perf IDs below point there; its `file:line` refs are from 2026-10-10, re-check them). A1 (working dots) stays as is.
  - B1: a daemon event (`session.usage` / `turn` / `plan` / `ports`, board…) notifies the root only when the model it feeds is on screen (inspector open on that session, Board open…). Hidden models still update their data.
  - B2: cache the sidebar view rows and the inbox count; mark dirty on `apply` / `load` / filter change. Status bar reads the cached count, not `inbox_entries().len()`. Tab bar lookup not O(panes×sessions).
  - B3: `doc_event` while Docs is hidden only marks the doc stale; read it again when Docs is shown (same pattern as Files/Git).
  - B4: title/status bar git summary refresh is throttled to ≥2 s (trailing, so the last change always shows).
  - B8: drop the 500 ms `settings.toml` poll; check it when the window gets focus (`observe_window_activation`).
  - B11: Files editor caches the longest line width per text version; no `Theme` clone per render.
  - A6: Markdown live preview in Files is rebuilt with a 300 ms debounce, not on every key.
  - Check: CPU of `mkrew-ui` with 2–3 agents `working`, before vs after; note the numbers in the plan.

- [~] **12. Perf: daemon watcher, git.changed and SQLite** [enh] (perf B5, B6, A4, B7) → plan: docs/superpowers/plans/2026-10-10-inbox-perf.md Task 7, 8, 9
  - B5: send `git.changed` only when a batch has real changes (no empty batches); `MAX_DELAY` ~5 s while any agent is `working`; stop a "kept" project watcher when its view closes.
  - B6: write `files_changed` only when the batch has a `.md` file (Docs is the only reader); use the in-memory session list, not `list_sessions`.
  - A4: stop storing raw hook payloads (`insert_session_event("hook", …)`); remove the tests that only pin it. Keep the table (no migration deletes).
  - B7: `PRAGMA synchronous=NORMAL` (WAL); daily backup `VACUUM INTO` on its own connection, not under the store mutex; prune `session_event` rows older than 7 days.

- [~] **13. Perf: turn snapshots and conflict detection become opt-in** [enh] (perf A2, A3; after item 12, both touch `daemon/session.rs`) → plan: docs/superpowers/plans/2026-10-10-inbox-perf.md Task 10, 11, 12
  - New settings, default off, hot-reloaded by the daemon like the other keys: turn snapshots (A2) and conflict detection (A3). Suggested: `[features] turn_snapshots = false`, `conflict_detection = false`.
  - Off = zero cost: no git snapshot at turn start/end and the start hook never waits; no `record_edits` / `list_sessions` / `conflict.detected`, and the UI does not prune conflicts on every event.
  - Off = UI hides what depends on it: Turns dialog, Undo dialog, Git view "since turn", inspector "Changed by", conflict warnings. On = today's behavior.
  - Changes default spec behavior → ADR + SPEC update in the same change.

- [~] **14. Perf: terminal path (daemon scan, scrollback, replay)** [enh] (perf B9, B10, B12) → plan: docs/superpowers/plans/2026-10-10-inbox-perf.md Task 13, 14, 15
  - B9: daemon screen scan builds only the last 4 lines the state machine reads, at most ~4 scans/s per session. Skip the scan for agents with hooks only if the hooks already report every state the scan detects (check first; default: keep the scan).
  - B10: UI scrollback 10,000 → 5,000 lines per pane (the log on disk keeps everything; SPEC update if the number is there). `grid()` reuses its buffer, no `Vec<char>` per cell.
  - B12: opening an exited session replays only the last ~1 MB of its log.

- [x] **15. Remote machine: one window per computer over SSH** [feature] → plan: docs/superpowers/plans/2026-10-29-remote-machine.md (spec docs/superpowers/specs/2026-10-29-remote-machine-design.md, ADR 0089)

- [ ] **Answer OSC 10/11 color queries** [enh] — the daemon's emulator answers background / foreground queries with the UI theme's colors, so omp / Claude Code can detect a light background (the theme colors must reach the daemon; out of scope of ADR 0078).
- [ ] **Windows `.git` guard bypass** [bug] - the daemon's `.git` check (fs.read, fs.write, fs.create, notes) compares names literally, so on Windows `.git.` (trailing dot) and the 8.3 short name `GIT~1` reach the repository folder; found in the Tern panes review (ADR 0108), older than that branch. Fix: normalize each part (strip trailing dots and spaces, refuse `~N` short names or resolve with `canonicalize`) before the compare.
- [ ] **Narrow Diff pane toolbar wraps one character per line** [bug] - in a narrow Diff pane (about 250 px) the toolbar buttons wrap and the labels break to one character per line; found in the Tern panes smoke (Task 9), cosmetic.
- [ ] **Sidebar "Needs you 2" count flickers** [bug] - the count of the Needs you chip jumps (for example 2, then 1, then 2) for a moment while the Tern panes smoke ran; not reproduced on purpose, cosmetic. Check whether a session that is viewed and done counts for one frame. Likely cause fixed by ADR 0155 (a resize is not activity), still to be checked by hand.
- [ ] **First tab chip shrinks to "+1 ..." after a restart** [bug] - after restarting the app the first tab chip showed "+1 ..." (a pane count with the title cut) until the next redraw; found in the Tern panes smoke, cosmetic.
- [ ] **Detached window's `+` looks pressable but a click does nothing** [bug] - the `+` of a detached window grows on hover but its first press does nothing until its items show; the items work. Found in the Tern panes review (ADR 0108), small UX gap.
- [ ] **Narrow file pane cuts a header button in the middle** [bug] - at about 310 px the file pane header keeps the path and clips its button group from the left, so a button shows half a label (`pen in Zed`) and Ln / Save / Find are gone; found in the Tern panes follow-up smoke, cosmetic. Fix: hide whole buttons that do not fit (or move them into a `⋯` menu) instead of clipping mid-button.
- [ ] **First workspace added while the UI is open stays on "Opening the workspace…"** [bug] - with no workspace yet, `mk project add` while the UI runs shows the workspace in the sidebar ("1 empty workspace") but the main area stays on "Opening the workspace…" (`status_line`, `shell/connection.rs`) until the user picks it; found while writing `scripts/smoke.ps1`. Fix: open the first workspace when one appears and none is active.
- [ ] **The daemon inherits its parent's handles, so pipes never close** [bug] - `mk daemon start | tail` (and a sandbox script piped the same way) never ends: Rust's `Command` spawns with handle inheritance on, so the detached daemon keeps the caller's pipe open although its stdio is null (`mkrew-cli/src/daemon.rs` `spawn_daemon`). Likely the same cause as `cargo test ... | tail` hanging when a test leaves a daemon behind (Tern panes Task 1). Fix: spawn the daemon without inheriting handles (for example `PROC_THREAD_ATTRIBUTE_HANDLE_LIST` or a non-inheritable spawn), and make the tests stop every daemon they start.
- [x] **Markdown tables are squeezed and hard to read** [enh] - in the Markdown preview a table with several columns was squeezed into the 720 px page with equal columns. Columns now follow their text, a wide table grows past 720 px up to the pane width and scrolls sideways when the pane is too narrow (ADR 0021 addendum, 2026-12-01).
- [ ] **`mkrew-cleanup` misses cargo's new build-dir layout** [bug] - `cleanup.sh --stale N` said "nothing to clean" with 37 GB in `target/debug/build`: cargo now keeps build-script output as `target/debug/build/<crate>/<hash>/` (146 copies of `mkrew-ui`, 20.7 GB), and the script only ages the `build/<crate>` folder, which every build touches. Fix: age the `<hash>` folders one level down (and the same for `deps`/`.fingerprint` if they moved too). Found on 2026-12-01 when a link failed with LNK1318.
- [ ] [bug] Database pane: a Telex composition that is still open is carried from one field to the next (older code; the Meeting pane's rule, forgetting the composition when the field changes, would fix it).
- [x] (2026-12-26: the test's fault. Its profile reads the state from the screen, so the hook never set Working; ConPTY's first bytes hid that on Windows.) [bug] Linux only: `task_runs::an_omp_pane_relaunches_with_tsp_off_and_back_on_in_the_same_pane` fails in every CI run since it was added (v0.10.4): "session stuck in NeedsInput, wanted Working" at its first `wait_state`. Not a slow machine: a busy time of 5 s instead of 1.5 s changed nothing (run 51761325613). Find out why the `busy` hook of an `omp` profile with `tsp = true` never shows as Working there; it may be a real fault of omp panes on Linux.
- [ ] **Schedules: keys after the chosen schedule was deleted elsewhere** [bug] - choose a row at the bottom, hide the tab, delete that schedule with `mk schedule rm`, show the tab and press Enter at once: the first row opens while it is above the view. Scroll to the cursor when the list arrives (ADR 0155, minor).
- [ ] **Queued sends: older gaps** [bug] - found in the review of the 0.16.1 send fix, not seen in use: a send right after a fast answer can go out on a stale `idle` (an owed screen scan is not run first); any output without a visible change releases the next queued text; on a live omp surface a queued text may wait until plain output arrives.
