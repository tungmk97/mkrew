//! `mk schedule …` (SPEC §9, ADR 0127).

use anyhow::{Context, bail};
use chrono::{Local, TimeZone, Weekday};
use mkrew_core::schedule::{self, Preset};
use mkrew_protocol::*;
use ulid::Ulid;

use crate::client::Client;
use crate::session::current_project;

#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Every {
    Hourly,
    Daily,
    Weekdays,
    Weekly,
}

/// When to run: one of `--at`, `--every` (with `--time`/`--day`) or `--cron`.
// The conflicts are spelled out on each flag: a derived group also holds `--time` and `--day`,
// and clap drops a `requires` whose target conflicts with a given flag.
#[derive(clap::Args, Debug, Clone, Default, PartialEq, Eq)]
pub struct WhenArgs {
    /// Once: "YYYY-MM-DD HH:MM", or "HH:MM" = the next time the clock shows it.
    #[arg(long, conflicts_with_all = ["every", "cron"])]
    pub at: Option<String>,
    /// Repeat on a preset.
    #[arg(long, value_enum, conflicts_with = "cron")]
    pub every: Option<Every>,
    /// Time of day for --every (default 09:00; hourly uses its minute).
    #[arg(long, requires = "every", conflicts_with_all = ["at", "cron"])]
    pub time: Option<String>,
    /// Weekday for --every weekly (default mon).
    #[arg(long, requires = "every", conflicts_with_all = ["at", "cron"])]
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
        /// Workspace id, name or folder; default = this session's, else the current folder's.
        project: Option<String>,
        #[arg(long)]
        name: String,
        #[command(flatten)]
        when: WhenArgs,
        /// Start an agent with this prompt.
        #[arg(long)]
        prompt: Option<String>,
        /// Agent profile; default = the workspace's default agent.
        #[arg(long, requires = "prompt", conflicts_with = "command")]
        agent: Option<String>,
        /// Run as a board task.
        #[arg(long, requires = "prompt", conflicts_with = "command")]
        task: bool,
        /// Give the board task its own worktree.
        #[arg(long, requires = "task", conflicts_with = "command")]
        worktree: bool,
        /// Run this shell command.
        #[arg(long)]
        command: Option<String>,
        /// Minutes a run may be late before it counts as missed.
        #[arg(long, default_value_t = DEFAULT_GRACE_MIN)]
        grace: u32,
        /// Add it switched off.
        #[arg(long)]
        disabled: bool,
        /// Print the schedule as JSON.
        #[arg(long)]
        json: bool,
    },
    /// List schedules (all workspaces, or one).
    List {
        /// Workspace id, name or folder.
        #[arg(long)]
        project: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Change a schedule; `--agent default` uses the workspace's default agent.
    #[command(group(clap::ArgGroup::new("change").required(true).multiple(true).args([
        "name", "at", "every", "cron", "prompt", "agent", "task", "worktree", "command", "grace",
        "enable", "disable",
    ])))]
    Edit {
        id: Ulid,
        #[arg(long)]
        name: Option<String>,
        #[command(flatten)]
        when: WhenArgs,
        #[arg(long, conflicts_with = "command")]
        prompt: Option<String>,
        #[arg(long, conflicts_with = "command")]
        agent: Option<String>,
        /// Run as a board task.
        #[arg(long, conflicts_with = "command")]
        task: bool,
        /// Give the board task its own worktree.
        #[arg(long, conflicts_with = "command")]
        worktree: bool,
        /// Run this shell command (no longer as a board task).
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

/// The time the flags ask for; `None` = no time flag given.
pub fn when_from(args: &WhenArgs, now: i64) -> anyhow::Result<Option<When>> {
    if let Some(at) = &args.at {
        return Ok(Some(When::Once(schedule::parse_at(at, now, &Local)?)));
    }
    if let Some(cron) = &args.cron {
        return Ok(Some(When::Cron(cron.trim().to_string())));
    }
    let Some(every) = args.every else {
        return Ok(None);
    };
    let (hour, minute) = match &args.time {
        Some(t) => {
            schedule::parse_hhmm(t).with_context(|| format!("not a time: {t} (use HH:MM)"))?
        }
        None => (9, 0),
    };
    if args.day.is_some() && every != Every::Weekly {
        bail!("--day only works with --every weekly");
    }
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
    Ok(Some(When::Cron(schedule::preset_cron(
        preset, hour, minute, day,
    ))))
}

pub fn run(client: &mut Client, command: ScheduleCommand) -> anyhow::Result<()> {
    match command {
        ScheduleCommand::Add {
            project,
            name,
            when,
            prompt,
            agent,
            task,
            worktree,
            command,
            grace,
            disabled,
            json,
        } => {
            let project_id = current_project(client, project)?.id;
            let when = when_from(&when, chrono::Utc::now().timestamp_millis())?
                .context("give --at, --every or --cron")?;
            add(
                client,
                ScheduleCreateParams {
                    project_id,
                    name,
                    action: if command.is_some() {
                        ScheduleAction::Command
                    } else {
                        ScheduleAction::Agent
                    },
                    agent_profile: agent,
                    prompt: prompt.unwrap_or_default(),
                    command: command.unwrap_or_default(),
                    target: if task {
                        ScheduleTarget::Task
                    } else {
                        ScheduleTarget::Session
                    },
                    worktree,
                    when,
                    grace_min: grace,
                    enabled: !disabled,
                },
                json,
            )
        }
        ScheduleCommand::List { project, json } => list(client, project, json),
        ScheduleCommand::Edit {
            id,
            name,
            when,
            prompt,
            agent,
            task,
            worktree,
            command,
            grace,
            enable,
            disable,
        } => {
            let action = match (&prompt, &command) {
                (Some(_), _) => Some(ScheduleAction::Agent),
                (None, Some(_)) => Some(ScheduleAction::Command),
                (None, None) => None,
            };
            // A command cannot run as a board task; clap rejects the two flags with it.
            let to_command = command.is_some();
            let target = if to_command {
                Some(ScheduleTarget::Session)
            } else {
                task.then_some(ScheduleTarget::Task)
            };
            edit(
                client,
                ScheduleUpdateParams {
                    id,
                    name,
                    action,
                    agent_profile: agent.map(|a| (a != "default").then_some(a)),
                    prompt,
                    command,
                    target,
                    worktree: (to_command || worktree).then_some(worktree),
                    when: when_from(&when, chrono::Utc::now().timestamp_millis())?,
                    grace_min: grace,
                    // clap rejects `--enable` with `--disable`.
                    enabled: (enable || disable).then_some(enable),
                },
            )
        }
        ScheduleCommand::Rm { id } => rm(client, id),
        ScheduleCommand::Run { id } => run_now(client, id),
        ScheduleCommand::Runs { id, limit, json } => runs(client, id, limit, json),
    }
}

fn add(client: &mut Client, params: ScheduleCreateParams, json: bool) -> anyhow::Result<()> {
    let created: Schedule = client.call(Request::ScheduleCreate(params))?;
    if json {
        println!("{}", serde_json::to_string_pretty(&created)?);
    } else {
        println!("{}", created.id);
    }
    Ok(())
}

fn list(client: &mut Client, project: Option<String>, json: bool) -> anyhow::Result<()> {
    let project_id = match project {
        Some(key) => Some(current_project(client, Some(key))?.id),
        None => None,
    };
    let schedules: Vec<Schedule> =
        client.call(Request::ScheduleList(ScheduleListParams { project_id }))?;
    if json {
        println!("{}", serde_json::to_string_pretty(&schedules)?);
        return Ok(());
    }
    if schedules.is_empty() {
        println!(
            "no schedules; add one with mk schedule add [project] --name N --at HH:MM --prompt \"...\""
        );
        return Ok(());
    }
    for s in &schedules {
        let next = s.next_run_at.map_or_else(|| "off".to_string(), local_time);
        let last = s.last_run.as_ref().map_or("-", |r| status_name(r.status));
        println!(
            "{:<24}  {:<20}  {:<16}  {:<12}  {}",
            s.name,
            schedule::describe(&s.when, &Local),
            next,
            last,
            s.id
        );
    }
    Ok(())
}

fn edit(client: &mut Client, params: ScheduleUpdateParams) -> anyhow::Result<()> {
    let updated: Schedule = client.call(Request::ScheduleUpdate(params))?;
    println!("updated {}", updated.id);
    Ok(())
}

fn rm(client: &mut Client, id: Ulid) -> anyhow::Result<()> {
    let () = client.call(Request::ScheduleDelete(ScheduleRef { id }))?;
    println!("removed {id}");
    Ok(())
}

fn run_now(client: &mut Client, id: Ulid) -> anyhow::Result<()> {
    let run: ScheduleRun = client.call(Request::ScheduleRunNow(ScheduleRef { id }))?;
    match (run.status, run.session_id) {
        (RunStatus::Started, Some(session)) => println!("{session}"),
        _ => bail!("{}", run.error.unwrap_or_default()),
    }
    Ok(())
}

fn runs(client: &mut Client, id: Ulid, limit: u32, json: bool) -> anyhow::Result<()> {
    let runs: Vec<ScheduleRun> =
        client.call(Request::ScheduleRuns(ScheduleRunsParams { id, limit }))?;
    if json {
        println!("{}", serde_json::to_string_pretty(&runs)?);
        return Ok(());
    }
    if runs.is_empty() {
        println!("no runs yet");
    }
    for run in &runs {
        println!("{}", run_line(run));
    }
    Ok(())
}

fn run_line(run: &ScheduleRun) -> String {
    let mut session = match run.session_id {
        // A skipped run started nothing: its session is the one that was still busy.
        Some(id) if run.status == RunStatus::SkippedBusy => format!("blocked by {id}"),
        Some(id) => id.to_string(),
        None => "-".to_string(),
    };
    if let Some(task) = run.task_id {
        session.push_str(&format!(" task {task}"));
    }
    let line = format!(
        "{}  {:<12}  {}  {}  {}",
        local_time(run.at),
        status_name(run.status),
        if run.manual { "manual" } else { "-" },
        session,
        run.error.as_deref().unwrap_or_default()
    );
    line.trim_end().to_string()
}

/// Local `YYYY-MM-DD HH:MM`.
fn local_time(ms: i64) -> String {
    Local.timestamp_millis_opt(ms).single().map_or_else(
        || "-".to_string(),
        |t| t.format("%Y-%m-%d %H:%M").to_string(),
    )
}

/// The wire name.
fn status_name(status: RunStatus) -> &'static str {
    match status {
        RunStatus::Started => "started",
        RunStatus::Missed => "missed",
        RunStatus::SkippedBusy => "skipped_busy",
        RunStatus::Failed => "failed",
    }
}

#[cfg(test)]
mod tests {
    use clap::Parser;

    use super::*;

    fn every(e: Every, time: Option<&str>, day: Option<&str>) -> WhenArgs {
        WhenArgs {
            every: Some(e),
            time: time.map(Into::into),
            day: day.map(Into::into),
            ..Default::default()
        }
    }

    #[test]
    fn every_with_time_and_day_becomes_cron() {
        let w = |a: WhenArgs| when_from(&a, 0).unwrap();
        assert_eq!(
            w(every(Every::Weekdays, Some("08:30"), None)),
            Some(When::Cron("30 8 * * 1-5".into()))
        );
        assert_eq!(
            w(every(Every::Daily, None, None)),
            Some(When::Cron("0 9 * * *".into()))
        );
        assert_eq!(
            w(every(Every::Hourly, Some("10:45"), None)),
            Some(When::Cron("45 * * * *".into()))
        );
        assert_eq!(
            w(every(Every::Weekly, Some("07:00"), Some("fri"))),
            Some(When::Cron("0 7 * * 5".into()))
        );
        let cron = WhenArgs {
            cron: Some("*/5 * * * *".into()),
            ..Default::default()
        };
        assert_eq!(w(cron), Some(When::Cron("*/5 * * * *".into())));
        assert_eq!(w(WhenArgs::default()), None);
    }

    #[test]
    fn bad_time_day_or_at_is_an_error() {
        assert!(when_from(&every(Every::Daily, Some("25:00"), None), 0).is_err());
        assert!(when_from(&every(Every::Weekly, None, Some("someday")), 0).is_err());
        let at = WhenArgs {
            at: Some("not a time".into()),
            ..Default::default()
        };
        assert!(when_from(&at, 0).is_err());
        assert!(when_from(&every(Every::Daily, None, Some("fri")), 0).is_err());
    }

    fn parse(args: &[&str]) -> Result<crate::Cli, clap::Error> {
        crate::Cli::try_parse_from(args)
    }

    /// `mk schedule add p --name n` followed by `more`.
    fn with<'a>(more: &[&'a str]) -> Vec<&'a str> {
        [&["mk", "schedule", "add", "p", "--name", "n"][..], more].concat()
    }

    #[test]
    fn add_needs_no_project_and_edit_needs_a_change() {
        let add = [
            "mk", "schedule", "add", "--name", "n", "--at", "09:00", "--prompt", "x",
        ];
        assert!(parse(&add).is_ok());
        let id = Ulid::nil().to_string();
        let edit = |more: &[&str]| {
            let args = [&["mk", "schedule", "edit", id.as_str()][..], more].concat();
            parse(&args).is_ok()
        };
        assert!(!edit(&[]));
        assert!(edit(&["--task"]));
        assert!(edit(&["--worktree"]));
        assert!(edit(&["--every", "daily"]));
        assert!(!edit(&["--command", "y", "--task"]));
        assert!(!edit(&["--command", "y", "--worktree"]));
    }

    #[test]
    fn flags_that_exclude_each_other_are_refused() {
        assert!(
            parse(&with(&[
                "--at",
                "09:00",
                "--cron",
                "* * * * *",
                "--prompt",
                "x"
            ]))
            .is_err()
        );
        assert!(parse(&with(&["--at", "09:00", "--prompt", "x", "--command", "y"])).is_err());
        assert!(parse(&with(&["--at", "09:00", "--command", "y", "--task"])).is_err());
        assert!(parse(&with(&["--at", "09:00", "--prompt", "x", "--worktree"])).is_err());
        assert!(
            parse(&with(&[
                "--at", "09:00", "--time", "10:00", "--prompt", "x"
            ]))
            .is_err()
        );
        assert!(
            parse(&with(&["--prompt", "x"])).is_err(),
            "a time is required"
        );
        assert!(
            parse(&with(&[
                "--every",
                "daily",
                "--time",
                "02:00",
                "--prompt",
                "x",
                "--task",
                "--worktree"
            ]))
            .is_ok()
        );
    }

    #[test]
    fn a_skipped_run_names_its_blocker() {
        let session = Ulid::from_parts(1, 1);
        let mut run = ScheduleRun {
            id: Ulid::nil(),
            schedule_id: Ulid::nil(),
            due_at: 0,
            at: 0,
            status: RunStatus::SkippedBusy,
            manual: false,
            session_id: Some(session),
            task_id: None,
            error: None,
        };
        assert!(run_line(&run).ends_with(&format!("-  blocked by {session}")));
        run.status = RunStatus::Started;
        assert!(!run_line(&run).contains("blocked"));
    }
}
