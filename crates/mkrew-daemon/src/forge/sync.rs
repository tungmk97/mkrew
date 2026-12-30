//! Repository links, the cached lists and PRs, and the background refresh. Blocking, except
//! [`run`].

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use mkrew_core::forge::{News, api_path, detail_news, host_of, list_news, pick_remote};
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

/// What [`links`] found per project, so that a round or a list from the cache runs no git.
#[derive(Default)]
pub struct KnownLinks {
    at: HashMap<Ulid, (i64, Found)>,
    epoch: u64,
}

type Found = Vec<(ForgeRepo, Option<String>)>;

impl KnownLinks {
    pub fn epoch(&self) -> u64 {
        self.epoch
    }

    pub fn get(&self, project: Ulid, now: i64) -> Option<Found> {
        let (at, found) = self.at.get(&project)?;
        (now.abs_diff(*at) < STALE_MS.unsigned_abs()).then(|| found.clone())
    }

    /// Keeps `found`, unless something changed since `epoch` was read.
    pub fn keep(&mut self, project: Ulid, now: i64, epoch: u64, found: Found) {
        if epoch == self.epoch {
            self.at.insert(project, (now, found));
        }
    }

    fn forget(&mut self, project: Ulid) {
        self.at.remove(&project);
    }

    pub fn clear(&mut self) {
        self.at.clear();
        self.epoch += 1;
    }
}

/// The folder of the repository `repo` of `project`; `None` when it has none by that name.
pub fn folder(git: &dyn GitBackend, project: &Project, repo: &str) -> Option<PathBuf> {
    let root = Path::new(&project.path);
    let known = repos_of(git, root).iter().any(|name| name == repo);
    known.then(|| root.join(repo))
}

/// The git repositories of a project folder, as `git.repos` names them.
pub fn repos_of(git: &dyn GitBackend, root: &Path) -> Vec<String> {
    let mut repos = crate::files::child_repos(root);
    if matches!(git.repo(root), Ok(Some(_))) {
        repos.insert(0, String::new());
    }
    repos
}

/// The remote and account of a repository, and its path on that account's host. `may_ask` says
/// whether an account may be asked now which repositories it reads. The last answer: a question
/// about that failed, so another look may find more.
fn link(
    accounts: &Accounts,
    all: &[ForgeAccount],
    at: RepoRef,
    root: &Path,
    may_ask: impl Fn(Ulid) -> bool,
) -> Result<(ForgeRepo, Option<String>, bool)> {
    let failed = Cell::new(false);
    let folder = if at.repo.is_empty() {
        root.to_path_buf()
    } else {
        root.join(&at.repo)
    };
    let found = remotes::of(&*accounts.hub.git, &accounts.aliases, &folder)
        .map_err(|e| ForgeError::Refused(format!("could not read the remotes: {e}")))?;
    let over_ssh: Vec<String> = (found.iter())
        .filter(|(_, ssh)| *ssh)
        .map(|(remote, _)| remote.name.clone())
        .collect();
    let remotes: Vec<ForgeRemote> = found.into_iter().map(|(remote, _)| remote).collect();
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
        let ssh = over_ssh.contains(&remote.name);
        let path_on = |a: &ForgeAccount| api_path(&a.base_url, &remote.path, ssh).to_owned();
        let saved = found.iter().find(|a| Some(a.id) == chosen_account);
        // An account with a cached list could read it: no request, also while offline.
        let cached = |a: &&&ForgeAccount| {
            matches!(accounts.hub.store().pr_list(a.id, &path_on(a)), Ok(Some(_)))
        };
        let readable = |a: &&&ForgeAccount| {
            may_ask(a.id)
                && (accounts.can_read(a.id, &path_on(a)))
                    .inspect_err(|_| failed.set(true))
                    .is_ok_and(|can| can)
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
        failed.get(),
    ))
}

/// [`link`] of every repository of `project`; one git cannot read is left out. Also whether
/// this is the whole answer: every repository was read, and none is without an account because a
/// question failed or an account does not answer.
fn links(
    accounts: &Accounts,
    all: &[ForgeAccount],
    project: &Project,
    may_ask: impl Fn(Ulid) -> bool + Copy,
) -> (Found, bool) {
    let root = Path::new(&project.path);
    let mut found = Found::new();
    let mut settled = true;
    for repo in repos_of(&*accounts.hub.git, root) {
        let at = RepoRef {
            project_id: project.id,
            repo,
        };
        match link(accounts, all, at, root, may_ask) {
            Ok((repo, path, failed)) => {
                settled &= repo.account_id.is_some()
                    || !failed && repo.accounts.iter().all(|&a| accounts.answers(a));
                found.push((repo, path));
            }
            Err(e) => {
                tracing::debug!("repository skipped: {e}");
                settled = false;
            }
        }
    }
    (found, settled)
}

/// [`links`], kept for [`STALE_MS`]. `again` looks in any case. `epoch` was read before `all`.
fn known_links(
    accounts: &Accounts,
    all: &[ForgeAccount],
    project: &Project,
    may_ask: impl Fn(Ulid) -> bool + Copy,
    again: bool,
    epoch: u64,
) -> Found {
    if !again && let Some(found) = lock(&accounts.known).get(project.id, now_ms()) {
        return found;
    }
    let (found, settled) = links(accounts, all, project, may_ask);
    let mut known = lock(&accounts.known);
    if settled {
        known.keep(project.id, now_ms(), epoch, found.clone());
    } else {
        // What was kept before is not what there is now.
        known.forget(project.id);
    }
    found
}

pub fn repos(accounts: &Accounts, project: &Project) -> Result<Vec<ForgeRepo>> {
    let epoch = lock(&accounts.known).epoch();
    let all = stored(accounts.hub.store().forge_accounts())?;
    let found = known_links(accounts, &all, project, |_| true, true, epoch);
    Ok(found.into_iter().map(|(repo, _)| repo).collect())
}

/// The names of the remotes of the repository `at`, from git alone; `None` when the project
/// has no such repository.
pub fn remote_names(
    accounts: &Accounts,
    project: &Project,
    at: &RepoRef,
) -> Result<Option<Vec<String>>> {
    let root = Path::new(&project.path);
    if !repos_of(&*accounts.hub.git, root).contains(&at.repo) {
        return Ok(None);
    }
    let found = remotes::of(&*accounts.hub.git, &accounts.aliases, &root.join(&at.repo))
        .map_err(|e| ForgeError::Refused(format!("could not read the remotes: {e}")))?;
    Ok(Some(
        found.into_iter().map(|(remote, _)| remote.name).collect(),
    ))
}

/// The repository `at` of `project`; `None` when the project has no such repository.
pub fn repo(accounts: &Accounts, project: &Project, at: RepoRef) -> Result<Option<ForgeRepo>> {
    let root = Path::new(&project.path);
    if !repos_of(&*accounts.hub.git, root).contains(&at.repo) {
        return Ok(None);
    }
    let all = stored(accounts.hub.store().forge_accounts())?;
    let (repo, ..) = link(accounts, &all, at, root, |_| true)?;
    Ok(Some(repo))
}

/// The lists of `projects`. A repository that fails without a cached list is left out; the
/// error is the answer only when there is no list at all.
// ponytail: one repository after another; a thread per host if many of them make this slow.
pub fn list(accounts: &Accounts, projects: &[Project], refresh: bool) -> Result<Vec<PrList>> {
    let epoch = lock(&accounts.known).epoch();
    let all = stored(accounts.hub.store().forge_accounts())?;
    let mut lists = Vec::new();
    let mut failure = None;
    let mut news: HashMap<Ulid, Vec<News>> = HashMap::new();
    // An account that cannot be reached is tried once; its other lists come from the cache.
    let mark = accounts.mark();
    let may_ask = |account| !accounts.stopping() && accounts.down(account, mark).is_none();
    if !all.is_empty() {
        'projects: for project in projects {
            let found = known_links(accounts, &all, project, may_ask, refresh, epoch);
            for (repo, path) in found {
                if accounts.stopping() {
                    break 'projects;
                }
                let (Some(account), Some(path)) = (repo.account_id, path) else {
                    let mut asked = repo.accounts.iter();
                    if let Some(e) = asked.find_map(|&a| accounts.down(a, mark)) {
                        failure = Some(e);
                    }
                    continue;
                };
                let out = news.entry(account).or_default();
                match refresh_list(accounts, repo.at, account, path, refresh, mark, out) {
                    Ok(list) => lists.push(list),
                    Err(e) => failure = Some(e),
                }
            }
        }
    }
    for (account, news) in news {
        announce(accounts, account, news);
    }
    match failure {
        Some(e) if lists.is_empty() => Err(e),
        _ => Ok(lists),
    }
}

/// The cached list unless `force` and it is old; a failed load answers with the cached one, and
/// so does an account that is down since `mark`.
fn refresh_list(
    accounts: &Accounts,
    at: RepoRef,
    account: Ulid,
    path: String,
    force: bool,
    mark: u64,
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
    let answer = match accounts.down(account, mark) {
        Some(e) => Err(e),
        None => accounts.run(account, |c| c.list(account, &path)),
    };
    match answer {
        Ok(prs) => {
            let old = cached.as_ref().map(|(prs, _)| prs.as_slice());
            let now = now_ms();
            stored(accounts.hub.store().save_pr_list(account, &path, &prs, now))?;
            // An account with a cached list is linked without being asked.
            if cached.is_none() {
                accounts.forget_links();
            }
            // Only what was saved is news, else the next load would report it again.
            news.extend(list_news(old, &prs));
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
    let reuse = if refresh {
        Reuse::Younger(accounts.fresh_ms)
    } else {
        Reuse::Any
    };
    let detail = refresh_detail(accounts, pr, reuse, &mut news);
    announce(accounts, pr.account_id, news);
    detail
}

/// `pr` as the host has it now; a failed load is an error, not the cached one.
pub fn loaded(accounts: &Accounts, pr: &PrRef) -> Result<PrDetail> {
    let mut news = Vec::new();
    let detail = refresh_detail(accounts, pr, Reuse::Never, &mut news);
    announce(accounts, pr.account_id, news);
    detail
}

/// Loads `pr` again after a write of the user. A failure keeps the cached one. The news rules
/// leave out what the user did; what they find is of others, and no later load finds it again.
pub fn reload(accounts: &Accounts, pr: &PrRef) {
    if let Err(e) = loaded(accounts, pr) {
        tracing::warn!("pull request not loaded again: {e}");
    }
}

/// Which cached copy of a PR will do in place of a load.
#[derive(Clone, Copy)]
enum Reuse {
    /// Any; also when the load it takes without one fails.
    Any,
    /// One loaded less than these ms ago; also when the load fails.
    Younger(i64),
    /// None: the host is asked, and its failure is the answer.
    Never,
}

/// Like [`refresh_list`], for one PR.
fn refresh_detail(
    accounts: &Accounts,
    pr: &PrRef,
    reuse: Reuse,
    news: &mut Vec<News>,
) -> Result<PrDetail> {
    let one = accounts.loading(pr.account_id, &pr.path, pr.number);
    let _one = lock(&one);
    let cached = stored(accounts.hub.store().pr_detail(pr))?;
    if let Some(detail) = &cached
        && match reuse {
            Reuse::Any => true,
            Reuse::Younger(age) => now_ms() - detail.loaded_at < age,
            Reuse::Never => false,
        }
    {
        return Ok(detail.clone());
    }
    let mut detail = match accounts.run(pr.account_id, |c| c.detail(pr)) {
        Ok(detail) => detail,
        Err(e) => {
            return match reuse {
                Reuse::Never => Err(e),
                Reuse::Any | Reuse::Younger(_) => cached.ok_or(e),
            };
        }
    };
    let login = accounts.account(pr.account_id)?.login;
    stored(accounts.hub.store().save_pr_detail(&detail))?;
    news.extend(detail_news(cached.as_ref(), &detail, &login));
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

pub fn changed(accounts: &Accounts, account_id: Ulid, pr: Option<PrRef>) {
    let event = Event::ForgeChanged(ForgeChangedEvent { account_id, pr });
    // Without a client nobody has to be told.
    let _ = accounts.hub.events.send(event);
}

/// What one round, or one request, found new for the user of `account`. Notifications start
/// here.
fn announce(accounts: &Accounts, account: Ulid, mut news: Vec<News>) {
    // The user sees it already.
    news.retain(|n| !accounts.viewed.has(&n.pr));
    if news.is_empty() {
        return;
    }
    tracing::debug!(%account, count = news.len(), "pull request news");
    let Some(tell) = accounts.news.get() else {
        return;
    };
    let found = placed(accounts, account, news);
    if !found.is_empty() {
        // The listener ends with the daemon.
        let _ = tell.send(found);
    }
}

/// Each of `news` with the first unarchived project that links its repository to `account`;
/// one without such a project is left out. The host is asked only for a repository whose list
/// was never loaded, whether `account` reads it.
fn placed(accounts: &Accounts, account: Ulid, news: Vec<News>) -> Vec<(Ulid, News)> {
    let found = {
        let store = accounts.hub.store();
        (store.forge_accounts()).and_then(|all| Ok((all, store.list_projects()?)))
    };
    let (all, projects) = match found {
        Ok(found) => found,
        Err(e) => {
            tracing::warn!("pull request news not placed: {e}");
            return Vec::new();
        }
    };
    let mut at: HashMap<String, Option<Ulid>> =
        news.iter().map(|n| (n.pr.path.clone(), None)).collect();
    for project in projects.iter().filter(|p| !p.archived) {
        if at.values().all(Option::is_some) {
            break;
        }
        for (repo, path) in links(accounts, &all, project, |a| a == account).0 {
            if repo.account_id == Some(account)
                && let Some(slot @ None) = path.and_then(|path| at.get_mut(&path))
            {
                *slot = Some(project.id);
            }
        }
    }
    news.into_iter()
        .filter_map(|news| {
            let project = at.get(&news.pr.path).copied().flatten();
            if project.is_none() {
                tracing::debug!(%account, "pull request news without a project");
            }
            Some((project?, news))
        })
        .collect()
}

/// Loads the old lists of the unarchived projects, then the PRs that moved and concern the
/// user; returns the news per account.
fn round(accounts: &Accounts) -> HashMap<Ulid, Vec<News>> {
    let mut news: HashMap<Ulid, Vec<News>> = HashMap::new();
    let epoch = lock(&accounts.known).epoch();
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
    // No git in any repository when no host may be asked.
    if !all.iter().any(|a| accounts.due(a.id, now_ms())) {
        return news;
    }
    // After a failure of an account its other repositories wait for the next round.
    let mark = accounts.mark();
    let may_ask =
        |account| accounts.due(account, now_ms()) && accounts.down(account, mark).is_none();
    let mut seen = HashSet::new();
    for project in projects.iter().filter(|p| !p.archived) {
        for (repo, path) in known_links(accounts, &all, project, may_ask, false, epoch) {
            if accounts.stopping() {
                return news;
            }
            let (Some(account), Some(path)) = (repo.account_id, path) else {
                continue;
            };
            if !may_ask(account) || !seen.insert((account, path.clone())) {
                continue;
            }
            let loaded = accounts.hub.store().pr_list(account, &path);
            let out = news.entry(account).or_default();
            let prs = match loaded {
                // A young list only spares its own request: a PR may be older than it.
                Ok(Some((prs, at))) if now_ms() - at < STALE_MS => prs,
                _ => match refresh_list(accounts, repo.at, account, path, true, mark, out) {
                    Ok(list) => list.prs,
                    Err(e) => {
                        tracing::debug!("pull requests not loaded: {e}");
                        continue;
                    }
                },
            };
            for summary in prs {
                if accounts.stopping() || !may_ask(account) {
                    break;
                }
                if !moved(accounts, &summary) {
                    continue;
                }
                let reuse = Reuse::Younger(accounts.fresh_ms);
                if let Err(e) = refresh_detail(accounts, &summary.pr, reuse, out) {
                    tracing::debug!("pull request not loaded: {e}");
                }
            }
        }
    }
    news
}

/// The background task loads this PR: it asks for the user or is theirs, or they wrote in one
/// of its threads, and its cached detail is older than the list says.
fn moved(accounts: &Accounts, summary: &PrSummary) -> bool {
    let concerns = summary.needs_me || summary.mine;
    match accounts.hub.store().pr_detail(&summary.pr) {
        Ok(Some(old)) => {
            old.summary.updated_at < summary.updated_at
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
        // `announce` runs git, so it stays on the blocking thread.
        let done = tokio::task::spawn_blocking(move || {
            for (account, news) in round(&shared) {
                announce(&shared, account, news);
            }
        });
        if let Err(e) = done.await {
            tracing::error!("pull request refresh failed: {e}");
        }
    }
}

#[cfg(test)]
mod tests;
