# Schedules: run an agent prompt or a command at a set time (design)

- Date: 2026-12-20
- Status: approved in chat, waiting for spec review
- Inspired by: [Orca scheduled automations](https://orca.dev/docs/cli/automations)
- ADR: 0127 (written in the first plan task, with the SPEC updates)

## 1. Goal

The user wants some work to start by itself at a set time, per workspace (project).
The main use is an agent prompt (omp, Claude Code, Codex); a shell command is the second use.
A schedule runs once (a date and time) or repeats (hourly, daily, weekdays, weekly, any cron).
It must work the same on Windows and macOS.

Success:

- A schedule made in the UI or with `mk schedule add` starts its agent or command at its time, while the daemon runs.
- A run missed because the machine slept or the daemon was stopped runs once on wake, if still inside the grace window; else it shows as `missed`.
- The user sees each schedule's next run and its run history, and can run it now.

Out of scope (YAGNI, add on request):

- Reusing one session across runs (Orca `--reuse-session`).
- Waking the machine (Task Scheduler wake timers, `pmset`).
- Prechecks before a run (Orca `--precheck`).
- Per-schedule time zones: the machine's local time only.
- The phone page (`mk web`).

## 2. Decisions

| Topic | Decision |
|---|---|
| Where the timer lives | In the daemon (tokio task). No OS scheduler. One code path for Windows and macOS. |
| What a run does | `action = agent` (main) or `command`. |
| Where an agent run goes | `target = session` (default): a new agent session in the workspace's "Scheduled" tab. `target = task`: a new task card, run at once, optionally in a worktree. |
| Missed runs | Run once on wake when `now - due <= grace` (default 60 min, per schedule); else record `missed`. Many missed occurrences give at most one run. |
| Overlap | When the previous run's session is still `working` or `needs_input`, the new run is `skipped_busy`. Run now ignores this. |
| Time zone | The machine's local time; cron is evaluated with `chrono::Local`. A once schedule is an absolute instant (unix ms). |
| Cron | 5 fields, parsed by the `croner` crate. UI presets are stored as cron, never as a second format. |
| Management | `mk schedule …` and a right panel tab "Schedules". |

## 3. Data model

Migration `0025_schedule.sql`:

```sql
CREATE TABLE schedule (
  id            TEXT PRIMARY KEY,           -- ULID
  project_id    TEXT NOT NULL REFERENCES project(id),
  name          TEXT NOT NULL,
  enabled       INTEGER NOT NULL DEFAULT 1,
  action        TEXT NOT NULL,              -- agent | command
  agent_profile TEXT,                       -- NULL = the project's default_agent (action = agent)
  prompt        TEXT NOT NULL DEFAULT '',   -- action = agent
  command       TEXT NOT NULL DEFAULT '',   -- action = command, typed into the default_shell
  target        TEXT NOT NULL DEFAULT 'session', -- session | task
  worktree      INTEGER NOT NULL DEFAULT 0, -- target = task only
  run_at        INTEGER,                    -- once: unix ms
  cron          TEXT,                       -- repeat: 5-field cron, local time
  grace_min     INTEGER NOT NULL DEFAULT 60,
  next_run_at   INTEGER,                    -- NULL = no further run (once done, or disabled)
  created_at    INTEGER NOT NULL,
  updated_at    INTEGER NOT NULL,
  CHECK ((run_at IS NULL) <> (cron IS NULL))
);
CREATE TABLE schedule_run (
  id          TEXT PRIMARY KEY,             -- ULID
  schedule_id TEXT NOT NULL REFERENCES schedule(id),
  due_at      INTEGER NOT NULL,             -- the scheduled time (Run now: the click time)
  at          INTEGER NOT NULL,             -- when the daemon handled it
  status      TEXT NOT NULL,                -- started | missed | skipped_busy | failed
  manual      INTEGER NOT NULL DEFAULT 0,   -- Run now
  session_id  TEXT,                         -- no REFERENCES: a session or task delete must not fail on a run row
  task_id     TEXT,
  error       TEXT
);
CREATE INDEX schedule_run_schedule ON schedule_run(schedule_id, at);
CREATE INDEX schedule_project ON schedule(project_id);
```

Rules:

- Exactly one of `run_at` and `cron` is set.
- UI presets: hourly `M * * * *`, daily `M H * * *`, weekdays `M H * * 1-5`, weekly `M H * * D`.
- A once schedule that ran or was missed gets `next_run_at = NULL` and `enabled = 0`; it stays in the list with its history, and editing its time enables it again.
- Disabling a schedule sets `next_run_at = NULL`; enabling computes it from now (a once time in the past is refused).
- Each schedule keeps its newest 50 runs; the hourly retention (§8) prunes the rest.
- Deleting a schedule deletes its runs; the sessions and tasks it made stay.
- Archiving a workspace keeps its schedules but they do not fire (the scheduler skips archived projects without recording a run).

## 4. Core logic (`mkrew-core/src/schedule.rs`)

Pure functions, no async, no SQLite, generic over `chrono::TimeZone` so tests can pin a zone:

- `When`: `Once(i64)` or `Cron(String)`.
- `validate(&When, now) -> Result<(), ScheduleError>`: cron parses; a once time is in the future.
- `next_due(&When, after, tz) -> Option<i64>`: the first occurrence strictly after `after`; `Once` returns its time when it is after `after`, else `None`.
- `upcoming(&When, after, tz, n) -> Vec<i64>`: the UI's "Next" preview.
- `decide(now, due, grace_min) -> Decision`: `Fire` when `now - due <= grace`, else `Missed`.
- `describe(&When, tz) -> String`: the list line, e.g. `Weekdays 09:00`, `Once · 22/12 18:00`, else the cron text.

DST: fixed-time crons (single values, lists or ranges in minute and hour) run once in a repeated hour and at the next valid time in a gap; crons with a wildcard or step in minute or hour run at every real occurrence (croner's `NoWildcard` rule, pinned by tests).

## 5. Daemon (§8)

A tokio task `scheduler`, started after resume and the run-command autostart:

1. Load enabled schedules of non-archived projects with `next_run_at` set.
2. For each with `next_run_at <= now` (wall clock): `decide`; on `Fire`, fire it (below); on `Missed`, insert a `missed` run. Then set `next_run_at = next_due(when, now)`; a once schedule becomes done (§3).
3. Sleep `min(earliest next_run_at - now, 30 s)`, or until a `Notify` signals a create, update, delete or enable.

Wall clock, not the sleep timer, decides: `tokio::time::sleep` stops counting while a Mac sleeps, so a long sleep would fire late.
The 30 s cap bounds that delay and also covers clock and time zone changes on both systems.

Firing:

- `skipped_busy` check: the schedule's newest `started` run has a session in `working` or `needs_input`.
- `action = agent, target = session`: spawn an agent session (the schedule's profile, else the project's `default_agent`) as a pane of the workspace's "Scheduled" tab, created on first use and found by title afterwards; the pane title is `⏰ <name>`. The prompt is delivered by the profile's `prompt` mode, as for a task run.
- `action = agent, target = task`: `task.create` with title `<name> · <YYYY-MM-DD HH:MM>`, the prompt, the profile and `worktree`; then `task.run`. The run row keeps `task_id` and the session id.
- `action = command`: spawn a shell session (`default_shell`, else the platform default) in the "Scheduled" tab and type the command plus Enter, as Run commands do.
- New PTYs start at 120x30; an attaching UI resizes them.
- Any error (unknown profile, no default agent, spawn failure, worktree failure) records a `failed` run with the message; the schedule keeps its next run.
- Notifications: an OS notification "⏰ <name> started" on fire and "⏰ <name> failed: <error>" on failure, gated by a new `[notify] schedules = true` key; the existing needs_input and done notifications cover the rest.
  `Notice.session_id` becomes `Option<Ulid>`.
  A failed run without a session shows a notice whose click does nothing.
  Run now shows no notice.
- Every change emits `schedule.changed { project_id }`.

The daemon must run for schedules to fire.
Closing the UI does not stop it; after a reboot it starts with the app, or at logon with the Task Scheduler entry described in ADR 0053.

## 6. Protocol (§7)

`PROTOCOL_VERSION` 66 → 67.

| Request | Result |
|---|---|
| `schedule.list { project_id? }` | `Schedule[]`, each with its `last_run: Option<ScheduleRun>` |
| `schedule.create { project_id, name, action, agent_profile?, prompt, command, target, worktree, when, grace_min, enabled }` | `Schedule` |
| `schedule.update { id, name?, action?, agent_profile?, prompt?, command?, target?, worktree?, when?, grace_min?, enabled? }` | `Schedule` (`agent_profile` is `Option<Option<String>>`, as for the project's default agent) |
| `schedule.delete { id }` | `null` |
| `schedule.run_now { id }` | `ScheduleRun` |
| `schedule.runs { id, limit }` | `ScheduleRun[]`, newest first |

`when` is `{"once": <unix ms>}` or `{"cron": "0 9 * * 1-5"}`.
The daemon validates it (error code `invalid_request`, `ErrorCode::InvalidRequest`, with the reason) and computes `next_run_at`.
Event: `schedule.changed { project_id }`.

## 7. CLI (§9)

```
mk schedule add <project> --name N
    (--at "2026-12-21 09:00" | --at 09:00
     | --every hourly|daily|weekdays|weekly [--time 09:00] [--day mon]
     | --cron "0 9 * * 1-5")
    (--prompt "..." [--agent omp] [--task [--worktree]] | --command "npm run backup")
    [--grace 60] [--disabled] [--json]
mk schedule list [--project P] [--json]
mk schedule edit <id> [the add flags] [--enable | --disable]
mk schedule rm <id>
mk schedule run <id>
mk schedule runs <id> [--limit 20] [--json]
```

- `--agent default` in `mk schedule edit` clears the agent (the project's default agent is used again).
- `--at HH:MM` is the next occurrence of that time (today, else tomorrow).
- `--every` with `--time` (default `09:00`; for `hourly` only its minute counts) and `--day` (weekly, default `mon`) becomes cron in the CLI.
- `<project>` resolves like other commands (name, id or path, and it also matches the project's folder path; default `MKREW_SESSION_ID`'s project, else cwd's), so an agent can schedule work for its own workspace.
- `list` prints name, when, next run, last status and id; `run` prints the session or task id.

## 8. UI (§10)

Right panel gets a fourth tab: `Files │ Session │ Git │ Schedules`, icon `Clock`, shortcut `Ctrl+Shift+6` (Cmd on macOS), palette command "Workspace: Schedules", `[ui] right_panel = "schedules"`.

The tab shows the shown workspace's schedules:

- Header "Schedules" with **+ New**.
- One row per schedule: enabled toggle, name, the `describe` line with agent (or `command`) and the relative next run, and a status dot with the last run (`started` success color, `missed` and `skipped_busy` warning, `failed` error).
- Hovering a row shows **▶ Run now** and **⋯** (Edit, Delete with confirmation).
- Clicking a row expands its 10 newest runs: time, status, `manual` mark, error text, and **Open** (focuses the run's session pane; task runs carry the session id too, so there is no separate task card jump).
- Empty state: a line explaining schedules and a **New schedule** button.
- The list refreshes on `schedule.changed`; relative times tick once a minute.

The create and edit dialog (on `base_dialog`, all text fields on `text_box::Input` / `TextBox`):

- Name.
- Do: segmented `Agent | Command`.
- Agent: profile select (default first), Prompt (`TextBox`), Run as `Session | Task` and Worktree (Task only, git workspaces only).
- Command: one line.
- When: `Once | Repeat`.
  - Once: date `YYYY-MM-DD` and time `HH:MM`, default tomorrow 09:00.
  - Repeat: preset `Hourly | Daily | Weekdays | Weekly | Custom`, time, weekday (Weekly), cron field (Custom).
- Next: the 3 upcoming runs from `schedule::upcoming`.
- Advanced (folded): grace minutes.
- Errors show under their field; Create and Save stay disabled while any field is invalid.

The "Scheduled" tab is an ordinary terminal tab.
All sizes and colors come from `theme.rs` tokens (§14).

## 9. Testing

| Layer | Tests |
|---|---|
| `mkrew-core::schedule` | `next_due` for every preset and a custom cron; DST in Europe/Berlin and America/New_York (`chrono-tz` as a dev-dependency); `decide` inside and past grace; many missed occurrences give one `Fire`; once in the past; bad cron; `describe`. |
| `mkrew-store` | Migration 0025; create, update, delete with runs; prune to 50 runs. |
| `mkrew-protocol` | Serde round trips of the new requests, `When`, `ScheduleRun` and the event. |
| Daemon (fake agent profile, no network) | once at now + 1 s spawns a session in "Scheduled" that receives the prompt and records `started`; startup with a due time inside grace fires once, past grace records `missed`; `skipped_busy`; `run_now` ignores busy; `target = task` with a worktree on a real temp git repo; `action = command` with the fake shell; unknown profile records `failed`; archived workspace does not fire. |
| CLI | Flag parsing: `--at` both forms, including `HH:MM` already past today; `--every` with `--time` and `--day` to cron; mutually exclusive flags. |
| UI | Form logic (validation, preset to cron, Next preview) as unit tests; dark and light screenshots with `scripts/smoke.ps1`; ui-reviewer. |
| Manual (`docs/HUMAN_CHECKS.md`) | On Windows and macOS: a schedule 5 minutes ahead, sleep through it, wake inside grace: it runs once; wake past grace: `missed`. |

The repository has no `e2e/e2e.config.ts`, and the UI is native GPUI, so the e2e-kit gate does not apply.

## 10. Documentation

- ADR 0127 "Schedules".
- SPEC: §5 (tables), §7 (requests, event, version), §8 (scheduler), §9 (commands), §10 (right panel tab), §13 (shortcut).
