//! The Schedules tab of the right panel (SPEC §10, ADR 0127): the parts without GPUI.

use mkrew_protocol::{RunStatus, Schedule, ScheduleAction, ScheduleRun};
use ulid::Ulid;

use crate::optimistic::Edit;

pub struct SchedulesView {
    pub project_id: Ulid,
    /// `None` = loading.
    pub list: Option<Result<Vec<Schedule>, String>>,
    pub expanded: Option<Ulid>,
    /// Runs of the expanded schedule, newest first; `None` = loading.
    pub runs: Option<Result<Vec<ScheduleRun>, String>>,
}

impl SchedulesView {
    pub fn new(project_id: Ulid) -> Self {
        Self {
            project_id,
            list: None,
            expanded: None,
            runs: None,
        }
    }

    pub fn loaded(&mut self, list: Result<Vec<Schedule>, String>) {
        let gone = match (&list, self.expanded) {
            (Ok(all), Some(open)) => !all.iter().any(|s| s.id == open),
            _ => false,
        };
        if gone {
            self.expanded = None;
            self.runs = None;
        }
        self.list = Some(list);
    }

    /// Expands `id` (closing another) or collapses it; `true` = now expanded (fetch its runs).
    pub fn toggle_expanded(&mut self, id: Ulid) -> bool {
        self.runs = None;
        self.expanded = (self.expanded != Some(id)).then_some(id);
        self.expanded.is_some()
    }

    /// Turns a listed schedule on or off and returns what it was; `None` = not listed here.
    pub fn swap(&mut self, edit: Edit) -> Option<Edit> {
        let (Edit::ScheduleEnabled(id, enabled), Some(Ok(list))) = (edit, &mut self.list) else {
            return None;
        };
        let schedule = list.iter_mut().find(|schedule| schedule.id == id)?;
        let held = std::mem::replace(&mut schedule.enabled, enabled);
        Some(Edit::ScheduleEnabled(id, held))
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

/// The button to a run's session. A skipped run carries the session that was still busy, not
/// one it started.
pub fn open_label(status: RunStatus) -> &'static str {
    match status {
        RunStatus::SkippedBusy => "Open busy session",
        RunStatus::Started | RunStatus::Missed | RunStatus::Failed => "Open",
    }
}

/// `Weekdays 09:00 · omp · in 14h`.
pub fn subtitle(s: &Schedule, now: i64) -> String {
    let who = match s.action {
        ScheduleAction::Command => "command",
        ScheduleAction::Agent => s.agent_profile.as_deref().unwrap_or("default agent"),
    };
    // A switched-off schedule keeps its time until the list is read again.
    let next = s
        .next_run_at
        .filter(|_| s.enabled)
        .map_or_else(|| "off".to_string(), |at| until(at, now));
    format!(
        "{} · {who} · {next}",
        mkrew_core::schedule::describe(&s.when, &chrono::Local)
    )
}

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
        // Its session is the blocking one, not one this run started.
        assert_eq!(open_label(RunStatus::SkippedBusy), "Open busy session");
        assert_eq!(open_label(RunStatus::Started), "Open");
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
        let off = Schedule {
            next_run_at: None,
            agent_profile: None,
            ..s.clone()
        };
        assert_eq!(subtitle(&off, 0), "Weekdays 09:00 · default agent · off");
        // Switched, before the list is read again.
        let switched_off = Schedule {
            enabled: false,
            ..s.clone()
        };
        assert_eq!(subtitle(&switched_off, 0), "Weekdays 09:00 · omp · off");
        let cmd = Schedule {
            action: ScheduleAction::Command,
            ..s
        };
        assert_eq!(subtitle(&cmd, 0), "Weekdays 09:00 · command · in 3h");
    }
}
