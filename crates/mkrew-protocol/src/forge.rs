//! Pull requests of GitHub and GitLab (spec 2026-12-26, ADR 0139): `forge.*`.
//! "PR" means a GitHub pull request or a GitLab merge request.

use serde::{Deserialize, Serialize};
use ulid::Ulid;

use crate::db::Secret;
use crate::files::ChangedFile;

#[cfg(test)]
mod tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ForgeKind {
    Github,
    Gitlab,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TokenSource {
    Keyring,
    /// Asked from `gh auth token` when needed; never stored.
    Gh,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccountState {
    #[default]
    Ok,
    Offline,
    SignedOut,
    Limited,
    /// The host's certificate is not trusted by this computer.
    Untrusted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeAccount {
    pub id: Ulid,
    pub kind: ForgeKind,
    /// `https://github.com`, `https://git.example.com`; no trailing `/`.
    pub base_url: String,
    pub login: String,
    /// GitLab only.
    pub version: Option<String>,
    pub source: TokenSource,
    pub created_at: i64,
    #[serde(default)]
    pub state: AccountState,
    /// Why the state is not `ok`, for the user.
    #[serde(default)]
    pub message: Option<String>,
    /// Unix ms of the last good answer.
    #[serde(default)]
    pub synced_at: Option<i64>,
}

/// Exactly one of `token` and `gh_login` is set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeConnectParams {
    pub kind: ForgeKind,
    pub base_url: String,
    #[serde(default)]
    pub token: Option<Secret>,
    #[serde(default)]
    pub gh_login: Option<String>,
}

/// Without `confirm` the answer is `invalid_state` naming the unsent drafts, if any.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeRemoveParams {
    pub account_id: Ulid,
    #[serde(default)]
    pub confirm: bool,
}

/// What `forge.setup` found on this computer.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ForgeSetup {
    pub keyring: bool,
    /// Logins of `gh` on github.com.
    pub gh_logins: Vec<String>,
}

/// One git repository of a workspace; `repo` is `""` for the project folder, else a child folder.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RepoRef {
    pub project_id: Ulid,
    #[serde(default)]
    pub repo: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeRemote {
    pub name: String,
    /// The real host, lower case, after `ssh -G`.
    pub host: String,
    pub path: String,
    /// The port of an http or https remote, when it is not the scheme's own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub port: Option<u16>,
    /// The remote's own scheme is plain http.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub http: bool,
}

impl ForgeRemote {
    /// The address a connect form starts with: the host, with its web port, and `http://` when
    /// the remote says so (a form reads an address without a scheme as https).
    pub fn address(&self) -> String {
        let scheme = if self.http { "http://" } else { "" };
        match self.port {
            Some(port) => format!("{scheme}{}:{port}", self.host),
            None => format!("{scheme}{}", self.host),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeRepo {
    pub at: RepoRef,
    pub remotes: Vec<ForgeRemote>,
    /// The remote in use; `None` when the repository has none on a host.
    pub remote: Option<String>,
    /// Accounts of that remote's host.
    pub accounts: Vec<Ulid>,
    pub account_id: Option<Ulid>,
}

/// `None` leaves a choice as it is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeLinkParams {
    pub at: RepoRef,
    #[serde(default)]
    pub remote: Option<String>,
    #[serde(default)]
    pub account_id: Option<Ulid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct PrRef {
    pub account_id: Ulid,
    /// `owner/name`, or a GitLab path with groups.
    pub path: String,
    pub number: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrState {
    Open,
    Merged,
    Closed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CiState {
    #[default]
    None,
    Running,
    Passed,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrSummary {
    pub pr: PrRef,
    pub title: String,
    /// `None` when the host no longer knows the user.
    pub author: Option<String>,
    pub url: String,
    pub state: PrState,
    pub draft: bool,
    pub source_branch: String,
    pub target_branch: String,
    pub head: String,
    pub updated_at: i64,
    pub ci: CiState,
    /// `None` when the list answer does not say.
    pub open_threads: Option<u32>,
    /// The user's review is asked for and not given since.
    pub needs_me: bool,
    pub mine: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrList {
    pub at: RepoRef,
    pub account_id: Ulid,
    pub path: String,
    pub prs: Vec<PrSummary>,
    /// Unix ms.
    pub loaded_at: i64,
}

/// `project_id` `None` = every workspace.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ForgeListParams {
    #[serde(default)]
    pub project_id: Option<Ulid>,
    #[serde(default)]
    pub refresh: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffSide {
    Old,
    New,
}

/// One line of a diff: a removed line has only `old`, an added one only `new`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct LineRef {
    pub old: Option<u32>,
    pub new: Option<u32>,
}

impl LineRef {
    pub fn side(self) -> DiffSide {
        if self.new.is_some() {
            DiffSide::New
        } else {
            DiffSide::Old
        }
    }

    /// The number on [`Self::side`]; 0 for a value with neither.
    pub fn number(self) -> u32 {
        self.new.or(self.old).unwrap_or(0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrAnchor {
    pub old_path: String,
    pub new_path: String,
    pub start: LineRef,
    pub end: LineRef,
    /// The old and new line counters of the diff at `start`; filled by the daemon.
    #[serde(default)]
    pub start_at: Option<(u32, u32)>,
    /// The same at `end`.
    #[serde(default)]
    pub end_at: Option<(u32, u32)>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrComment {
    pub id: String,
    pub author: Option<String>,
    pub body: String,
    pub created_at: i64,
    pub mine: bool,
    /// Written by the host ("changed the target branch").
    #[serde(default)]
    pub system: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrThread {
    pub id: String,
    /// `None` = a general comment.
    pub anchor: Option<PrAnchor>,
    /// Its line is not in the current diff.
    pub outdated: bool,
    pub resolvable: bool,
    pub resolved: bool,
    pub comments: Vec<PrComment>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReviewState {
    Waiting,
    Commented,
    Approved,
    ChangesRequested,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrReviewer {
    pub login: String,
    pub state: ReviewState,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CiJob {
    pub name: String,
    pub state: CiState,
    pub url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrCommit {
    pub sha: String,
    pub title: String,
    pub author: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MergeMethod {
    Merge,
    Squash,
    Rebase,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    #[default]
    Comment,
    Approve,
    RequestChanges,
}

/// Each `None` = allowed, `Some(reason)` = not, and why, for the user.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct PrLimits {
    pub approve: Option<String>,
    pub request_changes: Option<String>,
    pub merge: Option<String>,
    /// The verdicts that need a summary.
    pub summary_for: Vec<Verdict>,
    pub merge_methods: Vec<MergeMethod>,
    pub delete_branch: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrDetail {
    pub summary: PrSummary,
    pub description: String,
    /// The merge base: the diff goes from here to `summary.head`.
    pub base_sha: String,
    /// GitLab's `start_sha`; on GitHub the target branch's commit.
    pub start_sha: String,
    pub reviewers: Vec<PrReviewer>,
    pub jobs: Vec<CiJob>,
    /// Oldest first.
    pub commits: Vec<PrCommit>,
    pub threads: Vec<PrThread>,
    pub limits: PrLimits,
    pub loaded_at: i64,
    /// Head at the user's last review sent from Mkrew.
    #[serde(default)]
    pub reviewed_head: Option<String>,
    #[serde(default)]
    pub checkout_task: Option<Ulid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgePrParams {
    pub pr: PrRef,
    #[serde(default)]
    pub refresh: bool,
}

/// What a PR diff compares; both `None` = the whole PR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeDiffTarget {
    pub at: RepoRef,
    pub pr: PrRef,
    /// "Changes since my last review": from this commit to the head.
    #[serde(default)]
    pub since: Option<String>,
    /// One commit of the PR.
    #[serde(default)]
    pub commit: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeFileParams {
    pub target: ForgeDiffTarget,
    pub path: String,
    /// The head of the PR on screen: refused when the PR has another one by now.
    pub head: String,
}

/// `forge.files` answer; `viewed` is filled for the whole PR only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrFiles {
    pub head: String,
    pub files: Vec<ChangedFile>,
    pub viewed: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeSetViewedParams {
    pub at: RepoRef,
    pub pr: PrRef,
    pub path: String,
    pub viewed: bool,
    /// The head of the PR on screen: a mark is never kept for changes nobody saw.
    pub head: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrDraft {
    pub id: Ulid,
    /// `user`, or an agent profile id (phase 2).
    pub author: String,
    pub body: String,
    /// `false` while the user is still typing it.
    pub finished: bool,
    /// `None` = a general comment of the review.
    pub anchor: Option<PrAnchor>,
    /// The commented lines, without diff signs.
    pub quote: String,
    /// The head the anchor belongs to.
    pub head: String,
    /// Hash of the file's diff text at that head.
    #[serde(default)]
    pub diff_hash: Option<String>,
    #[serde(default)]
    pub outdated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SendState {
    #[default]
    Draft,
    Sending,
    /// An answer was lost; what arrived is checked before anything is sent again.
    Unknown,
    /// The comments are on the host, the verdict is not.
    Partial,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrReview {
    pub pr: PrRef,
    pub summary: String,
    pub verdict: Verdict,
    pub state: SendState,
    /// Why the last submit did not finish.
    #[serde(default)]
    pub message: Option<String>,
    pub drafts: Vec<PrDraft>,
    /// Draft notes the user wrote on the web, which a GitLab submit publishes too. `None` =
    /// not asked, or the host did not tell.
    #[serde(default)]
    pub other_drafts: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeReviewSetParams {
    pub pr: PrRef,
    pub summary: String,
    pub verdict: Verdict,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeDraftSaveParams {
    pub pr: PrRef,
    /// Inserted, or replaced when its id is known.
    pub draft: PrDraft,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeDraftRemoveParams {
    pub pr: PrRef,
    pub id: Ulid,
}

/// The PR this connection has on screen and focused, `None` when it has none. It gets no notice
/// while it is there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeViewingParams {
    #[serde(default)]
    pub pr: Option<PrRef>,
}

/// `head` is the commit on screen.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeSubmitParams {
    /// The repository whose diff places the comments before they are sent.
    pub at: RepoRef,
    pub pr: PrRef,
    pub head: String,
    /// The number of web drafts the user was shown; 0 when none was.
    pub other_drafts: u32,
}

/// Send now: one comment outside the review.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeCommentParams {
    /// The repository whose diff places a comment on lines.
    pub at: RepoRef,
    pub pr: PrRef,
    pub head: String,
    pub body: String,
    #[serde(default)]
    pub anchor: Option<PrAnchor>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeReplyParams {
    pub pr: PrRef,
    pub thread: String,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeResolveParams {
    pub pr: PrRef,
    pub thread: String,
    pub resolved: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeMergeParams {
    pub pr: PrRef,
    pub head: String,
    /// The target branch the user saw.
    pub target: String,
    pub method: MergeMethod,
    pub delete_branch: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeCheckoutParams {
    pub at: RepoRef,
    pub pr: PrRef,
}

/// Something of the account changed; `pr` names it when it is one PR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeChangedEvent {
    pub account_id: Ulid,
    #[serde(default)]
    pub pr: Option<PrRef>,
}

/// A click on a PR notification; `pr` `None` = the page of all pull requests.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ForgeClickedEvent {
    pub project_id: Ulid,
    #[serde(default)]
    pub pr: Option<PrRef>,
    #[serde(default)]
    pub thread: Option<String>,
}
