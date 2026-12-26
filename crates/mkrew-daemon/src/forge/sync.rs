//! Repository links, the cached lists and PRs, and the background refresh. Blocking, except
//! [`run`].

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use mkrew_core::forge::{News, detail_news, host_of, list_news, pick_remote};
use mkrew_protocol::{
    Event, ForgeAccount, ForgeChangedEvent, ForgeRemote, ForgeRepo, PrDetail, PrList, PrRef,
    PrSummary, Project, RepoRef,
};
use ulid::Ulid;

use super::{Accounts, ForgeError, Result, lock, remotes, stored};
use crate::git::GitBackend;
use crate::server::now_ms;

/// How often the background task looks for old lists.
const ROUND: Duration = Duration::from_secs(30);
/// The age at which the background task loads a list again.
const STALE_MS: i64 = 5 * 60 * 1000;

/// The git repositories of a project folder, as `git.repos` names them.
fn repos_of(git: &dyn GitBackend, root: &Path) -> Vec<String> {
    let mut repos = crate::files::child_repos(root);
    if matches!(git.repo(root), Ok(Some(_))) {
        repos.insert(0, String::new());
    }
    repos
}

/// The path the API knows: an http remote of an install below a folder starts with the folder.
fn api_path<'a>(base_url: &str, path: &'a str) -> &'a str {
    let folder = base_url
        .split_once("://")
        .and_then(|(_, rest)| rest.split_once('/'));
    folder
        .and_then(|(_, folder)| path.strip_prefix(folder)?.strip_prefix('/'))
        .unwrap_or(path)
}

/// The remote and account of a repository, and its path on that account's host. `may_ask` says
/// whether an account may be asked now which repositories it reads.
fn link(
    accounts: &Accounts,
    all: &[ForgeAccount],
    at: RepoRef,
    root: &Path,
    may_ask: impl Fn(Ulid) -> bool,
) -> Result<(ForgeRepo, Option<String>)> {
    let folder = if at.repo.is_empty() {
        root.to_path_buf()
    } else {
        root.join(&at.repo)
    };
    let remotes = remotes::of(&*accounts.hub.git, &accounts.aliases, &folder)
        .map_err(|e| ForgeError::Refused(format!("could not read the remotes: {e}")))?;
    let (chosen_remote, chosen_account) = stored(accounts.hub.store().forge_link(&at))?;
    let on = |host: &str| {
        let host = host.to_owned();
        all.iter().filter(move |a| host_of(&a.base_url) == host)
    };
    let hosted: Vec<ForgeRemote> = remotes
        .iter()
        .filter(|r| on(&r.host).next().is_some())
        .cloned()
        .collect();
    let picked = remotes
        .iter()
        .find(|r| Some(&r.name) == chosen_remote.as_ref())
        .or_else(|| pick_remote(&hosted, None))
        .or_else(|| pick_remote(&remotes, None));

    let mut candidates = Vec::new();
    let mut account = None;
    let mut path = None;
    if let Some(remote) = picked {
        let found: Vec<&ForgeAccount> = on(&remote.host).collect();
        candidates = found.iter().map(|a| a.id).collect();
        let path_on = |a: &ForgeAccount| api_path(&a.base_url, &remote.path).to_owned();
        let saved = found.iter().find(|a| Some(a.id) == chosen_account);
        // An account with a cached list could read it: no request, also while offline.
        let cached = |a: &&&ForgeAccount| {
            matches!(accounts.hub.store().pr_list(a.id, &path_on(a)), Ok(Some(_)))
        };
        let readable = |a: &&&ForgeAccount| {
            may_ask(a.id) && matches!(accounts.can_read(a.id, &path_on(a)), Ok(true))
        };
        let used = saved
            .or_else(|| found.iter().find(cached))
            .or_else(|| found.iter().find(readable));
        if let Some(a) = used {
            account = Some(a.id);
            path = Some(path_on(a));
        }
    }
    let remote = picked.map(|r| r.name.clone());
    Ok((
        ForgeRepo {
            at,
            remote,
            accounts: candidates,
            account_id: account,
            remotes,
        },
        path,
    ))
}

/// [`link`] of every repository of `project`; one git cannot read is left out.
fn links<'a>(
    accounts: &'a Accounts,
    all: &'a [ForgeAccount],
    project: &'a Project,
    may_ask: impl Fn(Ulid) -> bool + Copy + 'a,
) -> impl Iterator<Item = (ForgeRepo, Option<String>)> + 'a {
    let root = Path::new(&project.path);
    repos_of(&*accounts.hub.git, root)
        .into_iter()
        .filter_map(move |repo| {
            let at = RepoRef {
                project_id: project.id,
                repo,
            };
            link(accounts, all, at, root, may_ask)
                .inspect_err(|e| tracing::debug!("repository skipped: {e}"))
                .ok()
        })
}

pub fn repos(accounts: &Accounts, project: &Project) -> Result<Vec<ForgeRepo>> {
    let all = stored(accounts.hub.store().forge_accounts())?;
    Ok(links(accounts, &all, project, |_| true)
        .map(|(repo, _)| repo)
        .collect())
}

/// The repository `at` of `project`; `None` when the project has no such repository.
pub fn repo(accounts: &Accounts, project: &Project, at: RepoRef) -> Result<Option<ForgeRepo>> {
    let root = Path::new(&project.path);
    if !repos_of(&*accounts.hub.git, root).contains(&at.repo) {
        return Ok(None);
    }
    let all = stored(accounts.hub.store().forge_accounts())?;
    let (repo, _) = link(accounts, &all, at, root, |_| true)?;
    Ok(Some(repo))
}

/// The lists of `projects`. A repository that fails without a cached list is left out; the
/// error is the answer only when there is no list at all.
// ponytail: one repository after another; a thread per host if many of them make this slow.
pub fn list(accounts: &Accounts, projects: &[Project], refresh: bool) -> Result<Vec<PrList>> {
    let all = stored(accounts.hub.store().forge_accounts())?;
    let mut lists = Vec::new();
    let mut failure = None;
    let mut news: HashMap<Ulid, Vec<News>> = HashMap::new();
    if !all.is_empty() {
        for project in projects {
            for (repo, path) in links(accounts, &all, project, |_| true) {
                let (Some(account), Some(path)) = (repo.account_id, path) else {
                    continue;
                };
                let out = news.entry(account).or_default();
                match refresh_list(accounts, repo.at, account, path, refresh, out) {
                    Ok(list) => lists.push(list),
                    Err(e) => failure = Some(e),
                }
            }
        }
    }
    for (account, news) in news {
        announce(account, news);
    }
    match failure {
        Some(e) if lists.is_empty() => Err(e),
        _ => Ok(lists),
    }
}

/// The cached list unless `force` and it is old; a failed load answers with the cached one.
fn refresh_list(
    accounts: &Accounts,
    at: RepoRef,
    account: Ulid,
    path: String,
    force: bool,
    news: &mut Vec<News>,
) -> Result<PrList> {
    // Two repositories of one path and account share one request.
    let one = accounts.loading(account, &path, 0);
    let _one = lock(&one);
    let cached = stored(accounts.hub.store().pr_list(account, &path))?;
    let list = |prs: Vec<PrSummary>, loaded_at, path| PrList {
        at,
        account_id: account,
        path,
        prs,
        loaded_at,
    };
    if let Some((prs, at_ms)) = &cached
        && (!force || accounts.fresh(*at_ms))
    {
        return Ok(list(prs.clone(), *at_ms, path));
    }
    match accounts.run(account, |c| c.list(account, &path)) {
        Ok(prs) => {
            let old = cached.as_ref().map(|(prs, _)| prs.as_slice());
            news.extend(list_news(old, &prs));
            let now = now_ms();
            stored(accounts.hub.store().save_pr_list(account, &path, &prs, now))?;
            if old != Some(prs.as_slice()) {
                changed(accounts, account, None);
            }
            Ok(list(prs, now, path))
        }
        Err(e) => match cached {
            Some((prs, at_ms)) => Ok(list(prs, at_ms, path)),
            None => Err(e),
        },
    }
}

/// `forge.pr`.
pub fn pr(accounts: &Accounts, pr: &PrRef, refresh: bool) -> Result<PrDetail> {
    let mut news = Vec::new();
    let detail = refresh_detail(accounts, pr, refresh, &mut news);
    announce(pr.account_id, news);
    detail
}

/// Like [`refresh_list`], for one PR.
fn refresh_detail(
    accounts: &Accounts,
    pr: &PrRef,
    force: bool,
    news: &mut Vec<News>,
) -> Result<PrDetail> {
    let one = accounts.loading(pr.account_id, &pr.path, pr.number);
    let _one = lock(&one);
    let cached = stored(accounts.hub.store().pr_detail(pr))?;
    if let Some(detail) = &cached
        && (!force || accounts.fresh(detail.loaded_at))
    {
        return Ok(detail.clone());
    }
    let mut detail = match accounts.run(pr.account_id, |c| c.detail(pr)) {
        Ok(detail) => detail,
        Err(e) => return cached.ok_or(e),
    };
    let login = accounts.account(pr.account_id)?.login;
    news.extend(detail_news(cached.as_ref(), &detail, &login));
    stored(accounts.hub.store().save_pr_detail(&detail))?;
    // The store keeps these two beside the answer of the host.
    let same = cached.is_some_and(|mut old| {
        detail.reviewed_head.clone_from(&old.reviewed_head);
        detail.checkout_task = old.checkout_task;
        old.loaded_at = detail.loaded_at;
        old == detail
    });
    if !same {
        changed(accounts, pr.account_id, Some(pr.clone()));
    }
    Ok(detail)
}

fn changed(accounts: &Accounts, account_id: Ulid, pr: Option<PrRef>) {
    let event = Event::ForgeChanged(ForgeChangedEvent { account_id, pr });
    // Without a client nobody has to be told.
    let _ = accounts.hub.events.send(event);
}

/// What one round, or one request, found new for the user of `account`. Notifications start
/// here.
fn announce(account: Ulid, news: Vec<News>) {
    if !news.is_empty() {
        tracing::debug!(%account, count = news.len(), "pull request news");
    }
}

/// Loads the old lists of the unarchived projects, then the PRs that moved and concern the
/// user; returns the news per account.
fn round(accounts: &Accounts) -> HashMap<Ulid, Vec<News>> {
    let mut news: HashMap<Ulid, Vec<News>> = HashMap::new();
    let found = {
        let store = accounts.hub.store();
        (store.forge_accounts()).and_then(|all| Ok((all, store.list_projects()?)))
    };
    let (all, projects) = match found {
        Ok(found) => found,
        Err(e) => {
            tracing::warn!("pull requests not refreshed: {e}");
            return news;
        }
    };
    if all.is_empty() {
        return news;
    }
    // Their other repositories wait for the next round.
    let mut failed = HashSet::new();
    let mut seen = HashSet::new();
    let due = |account| accounts.due(account, now_ms());
    for project in projects.iter().filter(|p| !p.archived) {
        for (repo, path) in links(accounts, &all, project, due) {
            if accounts.stopping() {
                return news;
            }
            let (Some(account), Some(path)) = (repo.account_id, path) else {
                continue;
            };
            if failed.contains(&account) || !due(account) || !seen.insert((account, path.clone())) {
                continue;
            }
            let loaded = accounts.hub.store().pr_list(account, &path);
            if matches!(&loaded, Ok(Some((_, at))) if now_ms() - at < STALE_MS) {
                continue;
            }
            let out = news.entry(account).or_default();
            let list = refresh_list(accounts, repo.at, account, path, true, out);
            if !accounts.healthy(account) {
                failed.insert(account);
                continue;
            }
            for summary in list.map(|l| l.prs).unwrap_or_default() {
                if accounts.stopping() || !moved(accounts, &summary) {
                    continue;
                }
                if let Err(e) = refresh_detail(accounts, &summary.pr, true, out) {
                    tracing::debug!("pull request not loaded: {e}");
                }
                if !accounts.healthy(account) {
                    failed.insert(account);
                    break;
                }
            }
        }
    }
    news
}

/// The background task loads this PR: it asks for the user or is theirs, or they wrote in one
/// of its threads, and it moved since it was cached.
fn moved(accounts: &Accounts, summary: &PrSummary) -> bool {
    let concerns = summary.needs_me || summary.mine;
    match accounts.hub.store().pr_detail(&summary.pr) {
        Ok(Some(old)) => {
            old.summary.updated_at != summary.updated_at
                && (concerns
                    || old
                        .threads
                        .iter()
                        .any(|t| t.comments.iter().any(|c| c.mine)))
        }
        Ok(None) => concerns,
        Err(e) => {
            tracing::debug!("cached pull request unreadable: {e}");
            false
        }
    }
}

/// The background task; the daemon aborts it when it stops.
pub async fn run(accounts: Arc<Accounts>) {
    let mut ticks = tokio::time::interval(ROUND);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        ticks.tick().await;
        let shared = Arc::clone(&accounts);
        match tokio::task::spawn_blocking(move || round(&shared)).await {
            Ok(news) => news.into_iter().for_each(|(id, news)| announce(id, news)),
            Err(e) => tracing::error!("pull request refresh failed: {e}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use mkrew_core::forge::NewsKind;
    use mkrew_protocol::{ForgeKind, Secret, TokenSource};
    use mkrew_store::Store;
    use serde_json::json;

    use super::*;
    use crate::db::secret::{MemoryStore, SecretStore, forge_account};
    use crate::forge::fake::{Asked, Host, Say};
    use crate::session::Hub;

    const MRS: &str = "/api/v4/projects/acme%2Fshop/merge_requests";

    fn note(id: u64, author: &str) -> serde_json::Value {
        json!({"id": id, "body": "x", "system": false, "resolvable": true, "resolved": false,
            "created_at": "2026-12-01T10:00:00.000Z", "author": {"username": author}})
    }

    /// Merge request 13 of someone else, with `notes` in one thread.
    fn gitlab(updated: &str, notes: serde_json::Value, asked: &Asked) -> Say {
        let mr = json!({"iid": 13, "title": "Retry", "web_url": "u", "state": "opened",
            "draft": false, "updated_at": updated, "source_branch": "retry",
            "target_branch": "main", "sha": "h1", "author": {"username": "minh"},
            "description": "", "user": {"can_merge": false},
            "diff_refs": {"base_sha": "b1", "start_sha": "s1", "head_sha": "h1"}});
        let path = asked.path.split('?').next().unwrap();
        let one = format!("{MRS}/13");
        let body = match path {
            p if p == MRS && asked.path.contains("reviewer_username") => json!([]),
            p if p == MRS => json!([mr]),
            p if p == one => mr,
            p if p == format!("{one}/discussions") => {
                json!([{"id": "d1", "individual_note": false, "notes": notes}])
            }
            p if p == format!("{one}/approvals") => json!({}),
            p if p == format!("{one}/reviewers") || p == format!("{one}/commits") => json!([]),
            "/api/v4/projects/acme%2Fshop" => json!({"merge_method": "ff"}),
            _ => return Say::Json(404, json!({})),
        };
        Say::Json(200, body)
    }

    #[test]
    fn an_answer_in_a_thread_of_the_user_is_news_of_the_background_round() {
        let second = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let later = Arc::clone(&second);
        let host = Host::start(move |asked| {
            if later.load(std::sync::atomic::Ordering::SeqCst) {
                let notes = json!([note(1, "lan"), note(2, "minh")]);
                gitlab("2026-12-02T10:00:00.000Z", notes, asked)
            } else {
                gitlab("2026-12-01T10:00:00.000Z", json!([note(1, "lan")]), asked)
            }
        });
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path().join("repo");
        let url = format!("{}/acme/shop.git", host.url);
        std::fs::create_dir(&repo).unwrap();
        for args in [vec!["init", "-q"], vec!["remote", "add", "origin", &url]] {
            let done = std::process::Command::new("git")
                .arg("-C")
                .arg(&repo)
                .args(args)
                .status()
                .unwrap();
            assert!(done.success());
        }
        let store = Store::open(&dir.path().join("mkrew.db")).unwrap();
        store.add_project(&repo, None).unwrap();
        let account = ForgeAccount {
            id: Ulid::new(),
            kind: ForgeKind::Gitlab,
            base_url: host.url.clone(),
            login: "lan".into(),
            version: None,
            source: TokenSource::Keyring,
            created_at: 1,
            state: Default::default(),
            message: None,
            synced_at: None,
        };
        store.add_forge_account(&account).unwrap();
        let secrets = Arc::new(MemoryStore::default());
        secrets
            .set(&forge_account(account.id), &Secret("t".into()))
            .unwrap();
        let accounts = Accounts::new(Arc::new(Hub::new(store)), secrets);
        let thirteen = PrRef {
            account_id: account.id,
            path: "acme/shop".into(),
            number: 13,
        };
        // The user looked at it once: its detail is cached, its list is old.
        pr(&accounts, &thirteen, false).unwrap();
        accounts
            .hub
            .store()
            .save_pr_list(account.id, "acme/shop", &[], 0)
            .unwrap();
        second.store(true, std::sync::atomic::Ordering::SeqCst);
        // The detail is younger than the 10 s window of a request.
        let mut detail = accounts.hub.store().pr_detail(&thirteen).unwrap().unwrap();
        detail.loaded_at = 0;
        accounts.hub.store().save_pr_detail(&detail).unwrap();

        let news = round(&accounts);
        let kinds: Vec<_> = news[&account.id]
            .iter()
            .map(|n| (n.kind, n.thread.as_deref()))
            .collect();
        assert_eq!(kinds, [(NewsKind::Answered, Some("d1"))]);
        // The list is fresh now: the next round asks nothing.
        let asked = host.asked().len();
        assert!(round(&accounts).is_empty());
        assert_eq!(host.asked().len(), asked);
    }

    #[test]
    fn the_folder_of_an_install_is_not_part_of_a_repository_path() {
        let base = "https://example.com/gitlab";
        assert_eq!(api_path(base, "gitlab/acme/shop"), "acme/shop");
        assert_eq!(api_path(base, "acme/shop"), "acme/shop");
        assert_eq!(api_path("https://example.com", "acme/shop"), "acme/shop");
    }
}
