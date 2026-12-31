//! `forge.*` handlers (ADR 0139). The writes to the unsent review only touch the store and are
//! applied in request order, so a later save of the same text wins. The others are jobs beside
//! the connection's read loop: they wait for the host, git, gh or the keyring.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mkrew_core::Paths;
use mkrew_core::forge::{counters, host_of};
use mkrew_core::viewed::{Mark, resolve, text_hash};
use mkrew_protocol::{
    ChangedFile, ErrorCode, Event, ForgeCheckoutParams, ForgeCommentParams, ForgeConnectParams,
    ForgeDiffTarget, ForgeFileParams, ForgeKind, ForgeMergeParams, ForgeRemoveParams,
    ForgeReplyParams, ForgeSetViewedParams, ForgeSetup, ForgeSubmitParams, Outcome, PrAnchor,
    PrDetail, PrDraft, PrFiles, PrRef, PrThread, Project, RepoRef, Request, SendState, Task,
};
use mkrew_store::{StoreError, ViewedScope};
use serde::Serialize;
use ulid::Ulid;

use super::db::Job;
use super::{Daemon, ok, store_outcome};
use crate::emulator::TITLE_MAX_CHARS;
use crate::forge::{
    Accounts, Forge, ForgeError, SignIn, diff, http, remotes, submit, sync, unwanted_in_a_title,
};
use crate::git::{GitBackend, Side};
use crate::git_view;
use crate::retention;
use crate::worktree;

/// The longest comment GitHub takes is 65,536 characters; a margin for what is added.
const BODY_MAX: usize = 60_000;
const TOO_LONG: &str = "The comment is longer than 60,000 characters.";
/// A write whose answer was lost: it is never sent again.
const CUT: &str = "The connection was cut. Check on the page whether it arrived.";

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

fn refused(message: impl Into<String>) -> Outcome {
    Outcome::error(ErrorCode::InvalidState, message)
}

fn store_failed(error: StoreError) -> Outcome {
    store_outcome::<()>(Err(error))
}

fn forge_failed(error: ForgeError) -> Outcome {
    outcome::<()>(Err(error))
}

async fn blocking(job: impl FnOnce() -> Outcome + Send + 'static) -> Outcome {
    tokio::task::spawn_blocking(job)
        .await
        .unwrap_or_else(|e| Outcome::error(ErrorCode::Internal, format!("request failed: {e}")))
}

/// Answered by [`Daemon::forge_now`].
fn in_order(request: &Request) -> bool {
    matches!(
        request,
        Request::ForgeReviewSet(_)
            | Request::ForgeDraftSave(_)
            | Request::ForgeDraftRemove(_)
            | Request::ForgeViewing(_)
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
        if let Request::ForgeCheckout(params) = request {
            let lock = Arc::clone(&self.checking_out);
            let paths = self.paths.clone();
            return Ok(Box::pin(async move {
                // Owned by the blocking work: it is held until that ends.
                let one = lock.lock_owned().await;
                blocking(move || {
                    let _one = one;
                    checkout(&accounts, &paths, params).unwrap_or_else(|e| e)
                })
                .await
            }));
        }
        Ok(Box::pin(blocking(move || answer(&accounts, request))))
    }

    /// The `forge.*` writes to the unsent review. The store only: it runs on the read loop.
    pub(super) fn forge_now(&self, request: Request) -> Outcome {
        match request {
            Request::ForgeReviewSet(p) => {
                store_outcome(self.store().set_pr_review(&p.pr, &p.summary, p.verdict))
            }
            Request::ForgeDraftSave(p) => {
                if p.draft.body.chars().count() > BODY_MAX {
                    return invalid(TOO_LONG);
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

/// A pull request whose commits are in a repository of a workspace.
struct Fetched {
    project: Project,
    /// The root of the repository.
    dir: PathBuf,
    detail: PrDetail,
}

/// Loads the PR if it is not cached and gets its commits into the repository `at`.
fn fetched(
    accounts: &Accounts,
    at: &RepoRef,
    pr: &PrRef,
    head: Option<&str>,
) -> Result<Fetched, Outcome> {
    let git = &*accounts.hub.git;
    let project = project(accounts, at.project_id)?;
    let dir = sync::folder(git, &project, &at.repo)
        .and_then(|folder| git.toplevel(&folder).ok())
        .ok_or_else(|| {
            Outcome::error(ErrorCode::NotFound, "the workspace has no such repository")
        })?;
    let detail = sync::pr(accounts, pr, false).map_err(forge_failed)?;
    if let Some(head) = head {
        same_head(&detail, head)?;
    }
    diff::ensure(git, &dir, &detail, || {
        // Its error can carry git's own text.
        let repo = sync::repo(accounts, &project, at.clone())
            .map_err(|_| io::Error::other("the remotes of this repository cannot be read"))?;
        let remote = repo.and_then(|repo| repo.remote);
        let remote = remote.ok_or_else(|| io::Error::other("the repository has no remote"))?;
        let head_ref = accounts.head_ref(pr).map_err(io::Error::other)?;
        Ok((remote, head_ref))
    })
    .map_err(|e| refused(e.to_string()))?;
    Ok(Fetched {
        project,
        dir,
        detail,
    })
}

/// [`fetched`], and what `target` changes.
fn compared(accounts: &Accounts, target: &ForgeDiffTarget) -> Result<Compared, Outcome> {
    let fetched = fetched(accounts, &target.at, &target.pr, None)?;
    compare(accounts, fetched, target)
}

fn compare(
    accounts: &Accounts,
    fetched: Fetched,
    target: &ForgeDiffTarget,
) -> Result<Compared, Outcome> {
    let git = &*accounts.hub.git;
    let Fetched { dir, detail, .. } = fetched;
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

/// Why `body` cannot be sent.
fn check_body(body: &str) -> Result<(), Outcome> {
    if body.trim().is_empty() {
        return Err(invalid("Write something first."));
    }
    if body.chars().count() > BODY_MAX {
        return Err(invalid(TOO_LONG));
    }
    Ok(())
}

/// The cached PR, when `head` is still its head: what the user sees on screen.
fn on_screen(accounts: &Accounts, pr: &PrRef, head: &str) -> Result<PrDetail, Outcome> {
    let found = accounts.hub.store().pr_detail(pr).map_err(store_failed)?;
    let detail = found.ok_or_else(|| refused("Load the pull request first."))?;
    same_head(&detail, head)?;
    Ok(detail)
}

fn same_head(detail: &PrDetail, head: &str) -> Result<(), Outcome> {
    if detail.summary.head != head {
        return Err(forge_failed(ForgeError::HeadMoved));
    }
    Ok(())
}

/// Sends one write, once. The PR is loaded again when the host did it or may have done it, and
/// when it has new commits.
fn wrote(
    accounts: &Accounts,
    pr: &PrRef,
    write: impl FnOnce(&dyn Forge) -> Result<(), ForgeError>,
) -> Outcome {
    let sent = accounts.run(pr.account_id, write);
    if matches!(
        sent,
        Ok(()) | Err(ForgeError::Lost(_) | ForgeError::HeadMoved)
    ) {
        sync::reload(accounts, pr);
        sync::changed(accounts, pr.account_id, Some(pr.clone()));
    }
    match sent {
        Err(ForgeError::Lost(_)) => refused(CUT),
        other => outcome(other),
    }
}

/// Fills what GitHub and GitLab need of `anchor` from the diff: a client's own values for the
/// old path and the line counters are not used.
fn place(git: &dyn GitBackend, compared: &Compared, anchor: &mut PrAnchor) -> Result<(), Outcome> {
    if anchor.start.side() != anchor.end.side() {
        return Err(invalid(
            "The first and the last line must be on the same side.",
        ));
    }
    let gone = || refused("These lines are not in the diff of the pull request.");
    let file = compared.files.iter().find(|f| f.path == anchor.new_path);
    let file = file.ok_or_else(gone)?;
    let text = compared.text(git, file).map_err(unreadable_diff)?;
    let diff = git_view::file_diff(&text, &file.path);
    anchor.start_at = Some(counters(&diff, anchor.start).ok_or_else(gone)?);
    anchor.end_at = Some(counters(&diff, anchor.end).ok_or_else(gone)?);
    anchor
        .old_path
        .clone_from(file.old_path.as_ref().unwrap_or(&file.path));
    Ok(())
}

/// `forge.comment`: one comment now, outside the review.
fn comment(accounts: &Accounts, params: ForgeCommentParams) -> Result<Outcome, Outcome> {
    let ForgeCommentParams {
        at,
        pr,
        head,
        body,
        anchor,
    } = params;
    check_body(&body)?;
    let Some(mut anchor) = anchor else {
        return Ok(wrote(accounts, &pr, |c| c.comment(&pr, None, &body)));
    };
    on_screen(accounts, &pr, &head)?;
    let target = ForgeDiffTarget {
        at,
        pr: pr.clone(),
        since: None,
        commit: None,
    };
    let compared = compared(accounts, &target)?;
    // It may have been loaded again meanwhile.
    same_head(&compared.detail, &head)?;
    place(&*accounts.hub.git, &compared, &mut anchor)?;
    let at = Some((&anchor, &compared.detail));
    Ok(wrote(accounts, &pr, |c| c.comment(&pr, at, &body)))
}

/// GitHub has no reply to a comment of the conversation: it is answered with a new one.
fn answered_by_comment(kind: ForgeKind, threads: &[PrThread], thread: &str) -> bool {
    kind == ForgeKind::Github && threads.iter().any(|t| t.id == thread && !t.resolvable)
}

/// The cached threads of `pr`, refused when `thread` is not one of them: a GitHub thread id is
/// good on every pull request, so one of another PR would be written to.
fn threads_with(accounts: &Accounts, pr: &PrRef, thread: &str) -> Result<Vec<PrThread>, Outcome> {
    let found = accounts.hub.store().pr_detail(pr).map_err(store_failed)?;
    found
        .map(|detail| detail.threads)
        .filter(|threads| threads.iter().any(|t| t.id == thread))
        .ok_or_else(|| refused("This thread is not in this pull request. Load it again."))
}

fn reply(accounts: &Accounts, params: ForgeReplyParams) -> Result<Outcome, Outcome> {
    let ForgeReplyParams { pr, thread, body } = params;
    check_body(&body)?;
    let kind = accounts.account(pr.account_id).map_err(forge_failed)?.kind;
    let threads = threads_with(accounts, &pr, &thread)?;
    let general = answered_by_comment(kind, &threads, &thread);
    Ok(wrote(accounts, &pr, |c| {
        if general {
            c.comment(&pr, None, &body)
        } else {
            c.reply(&pr, &thread, &body)
        }
    }))
}

fn merge(accounts: &Accounts, params: ForgeMergeParams) -> Result<Outcome, Outcome> {
    let ForgeMergeParams {
        pr,
        head,
        target,
        method,
        delete_branch,
    } = params;
    on_screen(accounts, &pr, &head)?;
    // What allows a merge is what the host says now.
    let detail = sync::loaded(accounts, &pr).map_err(forge_failed)?;
    same_head(&detail, &head)?;
    if detail.summary.target_branch != target {
        return Err(refused(
            "The target branch changed. Check it before you merge.",
        ));
    }
    if let Some(reason) = &detail.limits.merge {
        return Err(refused(reason.as_str()));
    }
    if !detail.limits.merge_methods.contains(&method) {
        return Err(refused(
            "The repository does not allow this way of merging.",
        ));
    }
    Ok(wrote(accounts, &pr, |c| {
        c.merge(&detail, method, delete_branch)
    }))
}

/// The title of the task of a checkout. The PR's own is text of a stranger: it stays on one
/// line and short.
fn task_title(kind: ForgeKind, number: u64, title: &str) -> String {
    let sigil = match kind {
        ForgeKind::Github => '#',
        ForgeKind::Gitlab => '!',
    };
    format!("Review {sigil}{number}: {title}")
        .chars()
        .map(|c| if unwanted_in_a_title(c) { ' ' } else { c })
        .take(TITLE_MAX_CHARS)
        .collect()
}

/// The task an earlier checkout of `pr` made, while it still has its worktree.
fn checked_out(accounts: &Accounts, pr: &PrRef) -> Result<Option<Task>, Outcome> {
    let found = {
        let store = accounts.hub.store();
        let detail = store.pr_detail(pr).map_err(store_failed)?;
        let Some(id) = detail.and_then(|d| d.checkout_task) else {
            return Ok(None);
        };
        store.get_task(id)
    };
    match found {
        Ok(task) => Ok(Some(task).filter(|task| {
            let folder = task.worktree_path.as_deref();
            folder.is_some_and(|folder| Path::new(folder).is_dir())
        })),
        Err(StoreError::TaskNotFound(_)) => Ok(None),
        Err(e) => Err(store_failed(e)),
    }
}

/// `forge.checkout`: a task with a worktree at the head of the PR. The caller holds
/// `checking_out`.
fn checkout(
    accounts: &Accounts,
    paths: &Paths,
    params: ForgeCheckoutParams,
) -> Result<Outcome, Outcome> {
    let ForgeCheckoutParams { at, pr } = params;
    if let Some(task) = checked_out(accounts, &pr)? {
        return Ok(ok(&task));
    }
    if !at.repo.is_empty() {
        let message = "Checkout works for the repository of the workspace folder only.";
        return Err(refused(message));
    }
    let Fetched {
        project, detail, ..
    } = fetched(accounts, &at, &pr, None)?;
    let kind = accounts.account(pr.account_id).map_err(forge_failed)?.kind;
    let title = task_title(kind, pr.number, &detail.summary.title);
    // Its folder and branch are recorded with it, before git runs: a task started meanwhile, or
    // after a stop, fails on the missing folder instead of making a worktree at the project's
    // HEAD under a "Review" title.
    let task = accounts
        .hub
        .store()
        .create_task_in_worktree(project.id, &title, |id| {
            let root = worktree::dir(paths, project.id, id);
            let branch = worktree::branch_name(&title, id);
            (root.to_string_lossy().into_owned(), branch)
        })
        .map_err(store_failed)?;
    let root = worktree::dir(paths, project.id, task.id);
    let head = &detail.summary.head;
    match add_worktree(accounts, Path::new(&project.path), &pr, &task, &root, head) {
        Ok(()) => {
            // Without a client nobody has to be told.
            let _ = accounts.hub.events.send(Event::TaskUpdated(task.clone()));
            Ok(ok(&task))
        }
        Err(failed) => {
            if let Err(e) = accounts.hub.store().delete_task(task.id) {
                tracing::warn!("task of a failed checkout not deleted: {e}");
            }
            Err(failed)
        }
    }
}

/// Adds the worktree of `task` at `head` and links it to `pr`. On a failure what this call made
/// of the folder and the branch is removed again.
fn add_worktree(
    accounts: &Accounts,
    project_dir: &Path,
    pr: &PrRef,
    task: &Task,
    root: &Path,
    head: &str,
) -> Result<(), Outcome> {
    let git = &*accounts.hub.git;
    let branch = worktree::branch_name(&task.title, task.id);
    let full = format!("refs/heads/{branch}");
    let failed = |e: io::Error| refused(format!("cannot prepare the task's worktree: {e}"));
    let had_branch = git.commit_of(project_dir, &full).map_err(failed)?.is_some();
    let had_root = root.exists();
    let added = worktree::create(git, project_dir, root, &branch, head)
        .map_err(failed)
        .and_then(|skipped| {
            if !skipped.is_empty() {
                tracing::warn!(".worktreeinclude skipped {}", skipped.join("; "));
            }
            let linked = accounts.hub.store().set_checkout_task(pr, task.id);
            linked.map_err(store_failed)
        });
    if added.is_err() {
        if !had_root && root.exists() {
            if std::fs::remove_dir_all(root).is_err() {
                // git still has the branch checked out there.
                tracing::warn!(
                    folder = %root.display(),
                    "the folder of a failed checkout stays, and so does its branch"
                );
                return added;
            }
            // git forgets a worktree whose folder is gone, this one only.
            if git.worktree_remove(project_dir, root).is_err() {
                tracing::warn!("the worktree of a failed checkout is still listed");
            }
        }
        if !had_branch
            && git.commit_of(project_dir, &full).ok().flatten().is_some()
            && git.drop_branch(project_dir, &branch, head).is_err()
        {
            tracing::warn!("the branch of a failed checkout was not deleted");
        }
    }
    added
}

fn file_diff(accounts: &Accounts, params: ForgeFileParams) -> Result<Outcome, Outcome> {
    let target = &params.target;
    let fetched = fetched(accounts, &target.at, &target.pr, Some(&params.head))?;
    let compared = compare(accounts, fetched, target)?;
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
        on_screen(accounts, &params.pr, &params.head)?;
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
    let fetched = fetched(accounts, &target.at, &target.pr, Some(&params.head))?;
    let compared = compare(accounts, fetched, &target)?;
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
        Request::ForgeComment(p) => comment(accounts, p).unwrap_or_else(|e| e),
        Request::ForgeReply(p) => reply(accounts, p).unwrap_or_else(|e| e),
        Request::ForgeResolve(p) => match threads_with(accounts, &p.pr, &p.thread) {
            Ok(_) => wrote(accounts, &p.pr, |c| c.resolve(&p.pr, &p.thread, p.resolved)),
            Err(refused) => refused,
        },
        Request::ForgeMerge(p) => merge(accounts, p).unwrap_or_else(|e| e),
        // The writes to the unsent review and the checkout are answered by `forge_job`.
        _ => Outcome::error(ErrorCode::Internal, "not a forge request of this kind"),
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
    // Loopback: the tests.
    if params.kind == ForgeKind::Github
        && base_url != "https://github.com"
        && !matches!(host_of(&base_url), "127.0.0.1" | "localhost")
    {
        return invalid("Only https://github.com works: GitHub Enterprise is not supported.");
    }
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
    let remotes = match sync::remote_names(accounts, &project, &params.at) {
        Ok(Some(remotes)) => remotes,
        Ok(None) => return no_repo(),
        Err(e) => return outcome::<()>(Err(e)),
    };
    if let Some(name) = &params.remote
        && !remotes.contains(name)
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
    accounts.forget_links();
    // Only this one: another repository's host that does not answer would stall the choice.
    // Nothing is kept, so the whole workspace is looked up again when it is next needed.
    match sync::repo(accounts, &project, params.at.clone()) {
        Ok(Some(repo)) => ok(&repo),
        Ok(None) => no_repo(),
        Err(e) => outcome::<()>(Err(e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_github_conversation_comment_is_answered_with_a_new_one() {
        let thread = |id: &str, resolvable| PrThread {
            id: id.into(),
            anchor: None,
            outdated: false,
            resolvable,
            resolved: false,
            comments: Vec::new(),
        };
        let threads = [thread("IC_1", false), thread("T1", true)];
        assert!(answered_by_comment(ForgeKind::Github, &threads, "IC_1"));
        assert!(!answered_by_comment(ForgeKind::Github, &threads, "T1"));
        assert!(!answered_by_comment(ForgeKind::Gitlab, &threads, "IC_1"));
    }

    #[test]
    fn a_checkout_title_is_one_short_line() {
        let title = task_title(ForgeKind::Github, 7, "a\nb\u{2028}c\u{202e}d\u{0}");
        assert_eq!(title, "Review #7: a b c d ");
        let long = task_title(ForgeKind::Gitlab, 7, &"é".repeat(100));
        assert_eq!(long.chars().count(), TITLE_MAX_CHARS);
    }
}
