use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use mkrew_core::forge::NewsKind;
use mkrew_protocol::{AccountState, ForgeKind, Secret, TokenSource};
use mkrew_store::Store;
use serde_json::{Value, json};

use super::*;
use crate::db::DbError;
use crate::db::secret::{MemoryStore, SecretStore, forge_account};
use crate::forge::fake::{Asked, Host, Say};
use crate::session::Hub;

const EARLY: &str = "2026-12-01T10:00:00.000Z";
const LATE: &str = "2026-12-02T10:00:00.000Z";

/// The memory store, made to fail on demand.
#[derive(Default)]
struct Flaky {
    inner: MemoryStore,
    fail_get: AtomicBool,
    fail_delete: AtomicBool,
}

impl SecretStore for Flaky {
    fn available(&self) -> bool {
        true
    }

    fn get(&self, account: &str) -> Result<Option<Secret>, DbError> {
        if self.fail_get.load(Ordering::SeqCst) {
            return Err(DbError::Internal("OS keyring: locked".into()));
        }
        self.inner.get(account)
    }

    fn set(&self, account: &str, secret: &Secret) -> Result<(), DbError> {
        self.inner.set(account, secret)
    }

    fn delete(&self, account: &str) -> Result<(), DbError> {
        if self.fail_delete.load(Ordering::SeqCst) {
            return Err(DbError::Internal("OS keyring: locked".into()));
        }
        self.inner.delete(account)
    }
}

/// Merge request 13 of `author` in any project, with `notes` in one thread; `asks` = it waits
/// for the review of `lan`.
#[derive(Clone)]
struct Mr {
    updated: &'static str,
    author: &'static str,
    notes: Value,
    asks: bool,
}

impl Default for Mr {
    fn default() -> Self {
        Self {
            updated: EARLY,
            author: "minh",
            notes: json!([note(1, "lan")]),
            asks: false,
        }
    }
}

fn note(id: u64, author: &str) -> Value {
    json!({"id": id, "body": "x", "system": false, "resolvable": true, "resolved": false,
        "created_at": EARLY, "author": {"username": author}})
}

/// The same request after `minh` answered in the thread of `lan`.
fn answered() -> Mr {
    Mr {
        updated: LATE,
        notes: json!([note(1, "lan"), note(2, "minh")]),
        ..Mr::default()
    }
}

fn gitlab(mr: &Mr, asked: &Asked) -> Say {
    let body = json!({"iid": 13, "title": "Retry", "web_url": "u", "state": "opened",
        "draft": false, "updated_at": mr.updated, "source_branch": "retry",
        "target_branch": "main", "sha": "h1", "author": {"username": mr.author},
        "description": "", "user": {"can_merge": false},
        "diff_refs": {"base_sha": "b1", "start_sha": "s1", "head_sha": "h1"}});
    let path = asked.path.split('?').next().unwrap();
    let project = path.strip_prefix("/api/v4/projects/").unwrap();
    let tail = project.split_once('/').map_or("", |(_, tail)| tail);
    let body = match tail {
        "" => json!({"merge_method": "ff"}),
        "merge_requests" if asked.path.contains("reviewer_username") => {
            if mr.asks {
                json!([body])
            } else {
                json!([])
            }
        }
        "merge_requests" => json!([body]),
        "merge_requests/13" => body,
        "merge_requests/13/discussions" => {
            json!([{"id": "d1", "individual_note": false, "notes": mr.notes}])
        }
        "merge_requests/13/approvals" => json!({}),
        "merge_requests/13/reviewers" if mr.asks => {
            json!([{"user": {"username": "lan"}, "state": "unreviewed"}])
        }
        "merge_requests/13/reviewers" | "merge_requests/13/commits" => json!([]),
        _ => return Say::Json(404, json!({})),
    };
    Say::Json(200, body)
}

/// A host whose merge request can be replaced.
fn host(mr: Mr) -> (Host, Arc<Mutex<Mr>>) {
    let now = Arc::new(Mutex::new(mr));
    let script = Arc::clone(&now);
    let host = Host::start(move |asked| gitlab(&script.lock().unwrap(), asked));
    (host, now)
}

fn cut_host() -> Host {
    Host::start(|_| Say::Cut(Value::Null))
}

struct Fixture {
    dir: tempfile::TempDir,
    accounts: Arc<Accounts>,
    secrets: Arc<Flaky>,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("mkrew.db")).unwrap();
        let secrets = Arc::new(Flaky::default());
        let accounts = Accounts::new(Arc::new(Hub::new(store)), Arc::clone(&secrets) as _);
        Self {
            dir,
            accounts,
            secrets,
        }
    }

    fn account(&self, base_url: &str) -> Ulid {
        let account = ForgeAccount {
            id: Ulid::new(),
            kind: ForgeKind::Gitlab,
            base_url: base_url.into(),
            login: "lan".into(),
            version: None,
            source: TokenSource::Keyring,
            created_at: 1,
            state: AccountState::Ok,
            message: None,
            synced_at: None,
        };
        self.accounts
            .hub
            .store()
            .add_forge_account(&account)
            .unwrap();
        let key = forge_account(account.id);
        self.secrets.set(&key, &Secret("t".into())).unwrap();
        account.id
    }

    /// A project whose `origin` is `url`.
    fn repo(&self, name: &str, url: &str) {
        let repo = self.dir.path().join(name);
        self.init(&repo, url);
        self.accounts.hub.store().add_project(&repo, None).unwrap();
    }

    /// A repository in the folder `repo` whose `origin` is `url`.
    fn init(&self, repo: &Path, url: &str) {
        std::fs::create_dir(repo).unwrap();
        for args in [vec!["init", "-q"], vec!["remote", "add", "origin", url]] {
            let done = std::process::Command::new("git")
                .arg("-C")
                .arg(repo)
                .args(args)
                .env_remove("GIT_DIR")
                .env_remove("GIT_WORK_TREE")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .env("GIT_CONFIG_GLOBAL", self.dir.path().join("empty.gitconfig"))
                .status()
                .unwrap();
            assert!(done.success());
        }
    }

    /// A lookup of the one project that looks again, and what is kept of it after.
    fn looked_up(&self) -> Option<Found> {
        let project = self.accounts.hub.store().list_projects().unwrap().remove(0);
        let epoch = lock(&self.accounts.known).epoch();
        let all = self.accounts.hub.store().forge_accounts().unwrap();
        known_links(&self.accounts, &all, &project, |_| true, true, epoch);
        lock(&self.accounts.known).get(project.id, now_ms())
    }

    fn lists(&self, refresh: bool) -> Result<Vec<PrList>> {
        let projects = self.accounts.hub.store().list_projects().unwrap();
        list(&self.accounts, &projects, refresh)
    }

    fn state(&self) -> (AccountState, Option<i64>) {
        let account = &self.accounts.accounts().unwrap()[0];
        (account.state, account.synced_at)
    }

    /// Makes the cached detail older than the 10 s a request trusts.
    fn age(&self, pr: &PrRef) {
        let store = self.accounts.hub.store();
        let mut detail = store.pr_detail(pr).unwrap().unwrap();
        detail.loaded_at = 0;
        store.save_pr_detail(&detail).unwrap();
    }
}

fn thirteen(account_id: Ulid) -> PrRef {
    PrRef {
        account_id,
        path: "acme/shop".into(),
        number: 13,
    }
}

fn kinds(news: &HashMap<Ulid, Vec<News>>) -> Vec<(NewsKind, Option<&str>)> {
    news.values()
        .flatten()
        .map(|n| (n.kind, n.thread.as_deref()))
        .collect()
}

/// One account and repository whose PR 13 the user looked at once, before `minh` answered.
fn looked_once() -> (Fixture, Host, PrRef) {
    let (host, mr) = host(Mr::default());
    let fixture = Fixture::new();
    let account = fixture.account(&host.url);
    fixture.repo("repo", &format!("{}/acme/shop.git", host.url));
    let thirteen = thirteen(account);
    pr(&fixture.accounts, &thirteen, false).unwrap();
    *mr.lock().unwrap() = answered();
    fixture.age(&thirteen);
    (fixture, host, thirteen)
}

fn save_list(fixture: &Fixture, pr: &PrRef, prs: &[PrSummary], at: i64) {
    let store = fixture.accounts.hub.store();
    store
        .save_pr_list(pr.account_id, &pr.path, prs, at)
        .unwrap();
}

#[test]
fn an_answer_in_a_thread_of_the_user_is_news_of_the_background_round() {
    let (fixture, host, pr) = looked_once();
    save_list(&fixture, &pr, &[], 0);
    let news = round(&fixture.accounts);
    assert_eq!(kinds(&news), [(NewsKind::Answered, Some("d1"))]);
    // The list is fresh now: the next round asks nothing.
    let asked = host.asked().len();
    assert!(kinds(&round(&fixture.accounts)).is_empty());
    assert_eq!(host.asked().len(), asked);
}

#[test]
fn after_a_write_the_answer_of_another_is_announced_once_and_the_users_reply_never() {
    let (host, mr) = host(Mr::default());
    let fixture = Fixture::new();
    let account = fixture.account(&host.url);
    fixture.repo("repo", &format!("{}/acme/shop.git", host.url));
    let mut announced = fixture.accounts.listen();
    let thirteen = thirteen(account);
    fixture.lists(false).unwrap();
    pr(&fixture.accounts, &thirteen, false).unwrap();
    let thread = |notes: Value| {
        *mr.lock().unwrap() = Mr {
            updated: LATE,
            notes,
            ..Mr::default()
        };
        reload(&fixture.accounts, &thirteen);
    };

    thread(json!([note(1, "lan"), note(2, "lan")]));
    assert!(announced.try_recv().is_err(), "the user's own reply");
    let both = json!([
        note(1, "lan"),
        note(2, "lan"),
        note(3, "lan"),
        note(4, "minh")
    ]);
    thread(both.clone());
    let news = announced.try_recv().unwrap();
    let kinds: Vec<_> = news.iter().map(|(_, n)| (n.kind, &n.pr)).collect();
    assert_eq!(kinds, [(NewsKind::Answered, &thirteen)]);
    thread(both);
    assert!(announced.try_recv().is_err(), "only once");
}

#[test]
fn news_goes_once_to_the_first_unarchived_project_of_its_repository() {
    let (host, _) = host(Mr::default());
    let fixture = Fixture::new();
    let account = fixture.account(&host.url);
    for name in ["old", "first", "second"] {
        fixture.repo(name, &format!("{}/acme/shop.git", host.url));
    }
    fixture.lists(false).unwrap();
    let projects = fixture.accounts.hub.store().list_projects().unwrap();
    fixture
        .accounts
        .hub
        .store()
        .archive_project(projects[0].id)
        .unwrap();
    let mut announced = fixture.accounts.listen();
    let news = |path: &str| News {
        pr: PrRef {
            path: path.into(),
            ..thirteen(account)
        },
        title: "Retry".into(),
        kind: NewsKind::Answered,
        thread: None,
    };
    let asked = host.asked().len();
    announce(
        &fixture.accounts,
        account,
        vec![news("acme/shop"), news("acme/gone")],
    );
    let found = announced.try_recv().unwrap();
    assert_eq!(found, [(projects[1].id, news("acme/shop"))]);
    announce(&fixture.accounts, account, vec![news("acme/gone")]);
    assert!(announced.try_recv().is_err(), "no project, no notice");
    assert_eq!(host.asked().len(), asked);
}

#[test]
fn a_young_list_still_loads_the_prs_that_moved() {
    let (fixture, host, pr) = looked_once();
    // A request of the user loaded the list a moment ago.
    let mut summary = (fixture.accounts.hub.store().pr_detail(&pr))
        .unwrap()
        .unwrap()
        .summary;
    summary.updated_at += 1;
    save_list(&fixture, &pr, &[summary], now_ms());
    let before = host.asked().len();
    let news = round(&fixture.accounts);
    assert_eq!(kinds(&news), [(NewsKind::Answered, Some("d1"))]);
    let lists = host.asked()[before..]
        .iter()
        .filter(|a| a.path.contains("state=opened"))
        .count();
    assert_eq!(lists, 0);
}

#[test]
fn news_is_reported_only_once_it_is_saved() {
    let (fixture, _host, pr) = looked_once();
    save_list(&fixture, &pr, &[], 0);
    let db = rusqlite::Connection::open(fixture.dir.path().join("mkrew.db")).unwrap();
    db.execute_batch(
        "CREATE TRIGGER full BEFORE INSERT ON pr_cache BEGIN SELECT RAISE(ABORT, 'full'); END",
    )
    .unwrap();
    // The list cannot be saved.
    assert!(kinds(&round(&fixture.accounts)).is_empty());
    // Nor the detail.
    let mut news = Vec::new();
    assert!(
        refresh_detail(
            &fixture.accounts,
            &pr,
            Reuse::Younger(fixture.accounts.fresh_ms),
            &mut news
        )
        .is_err()
    );
    assert_eq!(news, []);
}

/// `shop`, `web` and `docs` on a host that is cut (only `web` cached), `api` on a healthy one.
fn one_host_cut() -> (Fixture, Host, Host) {
    let cut = cut_host();
    let (healthy, _) = host(Mr::default());
    let healthy_url = healthy.url.replace("127.0.0.1", "localhost");
    let fixture = Fixture::new();
    let down = fixture.account(&cut.url);
    fixture.account(&healthy_url);
    fixture.repo("shop", &format!("{}/acme/shop.git", cut.url));
    fixture.repo("web", &format!("{}/acme/web.git", cut.url));
    // Nothing cached: only asking the host could say whether the account reads it.
    fixture.repo("docs", &format!("{}/acme/docs.git", cut.url));
    fixture.repo("api", &format!("{healthy_url}/acme/api.git"));
    let web = PrRef {
        path: "acme/web".into(),
        ..thirteen(down)
    };
    save_list(&fixture, &web, &[], 0);
    (fixture, cut, healthy)
}

#[test]
fn an_unreachable_host_is_tried_once_and_the_others_still_answer() {
    let (fixture, cut, _healthy) = one_host_cut();
    let lists = fixture.lists(true).unwrap();
    let paths: Vec<_> = lists.iter().map(|l| l.path.as_str()).collect();
    assert_eq!(paths, ["acme/web", "acme/api"]);
    assert_eq!(cut.asked().len(), 1);
}

#[test]
fn a_failing_account_does_not_stop_a_round_of_the_healthy_one() {
    let (fixture, cut, healthy) = one_host_cut();
    assert!(kinds(&round(&fixture.accounts)).is_empty());
    assert_eq!(cut.asked().len(), 1);
    assert!(
        healthy
            .asked()
            .iter()
            .any(|a| a.path.contains("acme%2Fapi/merge_requests"))
    );
}

#[test]
fn a_rate_limit_answers_from_the_cache_and_sends_nothing() {
    let limited = Arc::new(AtomicBool::new(false));
    let switch = Arc::clone(&limited);
    let host = Host::start(move |asked| {
        if switch.load(Ordering::SeqCst) {
            Say::Head(429, vec![("Retry-After", "60".into())], json!({}))
        } else {
            gitlab(&Mr::default(), asked)
        }
    });
    let fixture = Fixture::new();
    let account = fixture.account(&host.url);
    fixture.repo("repo", &format!("{}/acme/shop.git", host.url));
    let thirteen = thirteen(account);
    let detail = pr(&fixture.accounts, &thirteen, false).unwrap();
    let good = fixture.lists(false).unwrap();
    save_list(&fixture, &thirteen, &good[0].prs, 0);
    fixture.age(&thirteen);
    limited.store(true, Ordering::SeqCst);
    assert_eq!(fixture.lists(true).unwrap()[0].prs, good[0].prs);
    assert_eq!(fixture.state().0, AccountState::Limited);

    let asked = host.asked().len();
    assert_eq!(fixture.lists(true).unwrap()[0].prs, good[0].prs);
    let cached = pr(&fixture.accounts, &thirteen, true).unwrap();
    assert_eq!(cached.summary, detail.summary);
    let other = PrRef {
        number: 14,
        ..thirteen
    };
    for refresh in [false, true] {
        let error = pr(&fixture.accounts, &other, refresh).unwrap_err();
        assert!(matches!(error, ForgeError::Limited { .. }), "{error}");
    }
    assert_eq!(host.asked().len(), asked);
    assert_eq!(fixture.state().0, AccountState::Limited);
}

#[test]
fn a_keyring_failure_says_nothing_about_the_account() {
    let cut = cut_host();
    let fixture = Fixture::new();
    let account = fixture.account(&cut.url);
    let ask = || fixture.accounts.run(account, |c| c.can_read("acme/shop"));
    assert!(ask().is_err());
    let before = fixture.state();
    assert_eq!(before.0, AccountState::Offline);
    // The next request builds the client again and needs the token.
    fixture.accounts.live.lock().unwrap().clear();
    fixture.secrets.fail_get.store(true, Ordering::SeqCst);
    assert!(ask().is_err());
    assert_eq!(fixture.state(), before);
    assert!(!fixture.accounts.due(account, now_ms()));
}

#[test]
fn the_first_round_is_silent() {
    // Each would be news beside an older copy: a review asked for, an answer in a thread.
    let asking = Mr {
        asks: true,
        ..answered()
    };
    let (host, _) = host(asking);
    let fixture = Fixture::new();
    let account = fixture.account(&host.url);
    fixture.repo("repo", &format!("{}/acme/shop.git", host.url));
    assert!(kinds(&round(&fixture.accounts)).is_empty());
    // It did load both, with what the news would be about.
    let store = fixture.accounts.hub.store();
    let (prs, _) = store.pr_list(account, "acme/shop").unwrap().unwrap();
    assert!(prs[0].needs_me);
    let detail = store.pr_detail(&thirteen(account)).unwrap().unwrap();
    assert_eq!(detail.threads[0].comments.len(), 2);
}

#[test]
fn a_missing_token_means_signed_out() {
    let (host, _) = host(Mr::default());
    let fixture = Fixture::new();
    let account = fixture.account(&host.url);
    let ask = || fixture.accounts.run(account, |c| c.can_read("acme/shop"));
    assert!(ask().unwrap());
    let (_, synced_at) = fixture.state();
    assert!(synced_at.is_some());
    fixture.secrets.delete(&forge_account(account)).unwrap();
    // The next request builds the client again and finds no token.
    fixture.accounts.live.lock().unwrap().clear();
    let asked = host.asked().len();
    let answer = ask();
    assert!(
        matches!(answer, Err(ForgeError::SignedOut(_))),
        "{answer:?}"
    );
    assert_eq!(fixture.state(), (AccountState::SignedOut, synced_at));
    assert_eq!(host.asked().len(), asked);
}

#[test]
fn a_stopping_daemon_sends_nothing_for_a_list() {
    let (host, _) = host(Mr::default());
    let fixture = Fixture::new();
    let account = fixture.account(&host.url);
    // The first has no cached list, so finding its account would ask the host.
    for name in ["new", "shop", "web"] {
        fixture.repo(name, &format!("{}/acme/{name}.git", host.url));
    }
    for path in ["acme/shop", "acme/web"] {
        let cached = PrRef {
            path: path.into(),
            ..thirteen(account)
        };
        save_list(&fixture, &cached, &[], 0);
    }
    fixture.accounts.stop();
    fixture.lists(true).unwrap();
    assert_eq!(host.asked().len(), 0);
}

#[test]
fn failures_in_a_row_wait_longer_until_one_answer() {
    let fixture = Fixture::new();
    let account = fixture.account("https://git.example.invalid");
    let offline = ForgeError::Offline("git.example.invalid".into());
    for wait in [30_000, 60_000, 120_000, 300_000, 300_000] {
        let before = now_ms();
        fixture.accounts.note(account, None, Some(&offline));
        let after = now_ms();
        assert!(!fixture.accounts.due(account, before + wait - 1));
        assert!(fixture.accounts.due(account, after + wait));
    }
    fixture.accounts.note(account, None, None);
    assert!(fixture.accounts.due(account, now_ms()));
    let before = now_ms();
    fixture.accounts.note(account, None, Some(&offline));
    assert!(fixture.accounts.due(account, now_ms() + 30_000));
    assert!(!fixture.accounts.due(account, before + 29_999));
}

#[test]
fn only_a_yes_to_can_read_is_kept() {
    let found = Arc::new(AtomicBool::new(false));
    let switch = Arc::clone(&found);
    let host = Host::start(move |_| {
        if switch.load(Ordering::SeqCst) {
            Say::Json(200, json!({}))
        } else {
            Say::Json(404, json!({}))
        }
    });
    let fixture = Fixture::new();
    let account = fixture.account(&host.url);
    let ask = || fixture.accounts.can_read(account, "acme/shop").unwrap();
    assert!(!ask());
    found.store(true, Ordering::SeqCst);
    assert!(ask());
    assert!(ask());
    assert_eq!(host.asked().len(), 2);
}

#[test]
fn a_repository_git_cannot_read_is_not_kept_and_ends_the_older_entry() {
    let (host, _) = host(Mr::default());
    let fixture = Fixture::new();
    fixture.account(&host.url);
    let url = format!("{}/acme/shop.git", host.url);
    fixture.repo("shop", &url);
    let child = fixture.dir.path().join("shop/lib");
    fixture.init(&child, &url);
    // The first yes of `can_read` drops what is being looked up.
    fixture.looked_up();
    assert_eq!(fixture.looked_up().map(|found| found.len()), Some(2));
    std::fs::write(child.join(".git/config"), "[").unwrap();
    assert!(fixture.looked_up().is_none());
}

#[test]
fn a_question_that_fails_without_saying_anything_about_the_account_is_not_kept() {
    let (host, _) = host(Mr::default());
    let fixture = Fixture::new();
    fixture.account(&host.url);
    fixture.repo("shop", &format!("{}/acme/shop.git", host.url));
    // The token cannot be read: `can_read` fails before the host is asked.
    fixture.secrets.fail_get.store(true, Ordering::SeqCst);
    assert!(fixture.looked_up().is_none());
    assert_eq!(fixture.state().0, AccountState::Ok);
}

#[test]
fn a_token_that_cannot_be_deleted_keeps_the_account() {
    let fixture = Fixture::new();
    let account = fixture.account("https://git.example.invalid");
    fixture.secrets.fail_delete.store(true, Ordering::SeqCst);
    let error = fixture.accounts.remove(account).unwrap_err();
    assert!(
        error.to_string().contains("could not be deleted"),
        "{error}"
    );
    assert_eq!(fixture.accounts.accounts().unwrap().len(), 1);
    fixture.secrets.fail_delete.store(false, Ordering::SeqCst);
    fixture.accounts.remove(account).unwrap().unwrap();
    assert_eq!(fixture.accounts.accounts().unwrap(), []);
    let key = forge_account(account);
    assert_eq!(fixture.secrets.get(&key).unwrap(), None);
}

/// A host that calls `meanwhile` with the accounts while it answers, then answers `status`.
fn during(
    status: u16,
    meanwhile: impl Fn(&Accounts) + Send + 'static,
) -> (Host, Arc<OnceLock<Arc<Accounts>>>) {
    let shared: Arc<OnceLock<Arc<Accounts>>> = Arc::default();
    let inside = Arc::clone(&shared);
    let host = Host::start(move |asked| {
        meanwhile(inside.get().unwrap());
        match status {
            200 => gitlab(&Mr::default(), asked),
            _ => Say::Json(status, json!({})),
        }
    });
    (host, shared)
}

#[test]
fn a_removal_during_a_refresh_leaves_nothing_behind() {
    let id: Arc<OnceLock<Ulid>> = Arc::default();
    let removed = Arc::clone(&id);
    let (host, shared) = during(200, move |accounts| {
        // Only the first request finds an account to remove.
        let _ = accounts.remove(*removed.get().unwrap()).unwrap();
    });
    let fixture = Fixture::new();
    let account = fixture.account(&host.url);
    id.set(account).unwrap();
    assert!(shared.set(Arc::clone(&fixture.accounts)).is_ok());
    fixture.repo("repo", &format!("{}/acme/shop.git", host.url));
    assert!(kinds(&round(&fixture.accounts)).is_empty());
    assert_eq!(fixture.accounts.accounts().unwrap(), []);
    assert!(fixture.accounts.live.lock().unwrap().is_empty());
    assert!(fixture.accounts.status.lock().unwrap().is_empty());
    let store = fixture.accounts.hub.store();
    assert_eq!(store.pr_list(account, "acme/shop").unwrap(), None);
}

#[test]
fn a_late_answer_to_a_replaced_client_changes_no_state() {
    let id: Arc<OnceLock<Ulid>> = Arc::default();
    let replaced = Arc::clone(&id);
    // What a new sign-in does while the old token is refused.
    let (host, shared) = during(401, move |accounts| {
        accounts.forget(*replaced.get().unwrap());
    });
    let fixture = Fixture::new();
    let account = fixture.account(&host.url);
    id.set(account).unwrap();
    assert!(shared.set(Arc::clone(&fixture.accounts)).is_ok());
    let held = fixture.accounts.loading(account, "acme/shop", 0);
    let answer = fixture.accounts.run(account, |c| c.can_read("acme/shop"));
    assert!(
        matches!(answer, Err(ForgeError::SignedOut(_))),
        "{answer:?}"
    );
    assert_eq!(fixture.state(), (AccountState::Ok, None));
    // A load that runs keeps its lock through the sign-in.
    let again = fixture.accounts.loading(account, "acme/shop", 0);
    assert!(Arc::ptr_eq(&held, &again));
}

#[test]
fn a_forced_load_is_forced_also_when_the_clock_was_set_back() {
    let (host, mr) = host(Mr::default());
    let fixture = Fixture::new();
    let account = fixture.account(&host.url);
    let thirteen = thirteen(account);
    pr(&fixture.accounts, &thirteen, false).unwrap();
    let ahead = || {
        let store = fixture.accounts.hub.store();
        let mut detail = store.pr_detail(&thirteen).unwrap().unwrap();
        detail.loaded_at = now_ms() + 3_600_000;
        store.save_pr_detail(&detail).unwrap();
    };
    ahead();
    *mr.lock().unwrap() = answered();
    let got = loaded(&fixture.accounts, &thirteen).unwrap();
    assert_eq!(got.threads[0].comments.len(), 2);
    ahead();
    *mr.lock().unwrap() = Mr::default();
    reload(&fixture.accounts, &thirteen);
    let store = fixture.accounts.hub.store();
    let kept = store.pr_detail(&thirteen).unwrap().unwrap();
    assert_eq!(kept.threads[0].comments.len(), 1);
}

#[test]
fn links_are_looked_up_again_after_five_minutes_or_a_change() {
    let mut known = KnownLinks::default();
    let project = Ulid::from_parts(1, 1);
    assert_eq!(known.get(project, 1_000), None);
    let epoch = known.epoch();
    known.keep(project, 1_000, epoch, Vec::new());
    assert_eq!(known.get(project, 1_000 + STALE_MS - 1), Some(Vec::new()));
    assert_eq!(known.get(project, 1_000 + STALE_MS), None);
    // A clock that was set back does not keep them for hours.
    assert_eq!(known.get(project, 1_000 - STALE_MS), None);
    known.keep(project, 1_000, epoch, Vec::new());
    known.clear();
    assert_eq!(known.get(project, 1_001), None);
    // A lookup that began before the change is not kept.
    known.keep(project, 1_000, epoch, Vec::new());
    assert_eq!(known.get(project, 1_001), None);
}

#[test]
fn a_cached_list_runs_no_git_and_a_refresh_looks_again() {
    let (host, _) = host(Mr::default());
    let fixture = Fixture::new();
    fixture.account(&host.url);
    fixture.repo("repo", &format!("{}/acme/shop.git", host.url));
    // The first load stores the first list, which forgets what was looked up before it.
    fixture.lists(false).unwrap();
    assert_eq!(fixture.lists(false).unwrap().len(), 1);
    let repo = fixture.dir.path().join("repo");
    std::fs::rename(repo.join(".git"), repo.join("gone")).unwrap();
    assert_eq!(fixture.lists(false).unwrap().len(), 1);
    assert_eq!(fixture.lists(true).unwrap(), []);
    assert_eq!(fixture.lists(false).unwrap(), []);
}

#[test]
fn a_repository_of_a_host_that_was_down_is_linked_once_it_is_back() {
    let cut = Arc::new(AtomicBool::new(true));
    let switch = Arc::clone(&cut);
    let host = Host::start(move |asked| {
        if switch.load(Ordering::SeqCst) {
            Say::Cut(Value::Null)
        } else {
            gitlab(&Mr::default(), asked)
        }
    });
    let fixture = Fixture::new();
    fixture.account(&host.url);
    fixture.repo("repo", &format!("{}/acme/shop.git", host.url));
    // The second time the state of the account does not change, so nothing is forgotten.
    assert!(fixture.lists(false).is_err());
    assert!(fixture.lists(false).is_err());
    cut.store(false, Ordering::SeqCst);
    assert_eq!(fixture.lists(false).unwrap().len(), 1);
}
