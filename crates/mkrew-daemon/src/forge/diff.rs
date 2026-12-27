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

use crate::git::{GitBackend, Side};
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
    let has = |rev: &str| git.commit_of(dir, rev).map(|id| id.is_some());
    if has(base)? && has(head)? {
        git.update_ref(dir, &format!("{prefix}head"), head)?;
        return git.update_ref(dir, &format!("{prefix}base"), base);
    }
    let (remote, head_ref) = source()?;
    let target = &detail.summary.target_branch;
    check_ref("branch", target)
        .and_then(|()| check_ref("ref", &head_ref))
        .map_err(io::Error::other)?;
    let refspecs = [
        format!("+{head_ref}:{prefix}head"),
        format!("+refs/heads/{target}:{prefix}base"),
    ];
    let fetched = git.fetch_refs(dir, &remote, &refspecs);
    // A failed fetch does not matter when an earlier one brought what is needed.
    if has(head)? && (has(base)? || has(&format!("{prefix}base"))?) {
        return Ok(());
    }
    Err(io::Error::other(match fetched {
        Ok(()) => "the host's commits did not arrive; load the pull request again".to_owned(),
        Err(_) => format!(
            "the commits of this pull request are not in this folder and could not be \
             fetched: check the network and that `git fetch {remote}` works here"
        ),
    }))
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
    whole(git, dir, detail)
}

/// [`sides`] of the whole pull request.
fn whole(git: &dyn GitBackend, dir: &Path, detail: &PrDetail) -> Result<(String, String), String> {
    let failed = |_: io::Error| GIT_FAILED.to_owned();
    let (base, head) = (&detail.base_sha, &detail.summary.head);
    if !is_sha(head) || !is_sha(base) {
        return Err(BAD_ID.into());
    }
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
    let side = Side::Between(from, to);
    match &file.old_path {
        Some(old) => git.rename_diff(dir, old, &file.path, side),
        None => git.file_diff(dir, &file.path, side),
    }
}

/// Moves the drafts of the pull request to the head and base of `detail`, whose commits are
/// here; returns how many were written. A draft that was typed into meanwhile stays for the
/// next time.
pub fn reanchor_all<G: Deref<Target = Store>>(
    git: &dyn GitBackend,
    dir: &Path,
    store: impl Fn() -> G,
    detail: &PrDetail,
) -> io::Result<usize> {
    let pr = &detail.summary.pr;
    let head = &detail.summary.head;
    let review = store().pr_review(pr).map_err(io::Error::other)?.review;
    if matches!(review.state, SendState::Sending | SendState::Unknown) {
        return Ok(0);
    }
    // Asked for with the first anchored draft; then one diff per file.
    let mut changed: Option<(String, String, Vec<ChangedFile>)> = None;
    let mut diffs: HashMap<&str, (FileDiff, Option<String>)> = HashMap::new();
    let mut written = 0;
    for draft in &review.drafts {
        let moved = match &draft.anchor {
            None if draft.head == *head => continue,
            None => reanchor(draft, &FileDiff::default(), None, head),
            Some(_) if draft.outdated && draft.head == *head => continue,
            Some(anchor) => {
                let (from, to, files) = match &mut changed {
                    Some(changed) => changed,
                    none => {
                        let (from, to) = whole(git, dir, detail).map_err(io::Error::other)?;
                        let files = git.changes(dir, Side::Between(&from, &to))?;
                        none.insert((from, to, files))
                    }
                };
                let (diff, hash) = match diffs.entry(&anchor.new_path) {
                    Entry::Occupied(found) => found.into_mut(),
                    Entry::Vacant(free) => {
                        // A path that left the list has an empty diff: the draft is outdated.
                        let shown = match files.iter().find(|f| f.path == anchor.new_path) {
                            Some(file) => text(git, dir, from, to, file)?,
                            None => String::new(),
                        };
                        let diff = mkrew_core::git::parse_diff(&shown).into_iter().next();
                        free.insert((diff.unwrap_or_default(), text_hash(&shown)))
                    }
                };
                if draft.head != *head {
                    reanchor(draft, diff, hash.as_deref(), head)
                } else if draft.diff_hash.is_none() {
                    // Saved by a client at this head: its lines are those of this diff.
                    let mut next = draft.clone();
                    next.diff_hash.clone_from(hash);
                    if let Some(at) = &mut next.anchor {
                        at.start_at = counters(diff, at.start);
                        at.end_at = counters(diff, at.end);
                    }
                    next
                } else if draft.diff_hash == *hash {
                    continue;
                } else {
                    reanchor(draft, diff, hash.as_deref(), head)
                }
            }
        };
        if moved != *draft
            && store()
                .move_pr_draft(pr, draft, &moved)
                .map_err(io::Error::other)?
        {
            written += 1;
        }
    }
    Ok(written)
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
        assert!(ensure(&git, repo.path(), &detail_with(gone, &head), source).is_err());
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

    #[test]
    fn drafts_follow_the_head_and_the_base_and_stay_while_being_sent() {
        let repo = init();
        let root = repo.path();
        let base = commit(root, &[("f.txt", "a\n")]);
        let first = commit(root, &[("f.txt", "target line\na\n")]);
        let second = commit(root, &[("f.txt", "new\ntarget line\na\n")]);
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
        let mut detail = detail_with(&base, &first);
        detail.summary.pr.account_id = account.id;
        let pr = detail.summary.pr.clone();
        let general = PrDraft {
            anchor: None,
            quote: String::new(),
            ..draft(&first)
        };
        store.save_pr_draft(&pr, &draft(&first)).unwrap();
        store.save_pr_draft(&pr, &general).unwrap();
        let store = Mutex::new(store);
        let run = |detail: &PrDetail| {
            reanchor_all(&GitCli, root, || store.lock().unwrap(), detail).unwrap()
        };
        let stored = || store.lock().unwrap().pr_review(&pr).unwrap().review.drafts;

        // Same head, no hash yet: filled, the lines stay.
        assert_eq!(run(&detail), 1);
        let filled = stored()[0].clone();
        let anchor = filled.anchor.clone().unwrap();
        assert!(filled.diff_hash.is_some() && anchor.start_at.is_some());
        assert_eq!(anchor.end, line(1));
        assert_eq!(run(&detail), 0);

        // The base moved under the same head: the diff text is another one.
        detail.base_sha = first.clone();
        detail.summary.head = second.clone();
        store.lock().unwrap().begin_send(&pr, &first, 1).unwrap();
        assert_eq!(run(&detail), 0, "a review being sent is left alone");
        store
            .lock()
            .unwrap()
            .set_send_state(&pr, mkrew_protocol::SendState::Draft, None)
            .unwrap();

        detail.base_sha = base.clone();
        assert_eq!(run(&detail), 2);
        let moved = stored();
        assert_eq!(moved[0].anchor.as_ref().unwrap().end, line(2));
        assert_eq!((&moved[0].head, moved[0].outdated), (&second, false));
        assert_eq!(moved[1].head, second);
        detail.base_sha = first;
        assert_eq!(run(&detail), 1);
        assert_ne!(stored()[0].diff_hash, moved[0].diff_hash);
    }
}
