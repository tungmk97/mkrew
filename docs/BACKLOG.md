# Backlog: planned work that is not done

Checked on 2026-12-27 at `6ec50b25`.
The checkboxes inside `docs/superpowers/plans/*.md` are never ticked, so they say nothing about the state.
This list comes from comparing the plans and specs with the code, `docs/PROGRESS.md`, the ADRs and the branches.
A plan that is not listed here showed no sign of being open; its manual checks are in `docs/HUMAN_CHECKS.md`.

## 1. Plan written, not implemented

| Feature | State | Source |
|---|---|---|
| Pull requests UI | 0 of 13 tasks. The engine is on master, the UI has no `forge` code. A click on a PR notice only shows the window. The spec's Ctrl+Shift+8 is already the Security tab. | `plans/2026-12-27-pull-requests-ui.md` |
| Pull requests engine, Task 1 | The GitLab probe has not run (`scripts/probe-gitlab.py` does not exist). The GitLab client has never met a real server. | `plans/2026-12-26-pull-requests-engine.md` |

## 2. Implemented on a branch, not merged

| Feature | State | Source |
|---|---|---|
| Tern font settings (ADR 0120) | 9 commits on `feat/tern-fonts`, worktree `.worktrees/tern-fonts`. A merge into master conflicts in 7 files: core `settings.rs`, UI `detached_actions.rs`, `sessions.rs`, `sidebar.rs`, `widgets.rs`, and `HUMAN_CHECKS.md`, `SPEC.md`. | `plans/2026-11-27-tern-font-settings.md` |

## 3. Partly done: the performance plan

Source: `plans/2026-10-10-inbox-perf.md`.
Tasks 1, 8, 13, 14, 15 and 16 were replaced by `plans/2026-10-28-perf-redraw-terminal.md`, which is done.
Task 11 is done and Task 4 was dropped.
The plan still marks these as "chưa làm", and nobody has decided on them.
Later work may cover some of them in part, so check the code before starting one.

| Task | What |
|---|---|
| 2 | Sidebar, waiting count and tab lookup recompute on every render (the sidebar view is cached since `0606f041`) |
| 3 | Docs is read again while hidden |
| 5 | Limit the git summary refresh to once per 2 s |
| 6 | Remove the `settings.toml` poll |
| 7 | SQLite: raw `hook` events are still stored, `synchronous=NORMAL` is not set |
| 9 | Write `files_changed` only for Markdown |
| 10 | The start hook does not wait when turn snapshots are off |
| 12 | Conflict detection as an option (no setting exists) |
| 17 | The phone poll renders only on a change |
| 18 | Mermaid draws one appearance and caches it |
| 19 | Git History graph width (the plan suggests dropping it) |

## 4. Spec approved or proposed, no plan yet

| Feature | Not built | Source |
|---|---|---|
| Security, rest of part 1 | Verify and fix a finding with an agent (section 9) | `specs/2026-12-26-security-scan-design.md` |
| Security, parts 2 and 3 | Testing the running app; scheduled scans, merge gate, report export | same |
| Pull requests, phases 2 and 3 | An agent drafts review comments; create a PR, hand threads and failed CI to an agent | `specs/2026-12-26-pull-requests-review-design.md` |
| E2E pane, part 2 | Compare runs, flaky cases, badge on the Board, case review | `specs/2026-12-26-e2e-pane-design.md` |
| Database pane, parts 2 to 4 | MySQL and SQL Server; MongoDB; Structure, New Record, delete rows, export, undo | `specs/2026-12-02-db-pane-design.md` |
| Files media preview, parts 2 and 3 | PDF; audio and video (the spike is in `.worktrees/spike-av`) | `specs/2026-12-01-files-media-preview-design.md` |
| Meetings, rest of parts 2 and 3 | Questions about a meeting, real names of speakers, floating window hidden from screen sharing | `specs/2026-12-23-meetings-live-design.md` |
| Captain (one agent runs a crew) | Everything; status "proposed" | `specs/2026-10-28-captain-design.md` |
| Open a port in an Edge profile | Everything; the Browser pane (ADR 0111) may replace it | `specs/2026-10-20-open-port-in-edge-design.md` |
| Jira MCP for agents (spec B) | Everything; the spec is not written | `specs/2026-10-19-jira-board-design.md` |

"Plan 2" of the detached windows is not listed: ADR 0108 made it unnecessary.

## 5. Open items in the inbox

Details are in `docs/INBOX.md`, the `[ ]` lines.

- Answer OSC 10/11 color queries.
- Windows `.git` guard bypass (`.git.`, `GIT~1`). This one is a security bug.
- Narrow Diff pane toolbar wraps one character per line.
- Sidebar "Needs you" count flickers.
- First tab chip shrinks to "+1 ..." after a restart.
- The `+` of a detached window ignores its first click.
- Narrow file pane cuts a header button in the middle.
- The first workspace added while the UI is open stays on "Opening the workspace…".
- The daemon inherits its parent's handles, so pipes never close.
- `mkrew-cleanup` misses cargo's new build-dir layout.
- Database pane: a Telex composition moves to the next field.

The `[~]` lines of 2026-10-08 are built and only lack their tick, except the logo item: `mk.exe` and `mkrew-daemon.exe` have no icon of their own ("if wanted").

## 6. Built, waiting for manual checks

`docs/HUMAN_CHECKS.md` has 1083 unticked boxes.
The newest features (Agent Review, E2E pane, Security, tab groups, pull requests engine, meetings) have not been checked by hand.
