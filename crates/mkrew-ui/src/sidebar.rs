//! Workspace sidebar view-model (SPEC §10, §11): workspaces, and per expanded workspace its
//! sessions with status. Run sessions are not session rows: the sidebar's Runs rows show
//! them (from [`crate::run::summary`]). Pure and tested headlessly; `main.rs` renders the rows.

use std::collections::{HashMap, HashSet};
use std::mem::replace;

use mkrew_core::settings::SidebarMode;
use mkrew_protocol::{Event, Project, Session, SessionKind, SessionState, StateSource};
use ulid::Ulid;

use crate::history;
use crate::icons::AgentLogo;
use crate::inbox::{self, Viewed};
use crate::optimistic::Edit;
use crate::status;
use crate::text_box::Input;
use crate::theme::{self, Theme};

mod items;
pub use items::{Placed, RowStatus, SidebarItem};

/// `[ui] sidebar_width` as drawn: kept between the limits.
pub fn saved_width(px: u16) -> f32 {
    f32::from(px).clamp(theme::SIDEBAR_MIN_WIDTH, theme::SIDEBAR_MAX_WIDTH)
}

/// The width while the right edge is dragged to `pointer_x` (window coordinates): the sidebar
/// is flush with the left edge. At most half of the window, so the terminals keep room.
pub fn width_from_pointer(window_width: f32, pointer_x: f32) -> f32 {
    let max = theme::SIDEBAR_MAX_WIDTH
        .min(window_width / 2.0)
        .max(theme::SIDEBAR_MIN_WIDTH);
    pointer_x.clamp(theme::SIDEBAR_MIN_WIDTH, max)
}

/// Least width of the title bar's left group, so that the tabs after it start at the right edge
/// of the full sidebar (ADR 0149): `inset` is the bar's left padding, and the bar's gap follows
/// the group. `None` beside the compact rail or no sidebar: the tabs follow the group.
pub fn tabs_start(drawn: bool, compact: bool, sidebar_width: f32, inset: f32) -> Option<f32> {
    (drawn && !compact).then_some(sidebar_width - inset - theme::space::S)
}

/// How a session state is shown: always icon + text, never color alone (SPEC §11).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StatusDisplay {
    pub icon: &'static str,
    pub label: &'static str,
}

pub fn status_display(state: SessionState) -> StatusDisplay {
    let (icon, label) = match state {
        SessionState::Starting => ("◌", "starting"),
        SessionState::Working => ("●", "working"),
        SessionState::NeedsInput => ("?", "needs input"),
        SessionState::Idle => ("○", "idle"),
        SessionState::Done => ("✓", "done"),
        SessionState::Exited => ("✕", "exited"),
        SessionState::Unknown => ("·", "unknown"),
    };
    StatusDisplay { icon, label }
}

/// Status color token of `state` (status colors are only used for agent states).
pub fn status_color(theme: &Theme, state: SessionState) -> u32 {
    match state {
        SessionState::Working => theme.status_working,
        SessionState::NeedsInput => theme.status_needs_input,
        SessionState::Done => theme.status_done,
        SessionState::Exited => theme.status_exited,
        SessionState::Idle => theme.status_idle,
        SessionState::Starting | SessionState::Unknown => theme.text_muted,
    }
}

/// What an agent chip shows (ADR 0025, ADR 0058).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Badge {
    Logo(AgentLogo),
    Text(String),
}

/// The badge before an agent name: a shipped agent's logo, else the profile's `icon`, else the
/// first letter of its id, uppercased (profiles written before `icon` existed, or not loaded
/// yet). The logo wins over `icon`: copied profiles still carry the old sample glyph.
pub fn agent_badge(icon: Option<&str>, agent: &str) -> Badge {
    if let Some(logo) = AgentLogo::of(agent) {
        return Badge::Logo(logo);
    }
    Badge::Text(match icon {
        Some(icon) => icon.to_owned(),
        None => agent
            .chars()
            .next()
            .map(|c| c.to_uppercase().collect())
            .unwrap_or_default(),
    })
}

/// The chips under the filter box.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Chip {
    #[default]
    All,
    Working,
    /// [`inbox::needs_you`]: needs input, or done and not yet viewed.
    NeedsYou,
}

impl Chip {
    fn admits(self, session: &Session, viewed: &Viewed) -> bool {
        match self {
            Chip::All => true,
            Chip::Working => agent_in(session, SessionState::Working),
            Chip::NeedsYou => inbox::needs_you(session, viewed),
        }
    }
}

impl Chip {
    pub const ALL: [Chip; 3] = [Chip::All, Chip::Working, Chip::NeedsYou];

    /// The chip `delta` places along All / Working / Needs you, wrapping (Tab / Shift+Tab).
    pub fn step(self, delta: isize) -> Chip {
        let at = Self::ALL.iter().position(|chip| *chip == self).unwrap_or(0);
        // `ALL` has three entries, so the remainder is in range.
        let next = (at as isize + delta).rem_euclid(Self::ALL.len() as isize) as usize;
        Self::ALL[next]
    }
}

/// An agent session in `state`. A shell's working/idle flips with every keystroke, so the
/// sidebar never counts or marks it as working or idle.
fn agent_in(session: &Session, state: SessionState) -> bool {
    session.kind == SessionKind::Agent && session.state == state
}

/// The chip numbers: live sessions matching the filter text (the chip itself does not shrink them).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub all: usize,
    pub working: usize,
    pub needs_you: usize,
}

/// What the sidebar draws.
#[derive(Debug)]
pub struct View {
    pub counts: Counts,
    pub rows: Vec<Row>,
}

impl View {
    /// The workspace whose listed rows hold `session`: its row is highlighted there, so that
    /// workspace's header is not (a collapsed or filtered-out one has no such row).
    pub fn shown_in(&self, session: Option<Ulid>) -> Option<Ulid> {
        self.rows.iter().find_map(|row| match row {
            Row::Session(row) if Some(row.session_id) == session => Some(row.project_id),
            _ => None,
        })
    }
}

/// Whether the (lowercase) `query` matches a session: every whitespace-separated word must be
/// found in one of `fields` (workspace name, agent, title), ignoring case.
// ponytail: lowercases the three fields per session per frame while a query is typed; cache
// the lowercase strings on `Sidebar::load` if a few hundred sessions ever make that visible.
pub fn matches(query: &str, fields: [&str; 3]) -> bool {
    let fields = fields.map(str::to_lowercase);
    query
        .split_whitespace()
        .all(|word| fields.iter().any(|field| field.contains(word)))
}

/// The workspace row's text: `1 working`, `2 idle`, `1 working · 1 needs you · 2 idle`; `None`
/// when none of the three exists (done, starting and unknown sessions are not named here).
pub fn workspace_summary(working: usize, asking: usize, idle: usize) -> Option<String> {
    let parts: Vec<String> = [(working, "working"), (asking, "needs you"), (idle, "idle")]
        .into_iter()
        .filter(|(count, _)| *count > 0)
        .map(|(count, what)| format!("{count} {what}"))
        .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// What the review count of a workspace says on hover.
pub fn review_words(reviews: usize) -> String {
    match reviews {
        1 => "1 pull request needs your review".to_owned(),
        n => format!("{n} pull requests need your review"),
    }
}

/// Hover text of a workspace in the compact rail: the name, then its summary (if any) and its
/// folder, one per line.
pub fn workspace_tip(row: &WorkspaceRow) -> String {
    let reviews = (row.reviews > 0).then(|| review_words(row.reviews));
    let mut lines = vec![row.name.as_str()];
    lines.extend(row.summary.as_deref());
    lines.extend(reviews.as_deref());
    lines.push(&row.path);
    lines.join("\n")
}

/// Hover text of a session in the compact rail: `agent · full title` (or just the agent), then
/// the status in words, `working · 2m`. Rows are live sessions only, so there is no exit code.
pub fn session_tip(row: &SessionRow, now_ms: i64) -> String {
    let name = match &row.title {
        Some(title) => format!("{} · {title}", row.agent),
        None => row.agent.clone(),
    };
    let state = status::text(row.state, None, row.state_changed_at, now_ms);
    format!("{name}\n{state}")
}

/// How the sidebar shows (SPEC §10): full width, the compact rail, or hidden. Hiding keeps the
/// width it comes back at. Remembered as `[ui] sidebar` (the two toggles write it).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Layout {
    hidden: bool,
    compact: bool,
}

impl Layout {
    /// The layout `[ui] sidebar` asks for at start.
    pub fn from_mode(mode: SidebarMode) -> Self {
        Self {
            hidden: mode == SidebarMode::Hidden,
            compact: mode == SidebarMode::Compact,
        }
    }

    /// What `[ui] sidebar` is saved as.
    pub fn mode(self) -> SidebarMode {
        if self.hidden {
            SidebarMode::Hidden
        } else if self.compact {
            SidebarMode::Compact
        } else {
            SidebarMode::Full
        }
    }

    pub fn hidden(self) -> bool {
        self.hidden
    }

    /// The full sidebar is on screen.
    pub fn full(self) -> bool {
        !self.hidden && !self.compact
    }

    /// The compact rail is on screen (false while hidden).
    pub fn compact(self) -> bool {
        !self.hidden && self.compact
    }

    /// Toggle sidebar: hide, or show again at the last width.
    pub fn toggle_hidden(&mut self) {
        self.hidden = !self.hidden;
    }

    /// Something the sidebar draws needs it (the peek, the workspace menu): shown at the last width.
    pub fn show(&mut self) {
        self.hidden = false;
    }

    /// Toggle compact sidebar: full width ↔ rail; a hidden sidebar comes back as the rail.
    pub fn toggle_compact(&mut self) {
        self.compact = self.hidden || !self.compact;
        self.hidden = false;
    }
}

/// One visible sidebar row, top to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    Workspace(WorkspaceRow),
    Session(SessionRow),
    /// An expanded workspace without sessions.
    NoSessions {
        project_id: Ulid,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkspaceRow {
    pub project_id: Ulid,
    pub name: String,
    pub path: String,
    pub expanded: bool,
    /// Agent sessions in `working`, `needs input` and `idle`.
    pub working: usize,
    pub asking: usize,
    pub idle: usize,
    /// Sessions that need the user ([`inbox::needs_you`]).
    pub needs_you: usize,
    /// Any session needs input (shown as `?`).
    pub needs_input: bool,
    /// `1 working` / `2 idle` …, `None` without sessions in those states.
    pub summary: Option<String>,
    /// A `WORKSPACE_COLORS` name.
    pub color: Option<String>,
    /// Pinned workspaces lead the list (SPEC §10).
    pub pinned: bool,
    /// Pull requests that need the user's review.
    pub reviews: usize,
    /// No live session and no run command: drawn on the sidebar's "N empty workspaces" line
    /// (see [`WorkspaceRow::parked`]).
    pub empty: bool,
}

impl WorkspaceRow {
    /// Drawn on the full sidebar's "N empty workspaces" line, not in its place: empty, not the
    /// shown workspace (`active`), not pinned, no review waiting, and no filter active.
    pub fn parked(&self, active: bool, filtering: bool) -> bool {
        self.empty && !active && !self.pinned && self.reviews == 0 && !filtering
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionRow {
    pub session_id: Ulid,
    pub project_id: Ulid,
    /// Agent profile id (`shell` for shell sessions).
    pub agent: String,
    pub title: Option<String>,
    /// A terminal (shell profile): its row keeps `powershell · title`, the chip alone does not
    /// say which shell it is.
    pub shell: bool,
    pub state: SessionState,
    pub state_source: StateSource,
    /// Unix ms of the last state change.
    pub state_changed_at: i64,
    /// Pinned sessions lead their workspace's list (SPEC §10).
    pub pinned: bool,
    /// Finished (done, or idle right after working) and not viewed since: a semibold title in the
    /// full sidebar, a tint in the compact rail, until its pane is focused ([`inbox::needs_you`]).
    pub unseen: bool,
    /// Finished, viewed or not ([`inbox::finished`]).
    pub finished: bool,
}

impl SessionRow {
    /// The state mark before the chip: none while idle (the time says how long) unless the
    /// agent just finished unseen (then done's), and none for a shell's working (it is just
    /// typing). The caller keeps the slot, so chips stay aligned.
    pub fn mark(&self) -> Option<SessionState> {
        match self.state {
            SessionState::Idle if self.unseen => Some(SessionState::Done),
            SessionState::Idle => None,
            SessionState::Working if self.shell => None,
            state => Some(state),
        }
    }

    /// The status icon of the full sidebar's row (an exited session has no row). A shell's
    /// working is just typing.
    pub fn status(&self) -> RowStatus {
        match self.state {
            SessionState::NeedsInput => RowStatus::NeedsYou,
            _ if self.unseen => RowStatus::NeedsYou,
            SessionState::Working if !self.shell => RowStatus::Working,
            _ if self.finished => RowStatus::Done,
            _ => RowStatus::Idle,
        }
    }

    /// How long the session is in its state (`3h`); none for a shell, whose state flips with
    /// every keystroke.
    pub fn age(&self, now_ms: i64) -> Option<String> {
        (!self.shell)
            .then(|| status::age(self.state_changed_at, now_ms))
            .flatten()
    }
}

/// What the owner does after [`Sidebar::apply`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// Nothing the sidebar shows changed.
    None,
    /// Re-render.
    Redraw,
    /// An unknown session reported: re-read `session.list`.
    Refresh,
}

#[derive(Debug, Default)]
pub struct Sidebar {
    /// Pinned first, then in `project.list` (age) order; archived projects are left out.
    projects: Vec<Project>,
    sessions: Vec<Session>,
    expanded: HashSet<Ulid>,
    /// The filter box text (client-side, SPEC §10); in memory only.
    filter: Input,
    chip: Chip,
    /// Which target of the filtered list ↑/↓ in the filter box points at (0 = the first).
    highlight: usize,
    /// Alt+0 put the filter in browse mode: with an empty box the highlight shows (on every
    /// visible row, workspaces too). Typing or clearing the filter ends it.
    browse: bool,
    /// Set once the first project list was loaded (decides the initial expansion).
    loaded: bool,
    /// Events applied since [`Sidebar::begin_load`]: the lists may predate them, so
    /// [`Sidebar::load`] replays them (events arrive on another channel than replies).
    since_load: Option<Vec<Event>>,
    /// [`WorkspaceRow::reviews`] by workspace.
    reviews: HashMap<Ulid, usize>,
}

impl Sidebar {
    pub fn set_reviews(&mut self, reviews: HashMap<Ulid, usize>) {
        self.reviews = reviews;
    }

    pub fn is_empty(&self) -> bool {
        self.projects.is_empty()
    }

    /// Workspaces in `project.list` order (archived ones left out).
    pub fn projects(&self) -> &[Project] {
        &self.projects
    }

    /// Workspace ids top to bottom as the sidebar draws `rows` with `active` shown: what
    /// Alt+1…9 and Next/Previous workspace step through. The `full` sidebar draws the open
    /// ones first, then the collapsed and the empty ones ([`Sidebar::place`]); the rail keeps
    /// them in place.
    pub fn shown_workspaces(&self, rows: Vec<Row>, active: Option<Ulid>, full: bool) -> Vec<Ulid> {
        let rows = if full {
            self.place(rows, active).rows(true)
        } else {
            rows
        };
        rows.into_iter()
            .filter_map(|row| match row {
                Row::Workspace(row) => Some(row.project_id),
                _ => None,
            })
            .collect()
    }

    /// Every known session, as last listed and updated by events.
    pub fn sessions(&self) -> &[Session] {
        &self.sessions
    }

    /// What the sidebar header's ⌫ removes: idle agents and every terminal row (live shells,
    /// not run sessions: the Runs rows own those).
    pub fn idle_agents_and_terminals(&self) -> Vec<Ulid> {
        (self.sessions.iter())
            .filter(|s| match s.kind {
                SessionKind::Agent => s.state == SessionState::Idle,
                SessionKind::Shell => {
                    s.state != SessionState::Exited && mkrew_core::run::command_name(s).is_none()
                }
            })
            .map(|s| s.id)
            .collect()
    }

    /// A `project.list` + `session.list` was just sent.
    pub fn begin_load(&mut self) {
        self.since_load = Some(Vec::new());
    }

    /// The lists could not be read: stop recording events.
    pub fn cancel_load(&mut self) {
        self.since_load = None;
    }

    /// Replaces workspaces and sessions with a fresh `project.list` + `session.list`, then
    /// replays the events applied since [`Sidebar::begin_load`]. The first load expands every
    /// workspace that has a live session.
    pub fn load(&mut self, projects: Vec<Project>, sessions: Vec<Session>) {
        self.projects = projects.into_iter().filter(|p| !p.archived).collect();
        self.sort_projects();
        self.sessions = sessions;
        for event in self.since_load.take().unwrap_or_default() {
            self.apply(&event);
        }
        if !self.loaded {
            self.loaded = true;
            self.expanded = self
                .sessions
                .iter()
                .filter(|session| session.state != SessionState::Exited)
                .map(|session| session.project_id)
                .collect();
        }
    }

    /// A workspace the user just added: shown and expanded.
    pub fn add_project(&mut self, project: Project) {
        self.expanded.insert(project.id);
        self.upsert_project(project);
    }

    pub fn toggle(&mut self, project_id: Ulid) {
        if !self.expanded.remove(&project_id) {
            self.expanded.insert(project_id);
        }
    }

    pub fn filter(&self) -> &Input {
        &self.filter
    }

    pub fn filter_mut(&mut self) -> &mut Input {
        // The text changes the matches: the highlight starts again at the first.
        self.highlight = 0;
        self.browse = false;
        &mut self.filter
    }

    /// Every row (workspaces too) is a target only while the box is empty; with text only the
    /// matching sessions are, whether or not browse mode is on.
    fn every_row(&self) -> bool {
        self.filter.trim().is_empty()
    }

    /// Whether the highlight walks every row (Alt+0, or ↑/↓ in an empty box).
    pub fn browsing(&self) -> bool {
        self.browse
    }

    /// What Enter in the filter box opens: the highlighted row (the first match until ↑/↓
    /// moves it). While browsing with an empty box any row can be highlighted; otherwise
    /// None while the box is empty.
    pub fn highlighted(&self, rows: &[Row]) -> Option<Target> {
        let every_row = self.every_row();
        if every_row && !self.browse {
            return None;
        }
        let targets = targets(rows, every_row);
        targets
            .get(self.highlight.min(targets.len().saturating_sub(1)))
            .copied()
    }

    /// ↑ (`-1`) / ↓ (`1`) in the filter box: the highlight moves one target and stops at the
    /// ends (no wrap).
    pub fn move_highlight(&mut self, rows: &[Row], delta: isize) {
        let every_row = self.every_row();
        let last = targets(rows, every_row).len().saturating_sub(1);
        self.highlight = self
            .highlight
            .min(last)
            .saturating_add_signed(delta)
            .min(last);
    }

    /// Alt+0: browse mode with the highlight on `session`'s row, else `workspace`'s, else the
    /// first row.
    pub fn browse_from(&mut self, rows: &[Row], session: Option<Ulid>, workspace: Option<Ulid>) {
        self.browse = true;
        let all = targets(rows, self.every_row());
        let at = |target: Target| all.iter().position(|t| *t == target);
        self.highlight = session
            .and_then(|id| at(Target::Session(id)))
            .or_else(|| workspace.and_then(|id| at(Target::Workspace(id))))
            .unwrap_or(0);
    }

    /// The filter box lost the keyboard without Esc: the next `/` starts from a plain box.
    pub fn end_browse(&mut self) {
        self.browse = false;
    }

    /// Opens or closes one workspace (← / → in the filter box).
    pub fn set_expanded(&mut self, project_id: Ulid, open: bool) {
        if open {
            self.expanded.insert(project_id);
        } else {
            self.expanded.remove(&project_id);
        }
    }

    pub fn chip(&self) -> Chip {
        self.chip
    }

    pub fn set_chip(&mut self, chip: Chip) {
        self.chip = chip;
    }

    /// A query or a chip other than `All` narrows the list.
    pub fn filtering(&self) -> bool {
        !self.filter.trim().is_empty() || self.chip != Chip::All
    }

    pub fn any_expanded(&self) -> bool {
        self.projects.iter().any(|p| self.expanded.contains(&p.id))
    }

    /// The header button: something open → close everything, else open everything.
    pub fn toggle_all(&mut self) {
        if self.any_expanded() {
            self.expanded.clear();
        } else {
            self.expanded = self.projects.iter().map(|p| p.id).collect();
        }
    }

    /// Makes `project_id`'s session rows visible: opened, and no query or chip hides them
    /// (the keyboard peek hangs on a row).
    pub fn reveal(&mut self, project_id: Ulid) {
        self.expanded.insert(project_id);
        self.clear_filter();
    }

    /// Drops the filter text and the chip (the compact rail draws neither control).
    pub fn clear_filter(&mut self) {
        self.browse = false;
        self.filter.clear();
        self.chip = Chip::All;
    }

    /// A session the user removed (`session.remove` answered ok): gone from the rows now.
    pub fn remove_session(&mut self, session_id: Ulid) {
        self.sessions.retain(|session| session.id != session_id);
    }

    /// Writes the value of a session's or workspace's field and returns the one it replaced;
    /// `None` = not listed (or not a field of either).
    pub fn swap(&mut self, edit: Edit) -> Option<Edit> {
        match edit {
            Edit::SessionTitle(id, title) => {
                let held = replace(&mut self.session_mut(id)?.title, title);
                return Some(Edit::SessionTitle(id, held));
            }
            Edit::SessionPinned(id, pinned) => {
                let held = replace(&mut self.session_mut(id)?.pinned, pinned);
                return Some(Edit::SessionPinned(id, held));
            }
            Edit::SessionColor(id, color) => {
                let held = replace(&mut self.session_mut(id)?.color, color);
                return Some(Edit::SessionColor(id, held));
            }
            Edit::SessionPosition(id, position) => {
                let held = replace(&mut self.session_mut(id)?.position, position);
                return Some(Edit::SessionPosition(id, held));
            }
            _ => {}
        }
        let held = match edit {
            Edit::ProjectAgent(id, agent) => {
                Edit::ProjectAgent(id, replace(&mut self.project_mut(id)?.default_agent, agent))
            }
            Edit::ProjectShell(id, shell) => {
                Edit::ProjectShell(id, replace(&mut self.project_mut(id)?.default_shell, shell))
            }
            Edit::ProjectCommands(id, commands) => Edit::ProjectCommands(
                id,
                replace(&mut self.project_mut(id)?.run_commands, commands),
            ),
            Edit::ProjectColor(id, color) => {
                Edit::ProjectColor(id, replace(&mut self.project_mut(id)?.color, color))
            }
            Edit::ProjectPinned(id, pinned) => {
                Edit::ProjectPinned(id, replace(&mut self.project_mut(id)?.pinned, pinned))
            }
            Edit::ProjectPosition(id, position) => {
                Edit::ProjectPosition(id, replace(&mut self.project_mut(id)?.position, position))
            }
            _ => return None,
        };
        self.sort_projects();
        Some(held)
    }

    fn session_mut(&mut self, id: Ulid) -> Option<&mut Session> {
        self.sessions.iter_mut().find(|session| session.id == id)
    }

    fn project_mut(&mut self, id: Ulid) -> Option<&mut Project> {
        self.projects.iter_mut().find(|project| project.id == id)
    }

    /// The ids of the pinned (`pinned` true) or unpinned workspaces, in sidebar order.
    pub fn workspace_order(&self, pinned: bool) -> Vec<Ulid> {
        (self.projects.iter())
            .filter(|p| p.pinned == pinned)
            .map(|p| p.id)
            .collect()
    }

    /// The live session ids of `project_id`'s agents (`shell` false) or terminals, in
    /// sidebar order (unfiltered: dragging is off while filtering).
    pub fn group_order(&self, project_id: Ulid, shell: bool) -> Vec<Ulid> {
        self.rows()
            .into_iter()
            .filter_map(|row| match row {
                Row::Session(row) if row.project_id == project_id && row.shell == shell => {
                    Some(row.session_id)
                }
                _ => None,
            })
            .collect()
    }

    /// Applies a daemon event.
    pub fn apply(&mut self, event: &Event) -> Change {
        if let Some(since_load) = &mut self.since_load
            && !matches!(
                event,
                Event::TabUpdated(_)
                    | Event::TaskUpdated(_)
                    | Event::TaskDeleted(_)
                    | Event::SessionSnapshot(_)
                    | Event::NotificationClicked(_)
                    | Event::SessionForked(_)
                    | Event::ConflictDetected(_)
                    | Event::CommentUpdated(_)
                    | Event::AiGenerated(_)
                    | Event::ProjectCloned(_)
                    | Event::ScheduleChanged(_)
                    | Event::AgentReviewChanged(_)
                    | Event::E2eChanged(_)
                    | Event::MeetingUpdate(_)
                    | Event::MeetingStatus(_)
                    | Event::MeetingLevel(_)
                    | Event::MeetingSummary(_)
                    | Event::ForgeChanged(_)
                    | Event::ForgeClicked(_)
                    | Event::SecurityChanged(_)
            )
        {
            since_load.push(event.clone());
        }
        match event {
            Event::SessionState(event) => self.update_session(event.session_id, |session| {
                session.state = event.state;
                session.state_source = event.source;
                session.state_changed_at = event.changed_at;
            }),
            Event::SessionExited(event) => self.update_session(event.session_id, |session| {
                session.state = SessionState::Exited;
                session.exit_code = event.exit_code;
            }),
            Event::SessionUpdated(updated) => {
                self.update_session(updated.id, |session| *session = (**updated).clone())
            }
            Event::SessionTerminalTitle(event) => {
                self.update_session(event.session_id, |session| {
                    session.terminal_title.clone_from(&event.title);
                })
            }
            Event::ProjectUpdated(project) => {
                self.upsert_project(project.clone());
                Change::Redraw
            }
            Event::TabUpdated(_)
            | Event::TaskUpdated(_)
            | Event::TaskDeleted(_)
            | Event::SessionSnapshot(_)
            | Event::NotificationClicked(_)
            | Event::SessionForked(_)
            | Event::ConflictDetected(_)
            | Event::DocChanged(_)
            | Event::CommentUpdated(_)
            | Event::GitChanged(_)
            | Event::ScheduleChanged(_)
            | Event::AgentReviewChanged(_)
            | Event::E2eChanged(_)
            | Event::SessionTurn(_)
            | Event::SessionQueue(_)
            | Event::SessionEdited(_)
            | Event::SessionUsage(_)
            | Event::SessionPorts(_)
            | Event::SessionPlan(_)
            | Event::AiGenerated(_)
            | Event::AgentLimits(_)
            | Event::TspUpdate(_)
            | Event::MeetingUpdate(_)
            | Event::MeetingStatus(_)
            | Event::MeetingLevel(_)
            | Event::MeetingSummary(_)
            | Event::ForgeChanged(_)
            | Event::ForgeClicked(_)
            | Event::SecurityChanged(_)
            | Event::ProjectCloned(_) => Change::None,
        }
    }

    /// Rows to show and the chip numbers, in one pass over the sessions (O(sessions) plus the
    /// newest-first sort inside each workspace). Each workspace, then (if open, or while a filter
    /// is active) its live sessions that pass the filter and the chip. While filtering,
    /// workspaces without such a session are left out.
    pub fn view(&self, viewed: &Viewed) -> View {
        let filtering = self.filtering();
        let mut counts = Counts::default();
        let mut rows = Vec::new();
        for (project, sessions) in self.grouped() {
            for session in &sessions {
                counts.all += 1;
                counts.working += usize::from(agent_in(session, SessionState::Working));
                counts.needs_you += usize::from(inbox::needs_you(session, viewed));
            }
            let shown: Vec<&Session> = sessions
                .iter()
                .copied()
                .filter(|session| self.chip.admits(session, viewed))
                .collect();
            if filtering && shown.is_empty() {
                continue;
            }
            let expanded = filtering || self.expanded.contains(&project.id);
            let count = |state| sessions.iter().filter(|s| agent_in(s, state)).count();
            let (working, asking, idle) = (
                count(SessionState::Working),
                count(SessionState::NeedsInput),
                count(SessionState::Idle),
            );
            rows.push(Row::Workspace(WorkspaceRow {
                project_id: project.id,
                name: project.name.clone(),
                path: project.path.clone(),
                expanded,
                working,
                asking,
                idle,
                needs_you: (sessions.iter())
                    .filter(|s| inbox::needs_you(s, viewed))
                    .count(),
                needs_input: asking > 0,
                summary: workspace_summary(working, asking, idle),
                color: project.color.clone(),
                pinned: project.pinned,
                reviews: self.reviews.get(&project.id).copied().unwrap_or(0),
                empty: sessions.is_empty() && project.run_commands.is_empty(),
            }));
            if !expanded {
                continue;
            }
            if shown.is_empty() {
                rows.push(Row::NoSessions {
                    project_id: project.id,
                });
            }
            rows.extend(shown.into_iter().map(|session| {
                Row::Session(SessionRow {
                    session_id: session.id,
                    project_id: session.project_id,
                    agent: session.agent_profile.clone(),
                    title: history::title(session).map(str::to_owned),
                    shell: session.kind == SessionKind::Shell,
                    state: session.state,
                    state_source: session.state_source,
                    state_changed_at: session.state_changed_at,
                    pinned: session.pinned,
                    unseen: session.state != SessionState::NeedsInput
                        && inbox::needs_you(session, viewed),
                    finished: inbox::finished(session, viewed),
                })
            }));
        }
        View { counts, rows }
    }

    /// Whether an agent works: its row or its workspace's header turns a running arc.
    pub fn shows_running(&self) -> bool {
        (self.sessions.iter()).any(|s| agent_in(s, SessionState::Working))
    }

    /// [`Sidebar::view`]'s rows with no `done` session counted as viewed: what the tests and the
    /// pane-lifecycle check read (only the `Needs you` chip looks at `viewed`).
    pub fn rows(&self) -> Vec<Row> {
        self.view(&Viewed::default()).rows
    }

    /// Per workspace (in list order): its live sessions matching the filter text, agents before
    /// terminals, each pinned first, then by dragged
    /// `position`, then newest first (a new session has position 0: on top).
    /// An exited session cannot be opened: no row (History and the Inbox read it from
    /// `sessions()`; ADR 0033). Run sessions are left out (the Runs rows show them).
    fn grouped(&self) -> Vec<(&Project, Vec<&Session>)> {
        let query = self.filter.trim().to_lowercase();
        let mut by_project: HashMap<Ulid, Vec<&Session>> = HashMap::new();
        for session in self.sessions.iter().filter(|session| {
            session.state != SessionState::Exited
                && mkrew_core::run::command_name(session).is_none()
        }) {
            by_project
                .entry(session.project_id)
                .or_default()
                .push(session);
        }
        self.projects
            .iter()
            .map(|project| {
                let mut sessions = by_project.remove(&project.id).unwrap_or_default();
                if !query.is_empty() {
                    sessions.retain(|session| {
                        let fields = [
                            project.name.as_str(),
                            session.agent_profile.as_str(),
                            history::title(session).unwrap_or(""),
                        ];
                        matches(&query, fields)
                    });
                }
                // Agents, then terminals; within each pinned first, then dragged position,
                // then newest first.
                sessions.sort_by(|a, b| {
                    let key = |s: &Session| (s.kind == SessionKind::Shell, !s.pinned);
                    key(a)
                        .cmp(&key(b))
                        .then(a.position.total_cmp(&b.position))
                        .then((b.started_at, b.id).cmp(&(a.started_at, a.id)))
                });
                (project, sessions)
            })
            .collect()
    }

    fn update_session(&mut self, session_id: Ulid, update: impl FnOnce(&mut Session)) -> Change {
        match self.sessions.iter_mut().find(|s| s.id == session_id) {
            Some(session) => {
                update(session);
                Change::Redraw
            }
            None => Change::Refresh,
        }
    }

    fn upsert_project(&mut self, project: Project) {
        let existing = self.projects.iter().position(|p| p.id == project.id);
        match (existing, project.archived) {
            (Some(index), true) => {
                self.projects.remove(index);
            }
            (Some(index), false) => self.projects[index] = project,
            (None, false) => self.projects.push(project),
            (None, true) => {}
        }
        self.sort_projects();
    }

    /// Pinned workspaces first; within a group by dragged `position`, then age (`created_at`),
    /// so an unpinned workspace returns to its own place.
    fn sort_projects(&mut self) {
        self.projects
            .sort_by_key(|p| (!p.pinned, p.position, p.created_at));
    }
}

/// A row the filter box can open with Enter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Session(Ulid),
    Workspace(Ulid),
}

/// The visible session rows in order; workspaces only when no session is listed. With
/// `every_row` (browsing) both kinds, in screen order.
fn targets(rows: &[Row], every_row: bool) -> Vec<Target> {
    if every_row {
        return rows
            .iter()
            .filter_map(|row| match row {
                Row::Session(row) => Some(Target::Session(row.session_id)),
                Row::Workspace(row) => Some(Target::Workspace(row.project_id)),
                _ => None,
            })
            .collect();
    }
    let sessions: Vec<Target> = rows
        .iter()
        .filter_map(|row| match row {
            Row::Session(row) => Some(Target::Session(row.session_id)),
            _ => None,
        })
        .collect();
    if !sessions.is_empty() {
        return sessions;
    }
    rows.iter()
        .filter_map(|row| match row {
            Row::Workspace(row) => Some(Target::Workspace(row.project_id)),
            _ => None,
        })
        .collect()
}

/// The workspace `offset` places after `current` in `order`, wrapping around; the first one if
/// `current` is not in it. `None` without workspaces.
pub fn workspace_at_offset(order: &[Ulid], current: Option<Ulid>, offset: isize) -> Option<Ulid> {
    let len = order.len() as isize;
    if len == 0 {
        return None;
    }
    let next = match current.and_then(|id| order.iter().position(|p| *p == id)) {
        Some(index) => (index as isize + offset).rem_euclid(len) as usize,
        None => 0,
    };
    Some(order[next])
}

/// The place `by` steps from `from` in a list of `len`, `None` past either end (no wrap).
/// Move tab and Move workspace use it; the result is the final index
/// (what [`drop_index`] gives a drag).
pub fn step_index(len: usize, from: usize, by: isize) -> Option<usize> {
    from.checked_add_signed(by).filter(|to| *to < len)
}

/// The item at `from` dragged onto `to` takes that slot; the new order as positions `1..=n`
/// (so every row of the group sorts after the 0 of a session never moved).
pub fn reordered<T: Copy>(order: &[T], from: usize, to: usize) -> Vec<(T, f64)> {
    let mut order = order.to_vec();
    if from < order.len() && to < order.len() {
        let moved = order.remove(from);
        order.insert(to, moved);
    }
    (order.into_iter().enumerate())
        .map(|(i, item)| (item, (i + 1) as f64))
        .collect()
}

/// [`reordered`] for a drag among `section`, a part of `order` drawn on its own: the others
/// keep their places.
pub fn reordered_within<T: Copy + PartialEq>(
    order: &[T],
    section: &[T],
    from: usize,
    to: usize,
) -> Vec<(T, f64)> {
    let mut moved = reordered(section, from, to).into_iter();
    (order.iter().enumerate())
        .map(|(i, item)| {
            let item = if section.contains(item) {
                moved.next().map_or(*item, |(item, _)| item)
            } else {
                *item
            };
            (item, (i + 1) as f64)
        })
        .collect()
}

/// The item at `from` dropped into the gap before `slot` (`0..=len`): its new index, `None` if
/// that gap is right beside it (nothing moves).
pub fn drop_index(from: usize, slot: usize) -> Option<usize> {
    match slot {
        _ if slot == from || slot == from + 1 => None,
        _ if slot > from => Some(slot - 1),
        _ => Some(slot),
    }
}

#[cfg(test)]
mod items_tests;
#[cfg(test)]
mod tests;
