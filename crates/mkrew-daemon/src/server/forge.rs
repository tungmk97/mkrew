//! `forge.*` handlers (ADR 0135). The writes to the unsent review only touch the store and are
//! applied in request order, so a later save of the same text wins. The others are jobs beside
//! the connection's read loop: they wait for the host, git, gh or the keyring.

use std::io;
use std::path::PathBuf;
use std::sync::Arc;

use mkrew_core::viewed::{Mark, resolve, text_hash};
use mkrew_protocol::{
    ChangedFile, ErrorCode, ForgeConnectParams, ForgeDiffTarget, ForgeFileParams, ForgeKind,
    ForgeRemoveParams, ForgeSetViewedParams, ForgeSetup, ForgeSubmitParams, Outcome, PrAnchor,
    PrDetail, PrDraft, PrFiles, PrRef, Project, RepoRef, Request, SendState,
};
use mkrew_store::ViewedScope;
use serde::Serialize;
use ulid::Ulid;

use super::db::Job;
use super::{Daemon, ok, store_outcome};
use crate::forge::{Accounts, ForgeError, SignIn, diff, http, remotes, submit, sync};
use crate::git::{GitBackend, Side};
use crate::git_view;
use crate::retention;

/// The longest comment GitHub takes is 65,536 characters; a margin for what is added.
const BODY_MAX: usize = 60_000;

fn outcome<T: Serialize>(result: Result<T, ForgeError>) -> Outcome {
    match result {
        Ok(value) => ok(&value),
        // All of them are states of the host or the PR, with text for the user.
        Err(e) => Outcome::error(ErrorCode::InvalidState, e.to_string()),
    }
}

fn invalid(message: impl Into<String>) -> Outcome {
    Outcome::error(ErrorCode::InvalidRequest, message)
}

/// Answered by [`Daemon::forge_now`].
fn in_order(request: &Request) -> bool {
    matches!(
        request,
        Request::ForgeReviewSet(_) | Request::ForgeDraftSave(_) | Request::ForgeDraftRemove(_)
    )
}

impl Daemon {
    /// The job for `request` if it is a `forge.*` one that waits, else the request back.
    // ponytail: the `Err` is the request handed back untouched; boxing it only adds noise.
    #[allow(clippy::result_large_err)]
    pub(super) fn forge_job(&self, request: Request) -> Result<Job, Request> {
        if !request.is_forge() || in_order(&request) {
            return Err(request);
        }
        let accounts = Arc::clone(&self.forge);
        Ok(Box::pin(async move {
            tokio::task::spawn_blocking(move || answer(&accounts, request))
                .await
                .unwrap_or_else(|e| {
                    Outcome::error(ErrorCode::Internal, format!("request failed: {e}"))
                })
        }))
    }

    /// The `forge.*` writes to the unsent review. The store only: it runs on the read loop.
    pub(super) fn forge_now(&self, request: Request) -> Outcome {
        match request {
            Request::ForgeReviewSet(p) => {
                store_outcome(self.store().set_pr_review(&p.pr, &p.summary, p.verdict))
            }
            Request::ForgeDraftSave(p) => {
                if p.draft.body.chars().count() > BODY_MAX {
                    return invalid("The comment is longer than 60,000 characters.");
                }
                if (p.draft.anchor.as_ref()).is_some_and(|a| a.start.side() != a.end.side()) {
                    return invalid("The first and the last line must be on the same side.");
                }
                let mut draft = p.draft;
                let store = self.store();
                let saved = store.pr_draft(&p.pr, draft.id).and_then(|old| {
                    keep_daemon_fields(&mut draft, old);
                    store.save_pr_draft(&p.pr, &draft)
                });
                store_outcome(saved.map(|()| draft))
            }
            Request::ForgeDraftRemove(p) => {
                store_outcome(self.store().remove_pr_draft(&p.pr, p.id))
            }
            _ => Outcome::error(ErrorCode::Internal, "answered by `forge_job`"),
        }
    }
}

/// `diff_hash` and the line counters are the daemon's: those of the stored draft while the
/// head and the place are the same, else none until the next `forge.files`.
fn keep_daemon_fields(draft: &mut PrDraft, old: Option<PrDraft>) {
    let place = |a: &Option<PrAnchor>| {
        a.as_ref()
            .map(|a| (a.old_path.clone(), a.new_path.clone(), a.start, a.end))
    };
    let old =
        old.filter(|old| old.head == draft.head && place(&old.anchor) == place(&draft.anchor));
    let (hash, anchor) = old.map_or((None, None), |old| (old.diff_hash, old.anchor));
    draft.diff_hash = hash;
    if let Some(at) = &mut draft.anchor {
        (at.start_at, at.end_at) = anchor.map_or((None, None), |a| (a.start_at, a.end_at));
    }
}

/// A diff of a pull request in the repository it was asked for.
struct Compared {
    /// The root of the repository: the paths of the files are relative to it.
    dir: PathBuf,
    detail: PrDetail,
    from: String,
    to: String,
    files: Vec<ChangedFile>,
}

impl Compared {
    fn file(&self, path: &str) -> Result<&ChangedFile, Outcome> {
        let found = self.files.iter().find(|f| f.path == path);
        found.ok_or_else(|| Outcome::error(ErrorCode::NotFound, "the diff has no such file"))
    }

    fn text(&self, git: &dyn GitBackend, file: &ChangedFile) -> io::Result<String> {
        diff::text(git, &self.dir, &self.from, &self.to, file)
    }
}

/// Git's own message stays out of the answer: it can hold a URL with credentials.
fn unreadable_diff(_: io::Error) -> Outcome {
    Outcome::error(ErrorCode::InvalidState, "git could not read the diff")
}

/// Loads the PR if it is not cached, gets its commits and lists what `target` changes.
fn compared(accounts: &Accounts, target: &ForgeDiffTarget) -> Result<Compared, Outcome> {
    let refused = |message: String| Outcome::error(ErrorCode::InvalidState, message);
    let git = &*accounts.hub.git;
    let project = project(accounts, target.at.project_id)?;
    let dir = sync::folder(git, &project, &target.at.repo)
        .and_then(|folder| git.toplevel(&folder).ok())
        .ok_or_else(|| {
            Outcome::error(ErrorCode::NotFound, "the workspace has no such repository")
        })?;
    let detail = sync::pr(accounts, &target.pr, false).map_err(|e| refused(e.to_string()))?;
    diff::ensure(git, &dir, &detail, || {
        // Its error can carry git's own text.
        let repo = sync::repo(accounts, &project, target.at.clone())
            .map_err(|_| io::Error::other("the remotes of this repository cannot be read"))?;
        let remote = repo.and_then(|repo| repo.remote);
        let remote = remote.ok_or_else(|| io::Error::other("the repository has no remote"))?;
        let head_ref = accounts.head_ref(&target.pr).map_err(io::Error::other)?;
        Ok((remote, head_ref))
    })
    .map_err(|e| refused(e.to_string()))?;
    let (from, to) = diff::sides(git, &dir, &detail, target).map_err(refused)?;
    let files = git
        .changes(&dir, Side::Between(&from, &to))
        .map_err(unreadable_diff)?;
    Ok(Compared {
        dir,
        detail,
        from,
        to,
        files,
    })
}

/// The list the viewed marks of a PR are in.
fn viewed_scope<'a>(at: &'a RepoRef, list: &'a str) -> ViewedScope<'a> {
    ViewedScope {
        project_id: at.project_id,
        worktree_task_id: None,
        repo: &at.repo,
        list,
    }
}

fn viewed_list(pr: &PrRef) -> String {
    format!("pr:{}:{}:{}", pr.account_id, pr.path, pr.number)
}

/// The paths still marked as viewed; a mark whose diff changed is deleted.
fn viewed(
    accounts: &Accounts,
    target: &ForgeDiffTarget,
    compared: &Compared,
) -> Result<Vec<String>, Outcome> {
    let list = viewed_list(&target.pr);
    let scope = viewed_scope(&target.at, &list);
    let failed = |e| store_outcome::<()>(Err(e));
    let marks = accounts.hub.store().viewed_marks(&scope).map_err(failed)?;
    let marks = marks
        .into_iter()
        .map(|(path, hash)| Mark { path, hash })
        .collect();
    let resolved = resolve(marks, &[false], |path, _| {
        let Some(file) = compared.files.iter().find(|f| f.path == path) else {
            return Ok(None);
        };
        compared
            .text(&*accounts.hub.git, file)
            .map(|text| text_hash(&text))
    })
    .map_err(unreadable_diff)?;
    let store = accounts.hub.store();
    for stale in &resolved.stale {
        store
            .remove_viewed(&scope, &stale.path, Some(&stale.hash))
            .map_err(failed)?;
    }
    Ok(resolved.viewed.into_iter().map(|file| file.path).collect())
}

/// Moves the drafts of `pr` to the commits of `compared`; tells the clients when one moved.
fn place_drafts(accounts: &Accounts, pr: &PrRef, compared: &Compared) -> io::Result<()> {
    let store = || accounts.hub.store();
    let (moved, result) = diff::reanchor_all(
        &*accounts.hub.git,
        &compared.dir,
        store,
        &compared.detail,
        (&compared.from, &compared.to),
        &compared.files,
    );
    if moved > 0 {
        sync::changed(accounts, pr.account_id, Some(pr.clone()));
    }
    result
}

fn files(accounts: &Accounts, target: ForgeDiffTarget) -> Result<Outcome, Outcome> {
    let compared = compared(accounts, &target)?;
    let mut marked = Vec::new();
    if target.since.is_none() && target.commit.is_none() {
        // The files are shown also when the drafts cannot be moved now.
        if place_drafts(accounts, &target.pr, &compared).is_err() {
            tracing::warn!("some drafts of a pull request could not be moved");
        }
        marked = viewed(accounts, &target, &compared)?;
    }
    Ok(ok(&PrFiles {
        head: compared.detail.summary.head,
        files: compared.files,
        viewed: marked,
    }))
}

/// The number of draft notes the user wrote on the web; `None` when it cannot be told.
fn other_drafts(accounts: &Accounts, pr: &PrRef) -> Option<u32> {
    // Only GitLab keeps draft notes.
    if accounts.account(pr.account_id).ok()?.kind == ForgeKind::Github {
        return Some(0);
    }
    if !accounts.answers(pr.account_id) {
        return None;
    }
    let ours = submit::server_ids(&accounts.hub.store().pr_review(pr).ok()?);
    accounts
        .run(pr.account_id, |c| c.other_drafts(pr, &ours))
        .ok()
}

/// `forge.review`.
fn review(accounts: &Accounts, pr: &PrRef) -> Outcome {
    let other_drafts = other_drafts(accounts, pr);
    // Read after the slow request: the text may have been saved meanwhile.
    let found = accounts.hub.store().pr_review(pr);
    store_outcome(found.map(|mut found| {
        found.review.other_drafts = other_drafts;
        found.review
    }))
}

/// `forge.submit`. The drafts are placed on the current diff first, so nothing goes to a line
/// that moved; a review that may be on the host already is locked and stays as it is.
fn submit_review(accounts: &Accounts, params: ForgeSubmitParams) -> Result<Outcome, Outcome> {
    let ForgeSubmitParams {
        at,
        pr,
        head,
        other_drafts,
    } = params;
    let found = accounts.hub.store().pr_review(&pr);
    let review = found.map_err(|e| store_outcome::<()>(Err(e)))?.review;
    // A review with nothing left is closed without git.
    if !matches!(review.state, SendState::Sending | SendState::Unknown)
        && !submit::nothing_left(&review)
    {
        let target = ForgeDiffTarget {
            at,
            pr: pr.clone(),
            since: None,
            commit: None,
        };
        let compared = compared(accounts, &target)?;
        place_drafts(accounts, &pr, &compared).map_err(|_| {
            let message = "Nothing was sent: the comments could not be placed on the diff.";
            Outcome::error(ErrorCode::InvalidState, message)
        })?;
    }
    let sent = submit::submit(accounts, &pr, &head, other_drafts);
    // Also after a failure: a part of the review may be public now.
    sync::reload(accounts, &pr);
    sync::changed(accounts, pr.account_id, Some(pr));
    Ok(outcome(sent))
}

fn unlock(accounts: &Accounts, pr: PrRef) -> Outcome {
    let unlocked = submit::unlock(accounts, &pr);
    if unlocked.is_ok() {
        sync::changed(accounts, pr.account_id, Some(pr));
    }
    outcome(unlocked)
}

fn file_diff(accounts: &Accounts, params: ForgeFileParams) -> Result<Outcome, Outcome> {
    let compared = compared(accounts, &params.target)?;
    let file = compared.file(&params.path)?;
    let text = compared
        .text(&*accounts.hub.git, file)
        .map_err(unreadable_diff)?;
    Ok(ok(&git_view::file_diff(&text, &file.path)))
}

fn set_viewed(accounts: &Accounts, params: ForgeSetViewedParams) -> Result<Outcome, Outcome> {
    let list = viewed_list(&params.pr);
    let scope = viewed_scope(&params.at, &list);
    if !params.viewed {
        let removed = accounts
            .hub
            .store()
            .remove_viewed(&scope, &params.path, None);
        return Ok(store_outcome(removed));
    }
    let target = ForgeDiffTarget {
        at: params.at.clone(),
        pr: params.pr.clone(),
        since: None,
        commit: None,
    };
    let compared = compared(accounts, &target)?;
    let file = compared.file(&params.path)?;
    let text = compared
        .text(&*accounts.hub.git, file)
        .map_err(unreadable_diff)?;
    let Some(hash) = text_hash(&text) else {
        let message = "the file has no changes to mark as viewed";
        return Ok(Outcome::error(ErrorCode::InvalidState, message));
    };
    let added = accounts.hub.store().add_viewed(&scope, &file.path, &hash);
    Ok(store_outcome(added))
}

fn answer(accounts: &Accounts, request: Request) -> Outcome {
    match request {
        Request::ForgeSetup => ok(&ForgeSetup {
            keyring: accounts.keyring(),
            gh_logins: remotes::gh_logins(),
        }),
        Request::ForgeAccounts => store_outcome(accounts.accounts()),
        Request::ForgeConnect(p) => connect(accounts, p),
        Request::ForgeRemove(p) => remove(accounts, p),
        Request::ForgeRepos(p) => match project(accounts, p.project_id) {
            Ok(project) => outcome(sync::repos(accounts, &project)),
            Err(refused) => refused,
        },
        Request::ForgeLink(p) => link(accounts, p),
        Request::ForgeList(p) => {
            let projects = match p.project_id {
                Some(id) => project(accounts, id).map(|project| vec![project]),
                None => match accounts.hub.store().list_projects() {
                    Ok(mut all) => {
                        all.retain(|project| !project.archived);
                        Ok(all)
                    }
                    Err(e) => Err(store_outcome::<()>(Err(e))),
                },
            };
            match projects {
                Ok(projects) => outcome(sync::list(accounts, &projects, p.refresh)),
                Err(refused) => refused,
            }
        }
        Request::ForgePr(p) => outcome(sync::pr(accounts, &p.pr, p.refresh)),
        Request::ForgeFiles(target) => files(accounts, target).unwrap_or_else(|e| e),
        Request::ForgeDiff(p) => file_diff(accounts, p).unwrap_or_else(|e| e),
        Request::ForgeSetViewed(p) => set_viewed(accounts, p).unwrap_or_else(|e| e),
        Request::ForgeReview(pr) => review(accounts, &pr),
        Request::ForgeSubmit(p) => submit_review(accounts, p).unwrap_or_else(|e| e),
        Request::ForgeUnlock(pr) => unlock(accounts, pr),
        _ => outcome::<()>(Err(ForgeError::Refused("not available yet".into()))),
    }
}

fn project(accounts: &Accounts, id: Ulid) -> Result<Project, Outcome> {
    let found = accounts.hub.store().get_project(id);
    found.map_err(|e| store_outcome::<()>(Err(e)))
}

fn connect(accounts: &Accounts, params: ForgeConnectParams) -> Outcome {
    let base_url = match http::origin(&params.base_url) {
        Ok(origin) => origin,
        Err(message) => return invalid(message),
    };
    let sign_in = match (params.token, params.gh_login) {
        (Some(token), None) if !token.0.is_empty() => SignIn::Token(token),
        (None, Some(login)) => {
            // The token of gh belongs to github.com: it goes nowhere else.
            if params.kind != ForgeKind::Github || base_url != "https://github.com" {
                return invalid("gh signs in to https://github.com only.");
            }
            if !remotes::valid_login(&login) {
                return invalid("This is not a GitHub login.");
            }
            SignIn::Gh(login)
        }
        _ => return invalid("Give either a token or a gh login."),
    };
    outcome(accounts.connect(params.kind, base_url, sign_in))
}

fn remove(accounts: &Accounts, params: ForgeRemoveParams) -> Outcome {
    if !params.confirm {
        let count = accounts.hub.store().forge_draft_count(params.account_id);
        match count {
            Ok(0) => {}
            Ok(n) => {
                let s = if n == 1 { "" } else { "s" };
                let message = format!("{n} unsent comment{s} of this account will be deleted");
                return Outcome::error(ErrorCode::InvalidState, message);
            }
            Err(e) => return store_outcome::<()>(Err(e)),
        }
    }
    match accounts.remove(params.account_id) {
        Ok(removed) => {
            if removed.is_ok() {
                drop_refs(accounts, params.account_id);
            }
            store_outcome(removed)
        }
        Err(e) => outcome::<()>(Err(e)),
    }
}

/// The commits kept for the pull requests of a removed account. A failure does not undo or
/// fail the removal.
fn drop_refs(accounts: &Accounts, account: Ulid) {
    let projects = accounts.hub.store().list_projects();
    match projects {
        Ok(projects) => retention::drop_account_refs(&*accounts.hub.git, &projects, account),
        Err(_) => tracing::warn!("pull request refs of a removed account not deleted"),
    }
}

fn link(accounts: &Accounts, params: mkrew_protocol::ForgeLinkParams) -> Outcome {
    let project = match project(accounts, params.at.project_id) {
        Ok(project) => project,
        Err(refused) => return refused,
    };
    let no_repo = || Outcome::error(ErrorCode::NotFound, "the workspace has no such repository");
    let repo = match sync::repo(accounts, &project, params.at.clone()) {
        Ok(Some(repo)) => repo,
        Ok(None) => return no_repo(),
        Err(e) => return outcome::<()>(Err(e)),
    };
    if let Some(name) = &params.remote
        && !repo.remotes.iter().any(|r| &r.name == name)
    {
        return invalid("The repository has no such remote.");
    }
    if let Some(id) = params.account_id
        && let Err(e) = accounts.account(id)
    {
        return Outcome::error(ErrorCode::NotFound, e.to_string());
    }
    let saved = {
        let store = accounts.hub.store();
        store.forge_link(&params.at).and_then(|(remote, account)| {
            store.set_forge_link(
                &params.at,
                params.remote.as_deref().or(remote.as_deref()),
                params.account_id.or(account),
            )
        })
    };
    if let Err(e) = saved {
        return store_outcome::<()>(Err(e));
    }
    match sync::repo(accounts, &project, params.at) {
        Ok(Some(repo)) => ok(&repo),
        Ok(None) => no_repo(),
        Err(e) => outcome::<()>(Err(e)),
    }
}
