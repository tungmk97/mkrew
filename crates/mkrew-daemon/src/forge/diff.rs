//! The files and diffs of a pull request from local git, and the drafts that move with it
//! (ADR 0135). Blocking. Everything a host sends is checked before git sees it, and errors
//! carry no output of git: it can hold a URL with credentials.

use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::io;
use std::ops::Deref;
use std::path::Path;

use mkrew_core::forge::{counters, reanchor};
use mkrew_core::viewed::text_hash;
use mkrew_protocol::{ChangedFile, FileDiff, ForgeDiffTarget, PrDetail, PrRef, SendState};
use mkrew_store::Store;

use crate::git::GitBackend;
use crate::git_view;
use crate::server::check_ref;

const GIT_FAILED: &str = "git could not compare the commits of this pull request";
const BAD_ID: &str = "the host sent a commit id that is not valid";

fn is_sha(id: &str) -> bool {
    (7..=64).contains(&id.len()) && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// Where the commits of `pr` are kept reachable.
pub fn ref_prefix(pr: &PrRef) -> String {
    // The path of an account's repository is never empty.
    let path = text_hash(&pr.path).unwrap_or_default();
    format!("refs/mkrew/pr/{}-{path}/{}/", pr.account_id, pr.number)
}

/// Makes the commits of `detail` be in the repository of `dir`, under [`ref_prefix`]. `source`
/// gives the remote and the ref of the head there; it is only asked when a commit is missing.
pub fn ensure(
    git: &dyn GitBackend,
    dir: &Path,
    detail: &PrDetail,
    source: impl FnOnce() -> io::Result<(String, String)>,
) -> io::Result<()> {
    let (base, head) = (&detail.base_sha, &detail.summary.head);
    if !is_sha(base) || !is_sha(head) {
        return Err(io::Error::other(BAD_ID));
    }
    let prefix = ref_prefix(&detail.summary.pr);
    let has = |rev: &str| match git.commit_of(dir, rev) {
        Ok(id) => Ok(id.is_some()),
        Err(_) => Err(io::Error::other(GIT_FAILED)),
    };
    let (has_base, has_head) = (has(base)?, has(head)?);
    if !has_base || !has_head {
        let (remote, head_ref) = source()?;
        let target = &detail.summary.target_branch;
        check_ref("branch", target)
            .and_then(|()| check_ref("ref", &head_ref))
            .map_err(io::Error::other)?;
        // The head alone first: a target branch that was deleted must not fail it.
        if !has_head {
            let refspec = format!("+{head_ref}:{prefix}head");
            let fetched = git.fetch_refs(dir, &remote, &[refspec]);
            if !has(head)? {
                return Err(io::Error::other(match fetched {
                    Ok(()) => {
                        "the host's commits did not arrive; load the pull request again".to_owned()
                    }
                    Err(_) => format!(
                        "the commits of this pull request are not in this folder and could \
                         not be fetched: check the network and that `git fetch {remote}` \
                         works here"
                    ),
                }));
            }
        }
        if !has(base)? {
            let refspec = format!("+refs/heads/{target}:{prefix}base");
            // A failed fetch does not matter when an earlier one brought the branch.
            let _ = git.fetch_refs(dir, &remote, &[refspec]);
            if !has(base)? && !has(&format!("{prefix}base"))? {
                return Err(io::Error::other(format!(
                    "the target branch of this pull request could not be fetched from {remote}"
                )));
            }
        }
    }
    write_ref(git, dir, &format!("{prefix}head"), head);
    if has(base)? {
        write_ref(git, dir, &format!("{prefix}base"), base);
    }
    Ok(())
}

/// Points `name` at `id` when it does not already. The diff does not need the ref, so a
/// failure only goes to the log.
fn write_ref(git: &dyn GitBackend, dir: &Path, name: &str, id: &str) {
    let current = git.commit_of(dir, name).ok().flatten();
    if current.as_deref() != Some(id) && git.update_ref(dir, name, id).is_err() {
        tracing::warn!("a pull request ref could not be written");
    }
}

/// The commits the diff of `target` goes from and to.
pub fn sides(
    git: &dyn GitBackend,
    dir: &Path,
    detail: &PrDetail,
    target: &ForgeDiffTarget,
) -> Result<(String, String), String> {
    let failed = |_: io::Error| GIT_FAILED.to_owned();
    let head = &detail.summary.head;
    if !is_sha(head) || !is_sha(&detail.base_sha) {
        return Err(BAD_ID.into());
    }
    if let Some(commit) = &target.commit {
        if !is_sha(commit) || !detail.commits.iter().any(|c| c.sha == *commit) {
            return Err("This commit is not part of the pull request.".into());
        }
        let commit = git
            .commit_of(dir, commit)
            .map_err(failed)?
            .ok_or("The commit is not in this folder; load the pull request again.")?;
        let parent = git.commit_of(dir, &format!("{commit}^")).map_err(failed)?;
        // A root commit is compared with the empty tree of the repository's hash.
        let from = parent.unwrap_or_else(|| {
            if commit.len() == 40 {
                "4b825dc642cb6eb9a060e54bf8d69288fbee4904".into()
            } else {
                "6ef19b41225c5369f1c104d45d8d85efa9b057b53b14b4b9b939dd74decc5321".into()
            }
        });
        return Ok((from, commit));
    }
    if let Some(since) = &target.since {
        if !is_sha(since) || !git.is_ancestor(dir, since, head).map_err(failed)? {
            return Err("The branch was rewritten since your last review.".into());
        }
        return Ok((since.clone(), head.clone()));
    }
    let base = &detail.base_sha;
    // The host's base may be the tip of the target branch: what others did there since is not
    // part of the pull request.
    let from = if git.commit_of(dir, base).map_err(failed)?.is_some() {
        let left = git.merge_base(dir, base, head).map_err(failed)?;
        left.unwrap_or_else(|| base.clone())
    } else {
        let fetched = format!("{}base", ref_prefix(&detail.summary.pr));
        git.merge_base(dir, &fetched, head)
            .map_err(failed)?
            .ok_or(GIT_FAILED)?
    };
    Ok((from, head.clone()))
}

/// What git prints for `file`, one of the changes from `from` to `to`.
pub fn text(
    git: &dyn GitBackend,
    dir: &Path,
    from: &str,
    to: &str,
    file: &ChangedFile,
) -> io::Result<String> {
    git.pr_diff(dir, from, to, file.old_path.as_deref(), &file.path)
}

/// Moves the drafts of the pull request to the head and base of `detail`, whose whole diff goes
/// from `from` to `to` and changes `files`. Returns how many were written, also when a later
/// one failed. A draft that was typed into meanwhile stays for the next time, and nothing is
/// written when the cached PR got another head or base meanwhile.
pub fn reanchor_all<G: Deref<Target = Store>>(
    git: &dyn GitBackend,
    dir: &Path,
    store: impl Fn() -> G,
    detail: &PrDetail,
    (from, to): (&str, &str),
    files: &[ChangedFile],
) -> (usize, io::Result<()>) {
    let pr = &detail.summary.pr;
    let head = &detail.summary.head;
    let review = match store().pr_review(pr) {
        Ok(stored) => stored.review,
        Err(e) => return (0, Err(io::Error::other(e))),
    };
    if matches!(review.state, SendState::Sending | SendState::Unknown) {
        return (0, Ok(()));
    }
    // One diff per file.
    let mut diffs: HashMap<&str, (FileDiff, Option<String>)> = HashMap::new();
    let mut moves = Vec::new();
    let mut result = Ok(());
    for draft in &review.drafts {
        let moved = match &draft.anchor {
            None if draft.head == *head => continue,
            None => reanchor(draft, &FileDiff::default(), None, head),
            Some(anchor) => {
                let path = anchor.new_path.as_str();
                let file = files.iter().find(|f| f.path == path);
                let (diff, hash) = match diffs.entry(path) {
                    Entry::Occupied(found) => found.into_mut(),
                    Entry::Vacant(free) => {
                        // A path that left the list has no diff: the draft is outdated.
                        let shown = match file.map(|f| text(git, dir, from, to, f)) {
                            Some(Ok(shown)) => shown,
                            None => String::new(),
                            Some(Err(e)) => {
                                // The first one is reported; the others go on.
                                result = result.and(Err(e));
                                continue;
                            }
                        };
                        // Over the size limit it has no lines, like on screen.
                        let diff = git_view::file_diff(&shown, path);
                        free.insert((diff, text_hash(&shown)))
                    }
                };
                let filled = draft.head == *head && !draft.outdated && draft.diff_hash.is_none();
                let mut next = if filled {
                    // Saved by a client at this head: its lines are those of this diff.
                    let mut next = draft.clone();
                    next.diff_hash.clone_from(hash);
                    if let Some(at) = &mut next.anchor {
                        at.start_at = counters(diff, at.start);
                        at.end_at = counters(diff, at.end);
                    }
                    next
                } else {
                    reanchor(draft, diff, hash.as_deref(), head)
                };
                if !next.outdated
                    && let Some(at) = &mut next.anchor
                {
                    let old = file.and_then(|f| f.old_path.as_deref()).unwrap_or(path);
                    old.clone_into(&mut at.old_path);
                }
                next
            }
        };
        if moved != *draft {
            moves.push((draft, moved));
        }
    }
    let mut written = 0;
    if moves.is_empty() {
        return (written, result);
    }
    // One guard from the check to the last write: no newer detail can be saved in between.
    let store = store();
    match store.pr_detail(pr) {
        Ok(Some(now)) if now.summary.head == *head && now.base_sha == detail.base_sha => {}
        Ok(_) => return (written, result),
        Err(e) => return (written, Err(io::Error::other(e))),
    }
    for (read, moved) in moves {
        match store.move_pr_draft(pr, read, &moved) {
            Ok(done) => written += usize::from(done),
            Err(e) => return (written, Err(io::Error::other(e))),
        }
    }
    (written, result)
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::process::Command;
    use std::sync::Mutex;

    use mkrew_protocol::{
        ForgeAccount, ForgeKind, LineRef, PrAnchor, PrDetail, PrDraft, PrLimits, PrRef, PrState,
        PrSummary, RepoRef, TokenSource,
    };
    use ulid::Ulid;

    use super::*;
    use crate::git::{GitCli, Side};

    fn sh(dir: &Path, args: &[&str]) -> String {
        let output = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(["-c", "commit.gpgsign=false"])
            .args(args)
            .env_remove("GIT_DIR")
            .env_remove("GIT_WORK_TREE")
            .output()
            .unwrap();
        assert!(output.status.success(), "git {args:?} failed");
        String::from_utf8(output.stdout).unwrap().trim().to_owned()
    }

    fn init() -> tempfile::TempDir {
        let repo = tempfile::tempdir().unwrap();
        let root = repo.path();
        sh(root, &["init", "-q", "--template=", "-b", "main"]);
        sh(root, &["config", "core.autocrlf", "false"]);
        sh(root, &["config", "core.hooksPath", "no-hooks"]);
        repo
    }

    fn commit(dir: &Path, files: &[(&str, &str)]) -> String {
        for (name, text) in files {
            std::fs::write(dir.join(name), text).unwrap();
        }
        sh(dir, &["add", "."]);
        sh(dir, &["commit", "-q", "-m", "c"]);
        sh(dir, &["rev-parse", "HEAD"])
    }

    fn pr_repo() -> (GitCli, tempfile::TempDir, String, String) {
        let repo = init();
        let root = repo.path();
        let base = commit(
            root,
            &[("-dash.txt", "a\n"), ("old name.txt", "1\n2\n3\n4\n5\n")],
        );
        sh(root, &["mv", "old name.txt", "new name.txt"]);
        let head = commit(
            root,
            &[
                ("-dash.txt", "b\n"),
                ("có dấu.txt", "x\n"),
                ("new name.txt", "1\n2\nthree\n4\n5\n"),
            ],
        );
        (GitCli, repo, base, head)
    }

    fn whole_pr() -> ForgeDiffTarget {
        ForgeDiffTarget {
            at: RepoRef {
                project_id: Ulid::new(),
                repo: String::new(),
            },
            pr: PrRef {
                account_id: Ulid::new(),
                path: "acme/shop".into(),
                number: 12,
            },
            since: None,
            commit: None,
        }
    }

    fn detail_with(base: &str, head: &str) -> PrDetail {
        PrDetail {
            summary: PrSummary {
                pr: whole_pr().pr,
                title: "T".into(),
                author: None,
                url: String::new(),
                state: PrState::Open,
                draft: false,
                source_branch: "feature".into(),
                target_branch: "main".into(),
                head: head.into(),
                updated_at: 0,
                ci: mkrew_protocol::CiState::None,
                open_threads: None,
                needs_me: false,
                mine: false,
            },
            description: String::new(),
            base_sha: base.into(),
            start_sha: base.into(),
            reviewers: vec![],
            jobs: vec![],
            commits: vec![],
            threads: vec![],
            limits: PrLimits::default(),
            loaded_at: 0,
            reviewed_head: None,
            checkout_task: None,
        }
    }

    fn no_fetch() -> io::Result<(String, String)> {
        panic!("the commits are here: nothing to fetch")
    }

    #[test]
    fn odd_and_renamed_paths_have_diffs() {
        let (git, repo, base, head) = pr_repo();
        let files = git
            .changes(repo.path(), Side::Between(&base, &head))
            .unwrap();
        assert_eq!(files.len(), 3);
        for file in &files {
            let text = text(&git, repo.path(), &base, &head, file).unwrap();
            assert!(!text.is_empty(), "{}", file.path);
        }
        let renamed = files.iter().find(|f| f.path == "new name.txt").unwrap();
        assert_eq!(renamed.old_path.as_deref(), Some("old name.txt"));
        let shown = text(&git, repo.path(), &base, &head, renamed).unwrap();
        assert!(
            shown.contains("rename from") && !shown.contains("new file mode"),
            "{shown}"
        );
    }

    #[test]
    fn since_a_lost_commit_is_refused_with_a_reason() {
        let (git, repo, base, head) = pr_repo();
        let mut target = whole_pr();
        target.since = Some(head.clone());
        // The new head does not contain the old one: a force push.
        let detail = detail_with(&base, &base);
        let refused = sides(&git, repo.path(), &detail, &target).unwrap_err();
        assert!(refused.contains("rewritten"), "{refused}");
        target.since = Some("not-a-sha; rm".into());
        assert!(sides(&git, repo.path(), &detail, &target).is_err());
    }

    #[test]
    fn the_whole_pr_starts_where_the_branch_left_a_target_that_moved_on() {
        let (git, repo, base, head) = pr_repo();
        let root = repo.path();
        sh(root, &["switch", "-q", "-c", "target", &base]);
        let tip = commit(root, &[("theirs.txt", "t\n")]);
        let detail = detail_with(&tip, &head);
        let (from, to) = sides(&git, root, &detail, &whole_pr()).unwrap();
        assert_eq!((from, to), (base, head));
    }

    #[test]
    fn one_commit_of_the_pr_is_compared_with_its_parent_and_no_other_is_taken() {
        let (git, repo, base, head) = pr_repo();
        let mut detail = detail_with(&base, &head);
        let mut target = whole_pr();
        target.commit = Some(head.clone());
        assert!(sides(&git, repo.path(), &detail, &target).is_err());
        detail.commits = [&base, &head]
            .map(|sha| mkrew_protocol::PrCommit {
                sha: sha.clone(),
                title: String::new(),
                author: String::new(),
                created_at: 0,
            })
            .into();
        let got = sides(&git, repo.path(), &detail, &target).unwrap();
        assert_eq!(got, (base.clone(), head));
        // A root commit is compared with nothing: all its files are new.
        target.commit = Some(base);
        let (from, to) = sides(&git, repo.path(), &detail, &target).unwrap();
        let files = git.changes(repo.path(), Side::Between(&from, &to)).unwrap();
        assert_eq!(files.len(), 2);
    }

    #[test]
    fn commits_that_are_here_need_no_fetch_and_are_kept_by_refs() {
        let (git, repo, base, head) = pr_repo();
        let detail = detail_with(&base, &head);
        ensure(&git, repo.path(), &detail, no_fetch).unwrap();
        let kept = format!("{}head", ref_prefix(&detail.summary.pr));
        assert_eq!(sh(repo.path(), &["rev-parse", &kept]), head);
    }

    #[test]
    fn a_failed_fetch_says_what_to_do_and_shows_no_secret() {
        let (git, repo, base, head) = pr_repo();
        let url = "http://lan:tok-secret-9@127.0.0.1:1/acme/shop.git";
        sh(repo.path(), &["remote", "add", "origin", url]);
        let source = || Ok(("origin".to_owned(), "refs/pull/12/head".to_owned()));
        let gone = "0123456789012345678901234567890123456789";
        let error = ensure(&git, repo.path(), &detail_with(&base, gone), source)
            .unwrap_err()
            .to_string();
        assert!(
            error.contains("git fetch") && error.contains("origin"),
            "{error}"
        );
        assert!(
            !error.contains("tok-secret-9") && !error.contains("127.0.0.1"),
            "{error}"
        );
        // The head is here and the base is not, with no earlier fetch to fall back on.
        let error = ensure(&git, repo.path(), &detail_with(gone, &head), source)
            .unwrap_err()
            .to_string();
        assert!(error.contains("target branch"), "{error}");
        assert!(
            !error.contains("network") && !error.contains("tok-secret-9"),
            "{error}"
        );
    }

    #[test]
    fn what_the_host_sends_is_checked_before_git_sees_it() {
        let (git, repo, base, head) = pr_repo();
        for bad in ["HEAD", "main", "--all", "abc", ""] {
            let detail = detail_with(&base, bad);
            assert!(
                ensure(&git, repo.path(), &detail, no_fetch).is_err(),
                "{bad}"
            );
            assert!(
                sides(&git, repo.path(), &detail, &whole_pr()).is_err(),
                "{bad}"
            );
        }
        let gone = "0123456789012345678901234567890123456789";
        let mut detail = detail_with(&base, gone);
        detail.summary.target_branch = "-x".into();
        let source = || Ok(("origin".to_owned(), "refs/pull/12/head".to_owned()));
        let refused = ensure(&git, repo.path(), &detail, source).unwrap_err();
        assert!(refused.to_string().contains("starts with"), "{refused}");
        detail.summary.target_branch = head;
        let source = || Ok(("origin".to_owned(), "--upload-pack=x".to_owned()));
        let refused = ensure(&git, repo.path(), &detail, source).unwrap_err();
        assert!(refused.to_string().contains("starts with"), "{refused}");
    }

    fn line(new: u32) -> LineRef {
        LineRef {
            old: None,
            new: Some(new),
        }
    }

    fn draft(head: &str) -> PrDraft {
        PrDraft {
            id: Ulid::new(),
            author: "user".into(),
            body: "why?".into(),
            finished: true,
            anchor: Some(PrAnchor {
                old_path: "f.txt".into(),
                new_path: "f.txt".into(),
                start: line(1),
                end: line(1),
                start_at: None,
                end_at: None,
            }),
            quote: "target line".into(),
            head: head.into(),
            diff_hash: None,
            outdated: false,
        }
    }

    /// A store with an account and a PR at `base` and `head`.
    fn reviewing(base: &str, head: &str) -> (tempfile::TempDir, Mutex<Store>, PrDetail) {
        let data = tempfile::tempdir().unwrap();
        let store = Store::open(&data.path().join("mkrew.db")).unwrap();
        let account = ForgeAccount {
            id: Ulid::new(),
            kind: ForgeKind::Gitlab,
            base_url: "https://git.example.invalid".into(),
            login: "lan".into(),
            version: None,
            source: TokenSource::Keyring,
            created_at: 1,
            state: Default::default(),
            message: None,
            synced_at: None,
        };
        store.add_forge_account(&account).unwrap();
        let mut detail = detail_with(base, head);
        detail.summary.pr.account_id = account.id;
        (data, Mutex::new(store), detail)
    }

    fn save(store: &Mutex<Store>, detail: &PrDetail, draft: &PrDraft) {
        let store = store.lock().unwrap();
        store.save_pr_draft(&detail.summary.pr, draft).unwrap();
    }

    fn drafts(store: &Mutex<Store>, detail: &PrDetail) -> Vec<PrDraft> {
        let store = store.lock().unwrap();
        store.pr_review(&detail.summary.pr).unwrap().review.drafts
    }

    /// The whole diff of `detail` and its files.
    fn whole(root: &Path, detail: &PrDetail) -> (String, String, Vec<ChangedFile>) {
        let (from, to) = sides(&GitCli, root, detail, &whole_pr()).unwrap();
        let files = GitCli.changes(root, Side::Between(&from, &to)).unwrap();
        (from, to, files)
    }

    /// A load of the PR at `detail`: it is cached, then the drafts are moved.
    fn load(root: &Path, store: &Mutex<Store>, detail: &PrDetail) -> usize {
        store.lock().unwrap().save_pr_detail(detail).unwrap();
        let (from, to, files) = whole(root, detail);
        let lock = || store.lock().unwrap();
        let (written, result) = reanchor_all(&GitCli, root, lock, detail, (&from, &to), &files);
        result.unwrap();
        written
    }

    #[test]
    fn drafts_follow_the_head_and_the_base_and_stay_while_being_sent() {
        let repo = init();
        let root = repo.path();
        let base = commit(root, &[("f.txt", "a\n")]);
        let first = commit(root, &[("f.txt", "target line\na\n")]);
        let second = commit(root, &[("f.txt", "new\ntarget line\na\n")]);
        let (_data, store, mut detail) = reviewing(&base, &first);
        let pr = detail.summary.pr.clone();
        let general = PrDraft {
            anchor: None,
            quote: String::new(),
            ..draft(&first)
        };
        save(&store, &detail, &draft(&first));
        save(&store, &detail, &general);

        // Same head, no hash yet: filled, the lines stay.
        assert_eq!(load(root, &store, &detail), 1);
        let filled = drafts(&store, &detail)[0].clone();
        let anchor = filled.anchor.clone().unwrap();
        assert!(filled.diff_hash.is_some() && anchor.start_at.is_some());
        assert_eq!(anchor.end, line(1));
        assert_eq!(load(root, &store, &detail), 0);

        // The base moved under the same head: the diff text is another one.
        detail.base_sha = first.clone();
        detail.summary.head = second.clone();
        store
            .lock()
            .unwrap()
            .begin_send(&pr, &first, "b1", "s1", 1)
            .unwrap();
        assert_eq!(
            load(root, &store, &detail),
            0,
            "a review being sent is left alone"
        );
        store
            .lock()
            .unwrap()
            .set_send_state(&pr, mkrew_protocol::SendState::Draft, None)
            .unwrap();

        detail.base_sha = base.clone();
        assert_eq!(load(root, &store, &detail), 2);
        let moved = drafts(&store, &detail);
        assert_eq!(moved[0].anchor.as_ref().unwrap().end, line(2));
        assert_eq!((&moved[0].head, moved[0].outdated), (&second, false));
        assert_eq!(moved[1].head, second);
        detail.base_sha = first;
        assert_eq!(load(root, &store, &detail), 1);
        assert_ne!(drafts(&store, &detail)[0].diff_hash, moved[0].diff_hash);
    }

    /// Ten numbered lines with line `changed` replaced, after `first`.
    fn numbered(first: &str, changed: u32) -> String {
        let lines = (1..=10).map(|n| match n == changed {
            true => "changed\n".to_owned(),
            false => format!("{n}\n"),
        });
        first.to_owned() + &lines.collect::<String>()
    }

    #[test]
    fn an_outdated_draft_is_found_again_at_the_same_head() {
        let repo = init();
        let root = repo.path();
        let a = commit(root, &[("f.txt", &numbered("", 0))]);
        let c = commit(root, &[("f.txt", &numbered("", 5))]);
        // With this base the line is not part of the diff.
        let b = commit(root, &[("f.txt", &numbered("target line\n", 10))]);
        let first = commit(root, &[("f.txt", &numbered("target line\n", 0))]);
        let second = commit(root, &[("f.txt", &numbered("", 0))]);
        let (_data, store, mut detail) = reviewing(&a, &first);
        save(&store, &detail, &draft(&first));
        load(root, &store, &detail);
        let outdated = |store: &Mutex<Store>, detail: &PrDetail| drafts(store, detail)[0].outdated;

        detail.base_sha = b;
        assert_eq!(load(root, &store, &detail), 1);
        assert!(outdated(&store, &detail));
        assert_eq!(load(root, &store, &detail), 0, "unchanged: not written");
        detail.base_sha = c;
        assert_eq!(load(root, &store, &detail), 1);
        assert!(!outdated(&store, &detail));

        // Outdated by a new head, then a force push back to the old one.
        detail.base_sha = a;
        detail.summary.head = second;
        load(root, &store, &detail);
        assert!(outdated(&store, &detail));
        detail.summary.head = first;
        assert_eq!(load(root, &store, &detail), 1);
        assert!(!outdated(&store, &detail));
    }

    #[test]
    fn a_moved_draft_takes_the_old_path_of_the_current_diff() {
        let repo = init();
        let root = repo.path();
        let base = commit(root, &[("a", &numbered("", 0))]);
        let first = commit(root, &[("b", &numbered("target line\n", 0))]);
        sh(root, &["rm", "-q", "a"]);
        let second = commit(root, &[("c", "c\n")]);
        let (_data, store, mut detail) = reviewing(&base, &first);
        let mut written = draft(&first);
        let at = written.anchor.as_mut().unwrap();
        (at.old_path, at.new_path) = ("b".into(), "b".into());
        save(&store, &detail, &written);
        load(root, &store, &detail);
        let old_path = |store: &Mutex<Store>, detail: &PrDetail| {
            drafts(store, detail)[0].anchor.clone().unwrap().old_path
        };
        assert_eq!(old_path(&store, &detail), "b");

        detail.summary.head = second.clone();
        load(root, &store, &detail);
        assert_eq!(old_path(&store, &detail), "a");
        // Also when only the hash and counters are filled in.
        written.head = second;
        save(&store, &detail, &written);
        load(root, &store, &detail);
        assert_eq!(old_path(&store, &detail), "a");
    }

    #[test]
    fn nothing_is_written_for_a_head_or_base_that_is_no_longer_cached() {
        let repo = init();
        let root = repo.path();
        let base = commit(root, &[("f.txt", "a\n")]);
        let first = commit(root, &[("f.txt", "target line\na\n")]);
        let second = commit(root, &[("f.txt", "new\ntarget line\na\n")]);
        let (_data, store, detail) = reviewing(&base, &first);
        save(&store, &detail, &draft(&first));
        let (from, to, files) = whole(root, &detail);
        for (newer_base, newer_head) in [(&base, &second), (&first, &first)] {
            let mut newer = detail.clone();
            newer.base_sha.clone_from(newer_base);
            newer.summary.head.clone_from(newer_head);
            store.lock().unwrap().save_pr_detail(&newer).unwrap();
            let lock = || store.lock().unwrap();
            let (written, result) =
                reanchor_all(&GitCli, root, lock, &detail, (&from, &to), &files);
            result.unwrap();
            assert_eq!(written, 0);
        }
    }

    #[test]
    fn a_draft_that_git_cannot_read_does_not_stop_the_others() {
        let repo = init();
        let root = repo.path();
        let base = commit(root, &[("f.txt", "a\n"), ("g.txt", "g\n")]);
        let head = commit(root, &[("f.txt", "target line\na\n"), ("g.txt", "h\n")]);
        let (_data, store, detail) = reviewing(&base, &head);
        store.lock().unwrap().save_pr_detail(&detail).unwrap();
        // The one git cannot read comes first: the other is still searched.
        let mut broken = draft(&head);
        broken.anchor.as_mut().unwrap().new_path = "g.txt".into();
        save(&store, &detail, &broken);
        save(&store, &detail, &draft(&head));
        let (from, to, files) = whole(root, &detail);
        let blob = sh(root, &["rev-parse", &format!("{head}:g.txt")]);
        let object = root.join(".git/objects").join(&blob[..2]).join(&blob[2..]);
        let mut writable = std::fs::metadata(&object).unwrap().permissions();
        #[allow(
            clippy::permissions_set_readonly_false,
            reason = "a temporary repository"
        )]
        writable.set_readonly(false);
        std::fs::set_permissions(&object, writable).unwrap();
        std::fs::remove_file(&object).unwrap();
        // The working copy would stand in for the missing object.
        std::fs::remove_file(root.join("g.txt")).unwrap();
        let lock = || store.lock().unwrap();
        let (written, result) = reanchor_all(&GitCli, root, lock, &detail, (&from, &to), &files);
        assert!(result.is_err());
        assert_eq!(written, 1);
    }

    #[test]
    fn a_draft_in_a_file_over_the_size_limit_is_outdated() {
        let repo = init();
        let root = repo.path();
        let base = commit(root, &[("f.txt", "a\n")]);
        let first = commit(root, &[("f.txt", "target line\na\n")]);
        let big = "target line\na\n".to_owned() + &"x\n".repeat(git_view::MAX_DIFF_BYTES / 2);
        let second = commit(root, &[("f.txt", &big)]);
        let (_data, store, mut detail) = reviewing(&base, &first);
        save(&store, &detail, &draft(&first));
        load(root, &store, &detail);
        detail.summary.head = second;
        load(root, &store, &detail);
        assert!(drafts(&store, &detail)[0].outdated);
    }

    #[test]
    fn the_text_of_a_pr_diff_does_not_depend_on_the_users_config() {
        let repo = init();
        let root = repo.path();
        let base = commit(root, &[("có.txt", &numbered("\n", 0))]);
        let head = commit(root, &[("có.txt", &numbered("\n", 5))]);
        let (from, to, files) = whole(root, &detail_with(&base, &head));
        let hash = || text_hash(&text(&GitCli, root, &from, &to, &files[0]).unwrap());
        let before = hash();
        for (key, value) in [
            ("diff.context", "0"),
            ("core.abbrev", "12"),
            ("diff.interHunkContext", "9"),
            ("diff.algorithm", "histogram"),
            ("diff.suppressBlankEmpty", "true"),
            ("core.quotePath", "false"),
        ] {
            sh(root, &["config", key, value]);
            assert_eq!(hash(), before, "{key}");
        }
    }

    /// A bare remote with `main`, a clone of it, and then the head of pull request 12, which
    /// the clone lacks: the remote, the clone, the base and the head.
    fn remote_and_clone() -> (tempfile::TempDir, tempfile::TempDir, String, String) {
        let remote = tempfile::tempdir().unwrap();
        sh(
            remote.path(),
            &["init", "-q", "--bare", "--template=", "-b", "main"],
        );
        let url = remote.path().to_str().unwrap();
        let work = init();
        let base = commit(work.path(), &[("f.txt", "a\n")]);
        sh(work.path(), &["push", "-q", url, "main"]);
        let clone = init();
        sh(clone.path(), &["remote", "add", "origin", url]);
        sh(clone.path(), &["fetch", "-q", "origin"]);
        let head = commit(work.path(), &[("f.txt", "b\n")]);
        sh(work.path(), &["push", "-q", url, "HEAD:refs/pull/12/head"]);
        (remote, clone, base, head)
    }

    fn pull_12() -> io::Result<(String, String)> {
        Ok(("origin".to_owned(), "refs/pull/12/head".to_owned()))
    }

    #[test]
    fn a_missing_head_is_fetched() {
        let (_remote, clone, base, head) = remote_and_clone();
        ensure(&GitCli, clone.path(), &detail_with(&base, &head), pull_12).unwrap();
        assert!(GitCli.commit_of(clone.path(), &head).unwrap().is_some());
    }

    #[test]
    fn a_deleted_target_branch_does_not_stop_the_fetch_of_the_head() {
        let (_remote, clone, base, head) = remote_and_clone();
        let mut detail = detail_with(&base, &head);
        detail.summary.target_branch = "deleted".into();
        ensure(&GitCli, clone.path(), &detail, pull_12).unwrap();
        assert!(GitCli.commit_of(clone.path(), &head).unwrap().is_some());
        // Without the base commit the error names what is missing. Another PR: no earlier
        // fetch of the target branch to fall back on.
        detail.summary.pr.number = 13;
        detail.base_sha = "0123456789012345678901234567890123456789".into();
        let error = ensure(&GitCli, clone.path(), &detail, pull_12).unwrap_err();
        assert!(error.to_string().contains("target branch"), "{error}");
    }

    #[test]
    fn a_ref_that_cannot_be_written_does_not_stop_the_diff() {
        let (git, repo, base, head) = pr_repo();
        let detail = detail_with(&base, &head);
        ensure(&git, repo.path(), &detail, no_fetch).unwrap();
        // A file where the folder of the refs goes: none can be written.
        std::fs::remove_dir_all(repo.path().join(".git/refs/mkrew")).unwrap();
        std::fs::write(repo.path().join(".git/refs/mkrew"), "").unwrap();
        ensure(&git, repo.path(), &detail, no_fetch).unwrap();
    }
}
