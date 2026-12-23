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
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        deserialize_with = "present"
    )]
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
