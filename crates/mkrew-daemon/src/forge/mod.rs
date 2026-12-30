//! Pull requests of GitHub and GitLab (ADR 0139). Clients block: call them in `spawn_blocking`.

pub mod diff;
#[cfg(test)]
pub mod fake;
pub mod github;
pub mod gitlab;
pub mod http;
pub mod remotes;
pub mod submit;
pub mod sync;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};

use mkrew_core::forge::{News, host_of};
use mkrew_protocol::{
    AccountState, Event, ForgeAccount, ForgeChangedEvent, ForgeKind, MergeMethod, PrAnchor,
    PrDetail, PrDraft, PrRef, PrSummary, Secret, TokenSource, Verdict,
};
use mkrew_store::{SendPhase, StoreError};
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::sync::mpsc;
use ulid::Ulid;
use ureq::http::HeaderMap;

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
    /// How far the last try got.
    pub phase: SendPhase,
}

/// Progress that must be saved before the next request goes out.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Staged(Ulid, String),
    SummaryStaged(String),
    /// The draft notes are about to be published.
    Publishing,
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
    /// Draft notes on the host that hold a text of `review` whose id was never saved.
    fn unsaved_drafts(&self, review: &Outgoing) -> Result<Vec<String>>;
    /// Sends what `review` still lacks; `saved` stores each step before the next request.
    fn send(&self, review: &Outgoing, saved: &mut dyn FnMut(Step) -> Result<()>) -> Result<()>;
    fn arrived(&self, review: &Outgoing) -> Result<Arrived>;
    /// Deletes draft notes that nobody else has seen; one that is gone already is fine.
    fn withdraw(&self, pr: &PrRef, server_ids: &[String]) -> Result<()>;
    /// One comment outside a review; `at` = its lines, with the pull request they are in.
    fn comment(&self, pr: &PrRef, at: Option<(&PrAnchor, &PrDetail)>, body: &str) -> Result<()>;
    fn reply(&self, pr: &PrRef, thread: &str, body: &str) -> Result<()>;
    fn resolve(&self, pr: &PrRef, thread: &str, resolved: bool) -> Result<()>;
    /// Merges `detail` when its head is still the head on the host.
    fn merge(&self, detail: &PrDetail, method: MergeMethod, delete_branch: bool) -> Result<()>;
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
/// The tolerance when what was sent is looked for by its time on the host: with the clock of
/// the host, and without.
const DATED_SKEW_MS: i64 = 60 * 1000;
const UNDATED_SKEW_MS: i64 = 5 * 60 * 1000;
/// After a lost answer the host may still be working: nothing is sent again for this long.
const SETTLE_MS: i64 = 60_000;

/// The earliest time, on the clock of the host whose answer has `headers`, of something sent
/// at `started` or later by this computer's clock.
fn window_start(headers: &HeaderMap, started: i64) -> i64 {
    let date = headers
        .get("date")
        .and_then(|v| chrono::DateTime::parse_from_rfc2822(v.to_str().ok()?).ok());
    match date {
        Some(host) => started + (host.timestamp_millis() - now_ms()) - DATED_SKEW_MS,
        None => started - UNDATED_SKEW_MS,
    }
}

/// A text as it is compared with what a host kept of it.
fn normal(text: &str) -> String {
    text.replace("\r\n", "\n").trim().to_owned()
}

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
    /// Why the state is not `ok`.
    error: Option<ForgeError>,
    /// The number of the last failure, see [`Accounts::mark`].
    failed: u64,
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

/// What the clients have on screen and focused.
#[derive(Clone, Default)]
struct Viewed(Arc<Mutex<HashMap<u64, PrRef>>>);

impl Viewed {
    fn has(&self, pr: &PrRef) -> bool {
        lock(&self.0).values().any(|seen| seen == pr)
    }
}

/// The entry of one connection in what is on screen; see [`Accounts::viewing`].
pub struct Viewing {
    all: Viewed,
    id: u64,
}

impl Viewing {
    pub fn set(&self, pr: Option<PrRef>) {
        let mut all = lock(&self.all.0);
        match pr {
            Some(pr) => all.insert(self.id, pr),
            None => all.remove(&self.id),
        };
    }
}

impl Drop for Viewing {
    fn drop(&mut self) {
        self.set(None);
    }
}

/// The connected accounts, their clients and states. Blocking: call it in `spawn_blocking`.
///
/// Lock order: a `loading` lock, then `connecting`, then `live`, then `status`. The store and
/// the other maps are each taken alone. No lock but `loading` is held over a request.
pub struct Accounts {
    pub hub: Arc<Hub>,
    secrets: Arc<dyn SecretStore>,
    live: Mutex<HashMap<Ulid, Live>>,
    status: Mutex<HashMap<Ulid, Status>>,
    pub aliases: remotes::Aliases,
    /// The repository paths an account was found to read. A "no" is asked again.
    readable: Mutex<HashSet<(Ulid, String)>>,
    /// Never held over git, a request or the store.
    known: Mutex<sync::KnownLinks>,
    /// The PRs the clients have on screen; they get no notice.
    viewed: Viewed,
    loading: Mutex<Loading>,
    /// One at a time: sign-ins, removals and the making of clients, so none sees an account
    /// half made or half removed.
    connecting: Mutex<()>,
    failures_seen: AtomicU64,
    fresh_ms: i64,
    stopping: AtomicBool,
    /// The reviews that are being sent: one sender at a time.
    sending: Mutex<HashSet<PrRef>>,
    /// [`SETTLE_MS`]; a field for the tests.
    settle_ms: AtomicI64,
    /// Where [`sync`] tells what needs the user, see [`Self::listen`].
    news: OnceLock<mpsc::UnboundedSender<Vec<(Ulid, News)>>>,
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
            known: Mutex::default(),
            viewed: Viewed::default(),
            loading: Mutex::default(),
            connecting: Mutex::default(),
            failures_seen: AtomicU64::new(0),
            fresh_ms,
            stopping: AtomicBool::new(false),
            sending: Mutex::default(),
            settle_ms: AtomicI64::new(SETTLE_MS),
            news: OnceLock::new(),
        })
    }

    /// What needs the user from now on, one batch per account and refresh, each item with the
    /// project that shows it. Without this call nothing is told. Called once.
    pub fn listen(&self) -> mpsc::UnboundedReceiver<Vec<(Ulid, News)>> {
        let (tell, news) = mpsc::unbounded_channel();
        // A second receiver would find its channel closed.
        let _ = self.news.set(tell);
        news
    }

    /// Runs `call` with the client of `account` and records what its error says about it.
    /// While a rate limit of the account runs, nothing is sent.
    pub fn run<T>(&self, account: Ulid, call: impl FnOnce(&dyn Forge) -> Result<T>) -> Result<T> {
        let live = self.client(account)?;
        let _permit = live.permits.take();
        // Asked here: a limit may have started while this one waited for its turn.
        if let Some(limited) = self.down(account, u64::MAX) {
            return Err(limited);
        }
        let result = call(&*live.client);
        self.note(account, Some(&live), result.as_ref().err());
        result
    }

    /// Records what `error` says about the account; tells the clients when its state changed.
    /// An answer to a client that was replaced or removed meanwhile (`from`) says nothing.
    fn note(&self, account: Ulid, from: Option<&Live>, error: Option<&ForgeError>) {
        let now = now_ms();
        let changed = {
            let mut live = lock(&self.live);
            if let Some(from) = from {
                let current = live.get(&account);
                if !current.is_some_and(|l| Arc::ptr_eq(&l.permits, &from.permits)) {
                    return;
                }
            }
            // The client keeps its token; the next request reads it again.
            if matches!(error, Some(ForgeError::SignedOut(_))) {
                live.remove(&account);
            }
            let mut all = lock(&self.status);
            let status = all.entry(account).or_default();
            let before = status.state;
            match error.and_then(|e| Some((e, e.account_state()?))) {
                Some((e, state)) => {
                    status.failures += 1;
                    status.failed = self.failures_seen.fetch_add(1, Ordering::Relaxed) + 1;
                    status.state = state;
                    status.error = Some(e.clone());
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
        if changed {
            self.forget_links();
            self.changed(account);
        }
    }

    /// A point in time for [`Self::down`].
    fn mark(&self) -> u64 {
        self.failures_seen.load(Ordering::Relaxed)
    }

    /// Why `account` is not to be asked: its rate limit runs, or a request after `mark` did not
    /// reach it.
    fn down(&self, account: Ulid, mark: u64) -> Option<ForgeError> {
        let all = lock(&self.status);
        let status = all.get(&account)?;
        let limited = matches!(&status.error,
            Some(ForgeError::Limited { until, .. }) if *until > now_ms());
        (limited || status.failed > mark)
            .then(|| status.error.clone())
            .flatten()
    }

    fn changed(&self, account_id: Ulid) {
        let event = Event::ForgeChanged(ForgeChangedEvent {
            account_id,
            pr: None,
        });
        // Without a client nobody has to be told.
        let _ = self.hub.events.send(event);
    }

    /// The ref of the head of `pr` on its host. No request.
    pub fn head_ref(&self, pr: &PrRef) -> Result<String> {
        Ok(self.client(pr.account_id)?.client.head_ref(pr.number))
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
        let _one = lock(&self.connecting);
        if let Some(live) = lock(&self.live).get(&id) {
            return Ok(live.clone());
        }
        let account = self.account(id)?;
        let token = match account.source {
            TokenSource::Keyring => self
                .secrets
                .get(&secret::forge_account(id))
                .map_err(|e| ForgeError::Refused(e.to_string()))?,
            // A gh that hangs says nothing about the sign-in.
            TokenSource::Gh => remotes::gh_token(&account.login).map_err(ForgeError::Refused)?,
        };
        // A keyring or store failure above is no answer of the host; a missing token is one.
        let Some(token) = token else {
            let signed_out = ForgeError::SignedOut(host_of(&account.base_url).to_owned());
            self.note(id, None, Some(&signed_out));
            return Err(signed_out);
        };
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
        lock(&self.live).insert(id, live.clone());
        Ok(live)
    }

    /// The stored accounts with their states.
    pub fn accounts(&self) -> Result<Vec<ForgeAccount>, StoreError> {
        let mut all = self.hub.store().forge_accounts()?;
        let status = lock(&self.status);
        for account in &mut all {
            if let Some(status) = status.get(&account.id) {
                account.state = status.state;
                account.message = status.error.as_ref().map(ToString::to_string);
                account.synced_at = status.synced_at;
            }
        }
        Ok(all)
    }

    /// Whether nothing is known against `account`.
    pub fn answers(&self, account: Ulid) -> bool {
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
        if lock(&self.readable).contains(&key) {
            return Ok(true);
        }
        let can = self.run(account, |c| c.can_read(path))?;
        if can {
            lock(&self.readable).insert(key);
            self.forget_links();
        }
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
                let token = remotes::gh_token(&login).map_err(ForgeError::Refused)?;
                let token = token.ok_or_else(|| {
                    ForgeError::Refused(format!("gh is not signed in to github.com as {login}"))
                })?;
                (token, TokenSource::Gh)
            }
        };
        let identity = build(kind, &base_url, token.clone(), String::new(), None)?
            .identity()
            .map_err(|error| match error {
                // There is no account to sign in again yet.
                ForgeError::SignedOut(host) => ForgeError::Refused(refused_sign_in(&host, source)),
                other => other,
            })?;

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
            TokenSource::Gh => {}
        }
        let saved = self.hub.store().add_forge_account(&account);
        if saved.is_err() && known.is_none() && source == TokenSource::Keyring {
            self.forget_secret(account.id);
        }
        stored(saved)?;
        // Only now: a failed save keeps the sign-in that worked.
        if source == TokenSource::Gh && known.is_some() {
            self.forget_secret(account.id);
        }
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
    /// The outer error is the keyring's: then the account stays.
    pub fn remove(&self, id: Ulid) -> Result<Result<(), StoreError>> {
        let _one = lock(&self.connecting);
        // The token first: while it may still be there, the account stays to be removed again.
        self.secrets
            .delete(&secret::forge_account(id))
            .map_err(|e| {
                ForgeError::Refused(format!(
                    "the account is kept, its token could not be deleted: {e}"
                ))
            })?;
        if let Err(e) = self.hub.store().remove_forge_account(id) {
            return Ok(Err(e));
        }
        self.forget(id);
        self.changed(id);
        Ok(Ok(()))
    }

    /// Drops what memory holds about an account.
    fn forget(&self, id: Ulid) {
        lock(&self.live).remove(&id);
        lock(&self.status).remove(&id);
        lock(&self.readable).retain(|(account, _)| *account != id);
        // A lock in use stays, so a load that runs now is not doubled.
        lock(&self.loading)
            .retain(|(account, ..), one| *account != id || Arc::strong_count(one) > 1);
        self.forget_links();
    }

    /// The repositories of every project are looked up again when they are next needed.
    pub fn forget_links(&self) {
        lock(&self.known).clear();
    }

    /// For one connection: what it has on screen, until it is dropped.
    pub fn viewing(&self) -> Viewing {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Viewing {
            all: self.viewed.clone(),
            id: NEXT.fetch_add(1, Ordering::Relaxed),
        }
    }

    fn forget_secret(&self, id: Ulid) {
        if let Err(e) = self.secrets.delete(&secret::forge_account(id)) {
            tracing::warn!(account = %id, "token not deleted: {e}");
        }
    }
}

/// What no title of a host may keep where it is shown on one line: control characters, what
/// else breaks a line or turns the text around, and what no toast XML may hold.
pub(crate) fn unwanted_in_a_title(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{fffe}' | '\u{ffff}')
}

/// RFC 3339 to Unix ms; 0 when it does not parse.
pub(super) fn time(text: &str) -> i64 {
    chrono::DateTime::parse_from_rfc3339(text).map_or(0, |t| t.timestamp_millis())
}

/// What a refused first sign-in says.
fn refused_sign_in(host: &str, source: TokenSource) -> String {
    match source {
        TokenSource::Gh => format!("Run gh auth login for {host}, then try again."),
        _ => format!("{host} did not accept this token."),
    }
}

#[cfg(test)]
mod refusal_tests {
    use super::*;

    #[test]
    fn a_refused_gh_sign_in_says_how_to_sign_in_again() {
        assert_eq!(
            refused_sign_in("github.com", TokenSource::Gh),
            "Run gh auth login for github.com, then try again."
        );
        assert_eq!(
            refused_sign_in("git.example.com", TokenSource::Keyring),
            "git.example.com did not accept this token."
        );
    }
}
