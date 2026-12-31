//! The new / edit schedule dialog (SPEC §10, ADR 0127). Pure and tested headlessly;
//! `shell/schedule_dialog.rs` renders it. The "Next" preview is computed by [`refresh`] when
//! the time choice changes, never in render: a cron that never matches is slow to search.
//!
//! [`refresh`]: ScheduleDialog::refresh

use chrono::{NaiveDate, TimeZone, Weekday};
use mkrew_core::schedule::{self, Preset};
use mkrew_protocol::schedule::DEFAULT_GRACE_MIN;
use mkrew_protocol::{
    Schedule, ScheduleAction, ScheduleCreateParams, ScheduleTarget, ScheduleUpdateParams, When,
};
use ulid::Ulid;

use crate::client::{CLOSED_BEFORE_REPLY, answer_lost};
use crate::task_dialog::DialogKey;
use crate::text_box::{Input, TextBox};
use crate::workspace_menu::Agents;

/// A text field of the dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Name,
    Prompt,
    Command,
    Date,
    Time,
    Cron,
    Grace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Repeat {
    Once,
    Preset(Preset),
    Custom,
}

impl Repeat {
    /// The choices of the "Repeat" dropdown.
    pub const REPEATING: [Repeat; 5] = [
        Repeat::Preset(Preset::Hourly),
        Repeat::Preset(Preset::Daily),
        Repeat::Preset(Preset::Weekdays),
        Repeat::Preset(Preset::Weekly),
        Repeat::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Repeat::Once => "Once",
            Repeat::Preset(Preset::Hourly) => "Hourly",
            Repeat::Preset(Preset::Daily) => "Daily",
            Repeat::Preset(Preset::Weekdays) => "Weekdays",
            Repeat::Preset(Preset::Weekly) => "Weekly",
            Repeat::Custom => "Custom",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ScheduleDialog {
    /// The schedule being edited; `None` for a new one.
    pub editing: Option<Ulid>,
    pub project_id: Ulid,
    pub action: ScheduleAction,
    pub target: ScheduleTarget,
    pub worktree: bool,
    /// The workspace folder is a git repository (assumed until the daemon says otherwise).
    pub git: bool,
    /// Agent profile id; `None` = the workspace default.
    pub agent: Option<String>,
    pub agents: Agents,
    pub repeat: Repeat,
    /// The weekday of a weekly schedule.
    pub day: Weekday,
    pub enabled: bool,
    pub advanced: bool,
    pub focus: Field,
    /// A `schedule.create` or `schedule.update` is in flight.
    pub busy: bool,
    pub error: Option<String>,
    /// The user changed something or tried to save: only then a new form says what is wrong.
    pub touched: bool,
    /// Opened with the keyboard in the Schedules list, which takes it back on close.
    pub from_list: bool,
    name: Input,
    prompt: TextBox,
    command: Input,
    date: Input,
    time: Input,
    cron: Input,
    grace: Input,
    /// The time and agent as the edited schedule had them: an unchanged one is not sent.
    opened: Option<(Option<When>, Option<String>)>,
    /// The time [`Self::refresh`] last saw, and its next runs.
    preview: Option<Preview>,
    /// Why [`Self::refresh`] found the form unsavable.
    problem: Option<String>,
}

/// The form's time and its next runs, each or why there is none.
type Preview = (Result<When, String>, Result<Vec<i64>, String>);

impl ScheduleDialog {
    pub fn new<Tz: TimeZone>(project_id: Ulid, now: i64, tz: &Tz) -> Self {
        let tomorrow = tz
            .timestamp_millis_opt(now)
            .single()
            .map(|now| now.naive_local().date() + chrono::Days::new(1))
            .map_or_else(String::new, |date| date.format("%Y-%m-%d").to_string());
        Self {
            from_list: false,
            editing: None,
            project_id,
            action: ScheduleAction::Agent,
            target: ScheduleTarget::Session,
            worktree: false,
            git: true,
            agent: None,
            agents: Agents::Loading,
            repeat: Repeat::Once,
            day: Weekday::Mon,
            enabled: true,
            advanced: false,
            focus: Field::Name,
            busy: false,
            error: None,
            touched: false,
            name: Input::default(),
            prompt: TextBox::default(),
            command: Input::default(),
            date: tomorrow.into(),
            time: "09:00".into(),
            cron: Input::default(),
            grace: DEFAULT_GRACE_MIN.to_string().into(),
            opened: None,
            preview: None,
            problem: None,
        }
    }

    pub fn edit<Tz: TimeZone>(s: &Schedule, tz: &Tz) -> Self {
        // The fields the schedule's kind of time does not fill start from its last save.
        let mut d = Self::new(s.project_id, s.updated_at, tz);
        match &s.when {
            When::Once(at) => {
                if let Some(at) = tz.timestamp_millis_opt(*at).single() {
                    let at = at.naive_local();
                    d.date = at.format("%Y-%m-%d").to_string().into();
                    d.time = at.format("%H:%M").to_string().into();
                }
            }
            When::Cron(expr) => match schedule::read_preset(expr) {
                Some((preset, hour, minute, day)) => {
                    d.repeat = Repeat::Preset(preset);
                    d.time = format!("{hour:02}:{minute:02}").into();
                    d.day = day;
                }
                None => {
                    d.repeat = Repeat::Custom;
                    d.cron = expr.as_str().into();
                }
            },
        }
        d.editing = Some(s.id);
        d.action = s.action;
        d.target = s.target;
        d.worktree = s.worktree;
        d.agent = s.agent_profile.clone();
        d.enabled = s.enabled;
        d.advanced = s.grace_min != DEFAULT_GRACE_MIN;
        d.grace = s.grace_min.to_string().into();
        d.name = s.name.as_str().into();
        d.prompt.insert(&s.prompt);
        d.command = s.command.as_str().into();
        d.opened = Some((d.when(tz).ok(), d.agent.clone()));
        d
    }

    /// The text fields on screen, in Tab order.
    pub fn visible(&self) -> Vec<Field> {
        let mut fields = vec![Field::Name];
        fields.push(match self.action {
            ScheduleAction::Agent => Field::Prompt,
            ScheduleAction::Command => Field::Command,
        });
        match self.repeat {
            Repeat::Once => fields.extend([Field::Date, Field::Time]),
            Repeat::Preset(_) => fields.push(Field::Time),
            Repeat::Custom => fields.push(Field::Cron),
        }
        if self.advanced {
            fields.push(Field::Grace);
        }
        fields
    }

    pub fn input(&self, f: Field) -> &Input {
        match f {
            Field::Name => &self.name,
            Field::Prompt => self.prompt.input(),
            Field::Command => &self.command,
            Field::Date => &self.date,
            Field::Time => &self.time,
            Field::Cron => &self.cron,
            Field::Grace => &self.grace,
        }
    }

    pub fn input_mut(&mut self, f: Field) -> &mut Input {
        match f {
            Field::Name => &mut self.name,
            Field::Prompt => self.prompt.input_mut(),
            Field::Command => &mut self.command,
            Field::Date => &mut self.date,
            Field::Time => &mut self.time,
            Field::Cron => &mut self.cron,
            Field::Grace => &mut self.grace,
        }
    }

    pub fn prompt_mut(&mut self) -> &mut TextBox {
        &mut self.prompt
    }

    /// The "Once | Repeat" choice; a repeating one keeps its kind.
    pub fn set_repeating(&mut self, on: bool) {
        if !on {
            self.repeat = Repeat::Once;
        } else if self.repeat == Repeat::Once {
            self.repeat = Repeat::Preset(Preset::Daily);
        }
    }

    /// The time the form describes. Messages are user copy.
    pub fn when<Tz: TimeZone>(&self, tz: &Tz) -> Result<When, String> {
        let hhmm = || schedule::parse_hhmm(&self.time).ok_or("Time: use HH:MM.");
        Ok(match self.repeat {
            Repeat::Once => {
                let date = NaiveDate::parse_from_str(self.date.trim(), "%Y-%m-%d")
                    .map_err(|_| "Date: use YYYY-MM-DD.")?;
                let (hour, minute) = hhmm()?;
                let at = date
                    .and_hms_opt(hour, minute, 0)
                    .and_then(|at| tz.from_local_datetime(&at).earliest())
                    .ok_or("Time: not a valid time here.")?;
                When::Once(at.timestamp_millis())
            }
            Repeat::Preset(preset) => {
                let (hour, minute) = hhmm()?;
                When::Cron(schedule::preset_cron(preset, hour, minute, self.day))
            }
            Repeat::Custom => When::Cron(self.cron.trim().to_owned()),
        })
    }

    /// The next three runs after `now`.
    pub fn upcoming<Tz: TimeZone>(&self, now: i64, tz: &Tz) -> Result<Vec<i64>, String> {
        let when = self.when(tz)?;
        schedule::validate(&when, now, tz).map_err(|e| e.to_string())?;
        Ok(schedule::upcoming(&when, now, tz, 3))
    }

    /// Call after every change: keeps the keyboard on a field that is on screen, computes
    /// [`Self::preview`] again when the time changed, and validates the form.
    pub fn refresh<Tz: TimeZone>(&mut self, now: i64, tz: &Tz) {
        // A grace that cannot be saved must be on screen.
        self.advanced |= !(self.grace_min()).is_ok_and(|grace| grace <= schedule::MAX_GRACE_MIN);
        if !self.visible().contains(&self.focus) {
            self.focus = Field::Name;
        }
        let when = self.when(tz);
        if self.preview.as_ref().is_none_or(|(seen, _)| *seen != when) {
            let runs = self.upcoming(now, tz);
            self.preview = Some((when, runs));
        }
        self.problem = match self.assemble(now, tz) {
            Err(problem) => Some(problem),
            // A one-time schedule that already ran stays editable while its time is untouched.
            Ok(s) if matches!(s.when, When::Once(_)) && !s.enabled => None,
            // The stored result: the cron search does not run again for every keystroke.
            Ok(_) => self.preview().and_then(|runs| runs.as_ref().err().cloned()),
        };
    }

    /// Why the form cannot be saved, as of the last [`Self::refresh`].
    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    fn grace_min(&self) -> Result<u32, String> {
        (self.grace.trim().parse()).map_err(|_| "Grace is a number of minutes.".to_owned())
    }

    /// The next runs, or why there are none, as of the last [`Self::refresh`].
    pub fn preview(&self) -> Option<&Result<Vec<i64>, String>> {
        self.preview.as_ref().map(|(_, runs)| runs)
    }

    /// The schedule to save, or the first problem in user words.
    pub fn build<Tz: TimeZone>(&self, now: i64, tz: &Tz) -> Result<Schedule, String> {
        let s = self.assemble(now, tz)?;
        schedule::check(&s, now, tz)?;
        Ok(s)
    }

    /// The form as a schedule, checked for everything but whether its time can still run.
    fn assemble<Tz: TimeZone>(&self, now: i64, tz: &Tz) -> Result<Schedule, String> {
        let command = self.action == ScheduleAction::Command;
        // A command has no "Run as": what an agent choice left behind does not count.
        let target = if command {
            ScheduleTarget::Session
        } else {
            self.target
        };
        #[expect(
            clippy::unwrap_or_default,
            reason = "the default is the nil id, not a new one"
        )]
        let id = self.editing.unwrap_or_else(Ulid::new);
        let mut s = Schedule {
            id,
            project_id: self.project_id,
            name: self.name.trim().to_owned(),
            // A disabled one-time schedule: `check` applies every rule but the time's.
            enabled: false,
            action: self.action,
            agent_profile: self.agent.clone(),
            prompt: self.prompt.text().to_owned(),
            command: self.command.to_string(),
            target,
            worktree: self.worktree && self.git && target == ScheduleTarget::Task,
            when: When::Once(0),
            grace_min: DEFAULT_GRACE_MIN,
            next_run_at: None,
            created_at: now,
            updated_at: now,
            last_run: None,
        };
        schedule::check(&s, now, tz)?;
        let when = self.when(tz)?;
        s.grace_min = self.grace_min()?;
        schedule::check(&s, now, tz)?;
        // As the daemon does, a new time enables the schedule again.
        s.enabled = self.enabled || self.time_changed(&when);
        s.when = when;
        Ok(s)
    }

    fn time_changed(&self, when: &When) -> bool {
        (self.opened.as_ref()).is_none_or(|(opened, _)| opened.as_ref() != Some(when))
    }

    pub fn create_params(s: Schedule) -> ScheduleCreateParams {
        ScheduleCreateParams {
            project_id: s.project_id,
            name: s.name,
            action: s.action,
            agent_profile: s.agent_profile,
            prompt: s.prompt,
            command: s.command,
            target: s.target,
            worktree: s.worktree,
            when: s.when,
            grace_min: s.grace_min,
            enabled: s.enabled,
        }
    }

    pub fn update_params(s: Schedule) -> ScheduleUpdateParams {
        ScheduleUpdateParams {
            id: s.id,
            name: Some(s.name),
            action: Some(s.action),
            agent_profile: Some(s.agent_profile),
            prompt: Some(s.prompt),
            command: Some(s.command),
            target: Some(s.target),
            worktree: Some(s.worktree),
            when: Some(s.when),
            grace_min: Some(s.grace_min),
            enabled: Some(s.enabled),
        }
    }

    /// [`Self::update_params`] without what the user left alone: `enabled` is the daemon's to
    /// decide (a new `when` enables; the list's switch may have moved meanwhile), and an agent
    /// profile is checked only when sent (a removed one must not block other edits).
    pub fn update_request(&self, s: Schedule) -> ScheduleUpdateParams {
        let time_changed = self.time_changed(&s.when);
        let agent_kept = (self.opened.as_ref()).is_some_and(|(_, agent)| *agent == s.agent_profile);
        let mut params = Self::update_params(s);
        params.enabled = None;
        if !time_changed {
            params.when = None;
        }
        if agent_kept {
            params.agent_profile = None;
        }
        params
    }

    /// Types or pastes into the focused field; only the prompt takes line breaks.
    pub fn insert(&mut self, text: &str) {
        if self.focus == Field::Prompt {
            self.prompt.insert(text);
            return;
        }
        let line: String = text.chars().filter(|c| *c != '\r' && *c != '\n').collect();
        let focus = self.focus;
        self.input_mut(focus).insert(&line);
    }

    /// Enter in the prompt: a new line.
    pub fn new_line(&mut self) {
        self.prompt.key(DialogKey::Enter);
    }

    /// A press on `field` at byte `at`.
    pub fn click(&mut self, field: Field, at: usize, extend: bool, clicks: usize) {
        self.focus = field;
        self.input_mut(field).click(at, extend, clicks);
    }

    /// Tab (`forward`) or Shift+Tab inside the fields.
    pub fn step(&mut self, forward: bool) {
        let visible = self.visible();
        let Some(at) = visible.iter().position(|field| *field == self.focus) else {
            self.focus = Field::Name;
            return;
        };
        let to = if forward {
            (at + 1) % visible.len()
        } else {
            (at + visible.len() - 1) % visible.len()
        };
        self.focus = visible[to];
    }

    /// Tab (`forward`) or Shift+Tab has no field left: the keyboard goes to the buttons.
    pub fn at_edge(&self, forward: bool) -> bool {
        let visible = self.visible();
        if forward {
            visible.last() == Some(&self.focus)
        } else {
            visible.first() == Some(&self.focus)
        }
    }

    /// The keyboard came back from the buttons: Tab lands on the first field, Shift+Tab on the
    /// last.
    pub fn enter(&mut self, forward: bool) {
        let visible = self.visible();
        let to = if forward {
            visible.first()
        } else {
            visible.last()
        };
        self.focus = to.copied().unwrap_or(Field::Name);
    }

    /// A save starts: `false` while one is in flight.
    pub fn begin(&mut self) -> bool {
        if self.busy {
            return false;
        }
        self.busy = true;
        self.error = None;
        true
    }

    /// The connection was lost: the form stays; a save on its way will not report back.
    pub fn disconnected(&mut self) {
        if self.busy {
            self.failed(CLOSED_BEFORE_REPLY.into());
        }
    }

    /// The save was refused or its answer lost; the dialog stays open.
    pub fn failed(&mut self, error: String) {
        self.busy = false;
        self.error = Some(if answer_lost(&error) {
            "The connection closed while saving; check the schedule list before saving again."
                .into()
        } else {
            error
        });
    }
}

#[cfg(test)]
mod tests {
    use chrono::{FixedOffset, NaiveDate, TimeZone, Weekday};
    use mkrew_core::schedule::Preset;
    use mkrew_protocol::{Schedule, ScheduleAction, When};
    use ulid::Ulid;

    use super::*;
    use crate::text_box::Input;

    fn tz() -> FixedOffset {
        FixedOffset::east_opt(3600).unwrap()
    }

    fn at(d: u32, h: u32, m: u32) -> i64 {
        let naive = NaiveDate::from_ymd_opt(2026, 12, d)
            .unwrap()
            .and_hms_opt(h, m, 0)
            .unwrap();
        tz().from_local_datetime(&naive).unwrap().timestamp_millis()
    }

    fn set(d: &mut ScheduleDialog, f: Field, text: &str) {
        *d.input_mut(f) = Input::from(text);
    }

    #[test]
    fn a_lost_connection_keeps_the_form_and_frees_save() {
        let mut d = ScheduleDialog::new(Ulid::new(), at(18, 10, 0), &tz());
        set(&mut d, Field::Name, "nightly");
        d.disconnected();
        assert_eq!(d.error, None, "nothing was lost");
        assert!(d.begin());
        d.disconnected();
        assert!(!d.busy);
        assert_eq!(d.input(Field::Name).as_str(), "nightly");
        assert!(
            d.error
                .as_deref()
                .is_some_and(|e| e.contains("connection closed"))
        );
    }

    #[test]
    fn a_reply_lost_before_the_disconnect_still_says_to_check() {
        let mut d = ScheduleDialog::new(Ulid::new(), at(18, 10, 0), &tz());
        assert!(d.begin());
        d.failed(crate::client::CLOSED_BEFORE_REPLY.into());
        d.disconnected();
        assert!(
            d.error
                .as_deref()
                .is_some_and(|e| e.contains("before saving again"))
        );
    }

    #[test]
    fn a_new_dialog_defaults_to_tomorrow_nine_once() {
        let d = ScheduleDialog::new(Ulid::new(), at(18, 10, 0), &tz());
        assert_eq!(d.when(&tz()), Ok(When::Once(at(19, 9, 0))));
        assert_eq!(
            d.visible(),
            [Field::Name, Field::Prompt, Field::Date, Field::Time]
        );
    }

    #[test]
    fn fields_follow_the_choices() {
        let mut d = ScheduleDialog::new(Ulid::new(), at(18, 10, 0), &tz());
        d.action = ScheduleAction::Command;
        d.repeat = Repeat::Preset(Preset::Weekdays);
        assert_eq!(d.visible(), [Field::Name, Field::Command, Field::Time]);
        d.repeat = Repeat::Custom;
        d.advanced = true;
        assert_eq!(
            d.visible(),
            [Field::Name, Field::Command, Field::Cron, Field::Grace]
        );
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
        assert_eq!(
            d.upcoming(now, &tz()).unwrap(),
            vec![
                at(22, 7, 30),
                at(22, 7, 30) + week,
                at(22, 7, 30) + 2 * week
            ]
        );
        d.repeat = Repeat::Custom;
        set(&mut d, Field::Cron, "0 9 * *");
        assert!(d.upcoming(now, &tz()).unwrap_err().contains("5 fields"));
    }

    #[test]
    fn the_stored_preview_follows_the_time_fields() {
        let now = at(18, 10, 0);
        let mut d = ScheduleDialog::new(Ulid::new(), now, &tz());
        d.refresh(now, &tz());
        assert_eq!(d.preview(), Some(&Ok(vec![at(19, 9, 0)])));
        set(&mut d, Field::Time, "9h");
        d.refresh(now, &tz());
        assert_eq!(d.preview(), Some(&Err("Time: use HH:MM.".to_owned())));
        // A field that left the screen loses the keyboard.
        d.focus = Field::Date;
        d.repeat = Repeat::Custom;
        d.refresh(now, &tz());
        assert_eq!(d.focus, Field::Name);
    }

    #[test]
    fn build_reports_problems_in_user_words() {
        let now = at(18, 10, 0);
        let mut d = ScheduleDialog::new(Ulid::new(), now, &tz());
        assert_eq!(d.build(now, &tz()).unwrap_err(), "Enter a name.");
        set(&mut d, Field::Name, "triage");
        assert_eq!(
            d.build(now, &tz()).unwrap_err(),
            "Enter a prompt for the agent."
        );
        d.prompt_mut().insert("look at issues");
        set(&mut d, Field::Date, "2026-12-17");
        assert_eq!(d.build(now, &tz()).unwrap_err(), "the time is in the past");
        set(&mut d, Field::Date, "2026-13-01");
        assert_eq!(d.build(now, &tz()).unwrap_err(), "Date: use YYYY-MM-DD.");
        set(&mut d, Field::Date, "2026-12-19");
        d.advanced = true;
        set(&mut d, Field::Grace, "x");
        assert_eq!(
            d.build(now, &tz()).unwrap_err(),
            "Grace is a number of minutes."
        );
        set(&mut d, Field::Grace, "15");
        let s = d.build(now, &tz()).unwrap();
        assert_eq!(
            (s.name.as_str(), s.grace_min, s.when.clone()),
            ("triage", 15, When::Once(at(19, 9, 0)))
        );
    }

    fn daily(now: i64) -> Schedule {
        let mut d = ScheduleDialog::new(Ulid::new(), now, &tz());
        set(&mut d, Field::Name, "n");
        d.prompt_mut().insert("p");
        d.repeat = Repeat::Preset(Preset::Daily);
        set(&mut d, Field::Time, "06:15");
        d.build(now, &tz()).unwrap()
    }

    #[test]
    fn editing_reads_back_presets_and_keeps_the_id() {
        let saved = daily(at(18, 10, 0));
        let again = ScheduleDialog::edit(&saved, &tz());
        assert_eq!(again.editing, Some(saved.id));
        assert_eq!(again.repeat, Repeat::Preset(Preset::Daily));
        assert_eq!(again.input(Field::Time).as_str(), "06:15");
        let custom = ScheduleDialog::edit(
            &Schedule {
                when: When::Cron("*/5 * * * *".into()),
                ..saved
            },
            &tz(),
        );
        assert_eq!(custom.repeat, Repeat::Custom);
    }

    #[test]
    fn a_hidden_grace_is_kept_and_a_bad_one_is_shown() {
        let now = at(18, 10, 0);
        let saved = Schedule {
            grace_min: 15,
            ..daily(now)
        };
        let mut d = ScheduleDialog::edit(&saved, &tz());
        d.advanced = false;
        d.refresh(now, &tz());
        assert!(!d.advanced);
        assert_eq!(d.build(now, &tz()).unwrap().grace_min, 15);
        set(&mut d, Field::Grace, "x");
        d.refresh(now, &tz());
        assert!(d.advanced);
        assert_eq!(d.problem(), Some("Grace is a number of minutes."));
    }

    #[test]
    fn the_stored_problem_allows_what_build_allows() {
        let now = at(18, 10, 0);
        let mut d = ScheduleDialog::new(Ulid::new(), now, &tz());
        d.refresh(now, &tz());
        assert_eq!(d.problem(), Some("Enter a name."));
        // A one-time schedule that ran: disabled, its time past.
        let ran = Schedule {
            enabled: false,
            when: When::Once(at(17, 9, 0)),
            ..daily(now)
        };
        let mut d = ScheduleDialog::edit(&ran, &tz());
        d.refresh(now, &tz());
        assert_eq!(d.problem(), None);
        set(&mut d, Field::Time, "08:00");
        d.refresh(now, &tz());
        assert_eq!(d.problem(), Some("the time is in the past"));
    }

    #[test]
    fn an_update_sends_the_time_and_agent_only_when_changed() {
        let now = at(18, 10, 0);
        let saved = Schedule {
            enabled: false,
            agent_profile: Some("gone".into()),
            ..daily(now)
        };
        let mut d = ScheduleDialog::edit(&saved, &tz());
        set(&mut d, Field::Name, "renamed");
        let params = d.update_request(d.build(now, &tz()).unwrap());
        assert_eq!(
            (params.when, params.agent_profile, params.enabled),
            (None, None, None)
        );
        set(&mut d, Field::Time, "07:00");
        d.agent = None;
        let built = d.build(now, &tz()).unwrap();
        assert!(built.enabled);
        let params = d.update_request(built);
        assert_eq!(params.when, Some(When::Cron("0 7 * * *".into())));
        assert_eq!(params.agent_profile, Some(None));
    }
}
