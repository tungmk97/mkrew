# Smooth UI: stutter, lost text and wasted work - Design

- Date: 2027-01-01
- Status: approved in advance by the user (2027-01-01: "làm cả 3 đợt ... tôi pre approval trước"), after the review of the same day.
- Branch and worktree: `feat/smooth-ui` in `.worktrees/smooth-ui`, from `master` at `e78ec402` (v0.16.0).
- ADR: `docs/decisions/0155-smooth-ui.md` (0154 is used by uncommitted work on the main checkout).
- Protocol: no change. Migration: none.
- Builds on ADR 0114, 0118 (cached panes), 0129 (optimistic edits), 0141 (tab arc), 0015 and 0088 (screen scan).

## 1. Problem

A read-only review of v0.16.0 found these causes. Costs were not measured in that review.

1. The daemon reads a client's next request only after it answered the current one, so a `git.push` or `git.status` holds back the keys typed in every pane.
2. A `git.changed` event reads the shown diff again, and a new answer resets the diff's scroll position even when nothing changed.
3. The running arc of a tab notifies `Shell` every 500 ms, which renders every pane of every window.
4. A key typed in a composer notifies `Shell` too.
5. The right panel is built inside the window root, so each output frame of a pane builds it again.
6. A reconnect closes dialogs with typed text, and Peek drops a half-typed reply.
7. A terminal resize makes a finished agent look active, then finished again, so "Needs you" jumps.
8. Run, Stop, Restart, Run now, Jira Refresh and History give no feedback or blank their content.
9. Arrow keys move a selection out of view.
10. Git status, transcript lookup, `session.files`, SQLite commits, no-op omp ops and the settings poll do more work than needed.

## 2. Success criteria

- A key reaches its session while a slow request of the same client still runs (daemon test).
- UI CPU of the scenarios in `crates/mkrew-ui/tests/measure.rs` does not rise, and the new scenario of section 6 falls against the v0.16.0 baseline.
- An identical diff answer keeps the scroll position; a changed one keeps the row that was on top as far as it still exists.
- No typed text is lost by a reconnect or by moving between agents in Peek.
- A resize alone never changes a session from `done` or `idle`.
- `scripts/verify.sh` passes.

## 3. Batch 1: stutter

### 3.1 Slow requests run beside the read loop

- Reuse the `Job` shape of `server/db.rs`. A new `slow_job` takes: git reads, `git.fetch`, `git.push`, `git.commit` and the other git writes, `session.transcript`, the session log tail, `session.files`, `doc.list`, `fs.find`, `slash.list`, `port.list`.
- `session.input`, `tsp.event`, resize, attach, detach, and tab, task and project edits stay in the loop, in order.
- Git writes of one client keep their order among themselves: they pass through one per-connection queue. Git reads do not wait in it.
- Work that registers a watch stays in the loop, so a late job never brings back a watch that `watch.release` ended.
- A job that outlives its connection finishes; its reply is dropped.

### 3.2 The diff keeps its place

- `GitView::diff_loaded` keeps the old `Rc` when the target is the same and the content is equal.
- When the content differs but path and mode are the same, the list is reset and the old top row is restored, clamped to the new length. A pending hunk jump still wins.

### 3.3 The arc redraws the chrome only

- A small `ChromeTick` entity is observed by the window roots and the sidebar, not by `PaneView`.
- `tab_runs` and the title bar's meeting clock notify it. Panes that move on their own are notified by session or by leaf.
- Every other reason of the status tick keeps notifying `Shell`.

### 3.4 A composer key redraws its pane

- An edit that only changes a composer's draft calls `notify_session_panes`.
- It still notifies `Shell` when a picker opens, the draft is sent, focus moves, or the target is a dialog.

### 3.5 The right panel is a cached view

- `RightPanelView` follows `SidebarView`: one per window, observes `Shell`, embedded `cached`.
- State it records while painting (menu anchors, the voice typing target) is cleared by the view itself, as `PaneView` does.

## 4. Batch 2: interaction

### 4.1 Dialogs survive a reconnect

- Broadcast, Ask AI, Run setup, the schedule dialog and the database connection dialog keep their text. Their in-flight flags are cleared and `dialog_serial` moves on, so an old reply is ignored.
- A dialog closes only when its workspace is gone. Broadcast lists the sessions again. Secrets typed in the database dialog stay in memory only.

### 4.2 Peek keeps drafts

- Drafts are kept per session in memory. They are stored on close and on a move, restored on open, and removed after a successful send or when the session is gone.

### 4.3 A resize is not activity

- After a resize, for two `SCAN_GAP`s, a scan only sets the fingerprint baseline. It still reads the tail for a prompt, so `needs_input` is not missed.
- Limit: work that starts inside that time shows as `working` up to 500 ms late.
- A detached window that marks a session viewed also lets the other windows redraw their count.

### 4.4 Pending states

- Run commands show "Starting…", "Stopping…" or "Restarting…" and ignore repeated clicks. The state ends on the reply, the exit event, an error or a disconnect.
- A schedule's Run now does the same.
- Schedules get keyboard access: arrows move, Enter edits, Space switches on or off, `r` runs now, Shift+F10 opens the menu.

### 4.5 Content stays while it loads

- Jira Refresh keeps the issues and the scroll position, with a loading mark; a failure shows above them. A change of the filter or the keys still clears them.
- History waits 100 ms after the last move before it loads, and keeps the old log dimmed until the new one is ready. A late answer for another session is dropped.

### 4.6 The selection stays in view

- Board columns, Jira Kanban, History, Turns and Broadcast scroll to the selection on a key move only, never on a refresh.

## 5. Batch 3: less work

- **Git status:** the summary runs at most once per 2 s per workspace with a trailing run, and reuses the Git view's answer when repository and mode match.
- **SQLite:** `synchronous=NORMAL`; raw `hook` rows are not written; the backup uses its own connection. A power cut can lose the last commits, never the consistency of the file.
- **Transcript:** the found path is cached per session and dropped when opening it fails; the recap is read again only when `history.db` or its `-wal` changed.
- **omp ops:** a `set` that changes nothing is not forwarded, except on input-like nodes. The frame still goes out, so `seq` has no gap. The UI does not redraw for an empty frame.
- **`session.files`:** asked for once when the Git view is refreshed or its repository is picked, when the "Changed by" menu opens, on the first edit of a session it does not list, and with each status only while the menu is open or a session is picked; never for `git.changed` alone.
- **Settings poll:** the disk reads run on the background executor.
- **Diff:** the longest line is computed once per diff; the file position does not clone the list.
- **Markdown Split:** the preview is built 300 ms after the last key.
- **Board:** Done draws the newest 30 cards and a "Show all" row; keys and drops respect the cut.
- **Chat:** measured first with 50 long turns. It becomes a virtual list only when a scroll step takes more than one 16 ms frame; the result is recorded in the ADR either way.

## 6. Verification

- Each behavior gets a test at the lowest level that shows it; daemon ordering is tested over a real socket.
- `measure.rs` gets one scenario: six panes in two windows, one working agent, the right panel open.
- The same scenario runs on v0.16.0 and on the branch, in release.
- Hidden-desktop smoke in dark and light of every changed view.
- What a script cannot check goes to `docs/HUMAN_CHECKS.md`.

## 7. Out of scope

- The 16 ms pacing of the terminal path: it needs its own measurements.
- Splitting `Shell` into several entities.
- The uncommitted sidebar and theme work on the main checkout.

## 8. Decisions made for the user

- One release for all three batches.
- `synchronous=NORMAL` is accepted: the risk was named in the review the user approved.
- Pull request, Meeting, Security and E2E panes change only where a shared mechanism does.
