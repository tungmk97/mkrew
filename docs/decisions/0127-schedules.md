# 0127 - Schedules

- Date: 2026-12-20
- Status: accepted (SPEC §5, §7, §8, §9, §10, §13)
- Protocol: 66 to 67. Migration: 0025.

## Context

The user wants some work to start by itself at a set time, per workspace.
The main use is an agent prompt; a shell command is the second use.
Orca's scheduled automations are the reference.
It must work the same on Windows and macOS, and survive a sleeping machine.

## Decision

- The daemon runs a tokio scheduler task.
  It decides by the wall clock and sleeps at most 30 s, because `tokio::time::sleep` stops counting while a Mac sleeps.
  The cap also covers clock and time zone changes.
- Schedules and their runs live in SQLite (`schedule`, `schedule_run`, migration 0025).
  A schedule is `once` (unix ms) or `cron` (5 fields, local time, parsed by the `croner` crate); UI presets are stored as cron.
- A run missed while the machine slept or the daemon was stopped runs once when it is inside the schedule's grace (default 60 min); else it is recorded as `missed`.
  Many missed occurrences give one run.
- Runs are at-most-once: the schedule is advanced before it fires, so a daemon crash between claim and fire loses that run without a history row.
- A "Scheduled" tab holds at most 8 panes; then "Scheduled 2", "Scheduled 3" open. A new run takes the place of the same schedule's finished (idle, done or exited) panes. It never kills their sessions: `idle` is read off the screen, so a silent command may still be running; the session stays in the sidebar.
- A run whose previous session is still `working` or `needs_input` is recorded as `skipped_busy`; Run now ignores this.
- An agent run opens a session in the workspace's "Scheduled" tab, or creates and runs a task; a command run types the command into a shell in that tab.
- The UI is a "Schedules" tab in the right panel; the CLI is `mk schedule`.
- Notifications are gated by `[notify] schedules`.

## Alternatives rejected

- OS schedulers (Task Scheduler, launchd): two implementations, Group Policy can block them, and entries are left behind after uninstall.
- A repo file `.mkrew/schedules.toml`: the UI would write files into the repo, and git would conflict.

## Consequences

- Schedules fire only while the daemon runs.
  Closing the UI does not stop it; after a reboot it starts with the app, or at logon (ADR 0053).
- Protocol 67 adds six `schedule.*` requests and the `schedule.changed` event.
- `schedule_run.session_id` and `task_id` have no foreign key, so deleting a session or task never fails on a run row.
