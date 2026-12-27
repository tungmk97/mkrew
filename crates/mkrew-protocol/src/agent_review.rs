//! Agent Review (spec 2026-12-26): what recent agent sessions say about how agents are used.
//!
//! Not re-exported at the crate root: names such as `Finding` and `Scope` are too general.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};
use ulid::Ulid;

/// Periods `agent_review.scan` accepts, in days.
pub const PERIODS: [u32; 3] = [7, 14, 30];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    HiddenFailures,
    RepeatedReview,
    LongSessions,
    HeavyFiles,
    CommitWithoutVerify,
    UnclearAnswers,
}

impl Group {
    pub const ALL: [Self; 6] = [
        Self::HiddenFailures,
        Self::RepeatedReview,
        Self::LongSessions,
        Self::HeavyFiles,
        Self::CommitWithoutVerify,
        Self::UnclearAnswers,
    ];

    /// The suggestion is a checklist for the user, not a change of a file.
    pub fn is_habit(self) -> bool {
        matches!(self, Self::RepeatedReview | Self::LongSessions)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// A project folder, with `/` separators.
    Project(String),
    All,
}

/// Where something happened. `turn` counts the prompts of the file from 1, as the Chat view
/// does; 0 is before the first one, and every hit of a subagent.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hit {
    pub turn: u32,
    /// Epoch milliseconds.
    pub at: Option<i64>,
}

/// The turns of one transcript behind a finding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Evidence {
    /// The [`SessionInfo::id`].
    pub session: String,
    /// The subagent whose transcript it is; `None` for the main one.
    #[serde(default)]
    pub agent: Option<String>,
    /// The first this many hits look failed (hidden checks).
    #[serde(default)]
    pub suspects: usize,
    pub hits: Vec<Hit>,
}

/// A document that costs context in many sessions.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeavyFile {
    pub project: String,
    pub path: String,
    pub sessions: usize,
    /// Characters returned to the agent, over all sessions.
    pub chars: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub group: Group,
    pub scope: Scope,
    /// Hidden checks, review prompts, long sessions, heavy files, commits or unclear prompts.
    pub count: usize,
    /// Hidden checks whose output looks failed, followed by a commit with no clean check.
    pub suspects: usize,
    /// Commits checked only by something narrower than the full verify; not in `count`.
    pub narrow: usize,
    pub evidence: Vec<Evidence>,
    pub files: Vec<HeavyFile>,
}

impl Finding {
    /// How many sessions the evidence comes from.
    pub fn sessions(&self) -> usize {
        let ids: BTreeSet<&str> = self.evidence.iter().map(|e| e.session.as_str()).collect();
        ids.len()
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    #[default]
    Open,
    /// Open, with an agent's answer.
    Suggested,
    /// A session was started to make the change.
    InProgress,
    Applied,
    Dismissed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    Real,
    FalseAlarm,
    Unsure,
}

/// What the agent said about a finding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Answer {
    pub verdict: Verdict,
    pub reason: String,
    /// The file to change; `None` for a checklist.
    #[serde(default)]
    pub target: Option<String>,
    /// A diff, or a checklist.
    #[serde(default)]
    pub change: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trend {
    /// One side has fewer than [`Comparison::MIN_SESSIONS`] sessions.
    NotEnough,
    NoClearChange,
    Lower,
    Higher,
}

/// The average per session before and after the change.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Comparison {
    pub before_sessions: usize,
    pub after_sessions: usize,
    pub before: f64,
    pub after: f64,
    pub trend: Trend,
}

impl Comparison {
    pub const MIN_SESSIONS: usize = 5;
}

/// A finding with what the user and the agent did about it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Item {
    pub group: Group,
    pub scope: Scope,
    /// `None`: applied or dismissed before, and not found in this period.
    pub finding: Option<Finding>,
    pub state: State,
    pub applied_at: Option<i64>,
    pub answer: Option<Answer>,
    /// The agent is reading.
    pub assessing: bool,
    /// Why the last assessment failed.
    pub error: Option<String>,
    pub comparison: Option<Comparison>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectInfo {
    /// With `/` separators.
    pub folder: String,
    pub name: String,
    /// The workspace; `None` for a folder Mkrew does not know.
    pub project_id: Option<Ulid>,
    pub excerpts: bool,
    /// Empty = commits are not judged ("Not configured").
    pub verify: Vec<String>,
    /// Commits in the period with a check narrower than the full verify, also when there is no
    /// finding about commits.
    pub narrow: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionInfo {
    /// The main transcript's file name without its extension.
    pub id: String,
    pub project: String,
    pub start: Option<i64>,
    pub end: Option<i64>,
    /// The Mkrew session, when there is one: its Chat view can show the turn.
    pub session_id: Option<Ulid>,
}

/// The last finished scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanInfo {
    pub at: i64,
    pub days: u32,
    pub files: u32,
    /// Files that were opened; the others had not changed.
    pub read: u32,
    pub unreadable: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub done: u32,
    pub total: u32,
}

/// A group that the sessions of one agent cannot show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NotMeasured {
    pub group: Group,
    pub reason: String,
}

/// Result of `agent_review.get`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Overview {
    /// `None`: never scanned.
    pub scan: Option<ScanInfo>,
    pub running: Option<Progress>,
    /// The transcript folders that are searched.
    pub folders: Vec<String>,
    /// Sessions in the period.
    pub sessions_read: usize,
    pub items: Vec<Item>,
    /// The sessions the items name.
    pub sessions: Vec<SessionInfo>,
    pub projects: Vec<ProjectInfo>,
    pub not_measured: Vec<NotMeasured>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanParams {
    /// One of [`PERIODS`].
    pub days: u32,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GetParams {
    /// One project folder; `None` = every project.
    #[serde(default)]
    pub project: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewParams {
    pub group: Group,
    pub scope: Scope,
    /// [`Excerpt::id`]s to leave out.
    #[serde(default)]
    pub skip: Vec<String>,
}

/// A masked piece of a transcript.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Excerpt {
    pub id: String,
    pub text: String,
}

/// Result of `agent_review.preview`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preview {
    /// Exactly what `agent_review.assess` sends.
    pub prompt: String,
    /// Every excerpt that could be in it, also the skipped ones.
    pub excerpts: Vec<Excerpt>,
    /// Some evidence comes from a project that does not allow excerpts.
    pub withheld: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssessParams {
    pub group: Group,
    pub scope: Scope,
    pub agent_profile: String,
    /// The [`Preview::prompt`] the user accepted.
    pub prompt: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApplyParams {
    pub group: Group,
    pub scope: Scope,
    /// The workspace the session opens in; for one project it must be that project.
    pub project_id: Ulid,
    /// Default: the workspace's default agent.
    #[serde(default)]
    pub agent_profile: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    /// The change was made now: the comparison starts.
    Applied,
    Dismiss,
    Reopen,
    DeleteAnswer,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetStateParams {
    pub group: Group,
    pub scope: Scope,
    pub action: Action,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetProjectParams {
    pub folder: String,
    pub excerpts: bool,
    pub verify: Vec<String>,
}

/// `agent_review.changed`: a scan moved on or ended, or an item changed. Holds no text of a
/// transcript.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedEvent {
    /// `None`: no scan runs; read `agent_review.get` again.
    pub running: Option<Progress>,
    /// Why the scan failed.
    #[serde(default)]
    pub error: Option<String>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{Event, Request};

    #[test]
    fn requests_have_stable_names_and_defaults() {
        let request = Request::AgentReviewSetState(SetStateParams {
            group: Group::CommitWithoutVerify,
            scope: Scope::Project("C:/repo".into()),
            action: Action::DeleteAnswer,
        });
        let value = json!({
            "method": "agent_review.set_state",
            "params": {
                "group": "commit_without_verify",
                "scope": {"project": "C:/repo"},
                "action": "delete_answer",
            },
        });
        assert_eq!(serde_json::to_value(&request).unwrap(), value);
        assert_eq!(serde_json::from_value::<Request>(value).unwrap(), request);

        let get = json!({"method": "agent_review.get", "params": {}});
        assert_eq!(
            serde_json::from_value::<Request>(get).unwrap(),
            Request::AgentReviewGet(GetParams::default())
        );
        // No period: a client that asks for another one than was scanned gets half the truth.
        assert_eq!(
            serde_json::to_value(GetParams::default()).unwrap(),
            json!({"project": null})
        );
        assert_eq!(serde_json::to_value(Scope::All).unwrap(), json!("all"));
    }

    #[test]
    fn a_changed_event_comes_back() {
        let event = Event::AgentReviewChanged(ChangedEvent {
            running: Some(Progress { done: 1, total: 2 }),
            error: None,
        });
        let value = serde_json::to_value(&event).unwrap();
        assert_eq!(serde_json::from_value::<Event>(value).unwrap(), event);
    }
}
