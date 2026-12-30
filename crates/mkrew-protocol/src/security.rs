//! Security findings (SPEC §20Q). Not re-exported at the crate root: the names are too general.

use serde::{Deserialize, Serialize};
use ulid::Ulid;

mod category;

pub use category::Category;

/// What the code rules cover. Said beside a result without findings, in the app and in `mk`.
pub const RULES_COVER: &str = "Mkrew's code rules are for FastAPI, React, Next.js and Express. \
    Code of other frameworks, such as Django, Flask or NestJS, is checked only in part, and \
    languages without a rule, such as PHP or Rust, not at all.";

/// Weaknesses whose line holds a password or a key.
const SECRET_CWES: [u32; 4] = [259, 321, 522, 798];

/// How bad a problem is. The order counts: the worst is the greatest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Low,
    Medium,
    High,
    Critical,
}

/// A place in a file. Lines count from 1. It never holds source text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub path: String,
    pub start_line: u32,
    pub end_line: u32,
}

/// What the fix may break. It says nothing about how bad the problem is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Impact {
    NotAssessed,
    None,
    Low,
    Medium,
    High,
}

/// Where an [`Impact`] comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImpactBasis {
    /// From version numbers.
    Estimated,
    /// An agent read the callers or the changelog.
    Assessed,
    /// An agent reports the tests it ran with the fix applied.
    Tested,
}

/// What the fix may break, and how anybody knows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImpactReport {
    pub impact: Impact,
    /// `None` exactly when the impact is `NotAssessed`.
    #[serde(default)]
    pub basis: Option<ImpactBasis>,
    #[serde(default)]
    pub reason: String,
    /// Flows or callers, as `file:line` where possible.
    #[serde(default)]
    pub affected: Vec<String>,
    #[serde(default)]
    pub tests: Vec<String>,
}

impl ImpactReport {
    /// The report of an estimate; `NotAssessed` has no basis.
    pub fn estimated(impact: Impact) -> Self {
        Self {
            impact,
            basis: (impact != Impact::NotAssessed).then_some(ImpactBasis::Estimated),
            reason: String::new(),
            affected: Vec::new(),
            tests: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Handling {
    Open,
    Fixed,
    Ignored,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    Suspected,
    Confirmed,
    LikelyFalsePositive,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Advisory {
    pub id: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub summary: String,
    pub severity: Severity,
    pub rated: bool,
    /// The first fixed version after the installed one.
    #[serde(default)]
    pub fixed: Option<String>,
}

/// What was found, by kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Detail {
    Source {
        rules: Vec<String>,
        #[serde(default)]
        cwe: Option<u32>,
        message: String,
        #[serde(default)]
        flow: Vec<Place>,
    },
    Secret {
        rule: String,
    },
    Dependency {
        ecosystem: String,
        name: String,
        versions: Vec<String>,
        advisories: Vec<Advisory>,
        #[serde(default)]
        target: Option<String>,
    },
}

impl Detail {
    /// The file at the finding's place holds a password, a key or a token.
    pub fn holds_secret(&self) -> bool {
        match self {
            Detail::Secret { .. } => true,
            Detail::Source { cwe, .. } => cwe.is_some_and(|cwe| SECRET_CWES.contains(&cwe)),
            Detail::Dependency { .. } => false,
        }
    }
}

/// One change to make. Paths are relative to the workspace folder, with `/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub id: Ulid,
    pub project_id: Ulid,
    pub detail: Detail,
    pub severity: Severity,
    /// `false`: the scanner gave no severity.
    pub rated: bool,
    pub impact: ImpactReport,
    pub handling: Handling,
    #[serde(default)]
    pub ignore_reason: Option<String>,
    pub confidence: Confidence,
    /// For a dependency the lockfile, line 1.
    pub place: Place,
    /// `None`: there is no base to compare with.
    #[serde(default)]
    pub new_in_branch: Option<bool>,
    pub first_seen: i64,
    pub last_seen: i64,
    /// Only in the list of the workspace.
    #[serde(default)]
    pub fix: Option<Fix>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scanner {
    Opengrep,
    OsvScanner,
    Gitleaks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScannerState {
    Queued,
    Running,
    Done,
    /// It finished, but could not read everything.
    Partial,
    NothingToCheck,
    Failed,
    Canceled,
}

/// One scanner in one scan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScannerRun {
    pub scanner: Scanner,
    pub state: ScannerState,
    /// Mkrew's own words, never scanner output.
    #[serde(default)]
    pub note: String,
    /// Files that were not read completely.
    #[serde(default)]
    pub unread: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scan {
    pub id: Ulid,
    pub project_id: Ulid,
    /// The task whose worktree was scanned; `None` = the workspace folder.
    #[serde(default)]
    pub task_id: Option<Ulid>,
    pub started_at: i64,
    #[serde(default)]
    pub ended_at: Option<i64>,
    /// Only those that were asked.
    pub scanners: Vec<ScannerRun>,
    /// What it looked for; empty = everything.
    #[serde(default)]
    pub categories: Vec<Category>,
    /// Why findings are not split into new and existing ones.
    #[serde(default)]
    pub base_note: Option<String>,
}

/// The workspace folder, or the worktree of one of its tasks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityTarget {
    pub project_id: Ulid,
    #[serde(default)]
    pub task_id: Option<Ulid>,
}

/// `security.scan`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScanParams {
    #[serde(flatten)]
    pub target: SecurityTarget,
    /// What to look for; empty = everything.
    #[serde(default)]
    pub categories: Vec<Category>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingRef {
    pub id: Ulid,
    /// The task whose list it stands in: severity and advisories are then those of its worktree.
    #[serde(default)]
    pub task_id: Option<Ulid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingIgnoreParams {
    pub id: Ulid,
    /// As in [`FindingRef`].
    #[serde(default)]
    pub task_id: Option<Ulid>,
    /// Must not be blank.
    pub reason: String,
}

/// What the newest scan says about a fix. Never what the agent says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FixState {
    /// No scan has looked, or it could not read the place.
    Unchecked,
    StillThere,
    /// Gone in the task's worktree; the workspace still has it until the merge.
    Fixed,
}

/// The newest task that was asked to fix a finding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fix {
    pub task_id: Ulid,
    pub state: FixState,
    /// Problems in the task's worktree that the workspace does not have.
    #[serde(default)]
    pub added: Vec<Place>,
}

/// `security.fix_check`: may these findings be fixed in a worktree?
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixCheckParams {
    pub project_id: Ulid,
    pub finding_ids: Vec<Ulid>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixCheck {
    /// The workspace is a Git repository with a commit.
    pub worktree: bool,
    /// Files whose code a new worktree would not hold: not committed, or in a repo of their own.
    #[serde(default)]
    pub missing: Vec<String>,
}

/// `security.fix`: one agent fixes all of them in one turn.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixParams {
    pub project_id: Ulid,
    pub finding_ids: Vec<Ulid>,
    /// `None` = the workspace's default agent.
    #[serde(default)]
    pub agent_profile: Option<String>,
    /// `false`: the agent edits the workspace folder itself.
    pub worktree: bool,
    /// The user agreed that the agent reads files that hold a secret.
    #[serde(default)]
    pub allow_secrets: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixStarted {
    pub task_id: Ulid,
    pub session_id: Ulid,
}

/// One scanner as `security.status` shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScannerInfo {
    pub scanner: Scanner,
    pub installed: bool,
    /// The user's own program from `settings.toml`.
    #[serde(default)]
    pub custom: Option<String>,
    /// What Mkrew would download; `None` = nothing for this system.
    #[serde(default)]
    pub download: Option<Download>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Download {
    pub version: String,
    pub license: String,
    pub url: String,
    pub size: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallProgress {
    pub scanner: Scanner,
    pub done: u64,
    pub total: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityStatus {
    pub scanners: Vec<ScannerInfo>,
    #[serde(default)]
    pub installing: Option<InstallProgress>,
    /// Why the last install stopped.
    #[serde(default)]
    pub install_error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityList {
    /// The scan that waits or runs now.
    #[serde(default)]
    pub active: Option<Scan>,
    #[serde(default)]
    pub last: Option<Scan>,
    /// In any handling state, by path.
    pub findings: Vec<Finding>,
}

/// Scans or findings of a workspace changed; `None` = the install did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityChangedEvent {
    #[serde(default)]
    pub project_id: Option<Ulid>,
}

#[cfg(test)]
mod tests;
