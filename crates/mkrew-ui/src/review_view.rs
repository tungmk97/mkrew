//! The Agent Review pane without its window (spec 2026-12-26 section 11): what is selected and
//! asked, every text, and which action works when. `shell/review*.rs` sends and draws.

use std::collections::BTreeMap;

pub use mkrew_protocol::agent_review::PERIODS;
use mkrew_protocol::agent_review::{
    AssessParams, ChangedEvent, Comparison, Finding, Group, Item, Overview, Preview, PreviewParams,
    Progress, ProjectInfo, ScanInfo, Scope, SetProjectParams, State, Trend, Verdict,
};
use ulid::Ulid;

use crate::text_box::TextBox;

pub type Key = (Group, Scope);

/// The right side of the pane.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Page {
    /// The selected finding.
    #[default]
    Finding,
    /// What would be sent to an agent.
    Assess,
    /// The project filter with each project's settings.
    Projects,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Row {
    Heading(Group),
    Item(Key),
}

/// What the pane shows instead of, or with, the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Shows {
    Loading,
    Failed(String),
    NeverScanned,
    /// The first scan runs: there are no old results to show.
    FirstScan,
    /// The folders that were searched.
    NoTranscripts(Vec<String>),
    Nothing(String),
    List,
}

/// Which actions work now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Can {
    pub scan: bool,
    pub cancel: bool,
    pub assess: bool,
    pub apply: bool,
    pub copy: bool,
    /// Mark as applied.
    pub applied: bool,
    pub dismiss: bool,
    pub reopen: bool,
    /// Delete the agent's answer.
    pub delete: bool,
}

/// The Assess page of one finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Assess {
    pub key: Key,
    /// Excerpts the user took out.
    pub skip: Vec<String>,
    /// The newest answer; the one before stays on screen while the next is out.
    pub preview: Option<Result<Preview, String>>,
    /// The question that is out.
    waiting: Option<u64>,
    /// The whole prompt is open.
    pub prompt_open: bool,
}

impl Assess {
    pub fn waiting(&self) -> bool {
        self.waiting.is_some()
    }
}

/// The settings of one project while they are edited.
#[derive(Debug, Clone, PartialEq)]
pub struct ProjectDraft {
    pub folder: String,
    pub excerpts: bool,
    /// One command per line.
    pub verify: TextBox,
}

/// A turn with hits of a finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Turn {
    pub n: u32,
    /// A check in it looks failed.
    pub suspect: bool,
    /// Its first hit.
    pub at: Option<i64>,
}

/// One transcript behind a finding.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EvidenceRow {
    pub session: String,
    pub project: String,
    pub agent: Option<String>,
    pub at: Option<i64>,
    /// The Mkrew session, when there is one.
    pub known: Option<Ulid>,
    /// Each turn once.
    pub turns: Vec<Turn>,
}

impl EvidenceRow {
    /// A name for a session without a title.
    pub fn short_name(&self) -> String {
        // omp and Codex put a time before the id: its end tells sessions apart.
        let skip = self.session.chars().count().saturating_sub(8);
        let end: String = self.session.chars().skip(skip).collect();
        format!("Session {end}")
    }

    /// What the copy button gives for a turn Mkrew cannot open.
    pub fn reference(&self, turn: u32) -> String {
        match &self.agent {
            Some(agent) => format!("session {}, agent {agent}", self.session),
            None if turn == 0 => format!("session {}", self.session),
            None => format!("session {}, turn {turn}", self.session),
        }
    }
}

#[derive(Debug, Default)]
pub struct Review {
    pub overview: Option<Overview>,
    /// Why the last read failed.
    pub read_error: Option<String>,
    pub scan_error: Option<String>,
    pub running: Option<Progress>,
    /// The period of the next scan, when the user picked one.
    pub picked_days: Option<u32>,
    /// One project folder; `None` = every project.
    filter: Option<String>,
    selected: Option<Key>,
    pub page: Page,
    /// A narrow pane shows the right side instead of the list.
    pub detail: bool,
    pub assess: Option<Assess>,
    pub draft: Option<ProjectDraft>,
    /// The agent picked for an assessment.
    pub agent: Option<String>,
    /// Where a change for all projects is made.
    pub workspace: Option<Ulid>,
    serial: u64,
    reading: bool,
    /// An event told the progress after the read that is out was asked for.
    moved: bool,
    /// The open page came from the list of a narrow pane.
    from_list: bool,
    /// Something changed during the read that is out.
    again: bool,
}

impl Review {
    // ---- reading ----

    /// Whether to send `agent_review.get` now; while one is out, another follows it.
    pub fn start_read(&mut self) -> bool {
        self.again = self.reading;
        self.moved &= self.reading;
        !std::mem::replace(&mut self.reading, true)
    }

    /// Returns whether to read again.
    pub fn loaded(&mut self, result: Result<Overview, String>) -> bool {
        self.reading = false;
        match result {
            Ok(overview) => {
                // An overview can be older than the last event.
                if !self.moved {
                    self.running = overview.running;
                }
                self.read_error = None;
                self.overview = Some(overview);
                self.keep_selection();
            }
            Err(error) => self.read_error = Some(error),
        }
        std::mem::take(&mut self.again)
    }

    /// Returns whether to read again.
    pub fn changed(&mut self, event: &ChangedEvent) -> bool {
        // The same progress twice: not the scan moved, but an item changed.
        let item = event.running == self.running;
        self.running = event.running;
        self.moved = true;
        if event.running.is_none() {
            self.scan_error.clone_from(&event.error);
        } else if !item {
            self.scan_error = None;
        }
        item || event.running.is_none()
    }

    /// The connection is new: nothing that is out will be answered. The list stays until it is
    /// read again.
    pub fn reconnect(&mut self) {
        self.reading = false;
        self.again = false;
        self.running = None;
        self.leave_assess();
    }

    // ---- the list ----

    fn items(&self) -> impl Iterator<Item = &Item> {
        let filter = self.filter.as_ref();
        self.overview
            .iter()
            .flat_map(|overview| &overview.items)
            .filter(move |item| match (filter, &item.scope) {
                (Some(wanted), Scope::Project(folder)) => wanted == folder,
                (Some(_), Scope::All) => false,
                (None, _) => true,
            })
    }

    pub fn rows(&self) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut group = None;
        for item in self.items() {
            if group.replace(item.group) != Some(item.group) {
                rows.push(Row::Heading(item.group));
            }
            rows.push(Row::Item((item.group, item.scope.clone())));
        }
        rows
    }

    pub fn find(&self, key: &Key) -> Option<&Item> {
        self.items()
            .find(|item| item.group == key.0 && item.scope == key.1)
    }

    /// The selected item.
    pub fn item(&self) -> Option<&Item> {
        self.find(self.selected.as_ref()?)
    }

    pub fn is_selected(&self, key: &Key) -> bool {
        self.selected.as_ref() == Some(key)
    }

    pub fn select(&mut self, key: Key) {
        if self.selected.as_ref() != Some(&key) {
            self.selected = Some(key);
            self.leave_assess();
        }
    }

    /// Moves the selection; the ends hold it.
    pub fn step(&mut self, down: bool) {
        let keys: Vec<Key> = self
            .items()
            .map(|item| (item.group, item.scope.clone()))
            .collect();
        let at = keys.iter().position(|key| self.is_selected(key));
        let next = match (at, down) {
            (None, _) => 0,
            (Some(at), true) => (at + 1).min(keys.len().saturating_sub(1)),
            (Some(at), false) => at.saturating_sub(1),
        };
        if let Some(key) = keys.into_iter().nth(next) {
            self.select(key);
        }
    }

    fn keep_selection(&mut self) {
        if self.item().is_some() {
            return;
        }
        let first = self.items().next();
        let first = first.map(|item| (item.group, item.scope.clone()));
        match first {
            Some(key) => self.select(key),
            None => {
                self.selected = None;
                self.leave_assess();
            }
        }
    }

    pub fn filter(&self) -> Option<&str> {
        self.filter.as_deref()
    }

    pub fn set_filter(&mut self, folder: Option<String>) {
        self.filter = folder;
        self.keep_selection();
    }

    pub fn shows(&self) -> Shows {
        let Some(overview) = &self.overview else {
            return match &self.read_error {
                Some(error) => Shows::Failed(error.clone()),
                None => Shows::Loading,
            };
        };
        if self.items().next().is_some() {
            return Shows::List;
        }
        match overview.scan {
            None if self.running.is_some() => Shows::FirstScan,
            None => Shows::NeverScanned,
            Some(scan) if scan.files == 0 => Shows::NoTranscripts(overview.folders.clone()),
            Some(_) => Shows::Nothing(match &self.filter {
                Some(folder) => format!("No findings in {}.", self.folder_name(folder)),
                None => format!(
                    "No findings in {}.",
                    many(overview.sessions_read, "session")
                ),
            }),
        }
    }

    /// The period of the next scan.
    pub fn days(&self) -> u32 {
        let scanned = self.scan().map(|scan| scan.days);
        self.picked_days.or(scanned).unwrap_or(PERIODS[1])
    }

    pub fn scan(&self) -> Option<ScanInfo> {
        self.overview.as_ref()?.scan
    }

    // ---- projects ----

    pub fn projects(&self) -> &[ProjectInfo] {
        self.overview.as_ref().map_or(&[], |o| &o.projects)
    }

    pub fn project(&self, folder: &str) -> Option<&ProjectInfo> {
        self.projects().iter().find(|p| p.folder == folder)
    }

    pub fn folder_name<'a>(&'a self, folder: &'a str) -> &'a str {
        match self.project(folder) {
            Some(project) => &project.name,
            None => folder.rsplit('/').next().unwrap_or(folder),
        }
    }

    pub fn scope_name<'a>(&'a self, scope: &'a Scope) -> &'a str {
        match scope {
            Scope::Project(folder) => self.folder_name(folder),
            Scope::All => "All projects",
        }
    }

    /// The workspace a change of the selected finding is made in: its own, or for all projects
    /// the picked one.
    pub fn target(&self) -> Option<Ulid> {
        match &self.item()?.scope {
            Scope::Project(folder) => self.project(folder)?.project_id,
            Scope::All => {
                let known = |id: &Ulid| self.projects().iter().any(|p| p.project_id == Some(*id));
                self.workspace
                    .filter(known)
                    .or_else(|| self.projects().iter().find_map(|p| p.project_id))
            }
        }
    }

    /// Opens the settings of `folder`.
    pub fn edit_project(&mut self, folder: &str) {
        // Clicked again: what is typed stays.
        if (self.draft.as_ref()).is_some_and(|draft| draft.folder == folder) {
            return;
        }
        self.draft = self.project(folder).map(|project| {
            let mut verify = TextBox::default();
            let text = project.verify.join("\n");
            verify.input_mut().replace_all(&text, text.len());
            ProjectDraft {
                folder: folder.to_owned(),
                excerpts: project.excerpts,
                verify,
            }
        });
    }

    /// What Save sends; `None` when nothing changed.
    pub fn project_params(&self) -> Option<SetProjectParams> {
        let draft = self.draft.as_ref()?;
        let saved = self.project(&draft.folder)?;
        let verify: Vec<String> = (draft.verify.text().lines())
            .map(|line| line.trim().to_owned())
            .filter(|line| !line.is_empty())
            .collect();
        (draft.excerpts != saved.excerpts || verify != saved.verify).then(|| SetProjectParams {
            folder: draft.folder.clone(),
            excerpts: draft.excerpts,
            verify,
        })
    }

    /// New verify commands make the project's stored facts useless: the daemon drops them.
    pub fn needs_scan(&self, params: &SetProjectParams) -> bool {
        (self.project(&params.folder)).is_some_and(|saved| saved.verify != params.verify)
    }

    /// Projects in view without a verify command: their commits are not judged.
    pub fn unjudged(&self) -> usize {
        self.projects()
            .iter()
            .filter(|p| p.verify.is_empty())
            .filter(|p| {
                self.filter
                    .as_ref()
                    .is_none_or(|wanted| *wanted == p.folder)
            })
            .count()
    }

    /// What the numbers leave out.
    pub fn notes(&self) -> Vec<String> {
        let missing = (self.overview.iter()).flat_map(|overview| &overview.not_measured);
        let mut notes: Vec<String> = missing
            .map(|missing| {
                let title = group_title(missing.group);
                format!("{title}: not measured. {}.", missing.reason)
            })
            .collect();
        let unjudged = self.unjudged();
        if unjudged > 0 {
            let projects = many(unjudged, "project");
            notes.push(format!(
                "Commits are not checked in {projects} without a verify command."
            ));
        }
        notes
    }

    // ---- actions ----

    pub fn can(&self) -> Can {
        let mut can = Can {
            scan: self.running.is_none(),
            cancel: self.running.is_some(),
            ..Can::default()
        };
        let Some(item) = self.item() else {
            return can;
        };
        let closed = matches!(item.state, State::Applied | State::Dismissed);
        can.assess = item.finding.is_some() && !item.assessing && !closed;
        can.dismiss = !closed;
        can.reopen = closed;
        if let Some(answer) = &item.answer {
            can.delete = true;
            can.copy = !answer.change.trim().is_empty();
            can.apply = can.copy && !closed && !item.group.is_habit() && self.target().is_some();
            can.applied = !closed;
        }
        can
    }

    pub fn close_page(&mut self) {
        self.page = Page::Finding;
        self.assess = None;
        self.draft = None;
    }

    /// A prompt is about one finding and one connection; the Projects page is about neither.
    fn leave_assess(&mut self) {
        if self.page == Page::Assess {
            self.close_page();
        }
    }

    /// Shows `page` in place of the finding, or of the list in a narrow pane.
    fn open_page(&mut self, page: Page) {
        let from_list = match self.page {
            Page::Finding => !self.detail,
            _ => self.from_list,
        };
        self.close_page();
        self.page = page;
        self.from_list = from_list;
        self.detail = true;
    }

    /// From a page to where it was opened, from the finding to the list.
    pub fn back(&mut self) {
        self.detail = self.page != Page::Finding && !self.from_list;
        self.close_page();
    }

    pub fn open_projects(&mut self) {
        self.open_page(Page::Projects);
        if let Some(folder) = self.filter.clone() {
            self.edit_project(&folder);
        }
    }

    /// Opens the Assess page of the selected finding: its question and serial.
    pub fn open_assess(&mut self) -> Option<(u64, PreviewParams)> {
        if !self.can().assess {
            return None;
        }
        let key = self.selected.clone()?;
        self.open_page(Page::Assess);
        self.assess = Some(Assess {
            key,
            skip: Vec::new(),
            preview: None,
            waiting: None,
            prompt_open: false,
        });
        self.ask()
    }

    /// Asks for the prompt of the Assess page again.
    pub fn ask(&mut self) -> Option<(u64, PreviewParams)> {
        self.serial += 1;
        let assess = self.assess.as_mut()?;
        assess.waiting = Some(self.serial);
        let params = PreviewParams {
            group: assess.key.0,
            scope: assess.key.1.clone(),
            skip: assess.skip.clone(),
        };
        Some((self.serial, params))
    }

    /// Takes an excerpt out of the prompt, or puts it back.
    pub fn toggle_excerpt(&mut self, id: &str) -> Option<(u64, PreviewParams)> {
        let skip = &mut self.assess.as_mut()?.skip;
        match skip.iter().position(|skipped| skipped == id) {
            Some(at) => drop(skip.remove(at)),
            None => skip.push(id.to_owned()),
        }
        self.ask()
    }

    pub fn previewed(&mut self, serial: u64, result: Result<Preview, String>) {
        if let Some(assess) = self.assess.as_mut()
            && assess.waiting == Some(serial)
        {
            assess.waiting = None;
            assess.preview = Some(result);
        }
    }

    /// What Send sends: exactly the prompt on screen, never while a newer one is out.
    pub fn assess_params(&self, agent: &str) -> Option<AssessParams> {
        let assess = self.assess.as_ref().filter(|assess| !assess.waiting())?;
        let Some(Ok(preview)) = &assess.preview else {
            return None;
        };
        Some(AssessParams {
            group: assess.key.0,
            scope: assess.key.1.clone(),
            agent_profile: agent.to_owned(),
            prompt: preview.prompt.clone(),
        })
    }

    /// The suggestion as text, and whether copying it is the change (a checklist is for the
    /// user; the date is set once).
    pub fn copied(&self) -> Option<(String, bool)> {
        let item = self.item()?;
        let answer = item.answer.as_ref()?;
        let text = match &answer.target {
            Some(target) => format!("File: {target}\n\n{}", answer.change),
            None => answer.change.clone(),
        };
        let open = !matches!(item.state, State::Applied | State::Dismissed);
        Some((text, item.group.is_habit() && open))
    }

    // ---- the finding ----

    /// The transcripts of the selected finding, the newest first.
    pub fn evidence(&self) -> Vec<EvidenceRow> {
        let (Some(overview), Some(finding)) = (
            &self.overview,
            self.item().and_then(|item| item.finding.as_ref()),
        ) else {
            return Vec::new();
        };
        let mut rows: Vec<EvidenceRow> = (finding.evidence.iter())
            .map(|evidence| {
                let info = (overview.sessions.iter()).find(|s| s.id == evidence.session);
                let mut turns: BTreeMap<u32, Turn> = BTreeMap::new();
                for (at, hit) in evidence.hits.iter().enumerate() {
                    let turn = turns.entry(hit.turn).or_insert(Turn {
                        n: hit.turn,
                        suspect: false,
                        at: hit.at,
                    });
                    turn.suspect |= at < evidence.suspects;
                    turn.at = [turn.at, hit.at].into_iter().flatten().min();
                }
                EvidenceRow {
                    session: evidence.session.clone(),
                    project: info
                        .map_or_else(String::new, |s| self.folder_name(&s.project).to_owned()),
                    agent: evidence.agent.clone(),
                    at: info.and_then(|s| s.end.or(s.start)),
                    known: info.and_then(|s| s.session_id),
                    turns: turns.into_values().collect(),
                }
            })
            .collect();
        rows.sort_by_key(|row| std::cmp::Reverse(row.at));
        rows
    }
}

// ---- texts ----

/// `1 session`, `2 sessions`.
pub fn many(count: usize, word: &str) -> String {
    let s = if count == 1 { "" } else { "s" };
    format!("{count} {word}{s}")
}

pub fn group_title(group: Group) -> &'static str {
    match group {
        Group::HiddenFailures => "Hidden failures",
        Group::RepeatedReview => "Repeated review",
        Group::LongSessions => "Long sessions",
        Group::HeavyFiles => "Heavy files",
        Group::CommitWithoutVerify => "Commits without verify",
        Group::UnclearAnswers => "Unclear answers",
    }
}

/// What was counted, and why it matters.
pub fn counted(finding: &Finding) -> String {
    let (count, sessions) = (finding.count, many(finding.sessions(), "session"));
    match finding.group {
        Group::HiddenFailures => {
            let checks = many(count, "build, test or lint command");
            let mut text = format!(
                "{checks} in {sessions} ended in \"tail\" or \"head\". That hides the exit code, so \
                 a failure can look like success."
            );
            if finding.suspects > 0 {
                text.push_str(&format!(
                    " {} looked failed, and the agent committed without a clean check.",
                    finding.suspects
                ));
            }
            text
        }
        Group::RepeatedReview => {
            format!("You asked for a review {count} times in {sessions}, at least 3 times in each.")
        }
        Group::LongSessions => format!(
            "{} with more than 400 messages, or with prompts on 3 or more days. Long sessions \
             cost more and lose early details.",
            many(count, "session")
        ),
        Group::HeavyFiles => format!(
            "{} of 16 KB or more that agents read in at least half of the sessions. Files an agent \
             loads by itself, such as AGENTS.md, are not counted.",
            many(count, "document")
        ),
        Group::CommitWithoutVerify => {
            let commits = many(count, "commit");
            let mut text = format!(
                "{commits} of code in {sessions} had no build, test or lint command after the \
                 last change."
            );
            if finding.narrow > 0 {
                text.push_str(&format!(
                    " {} more had a check, but not the full verify.",
                    finding.narrow
                ));
            }
            text
        }
        Group::UnclearAnswers => {
            format!("You asked for a clearer or shorter answer {count} times in {sessions}.")
        }
    }
}

/// What the comparison averages.
pub fn unit(group: Group) -> &'static str {
    match group {
        Group::HiddenFailures => "Hidden checks per session",
        Group::RepeatedReview => "Review prompts per session",
        Group::LongSessions => "Messages per session",
        Group::HeavyFiles => "Characters read from the document per session",
        Group::CommitWithoutVerify => "Commits without a check per session",
        Group::UnclearAnswers => "Requests to explain again per session",
    }
}

/// The number of a list row.
pub fn number(item: &Item) -> String {
    let Some(finding) = &item.finding else {
        return "Not found now".into();
    };
    let word = match item.group {
        Group::HiddenFailures => "command",
        Group::RepeatedReview | Group::UnclearAnswers => "request",
        Group::LongSessions => "session",
        Group::HeavyFiles => "document",
        Group::CommitWithoutVerify => "commit",
    };
    let count = many(finding.count, word);
    match finding.suspects {
        0 => count,
        suspects => format!("{count}, {suspects} looked failed"),
    }
}

pub fn state_label(item: &Item) -> &'static str {
    match item.state {
        _ if item.assessing => "Reading…",
        State::Open => "Open",
        State::Suggested => "Suggested",
        State::InProgress => "In progress",
        State::Applied => "Applied",
        State::Dismissed => "Dismissed",
    }
}

pub fn verdict_text(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Real => "A real problem",
        Verdict::FalseAlarm => "Probably a false alarm",
        Verdict::Unsure => "Not sure",
    }
}

/// Turn 0 is before the first prompt, and every hit of a subagent.
pub fn turn_label(turn: u32) -> String {
    match turn {
        0 => "Start".into(),
        turn => format!("Turn {turn}"),
    }
}

pub fn progress_text(progress: Progress) -> String {
    match progress.total {
        0 => "Looking for sessions…".into(),
        total => format!("Reading {} of {total} files", progress.done),
    }
}

/// The word and the numbers. They name no cause.
pub fn comparison_text(comparison: &Comparison) -> (&'static str, String) {
    let value = |value: f64| {
        if value < 100.0 {
            format!("{value:.1}")
        } else {
            format!("{value:.0}")
        }
    };
    let values = || {
        format!(
            "{} before, {} after.",
            value(comparison.before),
            value(comparison.after)
        )
    };
    match comparison.trend {
        Trend::NotEnough => (
            "Not enough data yet",
            format!(
                "Needs {} sessions on each side: {} before, {} after.",
                Comparison::MIN_SESSIONS,
                comparison.before_sessions,
                comparison.after_sessions
            ),
        ),
        Trend::NoClearChange => ("No clear change", values()),
        Trend::Lower => ("Lower", values()),
        Trend::Higher => ("Higher", values()),
    }
}

#[cfg(test)]
mod tests;
