//! Pull requests of GitHub and GitLab (ADR 0135). Clients block: call them in `spawn_blocking`.

#[cfg(test)]
pub mod fake;
pub mod github;
pub mod gitlab;
pub mod http;

use mkrew_protocol::{
    AccountState, MergeMethod, PrAnchor, PrDetail, PrDraft, PrRef, PrSummary, Verdict,
};
use serde::de::DeserializeOwned;
use serde_json::Value;
use ulid::Ulid;

/// Messages are user copy and never hold a token or a response body.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ForgeError {
    /// Nothing reached the host.
    #[error("{0} cannot be reached")]
    Offline(String),
    #[error("the certificate of {0} is not trusted by this computer")]
    Untrusted(String),
    #[error("sign in to {0} again")]
    SignedOut(String),
    #[error("{host} asks to wait before the next request")]
    Limited { host: String, until: i64 },
    #[error("{0}")]
    Refused(String),
    #[error("the pull request has new commits")]
    HeadMoved,
    #[error("could not read the answer of {host} ({field})")]
    Unreadable { host: String, field: String },
    /// A write went out and its answer did not come back.
    #[error("the connection to {0} was cut while sending")]
    Lost(String),
}

impl ForgeError {
    /// What the account's state becomes; `None` = it says nothing about the account.
    pub fn account_state(&self) -> Option<AccountState> {
        Some(match self {
            Self::Offline(_) | Self::Lost(_) => AccountState::Offline,
            Self::Untrusted(_) => AccountState::Untrusted,
            Self::SignedOut(_) => AccountState::SignedOut,
            Self::Limited { .. } => AccountState::Limited,
            Self::Refused(_) | Self::HeadMoved | Self::Unreadable { .. } => return None,
        })
    }
}

pub type Result<T, E = ForgeError> = std::result::Result<T, E>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identity {
    pub login: String,
    pub version: Option<String>,
}

/// A review on its way to the host.
#[derive(Debug, Clone)]
pub struct Outgoing {
    pub pr: PrRef,
    pub head: String,
    pub base_sha: String,
    pub start_sha: String,
    pub summary: String,
    pub verdict: Verdict,
    /// Unix ms when this review was first sent.
    pub started_at: i64,
    /// With the server id once the host has it as a draft note (GitLab).
    pub drafts: Vec<(PrDraft, Option<String>)>,
    pub summary_server_id: Option<String>,
}

/// Progress that must be saved before the next request goes out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Staged(Ulid, String),
    SummaryStaged(String),
    /// Every comment and the summary are visible to others.
    Published,
    Verdict,
}

/// What a check after a lost answer found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Arrived {
    pub staged: Vec<(Ulid, String)>,
    pub summary_staged: Option<String>,
    pub published: Vec<Ulid>,
    pub summary_published: bool,
    pub verdict: bool,
}

/// One account on one host.
pub trait Forge: Send + Sync {
    /// Who the token belongs to; refuses a token that may not write, when the host tells.
    fn identity(&self) -> Result<Identity>;
    /// The repository exists and the account may read it.
    fn can_read(&self, path: &str) -> Result<bool>;
    /// Open PRs, newest change first.
    fn list(&self, account: Ulid, path: &str) -> Result<Vec<PrSummary>>;
    /// A comment the host wrote (`system`) is never `mine`: later rules count `mine` as
    /// taking part.
    fn detail(&self, pr: &PrRef) -> Result<PrDetail>;
    fn head(&self, pr: &PrRef) -> Result<String>;
    /// Draft notes on the host that Mkrew did not write.
    fn other_drafts(&self, pr: &PrRef, ours: &[String]) -> Result<u32>;
    /// Sends what `review` still lacks; `saved` stores each step before the next request.
    fn send(&self, review: &Outgoing, saved: &mut dyn FnMut(Step) -> Result<()>) -> Result<()>;
    fn arrived(&self, review: &Outgoing) -> Result<Arrived>;
    /// Deletes draft notes that nobody else has seen; one that is gone already is fine.
    fn withdraw(&self, pr: &PrRef, server_ids: &[String]) -> Result<()>;
    fn comment(&self, pr: &PrRef, at: Option<(&PrAnchor, &PrDetail)>, body: &str) -> Result<()>;
    fn reply(&self, pr: &PrRef, thread: &str, body: &str) -> Result<()>;
    fn resolve(&self, pr: &PrRef, thread: &str, resolved: bool) -> Result<()>;
    fn merge(&self, pr: &PrRef, head: &str, method: MergeMethod, delete_branch: bool)
    -> Result<()>;
    /// `refs/pull/12/head`.
    fn head_ref(&self, number: u64) -> String;
}

/// `value[path]` as `T`, or [`ForgeError::Unreadable`] naming the field.
pub(super) fn field<T: DeserializeOwned>(host: &str, value: &Value, path: &str) -> Result<T> {
    let found = path.split('.').fold(value, |v, key| &v[key]);
    T::deserialize(found).map_err(|_| unreadable(host, path))
}

pub(super) fn unreadable(host: &str, field: &str) -> ForgeError {
    tracing::debug!(%host, %field, "forge answer unreadable");
    ForgeError::Unreadable {
        host: host.into(),
        field: field.into(),
    }
}

/// `value[path]`, borrowed, when it is a list.
pub(super) fn nodes<'a>(host: &str, value: &'a Value, path: &str) -> Result<&'a [Value]> {
    path.split('.')
        .fold(value, |v, key| &v[key])
        .as_array()
        .map(Vec::as_slice)
        .ok_or_else(|| unreadable(host, path))
}

/// What a client answers for what it cannot do yet.
pub(super) fn later() -> ForgeError {
    ForgeError::Refused("not available yet".into())
}

/// RFC 3339 to Unix ms; 0 when it does not parse.
pub(super) fn time(text: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(text).map_or(0, |t| t.timestamp_millis())
}
