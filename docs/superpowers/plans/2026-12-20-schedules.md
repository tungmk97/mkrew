# Schedules Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Run an agent prompt or a shell command in a workspace at a set time, once or on a cron schedule, managed from `mk schedule …` and a "Schedules" tab of the right panel.

**Architecture:** Pure schedule math (`When`, cron via `croner`, grace decision, presets) lives in `mkrew-core::schedule`; wire types in `mkrew-protocol::schedule`; two tables in `mkrew-store` (migration 0025).
The daemon owns one tokio scheduler task that sleeps at most 30 s, compares against the wall clock, fires due schedules through the existing session/task spawn paths and records each run.
The CLI and the GPUI right panel tab talk to the daemon over six new `schedule.*` requests and one `schedule.changed` event.

**Tech Stack:** Rust, tokio, rusqlite, serde, clap, GPUI (gpui-pre 0.3.7), `croner` 5 (new), `chrono` 0.4 (`chrono-tz` 0.10 as a dev-dependency of `mkrew-core`).

**Spec:** `docs/superpowers/specs/2026-12-20-schedules-design.md`

## Global Constraints

- Work in worktree `.worktrees/schedules` on branch `feat/schedules`; every tool path absolute or starting with `.worktrees/schedules/`; `cwd` set for bash.
- Windows and macOS behave the same; no OS scheduler, no `pmset`, no Task Scheduler.
- The scheduler never sleeps more than 30 s and decides with `now_ms()` (wall clock), never with a monotonic deadline alone.
- `PROTOCOL_VERSION` 66 → 67 (`crates/mkrew-protocol/src/lib.rs:18`).
- Migration file `crates/mkrew-store/migrations/0025_schedule.sql`; never edit older migrations.
- Default grace 60 min; max grace 1440 min; keep the newest 50 runs per schedule.
- The terminal tab for scheduled panes is titled exactly `Scheduled`; pane titles are `⏰ <name>`; never use the `run:` title prefix (it marks run commands).
- New PTYs of scheduled runs start at 120 cols x 30 rows.
- Cron is exactly 5 fields, evaluated in the machine's local time (`chrono::Local`).
- No `unwrap/expect` outside tests unless provably infallible (comment why); `thiserror` in libraries; `tracing` for logs.
- UI: every color, spacing, radius and font size from `crates/mkrew-ui/src/theme.rs`; clickables through `shell/widgets.rs`; text fields on `text_box::Input` / `TextBox` (skill `mkrew-ui-design`).
- No test calls a real agent or the network; daemon tests use the fake agent profile.
- Never use the em dash character in code, docs or commits.
- Commits: Conventional Commits, `git -c user.email=tungnv975@gmail.com commit`, stage only your own paths, no co-author line.
- Per-task checks: `cargo test -p <crate> <filter>` and `cargo clippy -p <crate> --all-targets -- -D warnings`; low RAM: add `-j 2`. The full `sh scripts/verify.sh` runs once in Task 10.
- Never kill the installed daemon (`%LOCALAPPDATA%\Programs\Mkrew`); only orphaned `target\debug` daemons.

## Review Focus

1. A once schedule whose time passes while the daemon is stopped: on restart it fires once inside grace, else records `missed`, and never fires twice (Task 6 restart test).
2. Many missed cron occurrences (machine asleep for days): one decision, then `next_run_at` is in the future (Task 3 `many_missed_occurrences_collapse_to_one_next_run`).
3. Daylight saving: a 02:30 daily cron on the autumn repeated hour fires once, and on the spring gap does not panic or loop (Task 3 DST tests).
4. Deleting a board task that a run row points to must not fail on a foreign key (Task 4 `a_run_does_not_block_deleting_its_task`).
5. Editing a finished once schedule's time re-enables it; disabling clears `next_run_at`; a past once time is refused with a readable message (Task 5 tests).

---

### Task 1: Docs - ADR 0127, SPEC sections, spec corrections

**Files:**
- Create: `docs/decisions/0127-schedules.md`
- Modify: `docs/SPEC.md` (§5 after the 0024 paragraph, §7 request list, §8 bullet list, §9 command block, §10 right panel paragraph at line ~1079, §13 shortcut table, `[notify]` settings list)
- Modify: `docs/superpowers/specs/2026-12-20-schedules-design.md`

**Interfaces:** docs only; later tasks implement exactly what these docs say.

- [ ] **Step 1: Correct the design spec** with what planning found:
  - §3 SQL: `schedule_run.session_id TEXT` and `schedule_run.task_id TEXT` without `REFERENCES` (a task delete must not fail on a run row); add `CHECK ((run_at IS NULL) <> (cron IS NULL))` and `CREATE INDEX schedule_project ON schedule(project_id)`.
  - §5 Notifications: gated by a new `[notify] schedules = true` key; `Notice.session_id` becomes `Option<Ulid>`; a failed run without a session shows a notice whose click does nothing; Run now shows no notice.
  - §6: the validation error code is `invalid_request` (`ErrorCode::InvalidRequest`).
  - §7: `--agent default` in `mk schedule edit` clears the agent; `<project>` also matches the project's folder path.
  - §8 runs list: **Open** focuses the run's session pane (task runs carry the session id too); no separate task-card jump.
- [ ] **Step 2: Write ADR 0127** (`docs/decisions/0127-schedules.md`), header style of `0126-macos-login-environment.md`: Status accepted, 2026-12-20.
  Context: the user wants timed agent prompts per workspace; Orca automations as reference.
  Decision: daemon tokio scheduler with a 30 s wall-clock cap; SQLite tables; one catch-up run inside grace; `skipped_busy`; the "Scheduled" tab; `croner`.
  Alternatives rejected: OS schedulers (two implementations, Group Policy, orphaned entries after uninstall); a repo file `.mkrew/schedules.toml` (the UI writes files, git conflicts).
  Consequences: schedules fire only while the daemon runs; protocol 67.
- [ ] **Step 3: Update SPEC.md**, one sentence per line:
  - §5: "`0025_schedule.sql` adds tables `schedule(...)` and `schedule_run(...)`" with the columns of design §3 (corrected), ADR 0127.
  - §7: the six `schedule.*` requests and `schedule.changed`; version 67.
  - §8: a **Schedules** bullet after **Run commands**: the loop, firing paths, missed/grace, `skipped_busy`, notifications, retention keeps 50 runs per schedule.
  - §9: the `mk schedule` lines of design §7.
  - §10: right panel tabs `Files │ Session │ Git │ Schedules`; `[ui] right_panel` accepts `"schedules"`; the Schedules tab paragraph (design §8).
  - §13: `Ctrl+Shift+6` (macOS `Ctrl+Cmd+6`) "Workspace: Schedules".
  - `[notify]`: `schedules` (default true).
- [ ] **Step 4: Commit**

```bash
git add docs/decisions/0127-schedules.md docs/SPEC.md docs/superpowers/specs/2026-12-20-schedules-design.md
git -c user.email=tungnv975@gmail.com commit -m "docs(schedules): ADR 0127 and SPEC sections"
```

---

### Task 2: Protocol - schedule types, requests, event, version 67

**Files:**
- Create: `crates/mkrew-protocol/src/schedule.rs`, `crates/mkrew-protocol/src/schedule/tests.rs`
- Modify: `crates/mkrew-protocol/src/lib.rs` (`pub mod schedule; pub use schedule::*;`, version 67)
- Modify: `crates/mkrew-protocol/src/message.rs` (Request variants after the `db.*` block at :280; Event variant next to `git.changed` at :~526; `fn present` at :1027 becomes `pub(crate)`)
- Modify (compile only): `crates/mkrew-ui/src/redraw.rs:~115`, `crates/mkrew-ui/src/sidebar.rs:617-673`, `crates/mkrew-daemon/src/server.rs` `handle` (:327), and any other exhaustive `match` on `Event`/`Request` the compiler names.

**Interfaces:**
- Produces (in `mkrew_protocol`): `DEFAULT_GRACE_MIN = 60`, `DEFAULT_RUNS_LIMIT = 20`, `When`, `ScheduleAction`, `ScheduleTarget`, `RunStatus`, `Schedule`, `ScheduleRun`, `ScheduleListParams`, `ScheduleCreateParams`, `ScheduleUpdateParams`, `ScheduleRef`, `ScheduleRunsParams`, `ScheduleChangedEvent`, `Request::{ScheduleList, ScheduleCreate, ScheduleUpdate, ScheduleDelete, ScheduleRunNow, ScheduleRuns}`, `Event::ScheduleChanged` (definitions in Step 3).

- [ ] **Step 1: Write the failing tests** in `crates/mkrew-protocol/src/schedule/tests.rs` (model: `crates/mkrew-protocol/src/db/tests.rs:62-75`):

```rust
use serde_json::json;
use ulid::Ulid;

use crate::*;

fn sid() -> Ulid {
    Ulid::from_parts(1_700_000_000_000, 7)
}

fn round_trip(message: &Message) -> serde_json::Value {
    let value = serde_json::to_value(message).unwrap();
    let back: Message = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(&back, message);
    value
}

fn check(request: Request, method: &str, params: serde_json::Value) {
    let value = round_trip(&Message::Request { id: 1, request });
    assert_eq!(value["method"], method);
    assert_eq!(value["params"], params);
}

#[test]
fn when_has_the_spec_wire_shape() {
    assert_eq!(serde_json::to_value(When::Once(5)).unwrap(), json!({"once": 5}));
    assert_eq!(
        serde_json::to_value(When::Cron("0 9 * * 1-5".into())).unwrap(),
        json!({"cron": "0 9 * * 1-5"})
    );
}

#[test]
fn every_schedule_request_round_trips_with_its_method_name() {
    let id = sid();
    check(
        Request::ScheduleList(ScheduleListParams { project_id: Some(id) }),
        "schedule.list",
        json!({"project_id": id}),
    );
    check(
        Request::ScheduleCreate(ScheduleCreateParams {
            project_id: id,
            name: "triage".into(),
            action: ScheduleAction::Agent,
            agent_profile: None,
            prompt: "triage".into(),
            command: String::new(),
            target: ScheduleTarget::Task,
            worktree: true,
            when: When::Cron("0 9 * * 1-5".into()),
            grace_min: 60,
            enabled: true,
        }),
        "schedule.create",
        json!({"project_id": id, "name": "triage", "action": "agent", "agent_profile": null,
               "prompt": "triage", "command": "", "target": "task", "worktree": true,
               "when": {"cron": "0 9 * * 1-5"}, "grace_min": 60, "enabled": true}),
    );
    check(
        Request::ScheduleUpdate(ScheduleUpdateParams { id, enabled: Some(false), ..Default::default() }),
        "schedule.update",
        json!({"id": id, "enabled": false}),
    );
    check(Request::ScheduleDelete(ScheduleRef { id }), "schedule.delete", json!({"id": id}));
    check(Request::ScheduleRunNow(ScheduleRef { id }), "schedule.run_now", json!({"id": id}));
    check(
        Request::ScheduleRuns(ScheduleRunsParams { id, limit: 10 }),
        "schedule.runs",
        json!({"id": id, "limit": 10}),
    );
}

#[test]
fn create_defaults_fill_missing_fields() {
    let params: ScheduleCreateParams = serde_json::from_value(json!({
        "project_id": sid(), "name": "n", "prompt": "p", "when": {"once": 9}
    }))
    .unwrap();
    assert_eq!(params.action, ScheduleAction::Agent);
    assert_eq!(params.target, ScheduleTarget::Session);
    assert_eq!(params.grace_min, DEFAULT_GRACE_MIN);
    assert!(params.enabled);
    let runs: ScheduleRunsParams = serde_json::from_value(json!({"id": sid()})).unwrap();
    assert_eq!(runs.limit, DEFAULT_RUNS_LIMIT);
}

#[test]
fn update_tells_a_missing_agent_from_null() {
    let id = sid();
    let parse = |v| serde_json::from_value::<ScheduleUpdateParams>(v).unwrap();
    assert_eq!(parse(json!({"id": id})).agent_profile, None);
    assert_eq!(parse(json!({"id": id, "agent_profile": null})).agent_profile, Some(None));
    assert_eq!(
        parse(json!({"id": id, "agent_profile": "omp"})).agent_profile,
        Some(Some("omp".into()))
    );
    let clear = ScheduleUpdateParams { id, agent_profile: Some(None), ..Default::default() };
    assert_eq!(serde_json::to_value(&clear).unwrap(), json!({"id": id, "agent_profile": null}));
}

#[test]
fn schedule_changed_event_round_trips() {
    let value = round_trip(&Message::Event(Event::ScheduleChanged(ScheduleChangedEvent {
        project_id: sid(),
    })));
    assert_eq!(value["event"], "schedule.changed");
    assert_eq!(value["data"], json!({"project_id": sid()}));
}

#[test]
fn run_status_uses_snake_case() {
    assert_eq!(serde_json::to_value(RunStatus::SkippedBusy).unwrap(), json!("skipped_busy"));
}
```

  `ScheduleUpdateParams` derives `Default`; `Ulid` implements `Default` (nil), so the derive compiles.

- [ ] **Step 2: Run to see it fail**

Run: `cargo test -p mkrew-protocol schedule`
Expected: compile errors (`When`, `ScheduleCreateParams` … not found).

- [ ] **Step 3: Implement `crates/mkrew-protocol/src/schedule.rs`**

```rust
//! Schedules (SPEC §7, ADR 0127): a workspace's timed agent prompts and commands.

use serde::{Deserialize, Serialize};
use ulid::Ulid;

use crate::message::present;

/// Default `grace_min` of a new schedule.
pub const DEFAULT_GRACE_MIN: u32 = 60;
/// Default `limit` of `schedule.runs`.
pub const DEFAULT_RUNS_LIMIT: u32 = 20;

/// When a schedule runs: once at a unix-ms instant, or on a 5-field cron in local time.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
    Once(i64),
    Cron(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScheduleAction {
    #[default]
    Agent,
    Command,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScheduleTarget {
    #[default]
    Session,
    Task,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Started,
    Missed,
    SkippedBusy,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Schedule {
    pub id: Ulid,
    pub project_id: Ulid,
    pub name: String,
    pub enabled: bool,
    #[serde(default)]
    pub action: ScheduleAction,
    /// `None` = the workspace's `default_agent` when it fires.
    #[serde(default)]
    pub agent_profile: Option<String>,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub target: ScheduleTarget,
    #[serde(default)]
    pub worktree: bool,
    pub when: When,
    pub grace_min: u32,
    /// `None` = no further run (a once schedule that ran, or a disabled one).
    #[serde(default)]
    pub next_run_at: Option<i64>,
    pub created_at: i64,
    pub updated_at: i64,
    /// Filled by `schedule.list`; the store leaves it `None`.
    #[serde(default)]
    pub last_run: Option<ScheduleRun>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleRun {
    pub id: Ulid,
    pub schedule_id: Ulid,
    /// The scheduled time (Run now: the click time).
    pub due_at: i64,
    /// When the daemon handled it.
    pub at: i64,
    pub status: RunStatus,
    #[serde(default)]
    pub manual: bool,
    #[serde(default)]
    pub session_id: Option<Ulid>,
    #[serde(default)]
    pub task_id: Option<Ulid>,
    #[serde(default)]
    pub error: Option<String>,
}

/// Params of `schedule.list`: one workspace, or all when `None`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ScheduleListParams {
    #[serde(default)]
    pub project_id: Option<Ulid>,
}

fn default_grace() -> u32 {
    DEFAULT_GRACE_MIN
}

fn yes() -> bool {
    true
}

fn default_runs_limit() -> u32 {
    DEFAULT_RUNS_LIMIT
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleCreateParams {
    pub project_id: Ulid,
    pub name: String,
    #[serde(default)]
    pub action: ScheduleAction,
    #[serde(default)]
    pub agent_profile: Option<String>,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub command: String,
    #[serde(default)]
    pub target: ScheduleTarget,
    #[serde(default)]
    pub worktree: bool,
    pub when: When,
    #[serde(default = "default_grace")]
    pub grace_min: u32,
    #[serde(default = "yes")]
    pub enabled: bool,
}

/// `None` leaves a field unchanged; `agent_profile: Some(None)` (JSON `null`) clears it.
/// A new `when` without `enabled` enables the schedule again.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ScheduleUpdateParams {
    pub id: Ulid,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<ScheduleAction>,
    #[serde(default, skip_serializing_if = "Option::is_none", deserialize_with = "present")]
    pub agent_profile: Option<Option<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prompt: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub target: Option<ScheduleTarget>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worktree: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<When>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grace_min: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleRef {
    pub id: Ulid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleRunsParams {
    pub id: Ulid,
    #[serde(default = "default_runs_limit")]
    pub limit: u32,
}

/// A workspace's schedules or their runs changed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScheduleChangedEvent {
    pub project_id: Ulid,
}

#[cfg(test)]
mod tests;
```

  `message.rs`: `pub(crate) fn present`; in `enum Request`:

```rust
    /// Returns `Schedule[]` (SPEC §7, ADR 0127).
    #[serde(rename = "schedule.list")]
    ScheduleList(ScheduleListParams),
    /// Returns the `Schedule`.
    #[serde(rename = "schedule.create")]
    ScheduleCreate(ScheduleCreateParams),
    /// Returns the `Schedule`.
    #[serde(rename = "schedule.update")]
    ScheduleUpdate(ScheduleUpdateParams),
    /// Returns nothing (`null`); deletes the runs too.
    #[serde(rename = "schedule.delete")]
    ScheduleDelete(ScheduleRef),
    /// Returns the `ScheduleRun`.
    #[serde(rename = "schedule.run_now")]
    ScheduleRunNow(ScheduleRef),
    /// Returns `ScheduleRun[]`, newest first.
    #[serde(rename = "schedule.runs")]
    ScheduleRuns(ScheduleRunsParams),
```

  in `enum Event`:

```rust
    /// A workspace's schedules or runs changed (ADR 0127).
    #[serde(rename = "schedule.changed")]
    ScheduleChanged(ScheduleChangedEvent),
```

  `lib.rs`: `pub mod schedule;`, `pub use schedule::*;`, `pub const PROTOCOL_VERSION: u32 = 67;`.
  Compile-only arms: `redraw.rs` `Event::ScheduleChanged(_) => false` (Task 8 makes it real); `sidebar.rs` add `Event::ScheduleChanged(_)` to the not-buffered list and the `Change::None` arm; daemon `handle`: one arm `Request::ScheduleList(_) | Request::ScheduleCreate(_) | Request::ScheduleUpdate(_) | Request::ScheduleDelete(_) | Request::ScheduleRunNow(_) | Request::ScheduleRuns(_) => (Outcome::error(ErrorCode::InvalidRequest, "schedules arrive in the next commit"), After::Continue),` (Task 5 replaces it).

- [ ] **Step 4: Run tests and build**

Run: `cargo test -p mkrew-protocol` then `cargo check --workspace --all-targets`
Expected: PASS; the workspace compiles.

- [ ] **Step 5: Commit**

```bash
git add crates/mkrew-protocol crates/mkrew-ui/src/redraw.rs crates/mkrew-ui/src/sidebar.rs crates/mkrew-daemon/src/server.rs
git -c user.email=tungnv975@gmail.com commit -m "feat(protocol): schedule requests and event (v67)"
```

---

### Task 3: Core - schedule math (`mkrew-core::schedule`)

**Files:**
- Create: `crates/mkrew-core/src/schedule.rs`
- Modify: `crates/mkrew-core/src/lib.rs` (`pub mod schedule;`)
- Modify: `crates/mkrew-core/Cargo.toml`: add `croner = "5"`; chrono features `["alloc"]` (format and parse need it when the crate builds alone); `[dev-dependencies] chrono-tz = "0.10"`

**Interfaces:**
- Consumes: `mkrew_protocol::{When, Schedule, ScheduleAction, ScheduleTarget}`.
- Produces:

```rust
pub const TAB_TITLE: &str = "Scheduled";
pub const MAX_GRACE_MIN: u32 = 1440;
pub const KEEP_RUNS: usize = 50;
pub enum ScheduleError { FieldCount(usize), Cron(String), Never, Past, BadTime(String) }
pub enum Decision { Fire, Missed }
pub enum Preset { Hourly, Daily, Weekdays, Weekly }
pub fn validate<Tz: TimeZone>(when: &When, now_ms: i64, tz: &Tz) -> Result<(), ScheduleError>;
pub fn next_due<Tz: TimeZone>(when: &When, after_ms: i64, tz: &Tz) -> Option<i64>;
pub fn upcoming<Tz: TimeZone>(when: &When, after_ms: i64, tz: &Tz, n: usize) -> Vec<i64>;
pub fn decide(now_ms: i64, due_ms: i64, grace_min: u32) -> Decision;
pub fn preset_cron(preset: Preset, hour: u32, minute: u32, day: Weekday) -> String;
pub fn read_preset(expr: &str) -> Option<(Preset, u32, u32, Weekday)>;
pub fn parse_hhmm(text: &str) -> Option<(u32, u32)>;
pub fn parse_weekday(text: &str) -> Option<Weekday>;
pub fn parse_at<Tz: TimeZone>(text: &str, now_ms: i64, tz: &Tz) -> Result<i64, ScheduleError>;
pub fn describe<Tz: TimeZone>(when: &When, tz: &Tz) -> String;
pub fn check<Tz: TimeZone>(s: &Schedule, now_ms: i64, tz: &Tz) -> Result<(), String>;
```

- [ ] **Step 1: Write the failing tests** (`#[cfg(test)] mod tests` at the bottom of `schedule.rs`):

```rust
#[cfg(test)]
mod tests {
    use chrono::{NaiveDate, TimeZone, Timelike, Weekday};
    use chrono_tz::{America::New_York, Europe::Berlin};
    use mkrew_protocol::{Schedule, ScheduleAction, ScheduleTarget, When};

    use super::*;

    fn at<Tz: TimeZone>(tz: &Tz, y: i32, m: u32, d: u32, h: u32, min: u32) -> i64 {
        let naive = NaiveDate::from_ymd_opt(y, m, d).unwrap().and_hms_opt(h, min, 0).unwrap();
        tz.from_local_datetime(&naive).earliest().unwrap().timestamp_millis()
    }

    fn cron(s: &str) -> When {
        When::Cron(s.into())
    }

    #[test]
    fn presets_map_to_cron_and_back() {
        for (preset, expr) in [
            (Preset::Hourly, "15 * * * *"),
            (Preset::Daily, "15 9 * * *"),
            (Preset::Weekdays, "15 9 * * 1-5"),
            (Preset::Weekly, "15 9 * * 3"),
        ] {
            assert_eq!(preset_cron(preset, 9, 15, Weekday::Wed), expr);
            let (back, h, m, day) = read_preset(expr).unwrap();
            assert_eq!((back, m), (preset, 15));
            if preset != Preset::Hourly {
                assert_eq!(h, 9);
            }
            if preset == Preset::Weekly {
                assert_eq!(day, Weekday::Wed);
            }
        }
        assert_eq!(read_preset("*/5 * * * *"), None);
        assert_eq!(read_preset("0 9 * * 0"), Some((Preset::Weekly, 9, 0, Weekday::Sun)));
    }

    #[test]
    fn next_due_follows_each_preset_in_local_time() {
        let fri_10 = at(&Berlin, 2026, 12, 18, 10, 0);
        assert_eq!(next_due(&cron("0 9 * * 1-5"), fri_10, &Berlin), Some(at(&Berlin, 2026, 12, 21, 9, 0)));
        assert_eq!(next_due(&cron("0 9 * * *"), fri_10, &Berlin), Some(at(&Berlin, 2026, 12, 19, 9, 0)));
        assert_eq!(next_due(&cron("30 * * * *"), fri_10, &Berlin), Some(at(&Berlin, 2026, 12, 18, 10, 30)));
        assert_eq!(next_due(&cron("0 9 * * 1"), fri_10, &Berlin), Some(at(&Berlin, 2026, 12, 21, 9, 0)));
        let nine = at(&Berlin, 2026, 12, 19, 9, 0);
        assert_eq!(next_due(&cron("0 9 * * *"), nine, &Berlin), Some(at(&Berlin, 2026, 12, 20, 9, 0)));
    }

    #[test]
    fn once_is_due_only_while_in_the_future() {
        assert_eq!(next_due(&When::Once(1_000), 999, &Berlin), Some(1_000));
        assert_eq!(next_due(&When::Once(1_000), 1_000, &Berlin), None);
        assert_eq!(validate(&When::Once(1_000), 1_000, &Berlin), Err(ScheduleError::Past));
        assert_eq!(validate(&When::Once(1_001), 1_000, &Berlin), Ok(()));
    }

    #[test]
    fn cron_must_have_five_valid_fields() {
        let now = at(&Berlin, 2026, 12, 18, 10, 0);
        assert_eq!(validate(&cron("0 0 9 * * *"), now, &Berlin), Err(ScheduleError::FieldCount(6)));
        assert_eq!(validate(&cron("0 9 * *"), now, &Berlin), Err(ScheduleError::FieldCount(4)));
        assert!(matches!(validate(&cron("61 9 * * *"), now, &Berlin), Err(ScheduleError::Cron(_))));
        assert_eq!(validate(&cron("0 9 31 2 *"), now, &Berlin), Err(ScheduleError::Never));
        assert_eq!(next_due(&cron("nonsense"), now, &Berlin), None);
    }

    #[test]
    fn autumn_repeated_hour_fires_once() {
        // Berlin 2026-10-25: 02:00-03:00 happens twice.
        let before = at(&Berlin, 2026, 10, 25, 0, 0);
        let first = next_due(&cron("30 2 * * *"), before, &Berlin).unwrap();
        let second = next_due(&cron("30 2 * * *"), first, &Berlin).unwrap();
        assert!(second - first >= 23 * 3_600_000, "fired twice in the repeated hour");
    }

    #[test]
    fn spring_gap_moves_on_without_looping() {
        // New York 2026-03-08: 02:00-03:00 does not exist.
        let before = at(&New_York, 2026, 3, 8, 0, 0);
        let next = next_due(&cron("30 2 * * *"), before, &New_York).unwrap();
        assert!(next > before);
        let local = New_York.timestamp_millis_opt(next).unwrap();
        let next_day = NaiveDate::from_ymd_opt(2026, 3, 9).unwrap();
        assert!(local.hour() == 3 || local.date_naive() == next_day, "{local}");
    }

    #[test]
    fn decide_fires_inside_grace_only() {
        assert_eq!(decide(60_000, 0, 1), Decision::Fire);
        assert_eq!(decide(60_001, 0, 1), Decision::Missed);
        assert_eq!(decide(5, 0, 0), Decision::Missed);
        assert_eq!(decide(0, 0, 0), Decision::Fire);
    }

    #[test]
    fn many_missed_occurrences_collapse_to_one_next_run() {
        let due = at(&Berlin, 2026, 12, 15, 9, 0);
        let now = at(&Berlin, 2026, 12, 18, 10, 0);
        assert_eq!(decide(now, due, 60), Decision::Missed);
        assert_eq!(next_due(&cron("0 9 * * *"), now, &Berlin), Some(at(&Berlin, 2026, 12, 19, 9, 0)));
    }

    #[test]
    fn parse_at_reads_a_date_time_or_the_next_clock_time() {
        let now = at(&Berlin, 2026, 12, 18, 10, 0);
        assert_eq!(parse_at("2026-12-21 09:00", now, &Berlin), Ok(at(&Berlin, 2026, 12, 21, 9, 0)));
        assert_eq!(parse_at("11:30", now, &Berlin), Ok(at(&Berlin, 2026, 12, 18, 11, 30)));
        assert_eq!(parse_at("09:00", now, &Berlin), Ok(at(&Berlin, 2026, 12, 19, 9, 0)));
        assert_eq!(parse_at("2026-12-17 09:00", now, &Berlin), Err(ScheduleError::Past));
        assert!(matches!(parse_at("tomorrow", now, &Berlin), Err(ScheduleError::BadTime(_))));
    }

    #[test]
    fn small_parsers() {
        assert_eq!(parse_hhmm("9:05"), Some((9, 5)));
        assert_eq!(parse_hhmm("24:00"), None);
        assert_eq!(parse_weekday("Mon"), Some(Weekday::Mon));
        assert_eq!(parse_weekday("sunday"), Some(Weekday::Sun));
        assert_eq!(parse_weekday("x"), None);
    }

    #[test]
    fn describe_names_presets_and_once() {
        assert_eq!(describe(&cron("0 9 * * 1-5"), &Berlin), "Weekdays 09:00");
        assert_eq!(describe(&cron("0 9 * * *"), &Berlin), "Daily 09:00");
        assert_eq!(describe(&cron("15 * * * *"), &Berlin), "Hourly at :15");
        assert_eq!(describe(&cron("0 9 * * 1"), &Berlin), "Weekly Mon 09:00");
        assert_eq!(describe(&cron("*/5 * * * *"), &Berlin), "*/5 * * * *");
        assert_eq!(describe(&When::Once(at(&Berlin, 2026, 12, 22, 18, 0)), &Berlin), "Once · 22/12 18:00");
    }

    fn base() -> Schedule {
        Schedule {
            id: ulid::Ulid::new(),
            project_id: ulid::Ulid::new(),
            name: "n".into(),
            enabled: true,
            action: ScheduleAction::Agent,
            agent_profile: None,
            prompt: "p".into(),
            command: String::new(),
            target: ScheduleTarget::Session,
            worktree: false,
            when: cron("0 9 * * *"),
            grace_min: 60,
            next_run_at: None,
            created_at: 0,
            updated_at: 0,
            last_run: None,
        }
    }

    #[test]
    fn check_reports_the_first_problem_in_user_words() {
        let now = at(&Berlin, 2026, 12, 18, 10, 0);
        assert_eq!(check(&base(), now, &Berlin), Ok(()));
        let bad = |s: Schedule| check(&s, now, &Berlin).unwrap_err();
        assert_eq!(bad(Schedule { name: "  ".into(), ..base() }), "Enter a name.");
        assert_eq!(bad(Schedule { prompt: " ".into(), ..base() }), "Enter a prompt for the agent.");
        assert_eq!(bad(Schedule { action: ScheduleAction::Command, ..base() }), "Enter a command to run.");
        assert_eq!(
            bad(Schedule { action: ScheduleAction::Command, command: "x".into(), target: ScheduleTarget::Task, ..base() }),
            "Only an agent can run as a board task."
        );
        assert_eq!(bad(Schedule { worktree: true, ..base() }), "A worktree needs Run as Task.");
        assert_eq!(bad(Schedule { grace_min: 1441, ..base() }), "Grace is at most 1440 minutes.");
        assert_eq!(bad(Schedule { when: When::Once(now - 1), ..base() }), "the time is in the past");
        // A disabled once schedule keeps its past time (it ran).
        let done = Schedule { enabled: false, when: When::Once(now - 1), ..base() };
        assert_eq!(check(&done, now, &Berlin), Ok(()));
    }
}
```

- [ ] **Step 2: Run to see it fail**

Run: `cargo test -p mkrew-core schedule`
Expected: FAIL (functions missing).

- [ ] **Step 3: Implement** above the tests. Look up the `croner` 5 API on docs.rs first (`Cron::from_str`; `find_next_occurrence(&T, inclusive: bool) -> Result<T, CronError>` where `T: CronDateTime`, implemented for `chrono::DateTime<Tz>`); add only the trait bounds the compiler asks for.

```rust
//! Schedule math (SPEC §8, ADR 0127): pure, no clock, no I/O. Callers pass `now` and a time
//! zone (`chrono::Local` in the apps, a fixed `chrono_tz` zone in tests).

use std::str::FromStr;

use chrono::{DateTime, NaiveDateTime, NaiveTime, TimeZone, Timelike, Weekday};
use croner::Cron;
use mkrew_protocol::{Schedule, ScheduleAction, ScheduleTarget, When};

/// Title of the terminal tab that holds scheduled panes.
pub const TAB_TITLE: &str = "Scheduled";
pub const MAX_GRACE_MIN: u32 = 24 * 60;
/// Runs kept per schedule by the hourly retention.
pub const KEEP_RUNS: usize = 50;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ScheduleError {
    #[error("cron needs 5 fields (minute hour day month weekday), got {0}")]
    FieldCount(usize),
    #[error("invalid cron: {0}")]
    Cron(String),
    #[error("the cron never matches")]
    Never,
    #[error("the time is in the past")]
    Past,
    #[error("not a time: {0} (use YYYY-MM-DD HH:MM or HH:MM)")]
    BadTime(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Fire,
    Missed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Preset {
    Hourly,
    Daily,
    Weekdays,
    Weekly,
}

fn parse(expr: &str) -> Result<Cron, ScheduleError> {
    let fields = expr.split_whitespace().count();
    if fields != 5 {
        return Err(ScheduleError::FieldCount(fields));
    }
    Cron::from_str(expr).map_err(|e| ScheduleError::Cron(e.to_string()))
}

fn next_cron<Tz: TimeZone>(cron: &Cron, after_ms: i64, tz: &Tz) -> Option<i64> {
    let after: DateTime<Tz> = tz.timestamp_millis_opt(after_ms).single()?;
    let mut next = cron.find_next_occurrence(&after, false).ok()?;
    // The autumn repeated hour shows the same wall time twice: fire it once.
    if next.naive_local() == after.with_nanosecond(0)?.naive_local() {
        next = cron.find_next_occurrence(&next, false).ok()?;
    }
    Some(next.timestamp_millis())
}

pub fn validate<Tz: TimeZone>(when: &When, now_ms: i64, tz: &Tz) -> Result<(), ScheduleError> {
    match when {
        When::Once(at) if *at <= now_ms => Err(ScheduleError::Past),
        When::Once(_) => Ok(()),
        When::Cron(expr) => {
            let cron = parse(expr)?;
            next_cron(&cron, now_ms, tz).map(|_| ()).ok_or(ScheduleError::Never)
        }
    }
}

/// The first run strictly after `after_ms`; `None` = never again (or a bad cron).
pub fn next_due<Tz: TimeZone>(when: &When, after_ms: i64, tz: &Tz) -> Option<i64> {
    match when {
        When::Once(at) => (*at > after_ms).then_some(*at),
        When::Cron(expr) => next_cron(&parse(expr).ok()?, after_ms, tz),
    }
}

/// The next `n` runs after `after_ms` (the dialog's "Next" line).
pub fn upcoming<Tz: TimeZone>(when: &When, after_ms: i64, tz: &Tz, n: usize) -> Vec<i64> {
    let mut out = Vec::with_capacity(n);
    let mut after = after_ms;
    while out.len() < n {
        let Some(next) = next_due(when, after, tz) else { break };
        out.push(next);
        after = next;
    }
    out
}

/// Fire a run due at `due_ms` when `now_ms` is at most `grace_min` minutes late.
pub fn decide(now_ms: i64, due_ms: i64, grace_min: u32) -> Decision {
    if now_ms - due_ms <= i64::from(grace_min) * 60_000 {
        Decision::Fire
    } else {
        Decision::Missed
    }
}

pub fn preset_cron(preset: Preset, hour: u32, minute: u32, day: Weekday) -> String {
    match preset {
        Preset::Hourly => format!("{minute} * * * *"),
        Preset::Daily => format!("{minute} {hour} * * *"),
        Preset::Weekdays => format!("{minute} {hour} * * 1-5"),
        Preset::Weekly => format!("{minute} {hour} * * {}", day.num_days_from_sunday()),
    }
}

/// The preset `expr` was made from, with its hour, minute and weekday (`Mon` when unused).
pub fn read_preset(expr: &str) -> Option<(Preset, u32, u32, Weekday)> {
    let fields: Vec<&str> = expr.split_whitespace().collect();
    let [minute, hour, "*", "*", dow] = fields.as_slice() else { return None };
    let minute: u32 = minute.parse().ok().filter(|m| *m < 60)?;
    if *hour == "*" {
        return (*dow == "*").then_some((Preset::Hourly, 0, minute, Weekday::Mon));
    }
    let hour: u32 = hour.parse().ok().filter(|h| *h < 24)?;
    match *dow {
        "*" => Some((Preset::Daily, hour, minute, Weekday::Mon)),
        "1-5" => Some((Preset::Weekdays, hour, minute, Weekday::Mon)),
        d => {
            let from_sunday: u8 = d.parse().ok().filter(|n| *n < 7)?;
            // chrono counts from Monday = 0.
            let day = Weekday::try_from((from_sunday + 6) % 7).ok()?;
            Some((Preset::Weekly, hour, minute, day))
        }
    }
}

pub fn parse_hhmm(text: &str) -> Option<(u32, u32)> {
    let t = NaiveTime::parse_from_str(text.trim(), "%H:%M").ok()?;
    Some((t.hour(), t.minute()))
}

pub fn parse_weekday(text: &str) -> Option<Weekday> {
    text.trim().parse().ok()
}

/// `YYYY-MM-DD HH:MM`, or `HH:MM` = the next time the clock shows it (today, else tomorrow).
pub fn parse_at<Tz: TimeZone>(text: &str, now_ms: i64, tz: &Tz) -> Result<i64, ScheduleError> {
    let bad = || ScheduleError::BadTime(text.to_string());
    let now = tz.timestamp_millis_opt(now_ms).single().ok_or_else(bad)?;
    let naive = match NaiveDateTime::parse_from_str(text.trim(), "%Y-%m-%d %H:%M") {
        Ok(naive) => naive,
        Err(_) => {
            let (h, m) = parse_hhmm(text).ok_or_else(bad)?;
            let today = now.date_naive().and_hms_opt(h, m, 0).ok_or_else(bad)?;
            if today > now.naive_local() { today } else { today + chrono::Days::new(1) }
        }
    };
    let at = tz.from_local_datetime(&naive).earliest().ok_or_else(bad)?.timestamp_millis();
    if at <= now_ms { Err(ScheduleError::Past) } else { Ok(at) }
}

/// The list line: `Weekdays 09:00`, `Once · 22/12 18:00`, else the cron text.
pub fn describe<Tz: TimeZone>(when: &When, tz: &Tz) -> String
where
    Tz::Offset: std::fmt::Display,
{
    match when {
        When::Once(at) => match tz.timestamp_millis_opt(*at).single() {
            Some(t) => format!("Once · {}", t.format("%d/%m %H:%M")),
            None => "Once".into(),
        },
        When::Cron(expr) => match read_preset(expr) {
            Some((Preset::Hourly, _, m, _)) => format!("Hourly at :{m:02}"),
            Some((Preset::Daily, h, m, _)) => format!("Daily {h:02}:{m:02}"),
            Some((Preset::Weekdays, h, m, _)) => format!("Weekdays {h:02}:{m:02}"),
            Some((Preset::Weekly, h, m, d)) => format!("Weekly {d} {h:02}:{m:02}"),
            None => expr.clone(),
        },
    }
}

/// The first problem of `s` in user words; `Ok` = it can be saved.
pub fn check<Tz: TimeZone>(s: &Schedule, now_ms: i64, tz: &Tz) -> Result<(), String> {
    if s.name.trim().is_empty() {
        return Err("Enter a name.".into());
    }
    match s.action {
        ScheduleAction::Agent if s.prompt.trim().is_empty() => {
            return Err("Enter a prompt for the agent.".into());
        }
        ScheduleAction::Command if s.command.trim().is_empty() => {
            return Err("Enter a command to run.".into());
        }
        _ => {}
    }
    if s.action == ScheduleAction::Command && s.target == ScheduleTarget::Task {
        return Err("Only an agent can run as a board task.".into());
    }
    if s.worktree && s.target != ScheduleTarget::Task {
        return Err("A worktree needs Run as Task.".into());
    }
    if s.grace_min > MAX_GRACE_MIN {
        return Err(format!("Grace is at most {MAX_GRACE_MIN} minutes."));
    }
    match (&s.when, s.enabled) {
        (When::Once(_), false) => Ok(()),
        (when, _) => validate(when, now_ms, tz).map_err(|e| e.to_string()),
    }
}
```

  If `describe` needs the `Tz::Offset: Display` bound, every caller passes `chrono::Local` or a `chrono_tz` / `FixedOffset` zone, which satisfy it.

- [ ] **Step 4: Run tests**

Run: `cargo test -p mkrew-core schedule` and `cargo clippy -p mkrew-core --all-targets -- -D warnings`
Expected: PASS. If a DST test fails, fix `next_cron` (the tests state the requirement); do not loosen the tests.

- [ ] **Step 5: Commit**

```bash
git add crates/mkrew-core Cargo.lock
git -c user.email=tungnv975@gmail.com commit -m "feat(core): schedule math with cron, grace and presets"
```

---

### Task 4: Store - migration 0025, schedule CRUD, runs, prune

**Files:**
- Create: `crates/mkrew-store/migrations/0025_schedule.sql`
- Modify: `crates/mkrew-store/src/lib.rs` (MIGRATIONS :18-43, `StoreError` :48-84, new functions after the `db_connection` block :~1307, raw mappers near `RawDbConnection` :1797)
- Modify: `crates/mkrew-store/src/tests.rs`
- Modify: `crates/mkrew-daemon/src/retention.rs` (`Purged.schedule_runs`, prune call, test) and `crates/mkrew-daemon/src/server.rs` `store_outcome` (:1896: `ScheduleNotFound` → `NotFound`)

**Interfaces:**
- Consumes: Task 2 types; `mkrew_core::schedule::KEEP_RUNS` (daemon).
- Produces on `Store`: `schedules(Option<Ulid>) -> Result<Vec<Schedule>>`, `schedule(Ulid) -> Result<Schedule>`, `save_schedule(&Schedule) -> Result<Schedule>`, `remove_schedule(Ulid) -> Result<()>`, `due_schedules(i64) -> Result<Vec<Schedule>>`, `next_schedule_at() -> Result<Option<i64>>`, `set_schedule_next(Ulid, Option<i64>, bool) -> Result<()>`, `add_schedule_run(&ScheduleRun) -> Result<()>`, `schedule_runs(Ulid, u32) -> Result<Vec<ScheduleRun>>`, `prune_schedule_runs(usize) -> Result<usize>`; `StoreError::ScheduleNotFound(Ulid)`.

- [ ] **Step 1: Write the migration**

```sql
-- SPEC §5, §8, ADR 0127. Never edit: schema changes go in a new numbered migration.
CREATE TABLE schedule (
  id            TEXT PRIMARY KEY,           -- ulid
  project_id    TEXT NOT NULL REFERENCES project(id),
  name          TEXT NOT NULL,
  enabled       INTEGER NOT NULL DEFAULT 1,
  action        TEXT NOT NULL,              -- agent | command
  agent_profile TEXT,                       -- NULL = the project's default_agent
  prompt        TEXT NOT NULL DEFAULT '',
  command       TEXT NOT NULL DEFAULT '',
  target        TEXT NOT NULL DEFAULT 'session', -- session | task
  worktree      INTEGER NOT NULL DEFAULT 0,
  run_at        INTEGER,                    -- once: unix ms
  cron          TEXT,                       -- repeat: 5-field cron, local time
  grace_min     INTEGER NOT NULL DEFAULT 60,
  next_run_at   INTEGER,
  created_at    INTEGER NOT NULL,
  updated_at    INTEGER NOT NULL,
  CHECK ((run_at IS NULL) <> (cron IS NULL))
);
CREATE INDEX schedule_project ON schedule(project_id);
CREATE TABLE schedule_run (
  id          TEXT PRIMARY KEY,             -- ulid
  schedule_id TEXT NOT NULL REFERENCES schedule(id),
  due_at      INTEGER NOT NULL,
  at          INTEGER NOT NULL,
  status      TEXT NOT NULL,                -- started | missed | skipped_busy | failed
  manual      INTEGER NOT NULL DEFAULT 0,
  session_id  TEXT,                         -- no FK: tasks are deleted on their own
  task_id     TEXT,
  error       TEXT
);
CREATE INDEX schedule_run_schedule ON schedule_run(schedule_id, at);
```

- [ ] **Step 2: Write the failing tests** in `crates/mkrew-store/src/tests.rs` (helpers `open`, `two_projects` at :~1780):

```rust
fn sched(project_id: Ulid, name: &str, when: When) -> Schedule {
    Schedule {
        id: Ulid::new(),
        project_id,
        name: name.into(),
        enabled: true,
        action: ScheduleAction::Agent,
        agent_profile: Some("omp".into()),
        prompt: "do it".into(),
        command: String::new(),
        target: ScheduleTarget::Task,
        worktree: true,
        when,
        grace_min: 30,
        next_run_at: Some(5_000),
        created_at: 1,
        updated_at: 2,
        last_run: None,
    }
}

fn run_of(schedule_id: Ulid, at: i64, status: RunStatus) -> ScheduleRun {
    ScheduleRun {
        id: Ulid::new(),
        schedule_id,
        due_at: at,
        at,
        status,
        manual: false,
        session_id: Some(Ulid::new()),
        task_id: Some(Ulid::new()),
        error: None,
    }
}

#[test]
fn schedules_round_trip_every_field_and_list_by_project() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (p, q) = two_projects(&dir, &store);
    let once = store.save_schedule(&sched(p.id, "once", When::Once(9_000))).unwrap();
    let cron = store.save_schedule(&sched(q.id, "cron", When::Cron("0 9 * * 1-5".into()))).unwrap();
    drop(store);
    let store = open(&dir);
    assert_eq!(store.schedule(once.id).unwrap(), once);
    assert_eq!(store.schedule(cron.id).unwrap(), cron);
    assert_eq!(store.schedules(Some(p.id)).unwrap(), vec![once.clone()]);
    assert_eq!(store.schedules(None).unwrap().len(), 2);
    let renamed = Schedule { name: "renamed".into(), when: When::Cron("0 8 * * *".into()), ..once.clone() };
    assert_eq!(store.save_schedule(&renamed).unwrap(), renamed);
    let missing = Ulid::new();
    assert!(matches!(store.schedule(missing), Err(StoreError::ScheduleNotFound(id)) if id == missing));
    assert!(matches!(
        store.save_schedule(&sched(Ulid::new(), "x", When::Once(1))),
        Err(StoreError::ProjectNotFound(_))
    ));
}

#[test]
fn due_schedules_skip_disabled_future_and_archived() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (p, q) = two_projects(&dir, &store);
    let due = store.save_schedule(&Schedule { next_run_at: Some(100), ..sched(p.id, "due", When::Once(100)) }).unwrap();
    store.save_schedule(&Schedule { next_run_at: Some(900), ..sched(p.id, "later", When::Once(900)) }).unwrap();
    store.save_schedule(&Schedule { enabled: false, next_run_at: Some(50), ..sched(p.id, "off", When::Once(50)) }).unwrap();
    store.save_schedule(&Schedule { next_run_at: Some(10), ..sched(q.id, "archived", When::Once(10)) }).unwrap();
    store.archive_project(q.id).unwrap();
    assert_eq!(store.due_schedules(500).unwrap(), vec![due.clone()]);
    assert_eq!(store.next_schedule_at().unwrap(), Some(100));
    store.set_schedule_next(due.id, None, false).unwrap();
    let after = store.schedule(due.id).unwrap();
    assert_eq!((after.next_run_at, after.enabled), (None, false));
    assert_eq!(store.next_schedule_at().unwrap(), Some(900));
}

#[test]
fn runs_list_newest_first_prune_per_schedule_and_go_with_their_schedule() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (p, _) = two_projects(&dir, &store);
    let a = store.save_schedule(&sched(p.id, "a", When::Once(1))).unwrap();
    let b = store.save_schedule(&sched(p.id, "b", When::Once(1))).unwrap();
    for at in 0..5 {
        store.add_schedule_run(&run_of(a.id, at, RunStatus::Started)).unwrap();
    }
    store.add_schedule_run(&run_of(b.id, 0, RunStatus::Missed)).unwrap();
    let ats: Vec<i64> = store.schedule_runs(a.id, 3).unwrap().iter().map(|r| r.at).collect();
    assert_eq!(ats, [4, 3, 2]);
    assert_eq!(store.schedule_runs(b.id, 1).unwrap()[0].status, RunStatus::Missed);
    assert_eq!(store.prune_schedule_runs(2).unwrap(), 3);
    assert_eq!(store.schedule_runs(a.id, 10).unwrap().len(), 2);
    assert_eq!(store.schedule_runs(b.id, 10).unwrap().len(), 1);
    store.remove_schedule(a.id).unwrap();
    assert!(store.schedule_runs(a.id, 10).unwrap().is_empty());
    assert!(matches!(store.remove_schedule(a.id), Err(StoreError::ScheduleNotFound(_))));
}

#[test]
fn a_run_does_not_block_deleting_its_task() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (p, _) = two_projects(&dir, &store);
    let s = store.save_schedule(&sched(p.id, "a", When::Once(1))).unwrap();
    let task = store.create_task(p.id, "t", "", None, None, false).unwrap();
    store
        .add_schedule_run(&ScheduleRun { task_id: Some(task.id), session_id: None, ..run_of(s.id, 1, RunStatus::Started) })
        .unwrap();
    store.delete_task(task.id).unwrap();
}

#[test]
fn migration_0025_adds_the_schedule_tables_to_a_populated_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mkrew.db");
    let project = Ulid::new();
    {
        let conn = Connection::open(&path).unwrap();
        for sql in &MIGRATIONS[..24] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 24).unwrap();
        conn.execute(
            "INSERT INTO project (id, name, path, created_at) VALUES (?1, 'old', '/old', 0)",
            [project.to_string()],
        )
        .unwrap();
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), MIGRATIONS.len());
    assert!(store.schedules(Some(project)).unwrap().is_empty());
}
```

- [ ] **Step 3: Run to see it fail**

Run: `cargo test -p mkrew-store schedule`
Expected: compile errors.

- [ ] **Step 4: Implement** in `lib.rs`, following the `db_connection` code (two-step `Raw*::from_row` → `into_*`, a columns constant, `parse_ulid`, `corrupt`):

```rust
const SCHEDULE_COLUMNS: &str = "id, project_id, name, enabled, action, agent_profile, prompt, command, \
     target, worktree, run_at, cron, grace_min, next_run_at, created_at, updated_at";
const SCHEDULE_COLUMNS_S: &str = "s.id, s.project_id, s.name, s.enabled, s.action, s.agent_profile, s.prompt, \
     s.command, s.target, s.worktree, s.run_at, s.cron, s.grace_min, s.next_run_at, s.created_at, s.updated_at";
const SCHEDULE_RUN_COLUMNS: &str = "id, schedule_id, due_at, at, status, manual, session_id, task_id, error";

fn action_str(a: ScheduleAction) -> &'static str {
    match a {
        ScheduleAction::Agent => "agent",
        ScheduleAction::Command => "command",
    }
}

fn parse_action(s: String) -> Result<ScheduleAction> {
    match s.as_str() {
        "agent" => Ok(ScheduleAction::Agent),
        "command" => Ok(ScheduleAction::Command),
        _ => Err(corrupt("schedule.action", s)),
    }
}

fn target_str(t: ScheduleTarget) -> &'static str {
    match t {
        ScheduleTarget::Session => "session",
        ScheduleTarget::Task => "task",
    }
}

fn parse_target(s: String) -> Result<ScheduleTarget> {
    match s.as_str() {
        "session" => Ok(ScheduleTarget::Session),
        "task" => Ok(ScheduleTarget::Task),
        _ => Err(corrupt("schedule.target", s)),
    }
}

fn run_status_str(s: RunStatus) -> &'static str {
    match s {
        RunStatus::Started => "started",
        RunStatus::Missed => "missed",
        RunStatus::SkippedBusy => "skipped_busy",
        RunStatus::Failed => "failed",
    }
}

fn parse_run_status(s: String) -> Result<RunStatus> {
    match s.as_str() {
        "started" => Ok(RunStatus::Started),
        "missed" => Ok(RunStatus::Missed),
        "skipped_busy" => Ok(RunStatus::SkippedBusy),
        "failed" => Ok(RunStatus::Failed),
        _ => Err(corrupt("schedule_run.status", s)),
    }
}

struct RawSchedule {
    id: String,
    project_id: String,
    name: String,
    enabled: bool,
    action: String,
    agent_profile: Option<String>,
    prompt: String,
    command: String,
    target: String,
    worktree: bool,
    run_at: Option<i64>,
    cron: Option<String>,
    grace_min: u32,
    next_run_at: Option<i64>,
    created_at: i64,
    updated_at: i64,
}

impl RawSchedule {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            project_id: row.get(1)?,
            name: row.get(2)?,
            enabled: row.get(3)?,
            action: row.get(4)?,
            agent_profile: row.get(5)?,
            prompt: row.get(6)?,
            command: row.get(7)?,
            target: row.get(8)?,
            worktree: row.get(9)?,
            run_at: row.get(10)?,
            cron: row.get(11)?,
            grace_min: row.get(12)?,
            next_run_at: row.get(13)?,
            created_at: row.get(14)?,
            updated_at: row.get(15)?,
        })
    }

    fn into_schedule(self) -> Result<Schedule> {
        let when = match (self.run_at, self.cron) {
            (Some(at), None) => When::Once(at),
            (None, Some(expr)) => When::Cron(expr),
            _ => return Err(corrupt("schedule.run_at", self.id)),
        };
        Ok(Schedule {
            id: parse_ulid("schedule.id", self.id)?,
            project_id: parse_ulid("schedule.project_id", self.project_id)?,
            name: self.name,
            enabled: self.enabled,
            action: parse_action(self.action)?,
            agent_profile: self.agent_profile,
            prompt: self.prompt,
            command: self.command,
            target: parse_target(self.target)?,
            worktree: self.worktree,
            when,
            grace_min: self.grace_min,
            next_run_at: self.next_run_at,
            created_at: self.created_at,
            updated_at: self.updated_at,
            last_run: None,
        })
    }
}

struct RawScheduleRun {
    id: String,
    schedule_id: String,
    due_at: i64,
    at: i64,
    status: String,
    manual: bool,
    session_id: Option<String>,
    task_id: Option<String>,
    error: Option<String>,
}

impl RawScheduleRun {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        Ok(Self {
            id: row.get(0)?,
            schedule_id: row.get(1)?,
            due_at: row.get(2)?,
            at: row.get(3)?,
            status: row.get(4)?,
            manual: row.get(5)?,
            session_id: row.get(6)?,
            task_id: row.get(7)?,
            error: row.get(8)?,
        })
    }

    fn into_run(self) -> Result<ScheduleRun> {
        Ok(ScheduleRun {
            id: parse_ulid("schedule_run.id", self.id)?,
            schedule_id: parse_ulid("schedule_run.schedule_id", self.schedule_id)?,
            due_at: self.due_at,
            at: self.at,
            status: parse_run_status(self.status)?,
            manual: self.manual,
            session_id: self.session_id.map(|s| parse_ulid("schedule_run.session_id", s)).transpose()?,
            task_id: self.task_id.map(|s| parse_ulid("schedule_run.task_id", s)).transpose()?,
            error: self.error,
        })
    }
}
```

  `impl Store` additions:

```rust
    pub fn schedules(&self, project_id: Option<Ulid>) -> Result<Vec<Schedule>> {
        let sql = format!(
            "SELECT {SCHEDULE_COLUMNS} FROM schedule
             WHERE ?1 IS NULL OR project_id = ?1 ORDER BY project_id, created_at, id"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([project_id.map(|id| id.to_string())], RawSchedule::from_row)?;
        rows.map(|raw| raw?.into_schedule()).collect()
    }

    pub fn schedule(&self, id: Ulid) -> Result<Schedule> {
        let sql = format!("SELECT {SCHEDULE_COLUMNS} FROM schedule WHERE id = ?1");
        let raw = self.conn.query_row(&sql, [id.to_string()], RawSchedule::from_row).optional()?;
        raw.ok_or(StoreError::ScheduleNotFound(id))?.into_schedule()
    }

    /// Inserts `s` or replaces every column but `created_at`.
    pub fn save_schedule(&self, s: &Schedule) -> Result<Schedule> {
        self.get_project(s.project_id)?;
        let (run_at, cron) = match &s.when {
            When::Once(at) => (Some(*at), None),
            When::Cron(expr) => (None, Some(expr.as_str())),
        };
        let values = params![
            s.id.to_string(), s.project_id.to_string(), s.name, s.enabled, action_str(s.action),
            s.agent_profile, s.prompt, s.command, target_str(s.target), s.worktree, run_at, cron,
            s.grace_min, s.next_run_at, s.created_at, s.updated_at
        ];
        let changed = self.conn.execute(
            "UPDATE schedule SET project_id = ?2, name = ?3, enabled = ?4, action = ?5,
                agent_profile = ?6, prompt = ?7, command = ?8, target = ?9, worktree = ?10,
                run_at = ?11, cron = ?12, grace_min = ?13, next_run_at = ?14, updated_at = ?16
             WHERE id = ?1",
            values,
        )?;
        if changed == 0 {
            let sql = format!(
                "INSERT INTO schedule ({SCHEDULE_COLUMNS})
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)"
            );
            self.conn.execute(&sql, values)?;
        }
        self.schedule(s.id)
    }

    pub fn remove_schedule(&self, id: Ulid) -> Result<()> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute("DELETE FROM schedule_run WHERE schedule_id = ?1", [id.to_string()])?;
        if tx.execute("DELETE FROM schedule WHERE id = ?1", [id.to_string()])? == 0 {
            return Err(StoreError::ScheduleNotFound(id));
        }
        tx.commit()?;
        Ok(())
    }

    /// Enabled schedules of non-archived workspaces due at `now`, earliest first.
    pub fn due_schedules(&self, now: i64) -> Result<Vec<Schedule>> {
        let sql = format!(
            "SELECT {SCHEDULE_COLUMNS_S} FROM schedule s JOIN project p ON p.id = s.project_id
             WHERE s.enabled = 1 AND s.next_run_at <= ?1 AND p.archived = 0
             ORDER BY s.next_run_at, s.id"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([now], RawSchedule::from_row)?;
        rows.map(|raw| raw?.into_schedule()).collect()
    }

    pub fn next_schedule_at(&self) -> Result<Option<i64>> {
        Ok(self.conn.query_row(
            "SELECT MIN(s.next_run_at) FROM schedule s JOIN project p ON p.id = s.project_id
             WHERE s.enabled = 1 AND p.archived = 0",
            [],
            |row| row.get(0),
        )?)
    }

    pub fn set_schedule_next(&self, id: Ulid, next: Option<i64>, enabled: bool) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE schedule SET next_run_at = ?2, enabled = ?3 WHERE id = ?1",
            params![id.to_string(), next, enabled],
        )?;
        if changed == 0 {
            return Err(StoreError::ScheduleNotFound(id));
        }
        Ok(())
    }

    pub fn add_schedule_run(&self, run: &ScheduleRun) -> Result<()> {
        let sql = format!(
            "INSERT INTO schedule_run ({SCHEDULE_RUN_COLUMNS}) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)"
        );
        self.conn.execute(
            &sql,
            params![
                run.id.to_string(), run.schedule_id.to_string(), run.due_at, run.at,
                run_status_str(run.status), run.manual, run.session_id.map(|i| i.to_string()),
                run.task_id.map(|i| i.to_string()), run.error
            ],
        )?;
        Ok(())
    }

    /// Newest first.
    pub fn schedule_runs(&self, id: Ulid, limit: u32) -> Result<Vec<ScheduleRun>> {
        let sql = format!(
            "SELECT {SCHEDULE_RUN_COLUMNS} FROM schedule_run WHERE schedule_id = ?1
             ORDER BY at DESC, id DESC LIMIT ?2"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![id.to_string(), limit], RawScheduleRun::from_row)?;
        rows.map(|raw| raw?.into_run()).collect()
    }

    /// Keeps the newest `keep` runs of each schedule (ADR 0127).
    pub fn prune_schedule_runs(&self, keep: usize) -> Result<usize> {
        Ok(self.conn.execute(
            "DELETE FROM schedule_run WHERE id IN (
                SELECT id FROM (
                    SELECT id, ROW_NUMBER() OVER (PARTITION BY schedule_id ORDER BY at DESC, id DESC) AS n
                    FROM schedule_run)
                WHERE n > ?1)",
            [i64::try_from(keep).unwrap_or(i64::MAX)],
        )?)
    }
```

  Add `#[error("schedule not found: {0}")] ScheduleNotFound(Ulid)` and the migration line `include_str!("../migrations/0025_schedule.sql"),`.
  `retention.rs`: `pub schedule_runs: usize` on `Purged`; in `run` add `purged.schedule_runs = store.prune_schedule_runs(mkrew_core::schedule::KEEP_RUNS)?;`; update every `Purged { .. }` literal in its tests (add `schedule_runs: 0`).
  `server.rs` `store_outcome`: add `StoreError::ScheduleNotFound(_)` to the `NotFound` arm.

- [ ] **Step 5: Run tests**

Run: `cargo test -p mkrew-store` and `cargo test -p mkrew-daemon --lib retention`
Expected: PASS.

- [ ] **Step 6: Commit**

```bash
git add crates/mkrew-store crates/mkrew-daemon/src/retention.rs crates/mkrew-daemon/src/server.rs
git -c user.email=tungnv975@gmail.com commit -m "feat(store): schedule and schedule_run tables (migration 0025)"
```

---

### Task 5: Daemon - schedule requests (CRUD, runs, event)

**Files:**
- Create: `crates/mkrew-daemon/src/server/schedule.rs` (`impl Daemon`; register `mod schedule;` with the others at `server.rs:39-57`)
- Modify: `crates/mkrew-daemon/src/server.rs` (`Daemon` :61-77 gains `schedule_wake: tokio::sync::Notify`, built in `Daemon::new` :98 with `Notify::new()`; replace the Task 2 placeholder arm in `handle` :327)
- Create: `crates/mkrew-daemon/tests/daemon/schedules.rs`; Modify: `crates/mkrew-daemon/tests/daemon/main.rs` (`mod schedules;`)

**Interfaces:**
- Consumes: Task 2 types; `schedule::{check, next_due}`; Task 4 store functions; `check_profile_kind(&self, &str, ProfileKind) -> Result<(), Outcome>` (:1140); `ok`, `store_outcome`, `now_ms`.
- Produces: `Daemon::{schedule_list, schedule_create, schedule_update, schedule_delete, schedule_runs}` (`fn(&self, params) -> Outcome`) and `schedule_changed(&self, project_id: Ulid)` (event + wake). Task 6 adds `schedule_run_now` and the loop.

- [ ] **Step 1: Write the failing integration tests** in `tests/daemon/schedules.rs`:

```rust
use super::*;

/// 2100-01-01: always in the future for these tests.
const FAR: i64 = 4_102_444_800_000;

fn create(project: &Project, name: &str, when: When) -> ScheduleCreateParams {
    ScheduleCreateParams {
        project_id: project.id,
        name: name.into(),
        action: ScheduleAction::Agent,
        agent_profile: Some("fake".into()),
        prompt: "scheduled hello".into(),
        command: String::new(),
        target: ScheduleTarget::Session,
        worktree: false,
        when,
        grace_min: 60,
        enabled: true,
    }
}

fn update(id: Ulid) -> ScheduleUpdateParams {
    ScheduleUpdateParams { id, ..Default::default() }
}

#[test]
fn schedules_are_created_listed_updated_and_deleted_with_events() {
    let env = Env::new();
    env.write_fake_profile();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let made: Schedule = client
        .call(Request::ScheduleCreate(create(&project, "nightly", When::Cron("0 2 * * *".into()))))
        .into_result()
        .unwrap();
    client.wait_event(&Event::ScheduleChanged(ScheduleChangedEvent { project_id: project.id }));
    assert!(made.next_run_at.is_some());
    let listed: Vec<Schedule> = client
        .call(Request::ScheduleList(ScheduleListParams { project_id: Some(project.id) }))
        .into_result()
        .unwrap();
    assert_eq!(listed, vec![made.clone()]);

    let off: Schedule = client
        .call(Request::ScheduleUpdate(ScheduleUpdateParams { enabled: Some(false), ..update(made.id) }))
        .into_result()
        .unwrap();
    assert_eq!((off.enabled, off.next_run_at), (false, None));
    let cleared: Schedule = client
        .call(Request::ScheduleUpdate(ScheduleUpdateParams { agent_profile: Some(None), ..update(made.id) }))
        .into_result()
        .unwrap();
    assert_eq!(cleared.agent_profile, None);

    client.call(Request::ScheduleDelete(ScheduleRef { id: made.id })).into_result::<()>().unwrap();
    assert_eq!(error_code(client.call(Request::ScheduleDelete(ScheduleRef { id: made.id }))), ErrorCode::NotFound);
    client.stop();
}

#[test]
fn invalid_schedules_are_refused_with_a_reason() {
    let env = Env::new();
    env.write_fake_profile();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    for params in [
        create(&project, "past", When::Once(1)),
        create(&project, "six", When::Cron("0 0 9 * * *".into())),
        create(&project, " ", When::Once(FAR)),
    ] {
        assert_eq!(error_code(client.call(Request::ScheduleCreate(params))), ErrorCode::InvalidRequest);
    }
    let ghost = ScheduleCreateParams { agent_profile: Some("no-such-agent".into()), ..create(&project, "ghost", When::Once(FAR)) };
    assert!(client.call(Request::ScheduleCreate(ghost)).into_result::<Schedule>().is_err());
    client.stop();
}

#[test]
fn a_new_time_enables_a_finished_once_schedule_and_a_past_time_is_refused() {
    let env = Env::new();
    env.write_fake_profile();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let made: Schedule = client.call(Request::ScheduleCreate(create(&project, "once", When::Once(FAR)))).into_result().unwrap();
    let off: Schedule = client
        .call(Request::ScheduleUpdate(ScheduleUpdateParams { enabled: Some(false), ..update(made.id) }))
        .into_result()
        .unwrap();
    assert!(!off.enabled);
    let again: Schedule = client
        .call(Request::ScheduleUpdate(ScheduleUpdateParams { when: Some(When::Once(FAR + 60_000)), ..update(made.id) }))
        .into_result()
        .unwrap();
    assert!(again.enabled);
    assert_eq!(again.next_run_at, Some(FAR + 60_000));
    let past = ScheduleUpdateParams { when: Some(When::Once(1)), ..update(made.id) };
    assert_eq!(error_code(client.call(Request::ScheduleUpdate(past))), ErrorCode::InvalidRequest);
    client.stop();
}
```

  If `Client::call(..).into_result::<()>()` does not decode `null` into `()`, use `serde_json::Value` and assert it is `Null`.

- [ ] **Step 2: Run to see it fail**

Run: `cargo test -p mkrew-daemon --test daemon schedules`
Expected: FAIL ("schedules arrive in the next commit").

- [ ] **Step 3: Implement `server/schedule.rs`**

```rust
//! `schedule.*` requests and the scheduler loop (SPEC §7, §8, ADR 0127).

use chrono::Local;
use mkrew_core::schedule;
use mkrew_protocol::*;
use ulid::Ulid;

use super::{Daemon, now_ms, ok, store_outcome};

impl Daemon {
    pub(super) fn schedule_list(&self, p: ScheduleListParams) -> Outcome {
        let store = self.store();
        let listed = store.schedules(p.project_id).and_then(|mut all| {
            for s in &mut all {
                s.last_run = store.schedule_runs(s.id, 1)?.pop();
            }
            Ok(all)
        });
        store_outcome(listed)
    }

    pub(super) fn schedule_create(&self, p: ScheduleCreateParams) -> Outcome {
        let now = now_ms();
        self.save_schedule(Schedule {
            id: Ulid::new(),
            project_id: p.project_id,
            name: p.name.trim().to_string(),
            enabled: p.enabled,
            action: p.action,
            agent_profile: p.agent_profile,
            prompt: p.prompt,
            command: p.command,
            target: p.target,
            worktree: p.worktree,
            when: p.when,
            grace_min: p.grace_min,
            next_run_at: None,
            created_at: now,
            updated_at: now,
            last_run: None,
        })
    }

    pub(super) fn schedule_update(&self, p: ScheduleUpdateParams) -> Outcome {
        let mut s = match self.store().schedule(p.id) {
            Ok(s) => s,
            Err(e) => return store_outcome::<()>(Err(e)),
        };
        if let Some(name) = p.name {
            s.name = name.trim().to_string();
        }
        if let Some(action) = p.action {
            s.action = action;
        }
        if let Some(agent) = p.agent_profile {
            s.agent_profile = agent;
        }
        if let Some(prompt) = p.prompt {
            s.prompt = prompt;
        }
        if let Some(command) = p.command {
            s.command = command;
        }
        if let Some(target) = p.target {
            s.target = target;
        }
        if let Some(worktree) = p.worktree {
            s.worktree = worktree;
        }
        if let Some(grace) = p.grace_min {
            s.grace_min = grace;
        }
        let new_time = p.when.is_some();
        if let Some(when) = p.when {
            s.when = when;
        }
        s.enabled = p.enabled.unwrap_or(s.enabled || new_time);
        self.save_schedule(s)
    }

    /// Checks `s`, computes its next run from now, saves it and replies with the saved row.
    fn save_schedule(&self, mut s: Schedule) -> Outcome {
        let now = now_ms();
        if let Err(message) = schedule::check(&s, now, &Local) {
            return Outcome::error(ErrorCode::InvalidRequest, message);
        }
        if s.action == ScheduleAction::Agent {
            if let Some(id) = &s.agent_profile {
                if let Err(outcome) = self.check_profile_kind(id, mkrew_core::ProfileKind::Agent) {
                    return outcome;
                }
            }
        }
        s.next_run_at = if s.enabled { schedule::next_due(&s.when, now, &Local) } else { None };
        s.updated_at = now;
        let saved = match self.store().save_schedule(&s) {
            Ok(saved) => saved,
            Err(e) => return store_outcome::<()>(Err(e)),
        };
        self.schedule_changed(saved.project_id);
        ok(&saved)
    }

    pub(super) fn schedule_delete(&self, p: ScheduleRef) -> Outcome {
        let removed = {
            let store = self.store();
            store.schedule(p.id).and_then(|s| store.remove_schedule(p.id).map(|()| s.project_id))
        };
        match removed {
            Ok(project_id) => {
                self.schedule_changed(project_id);
                ok(&())
            }
            Err(e) => store_outcome::<()>(Err(e)),
        }
    }

    pub(super) fn schedule_runs(&self, p: ScheduleRunsParams) -> Outcome {
        let store = self.store();
        store_outcome(store.schedule(p.id).and_then(|_| store.schedule_runs(p.id, p.limit)))
    }

    /// Tells clients and wakes the scheduler so it re-reads the next due time.
    pub(super) fn schedule_changed(&self, project_id: Ulid) {
        let _ = self.hub.events.send(Event::ScheduleChanged(ScheduleChangedEvent { project_id }));
        self.schedule_wake.notify_one();
    }
}
```

  Use the real path of `ProfileKind` (`grep -rn "enum ProfileKind" crates/mkrew-core/src`). Collapse the nested `if let` into a let-chain only if clippy asks and the edition allows it. Dispatch arms (replacing the placeholder; `ScheduleRunNow` keeps the placeholder until Task 6):

```rust
Request::ScheduleList(p) => (self.schedule_list(p), After::Continue),
Request::ScheduleCreate(p) => (self.schedule_create(p), After::Continue),
Request::ScheduleUpdate(p) => (self.schedule_update(p), After::Continue),
Request::ScheduleDelete(p) => (self.schedule_delete(p), After::Continue),
Request::ScheduleRuns(p) => (self.schedule_runs(p), After::Continue),
Request::ScheduleRunNow(_) => (Outcome::error(ErrorCode::InvalidRequest, "run now arrives in the next commit"), After::Continue),
```

- [ ] **Step 4: Run tests**

Run: `cargo test -p mkrew-daemon --test daemon schedules` and `cargo clippy -p mkrew-daemon --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/mkrew-daemon
git -c user.email=tungnv975@gmail.com commit -m "feat(daemon): schedule.* requests and schedule.changed"
```

---

### Task 6: Daemon - scheduler loop, firing, run now, notifications

**Files:**
- Modify: `crates/mkrew-daemon/src/server/schedule.rs`
- Modify: `crates/mkrew-daemon/src/server.rs`: in `serve` (:118-156) clone the notifier before `notify::start`, spawn the scheduler after `self.autostart_runs().await`, abort it after `accept` returns; `ScheduleRunNow` arm; extract `task_run`'s prompt block (:744-751) into `pub(super) fn deliver_prompt(profile: &mut mkrew_core::AgentProfile, prompt: &str) -> Option<String>` and call it from `task_run`.
- Modify: `crates/mkrew-daemon/src/notify.rs` (`Notice.session_id: Option<Ulid>` with `#[serde(skip_serializing_if = "Option::is_none")]`; `notify::start` wraps with `Some`; a click with `None` sends nothing), `crates/mkrew-daemon/src/wintoast.rs` (no launch link when `None`), `crates/mkrew-ui/src/machine_notify.rs` and any other `Notice {` / `.session_id` use the compiler names.
- Modify: `crates/mkrew-core/src/settings.rs` (`NotifySettings.schedules`, default `true`; template comment near :717 `# schedules = true`; the all-false sample near :992 `schedules = false`; a test next to `flash_taskbar_and_close_to_tray_default_on_and_parse` :1299)
- Modify: `crates/mkrew-daemon/tests/daemon/schedules.rs`

**Interfaces:**
- Consumes: `start_session(Start) -> Result<Ulid, Outcome>` (:948), `struct Start` (:1778), `load_profile` (:1012), `check_profile_kind`, `task_create(TaskCreateParams) -> Outcome` (:1152), `task_run(TaskRunParams) -> Outcome` (async, :680), `crate::launch::program`, `mkrew_core::run::{typed_line, layout}`, `crate::tabs::layout_sessions`, store `list_tabs`/`create_tab`/`set_tab_layout`/`get_project`/`get_session`, `Outcome::into_result`, `ResponseError::Daemon(ErrorBody)`, `notify::{Notifier, Notice, Clicked}`.
- Produces: `Daemon::run_schedules(self: Arc<Self>, Option<Arc<dyn Notifier>>)` (never returns), `Daemon::schedule_run_now(&self, ScheduleRef) -> Outcome` (`ScheduleRun`), `NotifySettings.schedules`, `Notice.session_id: Option<Ulid>`.

- [ ] **Step 1: Write the failing tests** (append to `tests/daemon/schedules.rs`; check `env.notifications()` / `wait_notification` in `tests/daemon/main.rs` and adapt to `session_id` being optional):

```rust
fn now() -> i64 {
    i64::try_from(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis()).unwrap()
}

fn runs(client: &mut Client, id: Ulid) -> Vec<ScheduleRun> {
    client.call(Request::ScheduleRuns(ScheduleRunsParams { id, limit: 50 })).into_result().unwrap()
}

/// The newest run matching `pred`, waiting up to `secs`.
fn wait_run(client: &mut Client, id: Ulid, secs: u64, pred: impl Fn(&ScheduleRun) -> bool) -> ScheduleRun {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(secs);
    loop {
        if let Some(run) = runs(client, id).into_iter().find(|r| pred(r)) {
            return run;
        }
        assert!(std::time::Instant::now() < deadline, "no matching run of {id}");
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
}

fn run_now(client: &mut Client, id: Ulid) -> ScheduleRun {
    client.call(Request::ScheduleRunNow(ScheduleRef { id })).into_result().unwrap()
}

#[test]
fn a_once_schedule_spawns_the_agent_in_the_scheduled_tab_with_its_prompt() {
    let env = Env::new();
    env.write_fake_profile_with_prompt("fake-type", "type");
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let params = ScheduleCreateParams { agent_profile: Some("fake-type".into()), ..create(&project, "hello", When::Once(now() + 1_500)) };
    let made: Schedule = client.call(Request::ScheduleCreate(params)).into_result().unwrap();
    let run = wait_run(&mut client, made.id, 20, |_| true);
    assert_eq!(run.status, RunStatus::Started);
    let session_id = run.session_id.unwrap();
    let tabs = list_tabs(&mut client, &project);
    let tab = tabs.iter().find(|t| t.title == "Scheduled").expect("Scheduled tab");
    assert!(tab.layout.to_string().contains(&session_id.to_string()));
    assert_eq!(client.session(session_id).title.as_deref(), Some("⏰ hello"));
    client.attach(session_id);
    client.wait_output(session_id, "scheduled hello");
    let after: Vec<Schedule> = client
        .call(Request::ScheduleList(ScheduleListParams { project_id: Some(project.id) }))
        .into_result()
        .unwrap();
    assert_eq!((after[0].enabled, after[0].next_run_at), (false, None));
    assert_eq!(after[0].last_run.as_ref().map(|r| r.id), Some(run.id));
    client.stop();
}

#[test]
fn a_run_due_while_stopped_fires_once_inside_grace_and_is_missed_past_it() {
    let env = Env::new();
    env.write_fake_profile();
    let (mut daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let inside: Schedule = client
        .call(Request::ScheduleCreate(create(&project, "inside", When::Once(now() + 1_000))))
        .into_result()
        .unwrap();
    let late_params = ScheduleCreateParams { grace_min: 0, ..create(&project, "late", When::Once(now() + 1_000)) };
    let late: Schedule = client.call(Request::ScheduleCreate(late_params)).into_result().unwrap();
    client.stop();
    daemon.wait_exit();
    std::thread::sleep(std::time::Duration::from_millis(2_500));
    let (_daemon, mut client) = env.start();
    assert_eq!(wait_run(&mut client, inside.id, 20, |_| true).status, RunStatus::Started);
    assert_eq!(wait_run(&mut client, late.id, 20, |_| true).status, RunStatus::Missed);
    std::thread::sleep(std::time::Duration::from_millis(1_500));
    assert_eq!(runs(&mut client, inside.id).len(), 1, "fired twice");
    client.stop();
}

#[test]
fn run_now_ignores_busy_but_the_timer_skips_while_the_last_run_works() {
    let env = Env::new();
    env.write_fake_profile();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let made: Schedule = client
        .call(Request::ScheduleCreate(create(&project, "busy", When::Cron("* * * * *".into()))))
        .into_result()
        .unwrap();
    let first = run_now(&mut client, made.id);
    assert!(first.manual);
    client.wait_state(first.session_id.unwrap(), SessionState::Working);
    assert_eq!(run_now(&mut client, made.id).status, RunStatus::Started);
    let timed = wait_run(&mut client, made.id, 70, |r| !r.manual);
    assert_eq!(timed.status, RunStatus::SkippedBusy);
    client.stop();
}

#[test]
fn task_target_creates_a_card_and_runs_it_in_a_worktree() {
    let env = Env::new();
    env.write_fake_profile();
    init_repo(&env.repo());
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let params = ScheduleCreateParams { target: ScheduleTarget::Task, worktree: true, ..create(&project, "card", When::Once(FAR)) };
    let made: Schedule = client.call(Request::ScheduleCreate(params)).into_result().unwrap();
    let run = run_now(&mut client, made.id);
    assert_eq!(run.status, RunStatus::Started, "{:?}", run.error);
    let task = list_tasks(&mut client, &project).into_iter().find(|t| Some(t.id) == run.task_id).unwrap();
    assert!(task.title.starts_with("card · "));
    assert!(task.worktree);
    client.stop();
}

#[test]
fn a_command_schedule_types_into_a_shell_pane() {
    let env = Env::new();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let params = ScheduleCreateParams {
        action: ScheduleAction::Command,
        agent_profile: None,
        command: shell_line("echo sched-ok", "echo sched-ok").into(),
        ..create(&project, "echo", When::Once(FAR))
    };
    let made: Schedule = client.call(Request::ScheduleCreate(params)).into_result().unwrap();
    let run = run_now(&mut client, made.id);
    client.attach(run.session_id.unwrap());
    client.wait_output(run.session_id.unwrap(), "sched-ok");
    client.stop();
}

#[test]
fn a_missing_default_agent_records_a_failed_run() {
    let env = Env::new();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let params = ScheduleCreateParams { agent_profile: None, ..create(&project, "nobody", When::Once(now() + 1_000)) };
    let made: Schedule = client.call(Request::ScheduleCreate(params)).into_result().unwrap();
    let run = wait_run(&mut client, made.id, 20, |_| true);
    assert_eq!(run.status, RunStatus::Failed);
    assert!(run.error.unwrap().contains("default agent"));
    let notices = std::fs::read_to_string(env.notifications()).unwrap_or_default();
    assert!(notices.contains("⏰ nobody"), "{notices}");
    client.stop();
}

#[test]
fn an_archived_workspace_does_not_fire() {
    let env = Env::new();
    env.write_fake_profile();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let made: Schedule = client
        .call(Request::ScheduleCreate(create(&project, "quiet", When::Once(now() + 1_000))))
        .into_result()
        .unwrap();
    client.call(Request::ProjectArchive(ProjectRef { project_id: project.id })).into_result::<Project>().unwrap();
    std::thread::sleep(std::time::Duration::from_millis(2_500));
    assert!(runs(&mut client, made.id).is_empty());
    client.stop();
}
```

  Use the harness's real names (`list_tabs`, `list_tasks`, `shell_line`, `init_repo`, `client.attach`, `client.wait_output`, `env.notifications()`).
  The busy test needs the fake agent to stay `Working` after the prompt: check `write_fake_profile` and the fakeagent flags (`crates/*/src/bin/*fake*`) and choose the mode that keeps it working; do not drop the busy assertion.

- [ ] **Step 2: Run to see it fail**

Run: `cargo test -p mkrew-daemon --test daemon schedules`
Expected: the new tests FAIL (no runs; run now refused).

- [ ] **Step 3: Implement** (append to `server/schedule.rs`; add `use std::{sync::Arc, time::Duration};`, `use crate::notify::{Clicked, Notice, Notifier};`):

```rust
/// Longest sleep between checks: a sleeping Mac stops tokio's clock, so the wall clock decides.
const MAX_SLEEP: Duration = Duration::from_secs(30);
const COLS: u16 = 120;
const ROWS: u16 = 30;

/// The user-facing text of a refused daemon call.
fn reason(outcome: Outcome) -> String {
    match outcome {
        Outcome::Error(body) => body.message,
        Outcome::Result(_) => "unexpected reply".into(),
    }
}

fn response_reason(e: ResponseError) -> String {
    match e {
        ResponseError::Daemon(body) => body.message,
        other => other.to_string(),
    }
}

impl Daemon {
    pub(super) async fn run_schedules(self: Arc<Self>, notifier: Option<Arc<dyn Notifier>>) {
        let (clicked, mut clicks) = tokio::sync::mpsc::unbounded_channel::<Notice>();
        loop {
            self.fire_due(now_ms(), notifier.as_deref(), &clicked).await;
            let next = self.store().next_schedule_at().unwrap_or_else(|e| {
                tracing::error!("next schedule lookup failed: {e}");
                None
            });
            let wait = next.map_or(MAX_SLEEP, |at| {
                Duration::from_millis(u64::try_from(at - now_ms()).unwrap_or(0)).min(MAX_SLEEP)
            });
            tokio::select! {
                () = tokio::time::sleep(wait) => {}
                () = self.schedule_wake.notified() => {}
                Some(notice) = clicks.recv() => {
                    if let Some(session_id) = notice.session_id {
                        let _ = self.hub.events.send(Event::NotificationClicked(NotificationClickedEvent {
                            session_id,
                            project_id: notice.project_id,
                        }));
                    }
                }
            }
        }
    }

    async fn fire_due(&self, now: i64, notifier: Option<&dyn Notifier>, clicked: &Clicked) {
        let due = match self.store().due_schedules(now) {
            Ok(due) => due,
            Err(e) => return tracing::error!("due schedules lookup failed: {e}"),
        };
        for s in due {
            let Some(due_at) = s.next_run_at else { continue };
            match schedule::decide(now, due_at, s.grace_min) {
                schedule::Decision::Fire => {
                    self.fire(&s, due_at, false, notifier, clicked).await;
                }
                schedule::Decision::Missed => self.record(&ScheduleRun {
                    id: Ulid::new(),
                    schedule_id: s.id,
                    due_at,
                    at: now,
                    status: RunStatus::Missed,
                    manual: false,
                    session_id: None,
                    task_id: None,
                    error: None,
                }),
            }
            let next = schedule::next_due(&s.when, now_ms(), &Local);
            if let Err(e) = self.store().set_schedule_next(s.id, next, next.is_some()) {
                tracing::error!(schedule = %s.id, "schedule advance failed: {e}");
            }
            self.schedule_changed(s.project_id);
        }
    }

    pub(super) async fn schedule_run_now(&self, p: ScheduleRef) -> Outcome {
        let s = match self.store().schedule(p.id) {
            Ok(s) => s,
            Err(e) => return store_outcome::<()>(Err(e)),
        };
        let (unused, _) = tokio::sync::mpsc::unbounded_channel();
        let run = self.fire(&s, now_ms(), true, None, &unused).await;
        self.schedule_changed(s.project_id);
        ok(&run)
    }

    async fn fire(
        &self,
        s: &Schedule,
        due_at: i64,
        manual: bool,
        notifier: Option<&dyn Notifier>,
        clicked: &Clicked,
    ) -> ScheduleRun {
        let mut run = ScheduleRun {
            id: Ulid::new(),
            schedule_id: s.id,
            due_at,
            at: now_ms(),
            status: RunStatus::Started,
            manual,
            session_id: None,
            task_id: None,
            error: None,
        };
        if !manual && self.schedule_busy(s.id) {
            run.status = RunStatus::SkippedBusy;
        } else {
            match self.start_schedule(s).await {
                Ok((session, task)) => {
                    run.session_id = Some(session);
                    run.task_id = task;
                }
                Err(error) => {
                    run.status = RunStatus::Failed;
                    run.error = Some(error);
                }
            }
        }
        self.record(&run);
        if let Some(notifier) = notifier {
            self.notify_run(notifier, clicked, s, &run);
        }
        run
    }

    fn record(&self, run: &ScheduleRun) {
        if let Err(e) = self.store().add_schedule_run(run) {
            tracing::error!(schedule = %run.schedule_id, "schedule run not recorded: {e}");
        }
    }

    /// The newest started run's session is still starting, working or waiting for input.
    fn schedule_busy(&self, id: Ulid) -> bool {
        let store = self.store();
        let Ok(runs) = store.schedule_runs(id, 50) else { return false };
        let newest = runs.iter().find(|r| r.status == RunStatus::Started).and_then(|r| r.session_id);
        let Some(session) = newest else { return false };
        store.get_session(session).is_ok_and(|s| {
            matches!(s.state, SessionState::Starting | SessionState::Working | SessionState::NeedsInput)
        })
    }

    async fn start_schedule(&self, s: &Schedule) -> Result<(Ulid, Option<Ulid>), String> {
        let project = self.store().get_project(s.project_id).map_err(|e| e.to_string())?;
        match (s.action, s.target) {
            (ScheduleAction::Agent, ScheduleTarget::Task) => {
                let title = format!("{} · {}", s.name, Local::now().format("%Y-%m-%d %H:%M"));
                let task: Task = self
                    .task_create(TaskCreateParams {
                        project_id: project.id,
                        title,
                        prompt: s.prompt.clone(),
                        agent_profile: s.agent_profile.clone(),
                        position: None,
                        worktree: s.worktree,
                    })
                    .into_result()
                    .map_err(response_reason)?;
                let spawned: SessionSpawnResult = self
                    .task_run(TaskRunParams { task_id: task.id, cols: COLS, rows: ROWS })
                    .await
                    .into_result()
                    .map_err(response_reason)?;
                Ok((spawned.session_id, Some(task.id)))
            }
            (ScheduleAction::Agent, ScheduleTarget::Session) => {
                let id = s.agent_profile.clone().or_else(|| project.default_agent.clone()).ok_or_else(|| {
                    "the workspace has no default agent; pick an agent for this schedule".to_string()
                })?;
                self.check_profile_kind(&id, mkrew_core::ProfileKind::Agent).map_err(reason)?;
                let mut profile = self.load_profile(&id).map_err(reason)?;
                let typed = super::deliver_prompt(&mut profile, &s.prompt);
                Ok((self.start_in_schedule_tab(project, profile, s, typed)?, None))
            }
            (ScheduleAction::Command, _) => {
                let id = project.default_shell.clone().unwrap_or_else(|| "shell".into());
                let profile = self.load_profile(&id).map_err(reason)?;
                let program = crate::launch::program(&profile);
                let typed = Some(mkrew_core::run::typed_line(&program, &s.command, false));
                Ok((self.start_in_schedule_tab(project, profile, s, typed)?, None))
            }
        }
    }

    /// Starts the session and adds it as a pane of the workspace's "Scheduled" tab.
    fn start_in_schedule_tab(
        &self,
        project: Project,
        profile: mkrew_core::AgentProfile,
        s: &Schedule,
        typed: Option<String>,
    ) -> Result<Ulid, String> {
        let project_id = project.id;
        let session = self
            .start_session(super::Start {
                project,
                profile,
                task_id: None,
                title: Some(format!("⏰ {}", s.name)),
                color: None,
                pinned: false,
                position: 0.0,
                cols: COLS,
                rows: ROWS,
                typed,
                native_session_id: None,
                dir: None,
                banner: None,
                env: Vec::new(),
                plan_path: None,
            })
            .map_err(reason)?;
        let tab = {
            let store = self.store();
            let existing = store
                .list_tabs(project_id)
                .map_err(|e| e.to_string())?
                .into_iter()
                .find(|t| t.title == schedule::TAB_TITLE);
            let tab = match existing {
                Some(tab) => tab,
                None => store.create_tab(project_id, schedule::TAB_TITLE, None).map_err(|e| e.to_string())?,
            };
            let mut sessions = crate::tabs::layout_sessions(&tab.layout);
            sessions.push(session);
            store.set_tab_layout(tab.id, &mkrew_core::run::layout(&sessions)).map_err(|e| e.to_string())?
        };
        let _ = self.hub.events.send(Event::TabUpdated(tab));
        Ok(session)
    }

    fn notify_run(&self, notifier: &dyn Notifier, clicked: &Clicked, s: &Schedule, run: &ScheduleRun) {
        let settings = self.settings.current().notify;
        if !settings.schedules {
            return;
        }
        let body = match (run.status, &run.error) {
            (RunStatus::Started, _) => "Started".to_string(),
            (RunStatus::Failed, Some(error)) => format!("Failed: {error}"),
            _ => return,
        };
        let notice = Notice {
            session_id: run.session_id,
            project_id: s.project_id,
            title: format!("⏰ {}", s.name),
            body,
            sound: settings.sound,
            machine: None,
        };
        notifier.show(notice, clicked.clone());
    }
}
```

  Match the real `Start` fields, `create_tab` and `set_tab_layout` signatures (adapt the `.map_err`s), and copy `session_spawn`'s `color`/`pinned`/`position` values (:607-660) if they differ from the ones above. Run now passes `notifier: None` (the user just clicked).
  `serve`:

```rust
let schedule_notifier = notifier.clone();
let notifications =
    notifier.map(|n| notify::start(Arc::clone(&self.hub), Arc::clone(&self.settings), n));
// … unchanged …
self.resume_sessions().await;
self.autostart_runs().await;
let schedules = tokio::spawn(Arc::clone(&self).run_schedules(schedule_notifier));
Arc::clone(&self).accept(listener).await;
schedules.abort();
```

  Dispatch: `Request::ScheduleRunNow(p) => (self.schedule_run_now(p).await, After::Continue),`.
  `deliver_prompt` (moved from `task_run`, which now calls it):

```rust
/// How a prompt reaches a new agent by its profile's `prompt` mode (§6): an extra argument, or
/// text typed once the agent is ready.
pub(super) fn deliver_prompt(profile: &mut mkrew_core::AgentProfile, prompt: &str) -> Option<String> {
    if prompt.is_empty() {
        return None;
    }
    match profile.prompt_mode {
        PromptMode::Arg => {
            profile.args.push(prompt.to_string());
            None
        }
        PromptMode::Type => Some(format!("{prompt}\r")),
        PromptMode::None => None,
    }
}
```

  Settings test:

```rust
#[test]
fn schedule_notices_default_on_and_parse() {
    assert!(settings("").notify.schedules);
    assert!(!settings("[notify]\nschedules = false\n").notify.schedules);
}
```

- [ ] **Step 4: Run tests**

Run: `cargo test -p mkrew-daemon --test daemon schedules`, `cargo test -p mkrew-daemon --test daemon task_runs`, `cargo test -p mkrew-daemon --lib notify`, `cargo test -p mkrew-core settings`, `cargo test -p mkrew-ui machine_notify`, `cargo clippy -p mkrew-daemon -p mkrew-core -p mkrew-ui --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/mkrew-daemon crates/mkrew-core/src/settings.rs crates/mkrew-ui/src/machine_notify.rs
git -c user.email=tungnv975@gmail.com commit -m "feat(daemon): scheduler loop fires schedules with grace and busy skip"
```

---

### Task 7: CLI - `mk schedule`

**Files:**
- Create: `crates/mkrew-cli/src/schedule.rs`
- Modify: `crates/mkrew-cli/src/main.rs` (`mod schedule;`; `/// Timed agent prompts and commands (ADR 0127). Schedule { #[command(subcommand)] command: schedule::ScheduleCommand }` in `enum Command` :33-122; dispatch in `run()` :304-433 like `Command::Task` :356-368)
- Modify: `crates/mkrew-cli/src/session.rs` (move `current_project`, `session_id`, `cwd` here from `comment.rs:57-98` as `pub fn`; `resolve_project` :20 also matches a folder path)
- Modify: `crates/mkrew-cli/src/comment.rs` (call `session::current_project`)
- Modify: `crates/mkrew-cli/tests/cli.rs`

**Interfaces:**
- Consumes: Task 2 requests; `mkrew_core::schedule::{parse_at, preset_cron, parse_hhmm, parse_weekday, describe, Preset}`; `project::connect(&paths)` (`project.rs:16-21`).
- Produces: `schedule::{Every, WhenArgs, ScheduleCommand, when_from, run}`.

- [ ] **Step 1: Write the failing tests.** Unit tests in `schedule.rs`:

```rust
#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;

    fn every(e: Every, time: Option<&str>, day: Option<&str>) -> WhenArgs {
        WhenArgs { every: Some(e), time: time.map(Into::into), day: day.map(Into::into), ..Default::default() }
    }

    #[test]
    fn every_with_time_and_day_becomes_cron() {
        let w = |a: WhenArgs| when_from(&a, 0).unwrap();
        assert_eq!(w(every(Every::Weekdays, Some("08:30"), None)), Some(When::Cron("30 8 * * 1-5".into())));
        assert_eq!(w(every(Every::Daily, None, None)), Some(When::Cron("0 9 * * *".into())));
        assert_eq!(w(every(Every::Hourly, Some("10:45"), None)), Some(When::Cron("45 * * * *".into())));
        assert_eq!(w(every(Every::Weekly, Some("07:00"), Some("fri"))), Some(When::Cron("0 7 * * 5".into())));
        let cron = WhenArgs { cron: Some("*/5 * * * *".into()), ..Default::default() };
        assert_eq!(w(cron), Some(When::Cron("*/5 * * * *".into())));
        assert_eq!(w(WhenArgs::default()), None);
    }

    #[test]
    fn bad_time_day_or_at_is_an_error() {
        assert!(when_from(&every(Every::Daily, Some("25:00"), None), 0).is_err());
        assert!(when_from(&every(Every::Weekly, None, Some("someday")), 0).is_err());
        let at = WhenArgs { at: Some("not a time".into()), ..Default::default() };
        assert!(when_from(&at, 0).is_err());
    }

    #[test]
    fn flags_that_exclude_each_other_are_refused() {
        let parse = |args: &[&str]| crate::Cli::try_parse_from(args);
        let base = ["mk", "schedule", "add", "p", "--name", "n"];
        let with = |more: &[&str]| [base.as_slice(), more].concat();
        assert!(parse(&with(&["--at", "09:00", "--cron", "* * * * *", "--prompt", "x"])).is_err());
        assert!(parse(&with(&["--at", "09:00", "--prompt", "x", "--command", "y"])).is_err());
        assert!(parse(&with(&["--at", "09:00", "--command", "y", "--task"])).is_err());
        assert!(parse(&with(&["--at", "09:00", "--prompt", "x", "--worktree"])).is_err());
        assert!(parse(&with(&["--prompt", "x"])).is_err(), "a time is required");
        assert!(parse(&with(&["--every", "daily", "--prompt", "x", "--task", "--worktree"])).is_ok());
    }
}
```

  Integration test in `tests/cli.rs`:

```rust
#[test]
fn schedule_add_list_edit_run_and_rm() {
    let env = Env::new();
    let repo = env.dir.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    env.ok(&["daemon", "start"]);
    env.ok(&["project", "add", repo.to_str().unwrap(), "--name", "demo"]);
    let id = env
        .ok(&["schedule", "add", "demo", "--name", "nightly", "--every", "daily", "--time", "02:00", "--command", "echo hi"])
        .trim()
        .to_string();
    let list = env.ok(&["schedule", "list", "--project", "demo"]);
    assert!(list.contains("nightly") && list.contains("Daily 02:00") && list.contains(&id), "{list}");
    let json: serde_json::Value = serde_json::from_str(&env.ok(&["schedule", "list", "--json"])).unwrap();
    assert_eq!(json[0]["when"]["cron"], "0 2 * * *");
    env.ok(&["schedule", "edit", &id, "--disable"]);
    assert!(env.ok(&["schedule", "list"]).contains("off"));
    let session = env.ok(&["schedule", "run", &id]);
    assert!(!session.trim().is_empty());
    assert!(env.ok(&["schedule", "runs", &id]).contains("started"));
    env.ok(&["schedule", "rm", &id]);
    assert!(!env.mk(&["schedule", "rm", &id]).status.success());
    let past = env.mk(&["schedule", "add", "demo", "--name", "x", "--at", "2000-01-01 09:00", "--prompt", "p"]);
    assert!(!past.status.success());
    let by_path = env.ok(&["schedule", "list", "--project", repo.to_str().unwrap()]);
    assert!(by_path.contains("no schedules"), "{by_path}");
}
```

- [ ] **Step 2: Run to see it fail**

Run: `cargo test -p mkrew-cli schedule`
Expected: compile errors.

- [ ] **Step 3: Implement** `crates/mkrew-cli/src/schedule.rs`:

```rust
//! `mk schedule …` (SPEC §9, ADR 0127).

use anyhow::{Context, bail};
use chrono::{Local, TimeZone, Weekday};
use mkrew_core::schedule::{self, Preset};
use mkrew_protocol::*;
use ulid::Ulid;

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Every {
    Hourly,
    Daily,
    Weekdays,
    Weekly,
}

#[derive(clap::Args, Debug, Clone, Default, PartialEq, Eq)]
#[group(id = "when", multiple = false)]
pub struct WhenArgs {
    /// Once: "YYYY-MM-DD HH:MM", or "HH:MM" = the next time the clock shows it.
    #[arg(long)]
    pub at: Option<String>,
    /// Repeat on a preset.
    #[arg(long, value_enum)]
    pub every: Option<Every>,
    /// Time of day for --every (default 09:00; hourly uses its minute).
    #[arg(long, requires = "every")]
    pub time: Option<String>,
    /// Weekday for --every weekly (default mon).
    #[arg(long, requires = "every")]
    pub day: Option<String>,
    /// Repeat on a 5-field cron in local time.
    #[arg(long)]
    pub cron: Option<String>,
}

#[derive(clap::Subcommand, Debug)]
pub enum ScheduleCommand {
    /// Add a schedule to a workspace; prints its id.
    #[command(group(clap::ArgGroup::new("what").required(true).args(["prompt", "command"])))]
    #[command(group(clap::ArgGroup::new("time_given").required(true).args(["at", "every", "cron"])))]
    Add {
        project: String,
        #[arg(long)]
        name: String,
        #[command(flatten)]
        when: WhenArgs,
        #[arg(long)]
        prompt: Option<String>,
        /// Agent profile; default = the workspace's default agent.
        #[arg(long, requires = "prompt")]
        agent: Option<String>,
        /// Run as a board task.
        #[arg(long, requires = "prompt")]
        task: bool,
        #[arg(long, requires = "task")]
        worktree: bool,
        #[arg(long)]
        command: Option<String>,
        #[arg(long, default_value_t = DEFAULT_GRACE_MIN)]
        grace: u32,
        #[arg(long)]
        disabled: bool,
        #[arg(long)]
        json: bool,
    },
    /// List schedules (all workspaces, or one).
    List {
        #[arg(long)]
        project: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Change a schedule; `--agent default` uses the workspace's default agent.
    Edit {
        id: Ulid,
        #[arg(long)]
        name: Option<String>,
        #[command(flatten)]
        when: WhenArgs,
        #[arg(long, conflicts_with = "command")]
        prompt: Option<String>,
        #[arg(long)]
        agent: Option<String>,
        #[arg(long)]
        command: Option<String>,
        #[arg(long)]
        grace: Option<u32>,
        #[arg(long, conflicts_with = "disable")]
        enable: bool,
        #[arg(long)]
        disable: bool,
    },
    /// Delete a schedule and its runs.
    Rm { id: Ulid },
    /// Run a schedule now; prints the session id.
    Run { id: Ulid },
    /// Show a schedule's runs, newest first.
    Runs {
        id: Ulid,
        #[arg(long, default_value_t = DEFAULT_RUNS_LIMIT)]
        limit: u32,
        #[arg(long)]
        json: bool,
    },
}

pub fn when_from(args: &WhenArgs, now: i64) -> anyhow::Result<Option<When>> {
    when_in(args, now, &Local)
}

fn when_in<Tz: TimeZone>(args: &WhenArgs, now: i64, tz: &Tz) -> anyhow::Result<Option<When>> {
    if let Some(at) = &args.at {
        return Ok(Some(When::Once(schedule::parse_at(at, now, tz)?)));
    }
    if let Some(cron) = &args.cron {
        return Ok(Some(When::Cron(cron.trim().to_string())));
    }
    let Some(every) = args.every else { return Ok(None) };
    let (hour, minute) = match &args.time {
        Some(t) => schedule::parse_hhmm(t).with_context(|| format!("not a time: {t} (use HH:MM)"))?,
        None => (9, 0),
    };
    let day = match &args.day {
        Some(d) => schedule::parse_weekday(d).with_context(|| format!("not a weekday: {d}"))?,
        None => Weekday::Mon,
    };
    let preset = match every {
        Every::Hourly => Preset::Hourly,
        Every::Daily => Preset::Daily,
        Every::Weekdays => Preset::Weekdays,
        Every::Weekly => Preset::Weekly,
    };
    Ok(Some(When::Cron(schedule::preset_cron(preset, hour, minute, day))))
}
```

  The `--at "not a time"` unit test passes because `parse_at` fails before the clock matters.
  Handlers, one `pub fn` each taking the client type `project::connect` returns (look it up) and returning `anyhow::Result<()>`; dispatch from `main.rs` with `let mut client = project::connect(&paths)?;` as `Command::Task` does:
  - `add`: `session::current_project(client, Some(project))`; `when_from(..)?.context("give --at, --every or --cron")?`; `ScheduleCreate` with `action` from `prompt`/`command`, `target: if task { Task } else { Session }`, `enabled: !disabled`; print the id, or the pretty JSON with `--json`.
  - `list`: `ScheduleList { project_id }` (resolved via `current_project` only when `--project` is given); `--json` → `serde_json::to_string_pretty`; else per row `format!("{:<24}  {:<20}  {:<16}  {:<12}  {}", name, schedule::describe(&s.when, &Local), next, last, s.id)` where `next` is `Local.timestamp_millis_opt(n).single()` formatted `%Y-%m-%d %H:%M`, or `off`; `last` is `started`, `missed`, `skipped_busy`, `failed` or `-`. Empty: `no schedules; add one with mk schedule add <project> --name N --at HH:MM --prompt "..."`.
  - `edit`: `ScheduleUpdateParams`; `when` only when one of the time flags was given; `--agent default` → `Some(None)`, other → `Some(Some(x))`; `--prompt` also sets `action: Some(Agent)`, `--command` sets `action: Some(Command)`; `--enable`/`--disable` → `enabled`; print `updated <id>`.
  - `rm`: `ScheduleDelete`; print `removed <id>`.
  - `run`: `ScheduleRunNow`; `Started` → print the session id; `Failed` → `bail!("{}", run.error.unwrap_or_default())`.
  - `runs`: rows `"{at}  {status:<12}  {manual}  {session}  {error}"` (`at` local `%Y-%m-%d %H:%M`, `manual` = `manual` or `-`, session id or `-`); `--json` supported.
  `session.rs`: move the three helpers unchanged and make them `pub`; in `resolve_project` add a match on the folder: `dunce::canonicalize(key).ok().is_some_and(|p| std::path::Path::new(&project.path) == p)` (adapt to the `path` field's type).

- [ ] **Step 4: Run tests**

Run: `cargo test -p mkrew-cli schedule`, `cargo test -p mkrew-cli --test cli schedule_add_list_edit_run_and_rm`, `cargo test -p mkrew-cli --test cli comment`, `cargo clippy -p mkrew-cli --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/mkrew-cli
git -c user.email=tungnv975@gmail.com commit -m "feat(cli): mk schedule add/list/edit/rm/run/runs"
```

---

### Task 8: UI - Schedules tab of the right panel

Load skill `mkrew-ui-design` before writing UI code.

**Files:**
- Create: `crates/mkrew-ui/src/schedules.rs` (pure; `pub mod schedules;` in `lib.rs`)
- Create: `crates/mkrew-ui/src/shell/schedules.rs` (`impl Shell`; `mod schedules;` in `shell.rs`)
- Modify (from the code survey):

| File:line | Change |
|---|---|
| `mkrew-ui/src/inspector.rs:34-76` | `PanelTab::Schedules`; `from_mode`/`mode` arms; add the mode to `the_right_panel_round_trips_through_its_saved_mode` |
| `mkrew-core/src/settings.rs:366-388, 46, 521, 1437-1463` | `RightPanelMode::Schedules` (`"schedules"`), doc lines, `right_panel_parses_defaults_to_hidden_and_round_trips` |
| `mkrew-ui/src/shell/inspector.rs:355-386` | tab row adds `PanelTab::Schedules => ("Schedules", Icon::Clock, self.keymap.label(Command::ShowSchedules))` |
| `shell/inspector.rs:388-447` | body arm `PanelTab::Schedules => self.render_schedules_panel(project_id, now, theme, window, cx)` |
| `shell/inspector.rs:36-146` | `show_schedules_panel` beside `show_git_panel`; `panel_changed` refreshes schedules when the tab comes on screen (as `refresh_git` at :116-122) |
| `shell/focus.rs:158-179` | `schedules_shown(host)` like `git_panel_shown` |
| `shell/workspace.rs:91-96, 540-545` | refresh schedules on activate/show while the tab is shown |
| `redraw.rs:41-116` | replace the Task 2 `false` with "this workspace is shown with the Schedules tab" in the shape `event_needs_redraw` uses |
| `keymap.rs` | `Command::ShowSchedules` in the enum (:158-184), `all()` after `ShowGitPanel` (:418), `name()` `"show_schedules"` (:564), `mac_keys()` `"ctrl-cmd-6"` (:693), `pc_keys()` `"ctrl-shift-6"` (:831), test `assert_eq!(bound("ctrl-shift-6"), Some(Command::ShowSchedules));` (:~1842) |
| `palette.rs:693, 796-806` | title `"Workspace: Schedules"`; available when `context.workspace` |
| `shell/sessions.rs:543` | `Command::ShowSchedules => self.show_schedules_panel(window, cx),` |
| `shell/connection.rs:1360-1490` | `if let Event::ScheduleChanged(e) = event { self.schedules_event(e.project_id, window, cx); }` |
| `main.rs:853/868/998`, `shell/connection.rs:337/535/913` | field `schedules: HashMap<Ulid, SchedulesView>`; init; clear on reconnect beside `git_summaries.clear()` |

**Interfaces:**
- Consumes: Task 2 types/requests; `mkrew_core::schedule::describe`; `git_history::age(at, now) -> String`; widgets (`shell/widgets.rs`) `toggle` :1318, `list_row` :1415, `row_action` :663, `status_dot` :1937, `meta_line` :1219, `empty_state` :41, `message` :29, `section_title` :936, `tooltip` :2012, `quiet_button` :367, `menu_panel` :1303, `menu_item` :1284, `primary_button` :1564; `Shell::show_session_here(project_id, session, window, cx)` (`shell/window_mode.rs:378`); delete confirmation `window.prompt(PromptLevel::Critical, .., &task_dialog::DELETE_ANSWERS, cx)` + `task_dialog::confirms_delete` (as `shell/db_connect.rs:414-472`).
- Produces:

```rust
// schedules.rs
pub struct SchedulesView { pub project_id: Ulid, pub list: Option<Result<Vec<Schedule>, String>>, pub expanded: Option<Ulid>, pub runs: Vec<ScheduleRun> }
impl SchedulesView { pub fn new(Ulid) -> Self; pub fn loaded(&mut self, Result<Vec<Schedule>, String>); pub fn toggle_expanded(&mut self, Ulid) -> bool; }
pub fn until(at: i64, now: i64) -> String;
pub fn status_word(RunStatus) -> &'static str;
#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum Tone { Good, Warn, Bad }
pub fn status_tone(RunStatus) -> Tone;
pub fn subtitle(s: &Schedule, now: i64) -> String;
// shell/schedules.rs (impl Shell)
pub(crate) fn show_schedules_panel(&mut self, window: &mut Window, cx: &mut Context<'_, Self>);
pub(crate) fn refresh_schedules(&mut self, project_id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>);
pub(crate) fn schedules_event(&mut self, project_id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>);
pub(crate) fn render_schedules_panel(&self, project_id: Ulid, now: i64, theme: &Theme, window: &mut Window, cx: &mut Context<'_, Self>) -> AnyElement;
```

- [ ] **Step 1: Write the failing tests** (in `schedules.rs`):

```rust
#[cfg(test)]
mod tests {
    use mkrew_protocol::{RunStatus, Schedule, ScheduleAction, ScheduleTarget, When};
    use ulid::Ulid;

    use super::*;

    #[test]
    fn until_uses_one_unit_and_rounds_up_minutes() {
        assert_eq!(until(1_000, 1_000), "now");
        assert_eq!(until(0, 5_000), "now");
        assert_eq!(until(59_000, 0), "in 1m");
        assert_eq!(until(5 * 60_000, 0), "in 5m");
        assert_eq!(until(3 * 3_600_000, 0), "in 3h");
        assert_eq!(until(2 * 86_400_000, 0), "in 2d");
    }

    #[test]
    fn statuses_have_words_and_tones() {
        assert_eq!(status_word(RunStatus::SkippedBusy), "skipped");
        assert_eq!(status_tone(RunStatus::Started), Tone::Good);
        assert_eq!(status_tone(RunStatus::Missed), Tone::Warn);
        assert_eq!(status_tone(RunStatus::SkippedBusy), Tone::Warn);
        assert_eq!(status_tone(RunStatus::Failed), Tone::Bad);
    }

    #[test]
    fn expanding_one_row_closes_the_other_and_a_deleted_row_collapses() {
        let mut view = SchedulesView::new(Ulid::new());
        let (a, b) = (Ulid::new(), Ulid::new());
        assert!(view.toggle_expanded(a));
        assert!(view.toggle_expanded(b));
        assert_eq!(view.expanded, Some(b));
        assert!(!view.toggle_expanded(b));
        assert_eq!(view.expanded, None);
        view.toggle_expanded(a);
        view.loaded(Ok(Vec::new()));
        assert_eq!(view.expanded, None);
    }

    #[test]
    fn subtitle_names_when_who_and_next() {
        let s = Schedule {
            id: Ulid::new(),
            project_id: Ulid::new(),
            name: "n".into(),
            enabled: true,
            action: ScheduleAction::Agent,
            agent_profile: Some("omp".into()),
            prompt: "p".into(),
            command: String::new(),
            target: ScheduleTarget::Session,
            worktree: false,
            when: When::Cron("0 9 * * 1-5".into()),
            grace_min: 60,
            next_run_at: Some(3 * 3_600_000),
            created_at: 0,
            updated_at: 0,
            last_run: None,
        };
        assert_eq!(subtitle(&s, 0), "Weekdays 09:00 · omp · in 3h");
        let off = Schedule { next_run_at: None, agent_profile: None, ..s.clone() };
        assert_eq!(subtitle(&off, 0), "Weekdays 09:00 · default agent · off");
        let cmd = Schedule { action: ScheduleAction::Command, ..s };
        assert_eq!(subtitle(&cmd, 0), "Weekdays 09:00 · command · in 3h");
    }
}
```

- [ ] **Step 2: Run to see it fail**

Run: `cargo test -p mkrew-ui schedules` and `cargo test -p mkrew-core settings`
Expected: compile errors.

- [ ] **Step 3: Implement the pure model**

```rust
//! The Schedules tab of the right panel (SPEC §10, ADR 0127): the parts without GPUI.

use mkrew_protocol::{RunStatus, Schedule, ScheduleAction, ScheduleRun};
use ulid::Ulid;

pub struct SchedulesView {
    pub project_id: Ulid,
    /// `None` = loading.
    pub list: Option<Result<Vec<Schedule>, String>>,
    pub expanded: Option<Ulid>,
    /// Runs of the expanded schedule, newest first.
    pub runs: Vec<ScheduleRun>,
}

impl SchedulesView {
    pub fn new(project_id: Ulid) -> Self {
        Self { project_id, list: None, expanded: None, runs: Vec::new() }
    }

    pub fn loaded(&mut self, list: Result<Vec<Schedule>, String>) {
        let gone = match (&list, self.expanded) {
            (Ok(all), Some(open)) => !all.iter().any(|s| s.id == open),
            _ => false,
        };
        if gone {
            self.expanded = None;
            self.runs.clear();
        }
        self.list = Some(list);
    }

    /// Expands `id` (closing another) or collapses it; `true` = now expanded (fetch its runs).
    pub fn toggle_expanded(&mut self, id: Ulid) -> bool {
        self.runs.clear();
        self.expanded = (self.expanded != Some(id)).then_some(id);
        self.expanded.is_some()
    }
}

/// `in 5m`, `in 3h`, `in 2d`; `now` when due.
pub fn until(at: i64, now: i64) -> String {
    let ms = at - now;
    if ms <= 0 {
        return "now".into();
    }
    let minutes = (ms + 59_999) / 60_000;
    match minutes {
        m if m < 60 => format!("in {m}m"),
        m if m < 48 * 60 => format!("in {}h", m / 60),
        m => format!("in {}d", m / (24 * 60)),
    }
}

pub fn status_word(status: RunStatus) -> &'static str {
    match status {
        RunStatus::Started => "started",
        RunStatus::Missed => "missed",
        RunStatus::SkippedBusy => "skipped",
        RunStatus::Failed => "failed",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Good,
    Warn,
    Bad,
}

pub fn status_tone(status: RunStatus) -> Tone {
    match status {
        RunStatus::Started => Tone::Good,
        RunStatus::Missed | RunStatus::SkippedBusy => Tone::Warn,
        RunStatus::Failed => Tone::Bad,
    }
}

/// `Weekdays 09:00 · omp · in 14h`.
pub fn subtitle(s: &Schedule, now: i64) -> String {
    let who = match s.action {
        ScheduleAction::Command => "command",
        ScheduleAction::Agent => s.agent_profile.as_deref().unwrap_or("default agent"),
    };
    let next = s.next_run_at.map_or_else(|| "off".to_string(), |at| until(at, now));
    format!("{} · {who} · {next}", mkrew_core::schedule::describe(&s.when, &chrono::Local))
}
```

  Note: `until(3 * 3_600_000, 0)` → 180 min → `in 3h` ✓; `subtitle` uses `Local` for `describe`, and the test's cron is a preset so the text does not depend on the zone.

- [ ] **Step 4: Implement `shell/schedules.rs`** following `shell/files.rs:99-161` (request + `Shell::answer`) and `shell/git_render.rs:10` (render):
  - `show_schedules_panel`: same body as `show_git_panel` with `PanelTab::Schedules`.
  - `refresh_schedules`: `self.schedules.entry(project_id).or_insert_with(|| SchedulesView::new(project_id))`; `connection.call::<Vec<Schedule>>(Request::ScheduleList(ScheduleListParams { project_id: Some(project_id) }))`; in the answer `view.loaded(result.map_err(|e| format!("{e:#}")))`; when `view.expanded` is set, fetch `ScheduleRuns { id, limit: 10 }` into `view.runs`; `cx.notify()`.
  - `schedules_event(project_id)`: when a host shows that workspace with the Schedules tab (`schedules_shown`), refresh; else `self.schedules.remove(&project_id)` so it reloads when shown.
  - `render_schedules_panel`, sizes and colors from `theme.rs`:
    - header row: `section_title("Schedules")`, right-aligned; Task 9 adds its **+ New** button here.
    - loading: `message(theme, None, "Loading schedules…".into(), None)`; error: `message` with the text.
    - empty: `empty_state` with title "No schedules yet" and line "Run an agent prompt or a command at a set time."; Task 9 adds its **New schedule** button.
    - one `list_row` per schedule: `toggle(..., s.enabled, true, theme)` → `ScheduleUpdate { enabled: Some(!s.enabled) }` (then refresh); the name; `meta_line(subtitle(s, now))`; with `last_run`: `status_dot` colored by `status_tone` (`theme.success` / `theme.warning` / `theme.error`, the real token names in `theme.rs`) and `"{status_word} {git_history::age(run.at, now)}"`; on hover `row_action` **▶ Run now** (`Icon::Play`, tooltip "Run now") → `ScheduleRunNow` (a `Failed` reply shows a toast with its error) and **⋯** (`Icon::Ellipsis`) opening a `menu_panel` with **Delete** (confirmation, then `ScheduleDelete`); Task 9 adds **Edit** to it.
    - a click on the row toggles expansion and fetches runs; the expanded block lists `view.runs`: local `%d/%m %H:%M`, the status dot and word, `manual` mark, error text in `text_dim`, and **Open** (`quiet_button`) when `session_id` is set → `self.show_session_here(project_id, session_id, window, cx)`.
  - Relative times: the `STATUS_TICK` loop (`shell/connection.rs:118-135`) re-renders; check that it calls `cx.notify()` when nothing else changed; if not, add a once-a-minute notify while any host shows a Schedules tab.

- [ ] **Step 5: Run tests and clippy**

Run: `cargo test -p mkrew-ui schedules inspector keymap palette redraw`, `cargo test -p mkrew-core settings`, `cargo clippy -p mkrew-ui -p mkrew-core --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 6: Commit**

```bash
git add crates/mkrew-ui crates/mkrew-core/src/settings.rs
git -c user.email=tungnv975@gmail.com commit -m "feat(ui): Schedules tab in the right panel"
```

---

### Task 9: UI - create / edit schedule dialog

**Files:**
- Create: `crates/mkrew-ui/src/schedule_dialog.rs` (pure; `pub mod schedule_dialog;` in `lib.rs`)
- Create: `crates/mkrew-ui/src/shell/schedule_dialog.rs` (`impl Shell`; `mod schedule_dialog;` in `shell.rs`)
- Modify: `main.rs` (`schedule_dialog: Option<ScheduleDialog>`), `shell/connection.rs:447` (init `None`), `shell/focus.rs:8-34` (`modal_open` includes it), `shell/space_render.rs:253-258` (render slot), `shell/schedules.rs` (**+ New** in the header, **New schedule** in the empty state, **Edit** in the ⋯ menu)

**Interfaces:**
- Consumes: `text_box::{Input, TextBox}`; `workspace_menu::{Agents, agent_choices}` and the agent picker of `shell/task_dialog.rs` (`render_task_dialog` :249, fetch of `agent.profiles` when it opens); widgets `segmented` :716, `segment` :728, `caret_field` :1086, `dropdown_trigger` :1360, `error_note` :1587, `dialog_frame` :1610, `dialog_body` :1518, `dialog_foot` :1531, `dialog_close` :1512, `floating_panel` :1477, `primary_button` :1564, `secondary_button` :344, `disabled_button` :378, `meta_line` :1219; `task_dialog::dialog_key`, `DialogKey`; shell helpers used by `shell/db_connect.rs` (`dialog_nav`, `dialog_control_focused`, `copy_selection`, `modal_shade`, `dialog_serial`, `dialog_focus`, `dialog_guard`, `typing`, `connected_or_toast`); `mkrew_core::schedule::{check, validate, upcoming, preset_cron, read_preset, parse_hhmm, Preset}`.
- Produces:

```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum Field { Name, Prompt, Command, Date, Time, Cron, Grace }
#[derive(Debug, Clone, Copy, PartialEq, Eq)] pub enum Repeat { Once, Preset(Preset), Custom }
pub struct ScheduleDialog { pub editing: Option<Ulid>, pub project_id: Ulid, pub action: ScheduleAction, pub target: ScheduleTarget,
    pub worktree: bool, pub agent: Option<String>, pub agents: Agents, pub repeat: Repeat, pub day: Weekday, pub enabled: bool,
    pub advanced: bool, pub focus: Field, pub busy: bool, pub error: Option<String>, /* private inputs */ }
impl ScheduleDialog {
    pub fn new<Tz: TimeZone>(project_id: Ulid, now: i64, tz: &Tz) -> Self;
    pub fn edit<Tz: TimeZone>(s: &Schedule, tz: &Tz) -> Self;
    pub fn visible(&self) -> Vec<Field>;
    pub fn input(&self, f: Field) -> &Input;  pub fn input_mut(&mut self, f: Field) -> &mut Input;  // Prompt → the TextBox's input
    pub fn prompt_mut(&mut self) -> &mut TextBox;
    pub fn when<Tz: TimeZone>(&self, tz: &Tz) -> Result<When, String>;
    pub fn upcoming<Tz: TimeZone>(&self, now: i64, tz: &Tz) -> Result<Vec<i64>, String>;
    pub fn build<Tz: TimeZone>(&self, now: i64, tz: &Tz) -> Result<Schedule, String>;
    pub fn create_params(s: Schedule) -> ScheduleCreateParams;
    pub fn update_params(s: Schedule) -> ScheduleUpdateParams;
    // insert, click, step, at_edge, enter, begin, failed: the db_connect::ConnectDialog contract (:271-330)
}
```

- [ ] **Step 1: Write the failing tests** (in `schedule_dialog.rs`; a `FixedOffset` zone keeps `mkrew-ui` free of `chrono-tz`):

```rust
#[cfg(test)]
mod tests {
    use chrono::{FixedOffset, NaiveDate, TimeZone, Weekday};
    use mkrew_core::schedule::Preset;
    use mkrew_protocol::{Schedule, ScheduleAction, When};
    use ulid::Ulid;

    use super::*;
    use crate::text_box::{Input, TextBox};

    fn tz() -> FixedOffset {
        FixedOffset::east_opt(3600).unwrap()
    }

    fn at(d: u32, h: u32, m: u32) -> i64 {
        let naive = NaiveDate::from_ymd_opt(2026, 12, d).unwrap().and_hms_opt(h, m, 0).unwrap();
        tz().from_local_datetime(&naive).unwrap().timestamp_millis()
    }

    fn set(d: &mut ScheduleDialog, f: Field, text: &str) {
        *d.input_mut(f) = Input::from(text);
    }

    #[test]
    fn a_new_dialog_defaults_to_tomorrow_nine_once() {
        let d = ScheduleDialog::new(Ulid::new(), at(18, 10, 0), &tz());
        assert_eq!(d.when(&tz()), Ok(When::Once(at(19, 9, 0))));
        assert_eq!(d.visible(), [Field::Name, Field::Prompt, Field::Date, Field::Time]);
    }

    #[test]
    fn fields_follow_the_choices() {
        let mut d = ScheduleDialog::new(Ulid::new(), at(18, 10, 0), &tz());
        d.action = ScheduleAction::Command;
        d.repeat = Repeat::Preset(Preset::Weekdays);
        assert_eq!(d.visible(), [Field::Name, Field::Command, Field::Time]);
        d.repeat = Repeat::Custom;
        d.advanced = true;
        assert_eq!(d.visible(), [Field::Name, Field::Command, Field::Cron, Field::Grace]);
    }

    #[test]
    fn presets_and_custom_build_cron_and_preview_three_runs() {
        let now = at(18, 10, 0); // Friday
        let mut d = ScheduleDialog::new(Ulid::new(), now, &tz());
        d.repeat = Repeat::Preset(Preset::Weekly);
        d.day = Weekday::Tue;
        set(&mut d, Field::Time, "07:30");
        assert_eq!(d.when(&tz()), Ok(When::Cron("30 7 * * 2".into())));
        let week = 7 * 86_400_000;
        assert_eq!(d.upcoming(now, &tz()).unwrap(), vec![at(22, 7, 30), at(22, 7, 30) + week, at(22, 7, 30) + 2 * week]);
        d.repeat = Repeat::Custom;
        set(&mut d, Field::Cron, "0 9 * *");
        assert!(d.upcoming(now, &tz()).unwrap_err().contains("5 fields"));
    }

    #[test]
    fn build_reports_problems_in_user_words() {
        let now = at(18, 10, 0);
        let mut d = ScheduleDialog::new(Ulid::new(), now, &tz());
        assert_eq!(d.build(now, &tz()).unwrap_err(), "Enter a name.");
        set(&mut d, Field::Name, "triage");
        assert_eq!(d.build(now, &tz()).unwrap_err(), "Enter a prompt for the agent.");
        *d.prompt_mut() = TextBox::from("look at issues");
        set(&mut d, Field::Date, "2026-12-17");
        assert_eq!(d.build(now, &tz()).unwrap_err(), "the time is in the past");
        set(&mut d, Field::Date, "2026-13-01");
        assert_eq!(d.build(now, &tz()).unwrap_err(), "Date: use YYYY-MM-DD.");
        set(&mut d, Field::Date, "2026-12-19");
        d.advanced = true;
        set(&mut d, Field::Grace, "x");
        assert_eq!(d.build(now, &tz()).unwrap_err(), "Grace is a number of minutes.");
        set(&mut d, Field::Grace, "15");
        let s = d.build(now, &tz()).unwrap();
        assert_eq!((s.name.as_str(), s.grace_min, s.when.clone()), ("triage", 15, When::Once(at(19, 9, 0))));
    }

    #[test]
    fn editing_reads_back_presets_and_keeps_the_id() {
        let now = at(18, 10, 0);
        let mut d = ScheduleDialog::new(Ulid::new(), now, &tz());
        set(&mut d, Field::Name, "n");
        *d.prompt_mut() = TextBox::from("p");
        d.repeat = Repeat::Preset(Preset::Daily);
        set(&mut d, Field::Time, "06:15");
        let saved = d.build(now, &tz()).unwrap();
        let again = ScheduleDialog::edit(&saved, &tz());
        assert_eq!(again.editing, Some(saved.id));
        assert_eq!(again.repeat, Repeat::Preset(Preset::Daily));
        assert_eq!(again.input(Field::Time).text(), "06:15");
        let custom = ScheduleDialog::edit(&Schedule { when: When::Cron("*/5 * * * *".into()), ..saved }, &tz());
        assert_eq!(custom.repeat, Repeat::Custom);
    }
}
```

  Adapt `Input::from`, `.text()` and `TextBox::from` to the real constructors and accessors in `text_box.rs` (keep what each line asserts).

- [ ] **Step 2: Run to see it fail**

Run: `cargo test -p mkrew-ui schedule_dialog`
Expected: compile errors.

- [ ] **Step 3: Implement the pure dialog** with the `db_connect.rs` shape (inputs, `visible`, `step`, `at_edge`, `enter`, `click`, `insert` filtering `\r\n` for one-line fields, `begin`, `failed`):
  - `new`: `name` empty, `prompt` empty, `date` = tomorrow in `tz` as `%Y-%m-%d`, `time` = `09:00`, `cron` empty, `grace` = `"60"`, `repeat = Repeat::Once`, `day = Weekday::Mon`, `action = Agent`, `target = Session`, `enabled = true`, `agents = Agents::Loading`, `focus = Field::Name`.
  - `visible()`: `Name`; `Prompt` (Agent) or `Command`; `Date`, `Time` (Once) or `Time` (Preset) or `Cron` (Custom); `Grace` when `advanced`.
  - `when()`: Once → `NaiveDate::parse_from_str(date, "%Y-%m-%d")` (error `"Date: use YYYY-MM-DD."`), `parse_hhmm(time)` (error `"Time: use HH:MM."`), `tz.from_local_datetime(&date.and_hms_opt(h, m, 0)).earliest()` (error `"Time: not a valid time here."`); Preset → `When::Cron(preset_cron(p, h, m, self.day))`; Custom → `When::Cron(cron.trim().to_string())`.
  - `upcoming()`: `let when = self.when(tz)?; schedule::validate(&when, now, tz).map_err(|e| e.to_string())?; Ok(schedule::upcoming(&when, now, tz, 3))`.
  - `build()` in this order, so the messages come in the order the test expects:
    1. `draft` = the `Schedule` with `when: When::Cron("0 0 * * *".into())` and `grace_min: DEFAULT_GRACE_MIN`; `schedule::check(&draft, now, tz)?` (name, prompt/command, target rules);
    2. `let when = self.when(tz)?;`
    3. grace: `DEFAULT_GRACE_MIN` unless `advanced`, else `grace.text().trim().parse::<u32>()` (error `"Grace is a number of minutes."`);
    4. the final `Schedule` (`id` = `editing` or a new ULID, `next_run_at: None`, `created_at`/`updated_at` = `now`, `enabled`), then `schedule::check(&s, now, tz)?` (past time, grace max); return it.
  - `edit(s)`: `repeat` from `When::Once` → `Once` (fill `date`/`time` from the instant in `tz`), `When::Cron` → `read_preset` → `Preset(p)` (fill `time` `HH:MM`, `day`) else `Custom` (fill `cron`); `advanced = s.grace_min != DEFAULT_GRACE_MIN`; `grace` = `s.grace_min.to_string()`; copy action, target, worktree, agent, enabled, prompt, command, name; `editing = Some(s.id)`.
  - `create_params(s)` maps field by field; `update_params(s)` sets every field `Some(..)`, with `agent_profile: Some(s.agent_profile)`.

- [ ] **Step 4: Implement the shell dialog**, copying the shape of `shell/db_connect.rs`:
  - `open_schedule_dialog(project_id, editing: Option<Schedule>, window, cx)`: `new(project_id, now, &Local)` or `edit(&s, &Local)`; fetch agent profiles exactly as the task dialog does into `dialog.agents`; `self.schedule_dialog = Some(..)`; `self.dialog_serial += 1`; focus `dialog_focus`.
  - `close_schedule_dialog`: as `close_db_dialog` (:205-210).
  - `schedule_dialog_key_down`: as `db_dialog_key_down` (:214-268), except `DialogKey::Enter` while `focus == Field::Prompt` goes to `TextBox::key` (newline) and only `DialogKey::Save` (Ctrl+Enter) saves there.
  - `save_schedule_dialog`: `build(now_ms, &Local)`; on `Err` set `dialog.error` and notify; `begin()`; send `ScheduleCreate(create_params(s))` or `ScheduleUpdate(update_params(s))`; on success close and `refresh_schedules(project_id)`; on error `failed(e)` while the same dialog (`dialog_serial`) is open.
  - `render_schedule_dialog` (`dialog_frame` + `modal_shade`, `DialogHead { icon: Icon::Clock, title: "New schedule" or "Edit schedule" }`), rows with captions (`font_size::META`, `weight::MEDIUM`, `text_dim`):
    - Name (`caret_field`);
    - Do: `segmented` **Agent** | **Command**;
    - Agent picker (Agent only), reusing the task dialog's agent rows;
    - Prompt: `TextBox` in a `caret_field` with a fixed height token from `theme.rs`, scrolling;
    - Run as: `segmented` **Session** | **Task**, and a Worktree toggle enabled only for Task;
    - Command (Command only);
    - When: `segmented` **Once** | **Repeat**; Once: Date and Time side by side; Repeat: a `dropdown_trigger` (Hourly, Daily, Weekdays, Weekly, Custom) + Time, a weekday `segmented` (Mon…Sun) for Weekly, Cron for Custom;
    - `meta_line` "Next: " + `upcoming(now, &Local)` formatted `%a %d/%m %H:%M` joined by " · ", or the error in the error color;
    - an **Advanced** disclosure toggling `advanced` (Grace minutes);
    - `error_note` for `dialog.error`;
    - foot: **Cancel** (`secondary_button`) and **Create** / **Save** (`primary_button` with `↵`; `disabled_button` while `busy`).
  - `shell/schedules.rs`: header **+ New** (`icon_button_in(Icon::Plus)`, tooltip "New schedule"), empty-state **New schedule** (`primary_button`) and ⋯ **Edit** → `open_schedule_dialog`.

- [ ] **Step 5: Run tests and clippy**

Run: `cargo test -p mkrew-ui schedule_dialog schedules`, `cargo clippy -p mkrew-ui --all-targets -- -D warnings`
Expected: PASS.

- [ ] **Step 6: Commit**

```bash
git add crates/mkrew-ui
git -c user.email=tungnv975@gmail.com commit -m "feat(ui): new and edit schedule dialog"
```

---

### Task 10: Smoke, screenshots, human checks, full verify

**Files:**
- Create: `docs/screenshots/schedules-panel-dark.png`, `docs/screenshots/schedules-panel-light.png`, `docs/screenshots/schedules-dialog-dark.png`, `docs/screenshots/schedules-dialog-light.png`
- Modify: `docs/HUMAN_CHECKS.md` ("To verify")

- [ ] **Step 1: Smoke the UI** with `powershell -File scripts/smoke.ps1 start -Theme dark` (private sandbox; usage in the script header).
  In the sandbox: add a workspace; `mk schedule add <ws> --name "Morning triage" --every weekdays --time 09:00 --prompt "triage"`; add a once schedule one minute ahead with `--command "echo hi"`; open the Schedules tab with Ctrl+Shift+6; wait for the once schedule; confirm the "Scheduled" tab shows the pane and the row shows `started`; open the dialog with **+ New** and with **Edit**.
  Take the four screenshots (`shot -Out …`), repeat with `-Theme light`, then `stop`.
- [ ] **Step 2: UI review** with the `ui-reviewer` checklist of skill `mkrew-ui-design` against the screenshots; fix every finding (tokens, spacing, alignment, empty state, focus ring) and re-shoot.
- [ ] **Step 3: Add HUMAN_CHECKS entries**, one sentence per line:
  - Windows: a schedule 5 minutes ahead; sleep the laptop through it; wake within grace: it runs once; wake after grace: the row shows `missed`.
  - macOS: the same two checks.
  - Windows and macOS: the "⏰ <name>" Started notification appears and a click opens the pane.
- [ ] **Step 4: Full verify**: run `sh scripts/verify.sh` (Git Bash) in the background and `wait` for it (it can pass 600 s); low RAM: `cargo test --workspace -j 2`; rerun a failing crate alone before calling a failure real.
  Expected: fmt, clippy `-D warnings` and every test green.
- [ ] **Step 5: Commit**

```bash
git add docs/screenshots/schedules-*.png docs/HUMAN_CHECKS.md
git -c user.email=tungnv975@gmail.com commit -m "docs(schedules): screenshots and human checks"
```
