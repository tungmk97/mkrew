//! Pull requests of GitHub and GitLab (ADR 0135). Clients block: call them in `spawn_blocking`.

#[cfg(test)]
pub mod fake;
pub mod github;
pub mod gitlab;
pub mod http;
pub mod remotes;
pub mod sync;

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};

use mkrew_core::forge::host_of;
use mkrew_protocol::{
    AccountState, Event, ForgeAccount, ForgeChangedEvent, ForgeKind, MergeMethod, PrAnchor,
    PrDetail, PrDraft, PrRef, PrSummary, Secret, TokenSource, Verdict,
};
use mkrew_store::StoreError;
use serde::de::DeserializeOwned;
use serde_json::Value;
use ulid::Ulid;

use crate::db::secret::{self, SecretStore};
use crate::server::now_ms;
use crate::session::Hub;
use github::GitHub;
use gitlab::GitLab;
use http::{Auth, Http};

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
#[expect(dead_code, reason = "for the review sender")]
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
#[expect(dead_code, reason = "for the review sender")]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Staged(Ulid, String),
    SummaryStaged(String),
    /// Every comment and the summary are visible to others.
    Published,
    Verdict,
}

/// What a check after a lost answer found.
#[cfg_attr(not(test), expect(dead_code, reason = "for the review sender"))]
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Arrived {
    pub staged: Vec<(Ulid, String)>,
    pub summary_staged: Option<String>,
    pub published: Vec<Ulid>,
    pub summary_published: bool,
    pub verdict: bool,
}

/// One account on one host.
#[expect(
    dead_code,
    reason = "for the review sender and the actions on a thread"
)]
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

/// Requests to one account at a time.
const PERMITS: usize = 4;
/// A list or PR younger than this is not asked for again.
const FRESH_MS: i64 = 10_000;

// A panic under one of these locks leaves whole values, so poison is ignored.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A store failure as the answer of a request.
fn stored<T>(result: Result<T, StoreError>) -> Result<T> {
    result.map_err(|e| {
        tracing::warn!("forge store: {e}");
        ForgeError::Refused(e.to_string())
    })
}

struct Permits(Mutex<usize>, Condvar);

impl Permits {
    fn take(&self) -> Permit<'_> {
        let free = self.1.wait_while(lock(&self.0), |free| *free == 0);
        *free.unwrap_or_else(PoisonError::into_inner) -= 1;
        Permit(self)
    }
}

struct Permit<'a>(&'a Permits);

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        *lock(&self.0.0) += 1;
        self.0.1.notify_one();
    }
}

#[derive(Clone)]
struct Live {
    client: Arc<dyn Forge>,
    permits: Arc<Permits>,
}

#[derive(Default, Clone)]
struct Status {
    state: AccountState,
    message: Option<String>,
    synced_at: Option<i64>,
    /// Failures in a row, for the back-off.
    failures: u32,
    /// No background request before this time.
    wait_until: i64,
}

/// One load at a time per list (number 0) or PR.
type Loading = HashMap<(Ulid, String, u64), Arc<Mutex<()>>>;

/// 30 s, 1 min, 2 min, then 5 min.
fn back_off(failures: u32) -> i64 {
    [30_000, 60_000, 120_000]
        .get(failures.saturating_sub(1) as usize)
        .copied()
        .unwrap_or(300_000)
}

/// What a new account signs in with.
pub enum SignIn {
    Token(Secret),
    /// A login of gh on github.com.
    Gh(String),
}

fn build(
    kind: ForgeKind,
    base_url: &str,
    token: Secret,
    login: String,
    version: Option<String>,
) -> Result<Arc<dyn Forge>> {
    Ok(match kind {
        ForgeKind::Github => {
            let api = match base_url {
                "https://github.com" => "https://api.github.com",
                other => other,
            };
            Arc::new(GitHub::new(Http::new(api, Auth::Bearer(token))?))
        }
        ForgeKind::Gitlab => {
            let http = Http::new(base_url, Auth::PrivateToken(token))?;
            Arc::new(GitLab::new(http, login, version))
        }
    })
}

/// The connected accounts, their clients and states. Blocking: call it in `spawn_blocking`.
///
/// Lock order: a `loading` lock or `connecting` comes first; the store and the other maps are
/// each taken alone, never one inside another, and none is held over a request.
pub struct Accounts {
    pub hub: Arc<Hub>,
    secrets: Arc<dyn SecretStore>,
    live: Mutex<HashMap<Ulid, Live>>,
    status: Mutex<HashMap<Ulid, Status>>,
    pub aliases: remotes::Aliases,
    /// Whether an account reads a repository path, once the host said.
    readable: Mutex<HashMap<(Ulid, String), bool>>,
    loading: Mutex<Loading>,
    /// Two sign-ins of one login must not make two accounts.
    connecting: Mutex<()>,
    fresh_ms: i64,
    stopping: AtomicBool,
}

impl Accounts {
    pub fn new(hub: Arc<Hub>, secrets: Arc<dyn SecretStore>) -> Arc<Self> {
        // Only the tests set it.
        let fresh_ms = std::env::var("MKREW_FORGE_FRESH_MS")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(FRESH_MS);
        Arc::new(Self {
            hub,
            secrets,
            live: Mutex::default(),
            status: Mutex::default(),
            aliases: remotes::Aliases::default(),
            readable: Mutex::default(),
            loading: Mutex::default(),
            connecting: Mutex::default(),
            fresh_ms,
            stopping: AtomicBool::new(false),
        })
    }

    /// Runs `call` with the client of `account` and records what its error says about it.
    pub fn run<T>(&self, account: Ulid, call: impl FnOnce(&dyn Forge) -> Result<T>) -> Result<T> {
        let result = self.client(account).and_then(|live| {
            let _permit = live.permits.take();
            call(&*live.client)
        });
        self.note(account, result.as_ref().err());
        result
    }

    /// Records what `error` says about the account; tells the clients when its state changed.
    fn note(&self, account: Ulid, error: Option<&ForgeError>) {
        let now = now_ms();
        let changed = {
            let mut all = lock(&self.status);
            let status = all.entry(account).or_default();
            let before = status.state;
            match error.and_then(|e| Some((e, e.account_state()?))) {
                Some((e, state)) => {
                    status.failures += 1;
                    status.state = state;
                    status.message = Some(e.to_string());
                    status.wait_until = match e {
                        ForgeError::Limited { until, .. } => *until,
                        ForgeError::SignedOut(_) => i64::MAX,
                        _ => now + back_off(status.failures),
                    };
                }
                // A refusal is an answer too: the host is there and knows the user.
                None => {
                    *status = Status {
                        synced_at: Some(now),
                        ..Status::default()
                    };
                }
            }
            before != status.state
        };
        // The client keeps its token; the next request reads it again.
        if matches!(error, Some(ForgeError::SignedOut(_))) {
            lock(&self.live).remove(&account);
        }
        if changed {
            self.changed(account);
        }
    }

    fn changed(&self, account_id: Ulid) {
        let event = Event::ForgeChanged(ForgeChangedEvent {
            account_id,
            pr: None,
        });
        // Without a client nobody has to be told.
        let _ = self.hub.events.send(event);
    }

    pub fn account(&self, id: Ulid) -> Result<ForgeAccount> {
        let all = stored(self.hub.store().forge_accounts())?;
        all.into_iter()
            .find(|a| a.id == id)
            .ok_or_else(|| ForgeError::Refused("the account was removed".into()))
    }

    /// The client of `id`, made with its token once.
    fn client(&self, id: Ulid) -> Result<Live> {
        if let Some(live) = lock(&self.live).get(&id) {
            return Ok(live.clone());
        }
        let account = self.account(id)?;
        let token = match account.source {
            TokenSource::Keyring => self
                .secrets
                .get(&secret::forge_account(id))
                .map_err(|e| ForgeError::Refused(e.to_string()))?,
            TokenSource::Gh => remotes::gh_token(&account.login),
        };
        let token =
            token.ok_or_else(|| ForgeError::SignedOut(host_of(&account.base_url).to_owned()))?;
        let client = build(
            account.kind,
            &account.base_url,
            token,
            account.login,
            account.version,
        )?;
        let live = Live {
            client,
            permits: Arc::new(Permits(Mutex::new(PERMITS), Condvar::new())),
        };
        Ok(lock(&self.live).entry(id).or_insert(live).clone())
    }

    /// The stored accounts with their states.
    pub fn accounts(&self) -> Result<Vec<ForgeAccount>, StoreError> {
        let mut all = self.hub.store().forge_accounts()?;
        let status = lock(&self.status);
        for account in &mut all {
            if let Some(status) = status.get(&account.id) {
                account.state = status.state;
                account.message.clone_from(&status.message);
                account.synced_at = status.synced_at;
            }
        }
        Ok(all)
    }

    /// The last request of `account` did not fail for a reason of the account.
    fn healthy(&self, account: Ulid) -> bool {
        lock(&self.status)
            .get(&account)
            .is_none_or(|s| s.state == AccountState::Ok)
    }

    /// Whether the background task may ask `account` at `now`.
    pub fn due(&self, account: Ulid, now: i64) -> bool {
        lock(&self.status)
            .get(&account)
            .is_none_or(|s| now >= s.wait_until)
    }

    /// Whether the account reads `path`; asked once.
    fn can_read(&self, account: Ulid, path: &str) -> Result<bool> {
        let key = (account, path.to_owned());
        if let Some(&can) = lock(&self.readable).get(&key) {
            return Ok(can);
        }
        let can = self.run(account, |c| c.can_read(path))?;
        lock(&self.readable).insert(key, can);
        Ok(can)
    }

    /// The lock that makes one load of this list or PR at a time.
    fn loading(&self, account: Ulid, path: &str, number: u64) -> Arc<Mutex<()>> {
        let key = (account, path.to_owned(), number);
        Arc::clone(lock(&self.loading).entry(key).or_default())
    }

    /// Loaded so recently that the host is not asked again.
    fn fresh(&self, loaded_at: i64) -> bool {
        now_ms() - loaded_at < self.fresh_ms
    }

    /// The daemon is stopping: the background round asks nothing more.
    pub fn stop(&self) {
        self.stopping.store(true, Ordering::Relaxed);
    }

    fn stopping(&self) -> bool {
        self.stopping.load(Ordering::Relaxed)
    }

    pub fn keyring(&self) -> bool {
        self.secrets.available()
    }

    /// Checks the sign-in, then saves it. A known login of the host keeps its account.
    pub fn connect(
        &self,
        kind: ForgeKind,
        base_url: String,
        sign_in: SignIn,
    ) -> Result<ForgeAccount> {
        let (token, source) = match sign_in {
            SignIn::Token(token) => (token, TokenSource::Keyring),
            SignIn::Gh(login) => {
                let token = remotes::gh_token(&login).ok_or_else(|| {
                    ForgeError::Refused(format!("gh is not signed in to github.com as {login}"))
                })?;
                (token, TokenSource::Gh)
            }
        };
        let identity = build(kind, &base_url, token.clone(), String::new(), None)?.identity()?;

        let _one = lock(&self.connecting);
        let known = stored(self.hub.store().forge_accounts())?
            .into_iter()
            .find(|a| a.base_url == base_url && a.login == identity.login);
        let now = now_ms();
        let account = ForgeAccount {
            id: known.as_ref().map_or_else(Ulid::new, |a| a.id),
            kind,
            base_url,
            login: identity.login,
            version: identity.version,
            source,
            created_at: known.as_ref().map_or(now, |a| a.created_at),
            state: AccountState::Ok,
            message: None,
            synced_at: Some(now),
        };
        let key = secret::forge_account(account.id);
        match source {
            // The token is saved first: a row without one could only ask to sign in again.
            TokenSource::Keyring => self
                .secrets
                .set(&key, &token)
                .map_err(|e| ForgeError::Refused(e.to_string()))?,
            TokenSource::Gh if known.is_some() => self.forget_secret(account.id),
            TokenSource::Gh => {}
        }
        let saved = self.hub.store().add_forge_account(&account);
        if saved.is_err() && known.is_none() && source == TokenSource::Keyring {
            self.forget_secret(account.id);
        }
        stored(saved)?;
        self.forget(account.id);
        lock(&self.status).insert(
            account.id,
            Status {
                synced_at: Some(now),
                ..Status::default()
            },
        );
        self.changed(account.id);
        Ok(account)
    }

    /// Deletes the account with its cached PRs, unsent reviews and token.
    pub fn remove(&self, id: Ulid) -> Result<(), StoreError> {
        self.hub.store().remove_forge_account(id)?;
        self.forget_secret(id);
        self.forget(id);
        self.changed(id);
        Ok(())
    }

    /// Drops what memory holds about an account.
    fn forget(&self, id: Ulid) {
        lock(&self.live).remove(&id);
        lock(&self.status).remove(&id);
        lock(&self.readable).retain(|(account, _), _| *account != id);
        lock(&self.loading).retain(|(account, ..), _| *account != id);
    }

    fn forget_secret(&self, id: Ulid) {
        if let Err(e) = self.secrets.delete(&secret::forge_account(id)) {
            tracing::warn!(account = %id, "token not deleted: {e}");
        }
    }
}

/// What a client answers for what it cannot do yet.
#[cfg_attr(not(test), expect(dead_code, reason = "for the review sender"))]
pub(super) fn later() -> ForgeError {
    ForgeError::Refused("not available yet".into())
}

/// RFC 3339 to Unix ms; 0 when it does not parse.
pub(super) fn time(text: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(text).map_or(0, |t| t.timestamp_millis())
}
