//! `schedule.*` requests and the scheduler that fires due schedules (SPEC §7, §8, ADR 0127).

use std::sync::Arc;
use std::time::Duration;

use chrono::Local;
use mkrew_core::schedule;
use mkrew_protocol::*;
use mkrew_store::{Store, StoreError};
use ulid::Ulid;

use super::{Daemon, now_ms, ok, store_outcome};
use crate::notify::{Clicked, Notice, Notifier};
use crate::tabs::{pane_count, without_session};

/// Longest sleep between checks: a sleeping Mac stops tokio's clock, so the wall clock decides.
const MAX_SLEEP: Duration = Duration::from_secs(30);
/// The loop's own wake-up delay does not count as late, so a grace of 0 still fires.
const ON_TIME_MS: i64 = 1_000;
const COLS: u16 = 120;
const ROWS: u16 = 30;
/// A full Scheduled tab opens the next one. Layouts are binary trees, so this also bounds their
/// depth: serde_json refuses to read JSON nested 128 deep.
const MAX_TAB_PANES: usize = 8;

/// `Scheduled`, `Scheduled 2`, ...
fn schedule_tab_title(n: u32) -> String {
    match n {
        1 => schedule::TAB_TITLE.to_string(),
        n => format!("{} {n}", schedule::TAB_TITLE),
    }
}

fn is_schedule_tab(title: &str) -> bool {
    title.strip_prefix(schedule::TAB_TITLE).is_some_and(|rest| {
        rest.is_empty()
            || rest
                .strip_prefix(' ')
                .is_some_and(|n| n.parse::<u32>().is_ok())
    })
}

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
        if let Some(id) = &p.agent_profile
            && let Err(outcome) = self.check_profile_kind(id, mkrew_core::ProfileKind::Agent)
        {
            return outcome;
        }
        let now = now_ms();
        let s = Schedule {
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
        };
        let saved = save_schedule(&self.store(), s, None);
        self.schedule_saved(saved)
    }

    pub(super) fn schedule_update(&self, p: ScheduleUpdateParams) -> Outcome {
        if let Some(Some(id)) = &p.agent_profile
            && let Err(outcome) = self.check_profile_kind(id, mkrew_core::ProfileKind::Agent)
        {
            return outcome;
        }
        // One lock from read to save, so a concurrent delete or edit is not undone.
        let store = self.store();
        let mut s = match store.schedule(p.id) {
            Ok(s) => s,
            Err(e) => return store_outcome::<()>(Err(e)),
        };
        let was_enabled = s.enabled;
        let same_when = p.when.as_ref().is_none_or(|when| *when == s.when);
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
        // An unchanged time keeps its next run, which may be due and not yet handled.
        let due = s
            .next_run_at
            .filter(|_| was_enabled && s.enabled && same_when);
        let saved = save_schedule(&store, s, due);
        drop(store);
        self.schedule_saved(saved)
    }

    fn schedule_saved(&self, saved: Result<Schedule, Outcome>) -> Outcome {
        match saved {
            Ok(saved) => {
                self.schedule_changed(saved.project_id);
                ok(&saved)
            }
            Err(outcome) => outcome,
        }
    }

    pub(super) fn schedule_delete(&self, p: ScheduleRef) -> Outcome {
        let removed = {
            let store = self.store();
            store
                .schedule(p.id)
                .and_then(|s| store.remove_schedule(p.id).map(|()| s.project_id))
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
        store_outcome(
            store
                .schedule(p.id)
                .and_then(|_| store.schedule_runs(p.id, p.limit)),
        )
    }

    /// Tells clients and wakes the scheduler so it re-reads the next due time.
    pub(super) fn schedule_changed(&self, project_id: Ulid) {
        let event = Event::ScheduleChanged(ScheduleChangedEvent { project_id });
        let _ = self.hub.events.send(event);
        self.schedule_wake.notify_one();
    }

    /// Fires due schedules until aborted. Each wake compares against the wall clock.
    pub(super) async fn run_schedules(self: Arc<Self>, notifier: Option<Arc<dyn Notifier>>) {
        let (clicked, mut clicks) = tokio::sync::mpsc::unbounded_channel::<Notice>();
        loop {
            let now = now_ms();
            let handled = self.fire_due(now, notifier.as_deref(), &clicked).await;
            // A fresh clock: a fire takes time, and a run that came due meanwhile must stay.
            let handled = handled.and_then(|()| self.refresh_next(now_ms()));
            // Past `now`, not all rows: a due row left unclaimed (unreadable) must not spin.
            let next = handled.and_then(|()| self.store().next_schedule_at(now));
            // After a store error, wait the full sleep instead of spinning on a due row.
            let wait = match next {
                Ok(Some(at)) => {
                    Duration::from_millis(u64::try_from(at - now_ms()).unwrap_or(0)).min(MAX_SLEEP)
                }
                Ok(None) => MAX_SLEEP,
                Err(e) => {
                    tracing::error!("scheduler failed: {e}");
                    MAX_SLEEP
                }
            };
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

    /// `next_run_at` is absolute, so a time zone change or a corrected clock leaves it stale
    /// (spec §5): cron rows not yet due get it computed again. Due rows are left to
    /// [`Self::claim_due`].
    fn refresh_next(&self, now: i64) -> Result<(), StoreError> {
        let mut changed = Vec::new();
        {
            let store = self.store();
            for s in store.schedules(None)? {
                let Some(at) = s.next_run_at else {
                    continue;
                };
                if !s.enabled || at <= now || !matches!(s.when, When::Cron(_)) {
                    continue;
                }
                let Some(next) = schedule::next_due(&s.when, now, &Local) else {
                    continue;
                };
                if next != at {
                    store.set_schedule_next(s.id, Some(next), true)?;
                    changed.push(s.project_id);
                }
            }
        }
        changed.sort_unstable();
        changed.dedup();
        for project_id in changed {
            self.schedule_changed(project_id);
        }
        Ok(())
    }

    /// The earliest schedule due at `now`, already advanced past that run (`next_run_at` in the
    /// returned copy is the claimed one). Read and advance share one store lock and nothing
    /// writes the row after the fire, so a disable, edit or delete made meanwhile stays.
    fn claim_due(&self, now: i64) -> Result<Option<Schedule>, StoreError> {
        let store = self.store();
        let Some(s) = store.due_schedules(now)?.into_iter().next() else {
            return Ok(None);
        };
        // Never before `now`, even if the clock was just set back: it must not stay due.
        let next = schedule::next_due(&s.when, now_ms().max(now), &Local);
        store.set_schedule_next(s.id, next, next.is_some())?;
        Ok(Some(s))
    }

    /// One claim per run: a fire awaits, and the user may change the others meanwhile.
    async fn fire_due(
        &self,
        now: i64,
        notifier: Option<&dyn Notifier>,
        clicked: &Clicked,
    ) -> Result<(), StoreError> {
        while let Some(s) = self.claim_due(now)? {
            let Some(due_at) = s.next_run_at else {
                continue;
            };
            match schedule::decide(now - ON_TIME_MS, due_at, s.grace_min) {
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
            self.schedule_changed(s.project_id);
        }
        Ok(())
    }

    /// `schedule.run_now`: fires at once, busy or disabled, and keeps the next run. Refused in
    /// an archived workspace. No notification: the user just clicked.
    pub(super) async fn schedule_run_now(&self, p: ScheduleRef) -> Outcome {
        let found = {
            let store = self.store();
            store.schedule(p.id).and_then(|s| {
                let project = store.get_project(s.project_id)?;
                Ok((s, project.archived))
            })
        };
        let s = match found {
            Ok((s, false)) => s,
            Ok((_, true)) => {
                let message = "the workspace is archived; restore it to run its schedules";
                return Outcome::error(ErrorCode::InvalidState, message);
            }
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
        let blocker = if manual {
            None
        } else {
            self.schedule_busy(s.id)
        };
        if blocker.is_some() {
            run.status = RunStatus::SkippedBusy;
            // Carried forward, so the blocker is still known after any number of skips.
            run.session_id = blocker;
        } else {
            match self.start_schedule(s, &mut run.task_id).await {
                Ok(session) => run.session_id = Some(session),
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

    /// The session that blocks the next timed run: that of the newest run with one (a started
    /// run, or a skip that carried it), while it is starting, working or waiting for input.
    fn schedule_busy(&self, id: Ulid) -> Option<Ulid> {
        let store = self.store();
        let runs = store.schedule_runs(id, 50).ok()?;
        let session = runs.iter().find_map(|r| r.session_id)?;
        let state = store.get_session(session).ok()?.state;
        matches!(
            state,
            SessionState::Starting | SessionState::Working | SessionState::NeedsInput
        )
        .then_some(session)
    }

    /// Starts what `s` asks for and returns the session. A board run stores its card in
    /// `task_id` as soon as it exists, so a run that then fails still names it.
    async fn start_schedule(
        &self,
        s: &Schedule,
        task_id: &mut Option<Ulid>,
    ) -> Result<Ulid, String> {
        let project = self
            .store()
            .get_project(s.project_id)
            .map_err(|e| e.to_string())?;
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
                *task_id = Some(task.id);
                let spawned: SessionSpawnResult = self
                    .task_run(TaskRunParams {
                        task_id: task.id,
                        cols: COLS,
                        rows: ROWS,
                    })
                    .await
                    .into_result()
                    .map_err(response_reason)?;
                Ok(spawned.session_id)
            }
            (ScheduleAction::Agent, ScheduleTarget::Session) => {
                let id = s
                    .agent_profile
                    .clone()
                    .or_else(|| project.default_agent.clone())
                    .ok_or("the workspace has no default agent; pick an agent for this schedule")?;
                self.check_profile_kind(&id, mkrew_core::ProfileKind::Agent)
                    .map_err(reason)?;
                let mut profile = self.load_profile(&id).map_err(reason)?;
                let typed = super::deliver_prompt(&mut profile, &s.prompt);
                self.start_in_schedule_tab(project, profile, s, typed)
            }
            (ScheduleAction::Command, _) => {
                let id = project.default_shell.as_deref().unwrap_or("shell");
                let profile = self.load_profile(id).map_err(reason)?;
                let program = crate::launch::program(&profile);
                let typed = Some(mkrew_core::run::typed_line(&program, &s.command, false));
                self.start_in_schedule_tab(project, profile, s, typed)
            }
        }
    }

    /// Starts the session and adds it as a pane of one of the workspace's "Scheduled" tabs.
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
        // The session runs from here on: a tab error must not turn the run into a failed one.
        match self.add_schedule_pane(project_id, s.id, session) {
            Ok(tabs) => {
                for tab in tabs {
                    let _ = self.hub.events.send(Event::TabUpdated(tab));
                }
            }
            Err(e) => tracing::warn!(%session, "pane not added to a Scheduled tab: {e}"),
        }
        Ok(session)
    }

    /// Takes the panes of the schedule's finished runs out of the Scheduled tabs, then places
    /// `session` in the first of those tabs with room. Returns the tabs it changed.
    /// No session is killed: `idle` is read off the screen, so a silent command may still run.
    fn add_schedule_pane(
        &self,
        project_id: Ulid,
        schedule_id: Ulid,
        session: Ulid,
    ) -> Result<Vec<TerminalTab>, StoreError> {
        // One lock, so a concurrent `tab.set_layout` is not overwritten.
        let store = self.store();
        let mut tabs = store.list_tabs(project_id)?;
        let mut changed = vec![false; tabs.len()];
        // The new run is not recorded yet, so every session here is an earlier one.
        let earlier = store.schedule_runs(schedule_id, 50)?;
        for id in earlier.iter().filter_map(|r| r.session_id) {
            let Ok(old) = store.get_session(id) else {
                continue;
            };
            if !matches!(
                old.state,
                SessionState::Idle | SessionState::Done | SessionState::Exited
            ) {
                continue;
            }
            for (tab, changed) in tabs.iter_mut().zip(&mut changed) {
                if is_schedule_tab(&tab.title)
                    && let Some(layout) = without_session(&tab.layout, id)
                {
                    tab.layout = layout;
                    *changed = true;
                }
            }
        }
        // Under the same lock as the exit's `leave_tabs`: a session that is already gone gets
        // no pane, and one that exits later finds its pane.
        if store.get_session(session)?.state != SessionState::Exited {
            let mut n = 1;
            let target = loop {
                let title = schedule_tab_title(n);
                let room = tabs
                    .iter()
                    .position(|t| t.title == title && pane_count(&t.layout) < MAX_TAB_PANES);
                if let Some(at) = room {
                    break at;
                }
                if !tabs.iter().any(|t| t.title == title) {
                    tabs.push(store.create_tab(project_id, &title, None)?);
                    changed.push(false);
                    break tabs.len() - 1;
                }
                n += 1;
            };
            // The new pane goes beside what the tab already has (the user's splits and file
            // panes stay).
            let tab = &mut tabs[target];
            let leaf = serde_json::json!({ "session": session.to_string() });
            tab.layout = if tab.layout.is_null() {
                leaf
            } else {
                let panes = pane_count(&tab.layout) as f64;
                serde_json::json!({
                    "split": "vertical",
                    "ratio": panes / (panes + 1.0),
                    "children": [tab.layout.take(), leaf],
                })
            };
            changed[target] = true;
        }
        let updated = tabs
            .iter()
            .zip(changed)
            .filter(|(_, changed)| *changed)
            .map(|(tab, _)| store.set_tab_layout(tab.id, &tab.layout))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(updated)
    }

    fn notify_run(
        &self,
        notifier: &dyn Notifier,
        clicked: &Clicked,
        s: &Schedule,
        run: &ScheduleRun,
    ) {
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
            pr: None,
            state: None,
        };
        notifier.show(notice, clicked.clone());
    }
}

/// Checks and saves `s`. `due` is a stored next run to keep; `None` computes it from now.
fn save_schedule(store: &Store, mut s: Schedule, due: Option<i64>) -> Result<Schedule, Outcome> {
    let now = now_ms();
    // A kept run may be past: check as of just before it.
    let as_of = due.map_or(now, |due| now.min(due - 1));
    schedule::check(&s, as_of, &Local)
        .map_err(|message| Outcome::error(ErrorCode::InvalidRequest, message))?;
    s.next_run_at = if s.enabled {
        due.or_else(|| schedule::next_due(&s.when, now, &Local))
    } else {
        None
    };
    s.updated_at = now;
    store
        .save_schedule(&s)
        .map_err(|e| store_outcome::<()>(Err(e)))
}

#[cfg(test)]
mod tests {
    use mkrew_core::Paths;

    use super::*;

    fn due(project_id: Ulid, when: When, next_run_at: i64) -> Schedule {
        Schedule {
            id: Ulid::new(),
            project_id,
            name: "s".into(),
            enabled: true,
            action: ScheduleAction::Agent,
            agent_profile: None,
            prompt: "p".into(),
            command: String::new(),
            target: ScheduleTarget::Session,
            worktree: false,
            when,
            grace_min: 60,
            next_run_at: Some(next_run_at),
            created_at: 1,
            updated_at: 1,
            last_run: None,
        }
    }

    fn daemon(dir: &tempfile::TempDir, store: Store) -> Arc<Daemon> {
        let paths = Paths {
            data_dir: dir.path().into(),
            config_dir: dir.path().into(),
            socket: String::new(),
        };
        Daemon::new(store, paths)
    }

    fn session(project_id: Ulid, kind: SessionKind, state: SessionState) -> Session {
        Session {
            id: Ulid::new(),
            task_id: None,
            project_id,
            agent_profile: "fake".into(),
            kind,
            title: None,
            terminal_title: None,
            color: None,
            pinned: false,
            position: 0.0,
            native_session_id: None,
            state,
            state_source: StateSource::Daemon,
            state_changed_at: 1,
            exit_code: None,
            cols: COLS,
            rows: ROWS,
            started_at: 1,
            ended_at: None,
            plan_path: None,
            tsp: TspState::Off,
        }
    }

    // Command shells never exit, so without a cap every run nested the tab's layout one level
    // deeper until it could no longer be read. Fires are the pane placement and the run row.
    #[test]
    fn many_runs_keep_the_scheduled_tabs_small_and_readable() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("mkrew.db")).unwrap();
        let project = store.add_project(dir.path(), None).unwrap();
        let [busy, idle] = [(); 2].map(|()| {
            let s = due(project.id, When::Once(1), 1);
            store.save_schedule(&s).unwrap().id
        });
        let daemon = daemon(&dir, store);
        let mut at = 0;
        let mut fire = |schedule_id: Ulid, state: SessionState| {
            let new = session(project.id, SessionKind::Shell, state);
            daemon.store().insert_session(&new).unwrap();
            daemon
                .add_schedule_pane(project.id, schedule_id, new.id)
                .unwrap();
            at += 1;
            daemon.record(&ScheduleRun {
                id: Ulid::new(),
                schedule_id,
                due_at: at,
                at,
                status: RunStatus::Started,
                manual: true,
                session_id: Some(new.id),
                task_id: None,
                error: None,
            });
            new.id
        };
        let panes = || -> Vec<usize> {
            let tabs = daemon.store().list_tabs(project.id).unwrap();
            tabs.iter().map(|t| pane_count(&t.layout)).collect()
        };

        for _ in 0..70 {
            fire(busy, SessionState::Working);
        }
        assert_eq!(panes(), [8, 8, 8, 8, 8, 8, 8, 8, 6]);

        // A finished run's pane makes way for the next one of its schedule; its shell stays.
        let old = fire(idle, SessionState::Idle);
        for _ in 0..69 {
            fire(idle, SessionState::Idle);
        }
        assert_eq!(panes(), [8, 8, 8, 8, 8, 8, 8, 8, 7]);
        assert_eq!(
            daemon.store().get_session(old).unwrap().state,
            SessionState::Idle
        );
        let tabs = daemon.store().list_tabs(project.id).unwrap();
        assert!(
            tabs.iter()
                .all(|t| !t.layout.to_string().contains(&old.to_string()))
        );

        // Gone before it was placed: no dead pane (the earlier idle one still leaves).
        let gone = fire(idle, SessionState::Exited);
        assert_eq!(panes(), [8, 8, 8, 8, 8, 8, 8, 8, 6]);
        let tabs = daemon.store().list_tabs(project.id).unwrap();
        assert!(
            tabs.iter()
                .all(|t| !t.layout.to_string().contains(&gone.to_string()))
        );
    }

    #[test]
    fn a_stale_next_run_is_computed_again_unless_it_is_due() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("mkrew.db")).unwrap();
        let project = store.add_project(dir.path(), None).unwrap();
        let cron = When::Cron("0 2 * * *".into());
        let now = now_ms();
        let stale = due(project.id, cron.clone(), now + 30 * 86_400_000);
        let stale = store.save_schedule(&stale).unwrap().id;
        let late = store
            .save_schedule(&due(project.id, cron.clone(), 1))
            .unwrap()
            .id;
        let daemon = daemon(&dir, store);

        daemon.refresh_next(now).unwrap();

        let next = |id| daemon.store().schedule(id).unwrap().next_run_at;
        assert_eq!(next(stale), schedule::next_due(&cron, now, &Local));
        assert_eq!(next(late), Some(1));
    }

    // A fire runs between two claims: what the user does then must not be written over.
    #[test]
    fn a_change_made_while_a_run_fires_is_kept() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("mkrew.db")).unwrap();
        let project = store.add_project(dir.path(), None).unwrap();
        let cron = When::Cron("0 2 * * *".into());
        let first = store.save_schedule(&due(project.id, cron, 1)).unwrap();
        let second = store
            .save_schedule(&due(project.id, When::Once(2), 2))
            .unwrap();
        let daemon = daemon(&dir, store);
        let now = now_ms();

        let claimed = daemon.claim_due(now).unwrap().unwrap();
        assert_eq!((claimed.id, claimed.next_run_at), (first.id, Some(1)));
        for id in [first.id, second.id] {
            daemon
                .schedule_update(ScheduleUpdateParams {
                    id,
                    enabled: Some(false),
                    ..Default::default()
                })
                .into_result::<Schedule>()
                .unwrap();
        }

        assert!(daemon.claim_due(now).unwrap().is_none());
        for id in [first.id, second.id] {
            let s = daemon.store().schedule(id).unwrap();
            assert_eq!((s.enabled, s.next_run_at), (false, None));
        }
    }

    #[tokio::test]
    async fn a_busy_session_still_blocks_after_more_skips_than_runs_are_read() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("mkrew.db")).unwrap();
        let project = store.add_project(dir.path(), None).unwrap();
        let s = store
            .save_schedule(&due(project.id, When::Once(1), 1))
            .unwrap();
        let session = session(project.id, SessionKind::Agent, SessionState::Working);
        store.insert_session(&session).unwrap();
        store
            .add_schedule_run(&ScheduleRun {
                id: Ulid::new(),
                schedule_id: s.id,
                due_at: 1,
                at: 1,
                status: RunStatus::Started,
                manual: false,
                session_id: Some(session.id),
                task_id: None,
                error: None,
            })
            .unwrap();
        let daemon = daemon(&dir, store);
        let (clicked, _clicks) = tokio::sync::mpsc::unbounded_channel();

        for skip in 0..60 {
            let run = daemon.fire(&s, 1, false, None, &clicked).await;
            assert_eq!(
                (run.status, run.session_id),
                (RunStatus::SkippedBusy, Some(session.id)),
                "skip {skip}"
            );
        }
    }

    // No `serve`, so no scheduler: the due run stays unhandled.
    #[test]
    fn an_edit_keeps_a_due_run_that_is_not_handled_yet() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("mkrew.db")).unwrap();
        let project = store.add_project(dir.path(), None).unwrap();
        let made = store
            .save_schedule(&due(project.id, When::Once(1), 1))
            .unwrap();
        let daemon = daemon(&dir, store);

        let renamed: Schedule = daemon
            .schedule_update(ScheduleUpdateParams {
                id: made.id,
                name: Some("renamed".into()),
                when: Some(When::Once(1)),
                ..Default::default()
            })
            .into_result()
            .unwrap();

        assert_eq!(
            (renamed.name.as_str(), renamed.next_run_at),
            ("renamed", Some(1))
        );
    }
}
