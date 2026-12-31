//! The Run button (SPEC §10, ADR 0018): per-command state from the session list, the ports
//! each run session printed, and the button/menu/pane texts. Pure; `main.rs` renders it.

use std::collections::{HashMap, HashSet};

use crate::icons::Icon;
use crate::theme::Theme;
use mkrew_core::run::{MAX_PORTS, command_name};
use mkrew_protocol::{Event, Project, Session, SessionPortsEvent, SessionState};
use ulid::Ulid;

/// What a Run control asks the daemon to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunAction {
    Start,
    Restart,
    Stop,
}

/// The glyph color of a Run control (the sidebar's run icons and the Run pill's menu): Start
/// and Restart gray (color is for status only), Stop red (it ends processes).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionColors {
    pub fg: u32,
}

pub fn action_colors(action: RunAction, theme: &Theme) -> ActionColors {
    let fg = match action {
        RunAction::Start | RunAction::Restart => theme.text_muted,
        RunAction::Stop => theme.status_exited,
    };
    ActionColors { fg }
}

/// Ports of live run sessions: loaded per workspace with `session.ports`, then kept live by
/// `session.ports` events; dropped when the session exits.
#[derive(Debug, Default)]
pub struct Ports {
    by_session: HashMap<Ulid, Vec<u16>>,
    requested: HashSet<Ulid>,
}

impl Ports {
    /// The workspaces among `project_ids` not requested yet, marked requested.
    pub fn to_request(&mut self, project_ids: impl IntoIterator<Item = Ulid>) -> Vec<Ulid> {
        project_ids
            .into_iter()
            .filter(|id| self.requested.insert(*id))
            .collect()
    }

    /// `project_id`'s `session.ports` failed: asked again next time.
    pub fn request_failed(&mut self, project_id: Ulid) {
        self.requested.remove(&project_id);
    }

    /// Keeps a `session.ports` event, drops an exited session; whether anything changed.
    pub fn apply(&mut self, event: &Event) -> bool {
        match event {
            Event::SessionPorts(ports) => self.keep(ports.clone()),
            Event::SessionExited(exited) => self.by_session.remove(&exited.session_id).is_some(),
            _ => false,
        }
    }

    /// Keeps one workspace's `session.ports` answer; whether anything changed.
    pub fn load(&mut self, listed: Vec<SessionPortsEvent>) -> bool {
        let mut changed = false;
        for ports in listed {
            changed |= self.keep(ports);
        }
        changed
    }

    /// A session's list only grows, so the longer one wins (an answer read before an event
    /// handled first does not undo it).
    fn keep(&mut self, ports: SessionPortsEvent) -> bool {
        match self.by_session.get(&ports.session_id) {
            Some(known) if known.len() >= ports.ports.len() => false,
            _ => {
                self.by_session.insert(ports.session_id, ports.ports);
                true
            }
        }
    }

    pub fn get(&self, session_id: Ulid) -> &[u16] {
        self.by_session.get(&session_id).map_or(&[], Vec::as_slice)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RowState {
    /// Never started (or its sessions are gone).
    Stopped,
    Running(SessionState),
    /// Its newest session ended. The exit code is not shown: a killed process reports a
    /// huge Windows status that reads like a timestamp.
    Exited,
}

/// One configured command.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub name: String,
    pub state: RowState,
    /// Its live session, else its newest one.
    pub session_id: Option<Ulid>,
    pub ports: Vec<u16>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Summary {
    /// The configured commands in order.
    pub rows: Vec<Row>,
    /// Live run sessions whose command left the config.
    pub stray: usize,
}

impl Summary {
    /// Configured commands running now.
    pub fn live(&self) -> usize {
        self.rows
            .iter()
            .filter(|row| matches!(row.state, RowState::Running(_)))
            .count()
    }

    /// Anything to restart or stop.
    pub fn any_live(&self) -> bool {
        self.live() > 0 || self.stray > 0
    }

    /// Something runs but not every configured command.
    pub fn warning(&self) -> bool {
        self.any_live() && self.live() < self.rows.len()
    }

    /// Distinct ports of the running commands, in config order.
    pub fn ports(&self) -> Vec<u16> {
        let mut ports = Vec::new();
        for port in self.rows.iter().flat_map(|row| &row.ports) {
            if !ports.contains(port) {
                ports.push(*port);
            }
        }
        ports
    }

    /// The pill's words: `Run`, else `2 running`; `1/2 running` when one is down (the dot
    /// turns amber, the icon + text rule of SPEC §11).
    pub fn label(&self) -> String {
        if !self.any_live() {
            "Run".to_owned()
        } else if self.warning() {
            format!("{}/{} running", self.live(), self.rows.len())
        } else {
            format!("{} running", self.live() + self.stray)
        }
    }

    /// The pill's ports in config order, `:8080 :5180` (`+N` past [`MAX_PORTS`]); `None`
    /// without any.
    pub fn ports_text(&self) -> Option<String> {
        let ports = self.ports();
        if ports.is_empty() {
            return None;
        }
        let mut text = (ports.iter().take(MAX_PORTS))
            .map(|p| format!(":{p}"))
            .collect::<Vec<_>>()
            .join(" ");
        if ports.len() > MAX_PORTS {
            text.push_str(&format!(" +{}", ports.len() - MAX_PORTS));
        }
        Some(text)
    }

    /// One line per command: `BE — :8080`, `FE — no port yet`, `API — stopped`.
    pub fn tooltip(&self) -> String {
        self.rows
            .iter()
            .map(|row| {
                let what = match &row.state {
                    RowState::Running(_) if row.ports.is_empty() => "no port yet".to_owned(),
                    RowState::Running(_) => row
                        .ports
                        .iter()
                        .map(|p| format!(":{p}"))
                        .collect::<Vec<_>>()
                        .join(" "),
                    other => state_text(other)
                        .trim_start_matches(['○', '✕', ' '])
                        .to_owned(),
                };
                format!("{} — {what}", row.name)
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}

/// The state of `project`'s run commands.
pub fn summary(project: &Project, sessions: &[Session], ports: &Ports) -> Summary {
    let runs: Vec<(&str, &Session)> = sessions
        .iter()
        .filter(|s| s.project_id == project.id)
        .filter_map(|s| Some((command_name(s)?, s)))
        .collect();
    let rows = project
        .run_commands
        .iter()
        .map(|command| {
            let mine = || {
                runs.iter()
                    .filter(|(name, _)| *name == command.name)
                    .map(|(_, s)| *s)
            };
            let live = mine().find(|s| s.state != SessionState::Exited);
            let newest = mine().max_by_key(|s| (s.started_at, s.id));
            let name = command.name.clone();
            match (live, newest) {
                (Some(s), _) => Row {
                    name,
                    state: RowState::Running(s.state),
                    session_id: Some(s.id),
                    ports: ports.get(s.id).to_vec(),
                },
                (None, Some(s)) => Row {
                    name,
                    state: RowState::Exited,
                    session_id: Some(s.id),
                    ports: Vec::new(),
                },
                (None, None) => Row {
                    name,
                    state: RowState::Stopped,
                    session_id: None,
                    ports: Vec::new(),
                },
            }
        })
        .collect();
    let stray = runs
        .iter()
        .filter(|(name, s)| {
            s.state != SessionState::Exited && !project.run_commands.iter().any(|c| c.name == *name)
        })
        .count();
    Summary { rows, stray }
}

/// Icon + text of a command's state (SPEC §11: never color alone).
pub fn state_text(state: &RowState) -> String {
    match state {
        RowState::Stopped => "○ stopped".to_owned(),
        RowState::Running(_) => "● running".to_owned(),
        RowState::Exited => "✕ exited".to_owned(),
    }
}

/// A per-command Run control: its glyph, tooltip and action.
pub type Control = (Icon, &'static str, RunAction);

/// The controls of one command row in the sidebar and the Run menu (SPEC §10): ↻ and ■ while it
/// runs (only ■ for a command that left the config: nothing to restart it from), ▶ otherwise.
/// The last one is the row's main action.
pub fn controls(live: bool, configured: bool) -> &'static [Control] {
    const RESTART: Control = (Icon::RotateCw, "Restart this command", RunAction::Restart);
    const STOP: Control = (Icon::CircleStop, "Stop this command", RunAction::Stop);
    const START: Control = (Icon::Play, "Run this command", RunAction::Start);
    match (live, configured) {
        (true, true) => &[RESTART, STOP],
        (true, false) => &[STOP],
        (false, _) => &[START],
    }
}

/// The run requests in flight (spec 4.4), by workspace and command; a request for all commands
/// (`None`) covers each of them.
#[derive(Debug, Default)]
pub struct Pending {
    requests: Vec<PendingRun>,
    /// Tells a request from a later one for the same command.
    last: u64,
}

#[derive(Debug)]
struct PendingRun {
    project_id: Ulid,
    name: Option<String>,
    action: RunAction,
    ticket: u64,
    /// The sessions a stop asked about: one started after its reply is not waited for.
    targets: Vec<Ulid>,
    /// The daemon replied (only a stop outlives that).
    answered: bool,
}

impl PendingRun {
    /// Still to show. A stop is over once it is answered and nothing it asked about runs.
    fn holds(&self, sessions: &[Session]) -> bool {
        self.action != RunAction::Stop
            || !self.answered
            || sessions
                .iter()
                .any(|s| s.state != SessionState::Exited && self.targets.contains(&s.id))
    }
}

/// The live run sessions of `name` (`None` = every command).
fn live_runs<'a>(
    sessions: &'a [Session],
    project_id: Ulid,
    name: Option<&'a str>,
) -> impl Iterator<Item = &'a Session> {
    sessions.iter().filter(move |s| {
        s.project_id == project_id
            && s.state != SessionState::Exited
            && command_name(s).is_some_and(|command| name.is_none_or(|n| n == command))
    })
}

impl Pending {
    /// Remembers a request about to be sent; `None` = one in flight covers it, send nothing.
    pub fn begin(
        &mut self,
        project_id: Ulid,
        name: Option<&str>,
        action: RunAction,
        sessions: &[Session],
    ) -> Option<u64> {
        self.exited(sessions);
        if self.covers(project_id, name, sessions) {
            return None;
        }
        // The new request replaces the one it names; one for all replaces every one.
        self.requests.retain(|r| {
            r.project_id != project_id || name.is_some_and(|name| r.name.as_deref() != Some(name))
        });
        self.last += 1;
        self.requests.push(PendingRun {
            project_id,
            name: name.map(str::to_owned),
            action,
            ticket: self.last,
            targets: match action {
                RunAction::Stop => (live_runs(sessions, project_id, name).map(|s| s.id)).collect(),
                RunAction::Start | RunAction::Restart => Vec::new(),
            },
            answered: false,
        });
        Some(self.last)
    }

    /// A request in flight already does what a press for `name` (`None` = all) would ask.
    pub fn covers(&self, project_id: Ulid, name: Option<&str>, sessions: &[Session]) -> bool {
        match name {
            Some(name) => self.state(project_id, name, sessions).is_some(),
            // Not a "Stop all" with a command running that was started after it.
            None => (self.requests.iter()).any(|r| {
                r.project_id == project_id
                    && r.name.is_none()
                    && (r.action != RunAction::Stop
                        || live_runs(sessions, project_id, None).all(|s| r.targets.contains(&s.id)))
            }),
        }
    }

    /// What `name` is waiting for: its own request, else the one for all.
    pub fn state(&self, project_id: Ulid, name: &str, sessions: &[Session]) -> Option<RunAction> {
        let of = |wanted: Option<&str>| {
            (self.requests.iter())
                .find(|r| r.project_id == project_id && r.name.as_deref() == wanted)
        };
        let request = of(Some(name)).or_else(|| of(None))?;
        match request.action {
            // A command that is gone has nothing left to stop, also while others of "all" run.
            RunAction::Stop => {
                live_runs(sessions, project_id, Some(name)).any(|s| request.targets.contains(&s.id))
            }
            RunAction::Start | RunAction::Restart => true,
        }
        .then_some(request.action)
    }

    /// The workspace's newest request still to show (the Run pill).
    pub fn shown(&self, project_id: Ulid, sessions: &[Session]) -> Option<RunAction> {
        (self.requests.iter().rev())
            .find(|r| r.project_id == project_id && r.holds(sessions))
            .map(|r| r.action)
    }

    /// The daemon answered. A stop's answer only says it asked (it kills after 5 s), so it
    /// stays while what it stopped lives: the sessions running now, as a start or restart in
    /// flight at the press may have added some.
    pub fn replied(&mut self, ticket: u64, sessions: &[Session]) {
        self.requests.retain_mut(|r| {
            if r.ticket != ticket {
                return true;
            }
            if r.action != RunAction::Stop {
                return false;
            }
            r.answered = true;
            r.targets = (live_runs(sessions, r.project_id, r.name.as_deref()))
                .map(|s| s.id)
                .collect();
            !r.targets.is_empty()
        });
    }

    pub fn failed(&mut self, ticket: u64) {
        self.requests.retain(|r| r.ticket != ticket);
    }

    /// A session exited. A restart stops the old one first, so only stops end here.
    pub fn exited(&mut self, sessions: &[Session]) {
        self.requests.retain(|r| r.holds(sessions));
    }

    /// Nothing will answer any more.
    pub fn disconnected(&mut self) {
        self.requests.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.requests.is_empty()
    }
}

/// The words of a request in flight.
pub fn pending_text(action: RunAction) -> &'static str {
    match action {
        RunAction::Start => "Starting…",
        RunAction::Stop => "Stopping…",
        RunAction::Restart => "Restarting…",
    }
}

/// The title of a pane (the drag chip, the tab tooltip): a live run session shows `name · :port …`,
/// an exited one its name, any other session its own title.
pub fn pane_title(session: &Session, ports: &[u16]) -> Option<String> {
    let Some(name) = command_name(session) else {
        return crate::history::title(session).map(str::to_owned);
    };
    if session.state == SessionState::Exited || ports.is_empty() {
        return Some(name.to_owned());
    }
    let ports: Vec<String> = ports.iter().map(|p| format!(":{p}")).collect();
    Some(format!("{name} · {}", ports.join(" ")))
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::{Project, RunCommand, SessionExitedEvent, SessionKind, StateSource};

    use super::*;

    fn project(names: &[&str]) -> Project {
        Project {
            id: Ulid::new(),
            jira_keys: Vec::new(),
            position: 0,
            name: "EA".into(),
            path: "/ea".into(),
            run_commands: names
                .iter()
                .map(|n| RunCommand {
                    name: (*n).into(),
                    dir: ".".into(),
                    command: "x".into(),
                    env_file: None,
                    env: Vec::new(),
                    exit_after: false,
                })
                .collect(),
            run_autostart: false,
            default_agent: None,
            default_shell: None,
            review_globs: None,
            created_at: 0,
            archived: false,
            base_ref: None,
            color: None,
            pinned: false,
        }
    }

    fn run(project: &Project, name: &str, state: SessionState, started_at: i64) -> Session {
        Session {
            id: Ulid::new(),
            task_id: None,
            project_id: project.id,
            agent_profile: "shell".into(),
            kind: SessionKind::Shell,
            title: Some(format!("run:{name}")),
            terminal_title: None,
            color: None,
            native_session_id: None,
            state,
            state_source: StateSource::Screen,
            state_changed_at: 0,
            exit_code: (state == SessionState::Exited).then_some(1),
            cols: 80,
            rows: 24,
            started_at,
            ended_at: None,
            pinned: false,
            position: 0.0,
            plan_path: None,
            tsp: mkrew_protocol::TspState::Off,
        }
    }

    fn ports_of(entries: &[(Ulid, &[u16])]) -> Ports {
        let mut ports = Ports::default();
        ports.load(
            entries
                .iter()
                .map(|(id, p)| SessionPortsEvent {
                    session_id: *id,
                    ports: p.to_vec(),
                })
                .collect(),
        );
        ports
    }

    #[test]
    fn nothing_running_offers_run() {
        let p = project(&["BE", "FE"]);
        let s = summary(&p, &[], &Ports::default());
        assert_eq!(s.label(), "Run");
        assert!(!s.any_live() && !s.warning());
        assert_eq!(state_text(&s.rows[0].state), "○ stopped");
        assert_eq!(
            summary(&project(&[]), &[], &Ports::default()).label(),
            "Run"
        );
    }

    #[test]
    fn running_commands_show_count_and_ports_in_config_order() {
        let p = project(&["BE", "FE"]);
        let fe = run(&p, "FE", SessionState::Working, 2);
        let be = run(&p, "BE", SessionState::Idle, 1);
        let old_be = run(&p, "BE", SessionState::Exited, 0);
        let ports = ports_of(&[(fe.id, &[5180]), (be.id, &[8080, 5180])]);
        let s = summary(&p, &[fe, old_be, be.clone()], &ports);
        assert_eq!(s.label(), "2 running");
        assert_eq!(s.ports_text().as_deref(), Some(":8080 :5180"));
        assert!(!s.warning());
        assert_eq!(s.rows[0].session_id, Some(be.id));
        assert_eq!(s.tooltip(), "BE — :8080 :5180\nFE — :5180");
    }

    #[test]
    fn an_exited_command_while_others_run_is_a_warning() {
        let p = project(&["BE", "FE"]);
        let fe = run(&p, "FE", SessionState::Working, 2);
        let be = run(&p, "BE", SessionState::Exited, 1);
        let s = summary(&p, &[fe, be], &Ports::default());
        assert_eq!(s.label(), "1/2 running");
        assert_eq!(s.ports_text(), None);
        assert!(s.warning());
        assert_eq!(state_text(&s.rows[0].state), "✕ exited");
        assert_eq!(s.tooltip(), "BE — exited\nFE — no port yet");
    }

    #[test]
    fn more_than_four_ports_are_counted() {
        let p = project(&["A"]);
        let a = run(&p, "A", SessionState::Working, 0);
        let ports = ports_of(&[(a.id, &[1, 2, 3, 4])]);
        let mut s = summary(&p, &[a], &ports);
        s.rows[0].ports.push(5);
        assert_eq!(s.ports_text().as_deref(), Some(":1 :2 :3 :4 +1"));
    }

    #[test]
    fn a_live_run_whose_command_was_removed_still_counts_as_running() {
        let p = project(&["BE"]);
        let gone = run(&p, "old", SessionState::Working, 0);
        let s = summary(&p, &[gone], &Ports::default());
        assert_eq!(s.stray, 1);
        assert!(s.any_live() && s.warning());
        assert_eq!(s.label(), "0/1 running");
    }

    #[test]
    fn ports_follow_events_and_drop_on_exit() {
        let id = Ulid::new();
        let mut ports = Ports::default();
        let event = Event::SessionPorts(SessionPortsEvent {
            session_id: id,
            ports: vec![8080],
        });
        assert!(ports.apply(&event));
        assert!(!ports.apply(&event));
        assert_eq!(ports.get(id), [8080]);
        let exited = Event::SessionExited(SessionExitedEvent {
            session_id: id,
            exit_code: None,
        });
        assert!(ports.apply(&exited));
        assert!(ports.get(id).is_empty());
        let project_id = Ulid::new();
        assert_eq!(ports.to_request([project_id]), [project_id]);
        assert!(ports.to_request([project_id]).is_empty());
        ports.request_failed(project_id);
        assert_eq!(ports.to_request([project_id]), [project_id]);
    }

    #[test]
    fn the_pane_title_of_a_run_session_is_its_name_and_ports() {
        let p = project(&["BE"]);
        let be = run(&p, "BE", SessionState::Working, 0);
        assert_eq!(pane_title(&be, &[8080]).as_deref(), Some("BE · :8080"));
        assert_eq!(pane_title(&be, &[]).as_deref(), Some("BE"));
        let exited = run(&p, "BE", SessionState::Exited, 0);
        assert_eq!(pane_title(&exited, &[8080]).as_deref(), Some("BE"));
        let shell = Session {
            title: Some("notes".into()),
            ..be
        };
        assert_eq!(pane_title(&shell, &[8080]).as_deref(), Some("notes"));
    }

    #[test]
    fn a_running_command_stops_and_a_stopped_one_starts() {
        let actions = |live, configured| {
            controls(live, configured)
                .iter()
                .map(|c| c.2)
                .collect::<Vec<_>>()
        };
        assert_eq!(actions(true, true), [RunAction::Restart, RunAction::Stop]);
        assert_eq!(actions(true, false), [RunAction::Stop]);
        assert_eq!(actions(false, true), [RunAction::Start]);
        assert_eq!(actions(false, false), [RunAction::Start]);
    }

    /// The glyph stays visible on every surface it sits on (title bar, menu panel, a hovered
    /// row).
    #[test]
    fn run_action_colors_are_visible_in_both_themes() {
        use crate::theme::contrast;
        for theme in [Theme::dark(), Theme::light()] {
            for action in [RunAction::Start, RunAction::Restart, RunAction::Stop] {
                let colors = action_colors(action, &theme);
                for bg in [theme.bg, theme.hover, theme.surface_raised] {
                    let ratio = contrast(colors.fg, bg);
                    assert!(
                        ratio >= 3.0,
                        "{action:?} {:06X} on {bg:06X}: {ratio:.2}",
                        colors.fg
                    );
                }
            }
        }
    }

    #[test]
    fn a_second_click_is_ignored_and_all_covers_each_command() {
        let p = project(&["BE", "FE"]);
        let mut pending = Pending::default();
        let none: [Session; 0] = [];
        assert!(
            pending
                .begin(p.id, Some("BE"), RunAction::Start, &none)
                .is_some()
        );
        assert!(
            pending
                .begin(p.id, Some("BE"), RunAction::Start, &none)
                .is_none()
        );
        assert!(
            pending
                .begin(p.id, Some("FE"), RunAction::Start, &none)
                .is_some()
        );
        // All takes over the named ones, and then covers every command.
        assert!(
            pending
                .begin(p.id, None, RunAction::Restart, &none)
                .is_some()
        );
        assert!(
            pending
                .begin(p.id, None, RunAction::Restart, &none)
                .is_none()
        );
        assert!(
            pending
                .begin(p.id, Some("BE"), RunAction::Start, &none)
                .is_none()
        );
        for name in ["BE", "FE"] {
            assert_eq!(pending.state(p.id, name, &none), Some(RunAction::Restart));
        }
        assert_eq!(pending.shown(p.id, &none), Some(RunAction::Restart));
        assert_eq!(pending.state(Ulid::new(), "BE", &none), None);
    }

    #[test]
    fn a_reply_clears_start_and_restart_but_stop_waits_for_the_exit() {
        let p = project(&["BE"]);
        let mut live = vec![run(&p, "BE", SessionState::Working, 1)];
        for action in [RunAction::Start, RunAction::Restart] {
            let mut pending = Pending::default();
            let ticket = pending.begin(p.id, Some("BE"), action, &live).unwrap();
            pending.exited(&live);
            assert_eq!(pending.state(p.id, "BE", &live), Some(action));
            pending.replied(ticket, &live);
            assert!(pending.is_empty(), "{action:?}");
        }
        // The stop reply only means the daemon asked.
        let mut pending = Pending::default();
        let ticket = pending
            .begin(p.id, Some("BE"), RunAction::Stop, &live)
            .unwrap();
        pending.replied(ticket, &live);
        assert_eq!(pending.state(p.id, "BE", &live), Some(RunAction::Stop));
        live[0].state = SessionState::Exited;
        pending.exited(&live);
        assert!(pending.is_empty());
    }

    /// The command dies during "Stopping…": the row is usable again, before the reply.
    #[test]
    fn a_command_that_is_gone_is_not_pending() {
        let p = project(&["BE", "FE"]);
        let mut sessions = vec![
            run(&p, "BE", SessionState::Working, 1),
            run(&p, "FE", SessionState::Working, 1),
        ];
        let mut pending = Pending::default();
        let ticket = pending
            .begin(p.id, None, RunAction::Stop, &sessions)
            .unwrap();
        sessions[0].state = SessionState::Exited;
        pending.exited(&sessions);
        assert_eq!(pending.state(p.id, "BE", &sessions), None);
        assert_eq!(pending.state(p.id, "FE", &sessions), Some(RunAction::Stop));
        assert!(
            pending
                .begin(p.id, Some("BE"), RunAction::Start, &sessions)
                .is_some()
        );
        sessions[1].state = SessionState::Exited;
        pending.replied(ticket, &sessions);
        assert_eq!(pending.state(p.id, "BE", &sessions), Some(RunAction::Start));
        assert_eq!(pending.state(p.id, "FE", &sessions), None);
        // Already gone when the reply comes: nothing to wait for.
        let mut pending = Pending::default();
        sessions[0].state = SessionState::Working;
        let ticket = pending
            .begin(p.id, Some("BE"), RunAction::Stop, &sessions)
            .unwrap();
        sessions[0].state = SessionState::Exited;
        pending.replied(ticket, &sessions);
        assert!(pending.is_empty());

        // The same command started again (another client, the palette) before the others exit is
        // not what the stop asked about.
        let mut sessions = vec![
            run(&p, "BE", SessionState::Working, 1),
            run(&p, "FE", SessionState::Working, 1),
        ];
        let mut pending = Pending::default();
        let ticket = pending
            .begin(p.id, None, RunAction::Stop, &sessions)
            .unwrap();
        pending.replied(ticket, &sessions);
        assert!(pending.covers(p.id, None, &sessions));
        sessions[0].state = SessionState::Exited;
        sessions.push(run(&p, "BE", SessionState::Working, 2));
        pending.exited(&sessions);
        assert_eq!(pending.state(p.id, "BE", &sessions), None);
        assert!(!pending.covers(p.id, Some("BE"), &sessions));
        assert!(pending.covers(p.id, Some("FE"), &sessions));
        // "Stop all" has something new to stop.
        assert!(!pending.covers(p.id, None, &sessions));
        sessions[1].state = SessionState::Exited;
        pending.exited(&sessions);
        assert!(pending.is_empty());
        assert_eq!(pending.shown(p.id, &sessions), None);
        // A named stop, too.
        let ticket = pending
            .begin(p.id, Some("BE"), RunAction::Stop, &sessions)
            .unwrap();
        pending.replied(ticket, &sessions);
        sessions[2].state = SessionState::Exited;
        sessions.push(run(&p, "BE", SessionState::Working, 3));
        pending.exited(&sessions);
        assert!(pending.is_empty());
    }

    /// "Stop all" while a restart is in flight: nothing may run at the press, and what the daemon
    /// stopped is known only with its reply.
    #[test]
    fn an_unanswered_stop_is_kept_and_takes_its_targets_from_the_reply() {
        let p = project(&["BE"]);
        let mut sessions = vec![run(&p, "BE", SessionState::Exited, 1)];
        let mut pending = Pending::default();
        pending
            .begin(p.id, Some("BE"), RunAction::Restart, &sessions)
            .unwrap();
        let ticket = pending
            .begin(p.id, None, RunAction::Stop, &sessions)
            .unwrap();
        pending.exited(&sessions);
        assert_eq!(pending.shown(p.id, &sessions), Some(RunAction::Stop));
        sessions.push(run(&p, "BE", SessionState::Working, 2));
        pending.replied(ticket, &sessions);
        assert_eq!(pending.state(p.id, "BE", &sessions), Some(RunAction::Stop));
        sessions[1].state = SessionState::Exited;
        pending.exited(&sessions);
        assert!(pending.is_empty());
        // A newer press for the same command replaces a stop that waits for its reply.
        sessions[1].state = SessionState::Working;
        pending
            .begin(p.id, Some("BE"), RunAction::Stop, &sessions)
            .unwrap();
        sessions[1].state = SessionState::Exited;
        pending
            .begin(p.id, Some("BE"), RunAction::Start, &sessions)
            .unwrap();
        assert_eq!(pending.state(p.id, "BE", &sessions), Some(RunAction::Start));
    }

    #[test]
    fn an_error_or_a_disconnect_clears_and_an_old_reply_keeps_the_new_one() {
        let p = project(&["BE"]);
        let live = [run(&p, "BE", SessionState::Working, 1)];
        let mut pending = Pending::default();
        let old = pending
            .begin(p.id, Some("BE"), RunAction::Stop, &live)
            .unwrap();
        pending.failed(old);
        assert!(pending.is_empty());
        let old = pending
            .begin(p.id, Some("BE"), RunAction::Restart, &live)
            .unwrap();
        pending.disconnected();
        assert!(pending.is_empty());
        assert!(
            pending
                .begin(p.id, Some("BE"), RunAction::Start, &live)
                .is_some()
        );
        pending.failed(old);
        pending.replied(old, &live);
        assert_eq!(pending.state(p.id, "BE", &live), Some(RunAction::Start));
    }
}
