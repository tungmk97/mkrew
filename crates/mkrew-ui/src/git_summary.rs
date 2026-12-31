//! The git state of the shown workspace (SPEC §10, ADR 0029): the `Git N` badge and the branch
//! name of the chat's branch chip. One `RepoSummary` per repository of the workspace folder,
//! reduced from its `git.status` (Working mode). Pure; `shell/git.rs` loads it, paced by [`SummaryFeed`].

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use mkrew_protocol::{GitMode, GitStatus, GitStatusParams};
use ulid::Ulid;

use crate::theme::GIT_SUMMARY_GAP;

/// One repository of a workspace.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RepoSummary {
    /// `""` = the workspace folder itself, else the child folder name (ADR 0029).
    pub repo: String,
    /// `None` = detached HEAD / unknown.
    pub branch: Option<String>,
    /// Full HEAD hash; `None` = no commit yet.
    pub head: Option<String>,
    /// Distinct paths in staged ∪ unstaged.
    pub modified: usize,
    pub untracked: usize,
}

impl RepoSummary {
    pub fn of(repo: &str, status: &GitStatus) -> Self {
        let modified = status
            .staged
            .iter()
            .chain(&status.unstaged)
            .map(|file| file.path.as_str())
            .collect::<HashSet<_>>()
            .len();
        Self {
            repo: repo.to_owned(),
            branch: status.branch.clone(),
            head: status.head.clone(),
            modified,
            untracked: status.untracked.len(),
        }
    }

    /// Changed files of this repository.
    pub fn changed(&self) -> usize {
        self.modified + self.untracked
    }

    /// The workspace name for the folder itself, else the child folder.
    pub fn label<'a>(&'a self, workspace: &'a str) -> &'a str {
        if self.repo.is_empty() {
            workspace
        } else {
            &self.repo
        }
    }

    /// `Clean`, `1 change`, `N changes`.
    pub fn state(&self) -> String {
        match self.changed() {
            0 => "Clean".to_owned(),
            1 => "1 change".to_owned(),
            n => format!("{n} changes"),
        }
    }

    /// The checked-out branch, `detached` on a detached HEAD.
    pub fn branch_name(&self) -> &str {
        self.branch.as_deref().unwrap_or("detached")
    }
}

/// Every repository of the shown workspace, in `git.repos` order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct GitSummary {
    pub repos: Vec<RepoSummary>,
}

impl GitSummary {
    /// Changed files over all repositories: the `Git N` badge.
    pub fn changed(&self) -> usize {
        self.repos.iter().map(RepoSummary::changed).sum()
    }

    /// `master` for one repository, `2 repos` for several; `None` when there is none.
    pub fn branch_label(&self) -> Option<String> {
        match self.repos.as_slice() {
            [] => None,
            [one] => Some(one.branch_name().to_owned()),
            many => Some(format!("{} repos", many.len())),
        }
    }
}

/// A number for a git read about to be sent: of two reads, the one sent later has the
/// larger one (the daemon may answer them in either order).
pub fn serial() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// The last read asked per project: an earlier one's late answer is not the last.
#[derive(Debug, Default)]
pub struct Latest(HashMap<Ulid, u64>);

impl Latest {
    /// A read of `project` is about to be sent: its number.
    pub fn ask(&mut self, project: Ulid) -> u64 {
        let asked = serial();
        self.0.insert(project, asked);
        asked
    }

    /// Whether no other read of `project` was asked for after `asked`.
    pub fn is_last(&self, project: Ulid, asked: u64) -> bool {
        self.0.get(&project) == Some(&asked)
    }
}

/// What to do about a wanted read of the summary.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// Read it now; the number goes back to [`SummaryFeed::answered`].
    Run(u64),
    /// Call [`SummaryFeed::due`] after this long.
    Wait(Duration),
    /// A read is in flight or already waited for.
    Nothing,
}

/// One workspace's summary and when it is read (spec 5): one read in flight, at most one start
/// in [`GIT_SUMMARY_GAP`] with a trailing one for what came meanwhile, and no older answer over
/// a newer one.
#[derive(Debug, Default)]
pub struct SummaryFeed {
    pub summary: Option<GitSummary>,
    /// [`serial`] of the read each repository's entry comes from.
    sent: HashMap<String, u64>,
    started: Option<Instant>,
    running: Option<u64>,
    /// A read was asked for while one ran; `true` = it must not wait out the gap.
    again: Option<bool>,
    /// The trailing read is waited for.
    waiting: bool,
}

impl SummaryFeed {
    /// The summary is wanted: after a change (`at_once` = false), or after the user's own git
    /// action, which does not wait out the gap.
    pub fn ask(&mut self, now: Instant, at_once: bool) -> Step {
        if self.running.is_some() {
            self.again = Some(at_once || self.again == Some(true));
            return Step::Nothing;
        }
        let left = (self.started)
            .filter(|_| !at_once)
            .and_then(|started| GIT_SUMMARY_GAP.checked_sub(now.saturating_duration_since(started)))
            .filter(|left| !left.is_zero());
        if let Some(left) = left {
            if std::mem::replace(&mut self.waiting, true) {
                return Step::Nothing;
            }
            return Step::Wait(left);
        }
        let run = serial();
        self.waiting = false;
        self.started = Some(now);
        self.running = Some(run);
        Step::Run(run)
    }

    /// The wait of [`Step::Wait`] is over.
    pub fn due(&mut self, now: Instant) -> Step {
        if !std::mem::take(&mut self.waiting) {
            return Step::Nothing;
        }
        self.ask(now, false)
    }

    /// The answer of read `run` (`None` = it failed: the summary stays). `skipped` is the
    /// repository it did not ask for: its entry stays. Returns whether the summary changed and
    /// what to do next.
    pub fn answered(
        &mut self,
        run: u64,
        now: Instant,
        loaded: Option<GitSummary>,
        skipped: Option<&str>,
    ) -> (bool, Step) {
        if self.running != Some(run) {
            return (false, Step::Nothing);
        }
        self.running = None;
        let mut changed = false;
        if let Some(mut loaded) = loaded {
            for repo in &mut loaded.repos {
                let left = skipped == Some(repo.repo.as_str());
                if left || self.sent.get(&repo.repo).is_some_and(|&sent| sent > run) {
                    if let Some(held) = self.held(&repo.repo) {
                        repo.clone_from(held);
                    }
                } else {
                    self.sent.insert(repo.repo.clone(), run);
                }
            }
            changed = self.summary.as_ref() != Some(&loaded);
            self.summary = Some(loaded);
        }
        let next = match self.again.take() {
            Some(at_once) => self.ask(now, at_once),
            None => Step::Nothing,
        };
        (changed, next)
    }

    /// The Git view's `git.status` answer to a read numbered `sent`, taken when it reads the
    /// same as the summary does (the working changes of a repository of the workspace folder).
    /// Returns whether the summary changed.
    pub fn feed(&mut self, asked: &GitStatusParams, status: &GitStatus, sent: u64) -> bool {
        if asked.worktree_task_id.is_some()
            || asked.mode != GitMode::Working
            || asked.since.is_some()
        {
            return false;
        }
        let name = asked.repo.as_deref().unwrap_or("");
        if self.sent.get(name).is_some_and(|&newer| newer >= sent) {
            return false;
        }
        let Some(entry) = (self.summary.as_mut())
            .and_then(|summary| summary.repos.iter_mut().find(|repo| repo.repo == name))
        else {
            return false;
        };
        self.sent.insert(name.to_owned(), sent);
        let read = RepoSummary::of(name, status);
        let changed = *entry != read;
        *entry = read;
        changed
    }

    /// The entry of repository `name`.
    pub fn held(&self, name: &str) -> Option<&RepoSummary> {
        (self.summary.as_ref()?.repos.iter()).find(|repo| repo.repo == name)
    }
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::{ChangeKind, ChangedFile, GitStatus};

    use super::*;

    fn file(path: &str, kind: ChangeKind) -> ChangedFile {
        ChangedFile {
            path: path.into(),
            old_path: None,
            kind,
            added: Some(1),
            removed: Some(0),
        }
    }

    fn status(branch: Option<&str>, head: Option<&str>) -> GitStatus {
        GitStatus {
            branch: branch.map(str::to_owned),
            head: head.map(str::to_owned),
            ..GitStatus::default()
        }
    }

    fn summary(repos: &[(&str, GitStatus)]) -> GitSummary {
        GitSummary {
            repos: repos
                .iter()
                .map(|(name, s)| RepoSummary::of(name, s))
                .collect(),
        }
    }

    #[test]
    fn one_repo_label_is_its_branch() {
        let s = summary(&[("", status(Some("master"), Some("1a2b3c4d5e6f")))]);
        assert_eq!(s.branch_label().as_deref(), Some("master"));
    }

    #[test]
    fn many_repos_label_counts_them() {
        let s = summary(&[
            ("fe", status(Some("main"), Some("1a2b3c4d5e6f"))),
            ("be", status(Some("feature/x"), Some("9f8e7d6c5b4a"))),
        ]);
        assert_eq!(s.branch_label().as_deref(), Some("2 repos"));
    }

    /// The workspace folder has no `.git` (git.repos has no `""`), but two children do: the
    /// chip and the badge must still show.
    #[test]
    fn a_non_git_root_with_child_repos_is_never_blank() {
        let mut dirty = status(Some("main"), Some("aaaaaaaa"));
        dirty.unstaged = vec![file("a.rs", ChangeKind::Modified)];
        dirty.untracked = vec![file("n.txt", ChangeKind::Untracked)];
        let s = summary(&[("fe", dirty), ("be", status(Some("dev"), Some("bbbbbbbb")))]);
        assert_eq!(s.branch_label().as_deref(), Some("2 repos"));
        assert_eq!(s.changed(), 2);
        // One child only: its own branch, not "1 repos".
        let one = summary(&[("be", status(Some("dev"), Some("bbbbbbbb")))]);
        assert_eq!(one.branch_label().as_deref(), Some("dev"));
    }

    #[test]
    fn the_badge_sums_every_repo() {
        let mut a = status(Some("main"), Some("aaaaaaaa"));
        a.staged = vec![
            file("a.rs", ChangeKind::Modified),
            file("b.rs", ChangeKind::Added),
        ];
        let mut b = status(Some("main"), Some("bbbbbbbb"));
        b.unstaged = vec![file("c.rs", ChangeKind::Deleted)];
        b.untracked = vec![file("d.txt", ChangeKind::Untracked)];
        let s = summary(&[("fe", a), ("be", b)]);
        assert_eq!(s.repos[0].changed(), 2);
        assert_eq!(s.repos[1].changed(), 2);
        assert_eq!(s.changed(), 4);
    }

    /// A file staged and then edited again is in both lists: one changed file.
    #[test]
    fn staged_and_unstaged_changes_of_one_path_count_once() {
        let mut st = status(Some("main"), Some("aaaaaaaa"));
        st.staged = vec![file("a.rs", ChangeKind::Modified)];
        st.unstaged = vec![
            file("a.rs", ChangeKind::Modified),
            file("b.rs", ChangeKind::Deleted),
        ];
        st.untracked = vec![file("new.txt", ChangeKind::Untracked)];
        let repo = RepoSummary::of("", &st);
        assert_eq!((repo.modified, repo.untracked, repo.changed()), (2, 1, 3));
    }

    #[test]
    fn a_detached_head_still_has_a_label() {
        let s = summary(&[("", status(None, Some("1a2b3c4d5e6f")))]);
        assert_eq!(s.branch_label().as_deref(), Some("detached"));
    }

    #[test]
    fn no_repository_means_no_chip_and_no_badge() {
        let s = GitSummary::default();
        assert_eq!((s.branch_label(), s.changed()), (None, 0));
    }

    const MS: Duration = Duration::from_millis(1);

    fn run(step: Step) -> u64 {
        match step {
            Step::Run(serial) => serial,
            other => panic!("no run: {other:?}"),
        }
    }

    /// `repos` as `(name, untracked files)`.
    fn counts(repos: &[(&str, usize)]) -> GitSummary {
        GitSummary {
            repos: repos
                .iter()
                .map(|&(repo, untracked)| RepoSummary {
                    repo: repo.into(),
                    untracked,
                    ..RepoSummary::default()
                })
                .collect(),
        }
    }

    fn asked(repo: Option<&str>, mode: GitMode) -> GitStatusParams {
        GitStatusParams {
            project_id: Default::default(),
            worktree_task_id: None,
            repo: repo.map(str::to_owned),
            mode,
            since: None,
        }
    }

    fn untracked(n: usize) -> GitStatus {
        GitStatus {
            untracked: (0..n)
                .map(|i| file(&i.to_string(), ChangeKind::Untracked))
                .collect(),
            ..GitStatus::default()
        }
    }

    #[test]
    fn a_burst_gives_one_run_now_and_one_trailing_run() {
        let start = Instant::now();
        let mut feed = SummaryFeed::default();
        let first = run(feed.ask(start, false));
        assert_eq!(feed.ask(start + 100 * MS, false), Step::Nothing);
        assert_eq!(feed.ask(start + 200 * MS, false), Step::Nothing);
        let (changed, next) =
            feed.answered(first, start + 500 * MS, Some(counts(&[("", 1)])), None);
        assert!(changed);
        assert_eq!(next, Step::Wait(1500 * MS));
        assert_eq!(feed.ask(start + 600 * MS, false), Step::Nothing);
        let trailing = run(feed.due(start + 2000 * MS));
        let (_, next) = feed.answered(trailing, start + 2100 * MS, None, None);
        assert_eq!(next, Step::Nothing);
        assert_eq!(
            feed.summary,
            Some(counts(&[("", 1)])),
            "a failed read keeps it"
        );
        assert_eq!(feed.due(start + 4000 * MS), Step::Nothing);
    }

    #[test]
    fn a_change_soon_after_a_read_waits_out_the_gap() {
        let start = Instant::now();
        let mut feed = SummaryFeed::default();
        let first = run(feed.ask(start, false));
        feed.answered(first, start + 10 * MS, None, None);
        assert_eq!(feed.ask(start + 500 * MS, false), Step::Wait(1500 * MS));
        run(feed.due(start + 2000 * MS));
    }

    #[test]
    fn the_users_own_action_does_not_wait() {
        let start = Instant::now();
        let mut feed = SummaryFeed::default();
        let first = run(feed.ask(start, false));
        feed.answered(first, start, None, None);
        assert_eq!(feed.ask(start + 10 * MS, false), Step::Wait(1990 * MS));
        let own = run(feed.ask(start + 20 * MS, true));
        assert_eq!(
            feed.due(start + 2000 * MS),
            Step::Nothing,
            "the wait is over"
        );
        assert_eq!(
            feed.ask(start + 30 * MS, true),
            Step::Nothing,
            "one at a time"
        );
        let (_, next) = feed.answered(own, start + 40 * MS, None, None);
        run(next);
    }

    #[test]
    fn an_answer_to_a_read_of_another_feed_is_dropped() {
        let start = Instant::now();
        let old = run(SummaryFeed::default().ask(start, false));
        let mut feed = SummaryFeed::default();
        let new = run(feed.ask(start, false));
        assert!(!feed.answered(old, start, Some(counts(&[("", 7)])), None).0);
        assert!(feed.answered(new, start, Some(counts(&[("", 1)])), None).0);
        assert_eq!(feed.summary, Some(counts(&[("", 1)])));
    }

    #[test]
    fn the_views_answer_feeds_only_its_repository_and_mode() {
        let start = Instant::now();
        let mut feed = SummaryFeed::default();
        let first = run(feed.ask(start, false));
        feed.answered(first, start, Some(counts(&[("fe", 1), ("be", 1)])), None);
        let status = untracked(3);
        assert!(!feed.feed(&asked(None, GitMode::Working), &status, serial()));
        assert!(!feed.feed(&asked(Some("fe"), GitMode::Base), &status, serial()));
        let since = GitStatusParams {
            since: Some("abc".into()),
            ..asked(Some("fe"), GitMode::Working)
        };
        assert!(!feed.feed(&since, &status, serial()));
        let task = GitStatusParams {
            worktree_task_id: Some(Default::default()),
            ..asked(Some("fe"), GitMode::Working)
        };
        assert!(!feed.feed(&task, &status, serial()));
        assert!(feed.feed(&asked(Some("fe"), GitMode::Working), &status, serial()));
        assert_eq!(feed.summary, Some(counts(&[("fe", 3), ("be", 1)])));
    }

    #[test]
    fn an_older_answer_does_not_replace_a_newer_one() {
        let start = Instant::now();
        let mut feed = SummaryFeed::default();
        let first = run(feed.ask(start, false));
        feed.answered(first, start, Some(counts(&[("fe", 1), ("be", 1)])), None);
        let fe = asked(Some("fe"), GitMode::Working);
        let before = serial();
        let summary = run(feed.ask(start + 3000 * MS, false));
        assert!(feed.feed(&fe, &untracked(5), serial()));
        // The run was sent before the view's read: only its other repository counts.
        let loaded = counts(&[("fe", 2), ("be", 2)]);
        feed.answered(summary, start + 3100 * MS, Some(loaded), None);
        assert_eq!(feed.summary, Some(counts(&[("fe", 5), ("be", 2)])));
        assert!(!feed.feed(&fe, &untracked(9), before), "read before both");
    }

    #[test]
    fn a_repository_left_to_the_view_keeps_its_entry_and_takes_the_views_answer() {
        let start = Instant::now();
        let mut feed = SummaryFeed::default();
        let first = run(feed.ask(start, false));
        feed.answered(first, start, Some(counts(&[("fe", 1), ("be", 1)])), None);
        // The view asks first, then the run that leaves `fe` to it.
        let view = serial();
        let summary = run(feed.ask(start + 3000 * MS, false));
        let loaded = counts(&[("fe", 0), ("be", 2)]);
        feed.answered(summary, start + 3100 * MS, Some(loaded), Some("fe"));
        assert_eq!(feed.summary, Some(counts(&[("fe", 1), ("be", 2)])));
        assert!(feed.feed(&asked(Some("fe"), GitMode::Working), &untracked(4), view));
        assert_eq!(feed.summary, Some(counts(&[("fe", 4), ("be", 2)])));
    }

    #[test]
    fn only_the_last_git_repos_asked_for_a_project_counts() {
        let mut latest = Latest::default();
        let (one, two) = (Ulid(1), Ulid(2));
        let old = latest.ask(one);
        let other = latest.ask(two);
        let new = latest.ask(one);
        assert!(!latest.is_last(one, old));
        assert!(latest.is_last(one, new));
        assert!(latest.is_last(two, other), "per project");
    }
}
