//! Schedule math (SPEC §8, ADR 0127): pure, no clock, no I/O. Callers pass `now` and a time
//! zone (`chrono::Local` in the apps, a fixed `chrono_tz` zone in tests).

use chrono::{DateTime, NaiveDateTime, NaiveTime, TimeZone, Timelike, Weekday};
use croner::Cron;
use croner::parser::{CronParser, FixedTimeRule};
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
    // croner's default rule treats lists and ranges (`30 2,14 * * *`) as interval jobs.
    CronParser::builder()
        .fixed_time_rule(FixedTimeRule::NoWildcard)
        .build()
        .parse(expr)
        .map_err(|e| ScheduleError::Cron(e.to_string()))
}

fn next_cron<Tz: TimeZone>(cron: &Cron, after_ms: i64, tz: &Tz) -> Option<i64> {
    let after: DateTime<Tz> = tz.timestamp_millis_opt(after_ms).single()?;
    // croner owns DST: a fixed-time cron runs once (in the autumn repeated hour, or right after
    // the spring gap); a wildcard or step in minute or hour runs on every real instant.
    let next = cron.find_next_occurrence(&after, false).ok()?;
    Some(next.timestamp_millis())
}

pub fn validate<Tz: TimeZone>(when: &When, now_ms: i64, tz: &Tz) -> Result<(), ScheduleError> {
    match when {
        When::Once(at) if *at <= now_ms => Err(ScheduleError::Past),
        When::Once(_) => Ok(()),
        When::Cron(expr) => {
            let cron = parse(expr)?;
            next_cron(&cron, now_ms, tz)
                .map(|_| ())
                .ok_or(ScheduleError::Never)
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
        let Some(next) = next_due(when, after, tz) else {
            break;
        };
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
    let [minute, hour, "*", "*", dow] = fields.as_slice() else {
        return None;
    };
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
            if today > now.naive_local() {
                today
            } else {
                today + chrono::Days::new(1)
            }
        }
    };
    let at = tz
        .from_local_datetime(&naive)
        .earliest()
        .ok_or_else(bad)?
        .timestamp_millis();
    if at <= now_ms {
        Err(ScheduleError::Past)
    } else {
        Ok(at)
    }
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

#[cfg(test)]
mod tests {
    use chrono::{NaiveDate, TimeZone, Timelike, Weekday};
    use chrono_tz::{America::New_York, Europe::Berlin};
    use mkrew_protocol::{Schedule, ScheduleAction, ScheduleTarget, When};

    use super::*;

    fn at<Tz: TimeZone>(tz: &Tz, y: i32, m: u32, d: u32, h: u32, min: u32) -> i64 {
        let naive = NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(h, min, 0)
            .unwrap();
        tz.from_local_datetime(&naive)
            .earliest()
            .unwrap()
            .timestamp_millis()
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
        assert_eq!(
            read_preset("0 9 * * 0"),
            Some((Preset::Weekly, 9, 0, Weekday::Sun))
        );
    }

    #[test]
    fn next_due_follows_each_preset_in_local_time() {
        let fri_10 = at(&Berlin, 2026, 12, 18, 10, 0);
        assert_eq!(
            next_due(&cron("0 9 * * 1-5"), fri_10, &Berlin),
            Some(at(&Berlin, 2026, 12, 21, 9, 0))
        );
        assert_eq!(
            next_due(&cron("0 9 * * *"), fri_10, &Berlin),
            Some(at(&Berlin, 2026, 12, 19, 9, 0))
        );
        assert_eq!(
            next_due(&cron("30 * * * *"), fri_10, &Berlin),
            Some(at(&Berlin, 2026, 12, 18, 10, 30))
        );
        assert_eq!(
            next_due(&cron("0 9 * * 1"), fri_10, &Berlin),
            Some(at(&Berlin, 2026, 12, 21, 9, 0))
        );
        let nine = at(&Berlin, 2026, 12, 19, 9, 0);
        assert_eq!(
            next_due(&cron("0 9 * * *"), nine, &Berlin),
            Some(at(&Berlin, 2026, 12, 20, 9, 0))
        );
    }

    #[test]
    fn once_is_due_only_while_in_the_future() {
        assert_eq!(next_due(&When::Once(1_000), 999, &Berlin), Some(1_000));
        assert_eq!(next_due(&When::Once(1_000), 1_000, &Berlin), None);
        assert_eq!(
            validate(&When::Once(1_000), 1_000, &Berlin),
            Err(ScheduleError::Past)
        );
        assert_eq!(validate(&When::Once(1_001), 1_000, &Berlin), Ok(()));
    }

    #[test]
    fn cron_must_have_five_valid_fields() {
        let now = at(&Berlin, 2026, 12, 18, 10, 0);
        assert_eq!(
            validate(&cron("0 0 9 * * *"), now, &Berlin),
            Err(ScheduleError::FieldCount(6))
        );
        assert_eq!(
            validate(&cron("0 9 * *"), now, &Berlin),
            Err(ScheduleError::FieldCount(4))
        );
        assert!(matches!(
            validate(&cron("61 9 * * *"), now, &Berlin),
            Err(ScheduleError::Cron(_))
        ));
        assert_eq!(
            validate(&cron("0 9 31 2 *"), now, &Berlin),
            Err(ScheduleError::Never)
        );
        assert_eq!(next_due(&cron("nonsense"), now, &Berlin), None);
    }

    #[test]
    fn autumn_repeated_hour_fires_once() {
        // Berlin 2026-10-25: 02:00-03:00 happens twice.
        let before = at(&Berlin, 2026, 10, 25, 0, 0);
        let first = next_due(&cron("30 2 * * *"), before, &Berlin).unwrap();
        let second = next_due(&cron("30 2 * * *"), first, &Berlin).unwrap();
        assert!(
            second - first >= 23 * 3_600_000,
            "fired twice in the repeated hour"
        );
    }

    #[test]
    fn list_cron_fires_once_in_the_repeated_hour() {
        let before = at(&Berlin, 2026, 10, 25, 0, 0);
        assert_eq!(
            upcoming(&cron("30 2,14 * * *"), before, &Berlin, 3),
            [
                at(&Berlin, 2026, 10, 25, 2, 30),
                at(&Berlin, 2026, 10, 25, 14, 30),
                at(&Berlin, 2026, 10, 26, 2, 30),
            ]
        );
    }

    #[test]
    fn list_cron_runs_a_skipped_time_right_after_the_gap() {
        let before = at(&New_York, 2026, 3, 8, 0, 0);
        assert_eq!(
            upcoming(&cron("30 2,14 * * *"), before, &New_York, 2),
            [
                at(&New_York, 2026, 3, 8, 3, 0),
                at(&New_York, 2026, 3, 8, 14, 30),
            ]
        );
    }

    #[test]
    fn hourly_runs_every_real_hour_of_the_repeated_hour() {
        let before = at(&Berlin, 2026, 10, 25, 1, 0);
        let runs = upcoming(&cron("30 * * * *"), before, &Berlin, 4);
        assert_eq!(runs.len(), 4);
        assert!(
            runs.windows(2).all(|w| w[1] - w[0] == 3_600_000),
            "{runs:?}"
        );
    }

    #[test]
    fn spring_gap_moves_on_without_looping() {
        // New York 2026-03-08: 02:00-03:00 does not exist.
        let before = at(&New_York, 2026, 3, 8, 0, 0);
        let next = next_due(&cron("30 2 * * *"), before, &New_York).unwrap();
        assert!(next > before);
        let local = New_York.timestamp_millis_opt(next).unwrap();
        let next_day = NaiveDate::from_ymd_opt(2026, 3, 9).unwrap();
        assert!(
            local.hour() == 3 || local.date_naive() == next_day,
            "{local}"
        );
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
        assert_eq!(
            next_due(&cron("0 9 * * *"), now, &Berlin),
            Some(at(&Berlin, 2026, 12, 19, 9, 0))
        );
    }

    #[test]
    fn parse_at_reads_a_date_time_or_the_next_clock_time() {
        let now = at(&Berlin, 2026, 12, 18, 10, 0);
        assert_eq!(
            parse_at("2026-12-21 09:00", now, &Berlin),
            Ok(at(&Berlin, 2026, 12, 21, 9, 0))
        );
        assert_eq!(
            parse_at("11:30", now, &Berlin),
            Ok(at(&Berlin, 2026, 12, 18, 11, 30))
        );
        assert_eq!(
            parse_at("09:00", now, &Berlin),
            Ok(at(&Berlin, 2026, 12, 19, 9, 0))
        );
        assert_eq!(
            parse_at("2026-12-17 09:00", now, &Berlin),
            Err(ScheduleError::Past)
        );
        assert!(matches!(
            parse_at("tomorrow", now, &Berlin),
            Err(ScheduleError::BadTime(_))
        ));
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
        assert_eq!(
            describe(&When::Once(at(&Berlin, 2026, 12, 22, 18, 0)), &Berlin),
            "Once · 22/12 18:00"
        );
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
        assert_eq!(
            bad(Schedule {
                name: "  ".into(),
                ..base()
            }),
            "Enter a name."
        );
        assert_eq!(
            bad(Schedule {
                prompt: " ".into(),
                ..base()
            }),
            "Enter a prompt for the agent."
        );
        assert_eq!(
            bad(Schedule {
                action: ScheduleAction::Command,
                ..base()
            }),
            "Enter a command to run."
        );
        assert_eq!(
            bad(Schedule {
                action: ScheduleAction::Command,
                command: "x".into(),
                target: ScheduleTarget::Task,
                ..base()
            }),
            "Only an agent can run as a board task."
        );
        assert_eq!(
            bad(Schedule {
                worktree: true,
                ..base()
            }),
            "A worktree needs Run as Task."
        );
        assert_eq!(
            bad(Schedule {
                grace_min: 1441,
                ..base()
            }),
            "Grace is at most 1440 minutes."
        );
        assert_eq!(
            bad(Schedule {
                when: When::Once(now - 1),
                ..base()
            }),
            "the time is in the past"
        );
        // A disabled once schedule keeps its past time (it ran).
        let done = Schedule {
            enabled: false,
            when: When::Once(now - 1),
            ..base()
        };
        assert_eq!(check(&done, now, &Berlin), Ok(()));
    }
}
