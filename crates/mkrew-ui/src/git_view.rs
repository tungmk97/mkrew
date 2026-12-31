//! Git view-model (SPEC §12B): the `git.status` of one workspace in the shown mode (Working
//! changes grouped Staged / Unstaged / Untracked, or Against base), the selected changed file
//! and its `git.diff` laid out as rows (hunk headers, lines, and "unchanged lines" gaps between
//! hunks), and the current hunk moved by `n` / `p`. `git.changed` re-asks the status and the
//! shown diff. Stage / unstage a file or hunk (`s` / `u`) and the discard confirmation; the
//! commit box and Fetch / Push live in [`crate::git_actions`]. The History section (`h`)
//! lists commits instead ([`crate::git_history`]); their files' diffs show here too.
//! Pure and tested headlessly; `main.rs` does the requests and renders it.

use std::collections::{HashSet, VecDeque};
use std::ops::Range;
use std::rc::Rc;

use gpui::Keystroke;
use mkrew_core::settings::DiffMode;
use mkrew_protocol::{
    ChangeKind, ChangedFile, CommentContext, Commit, CommitDetail, DiffLine, DiffLineKind, Event,
    FileDiff, GitDiffParams, GitDiscardParams, GitLogParams, GitMode, GitSetViewedParams,
    GitShowParams, GitStageParams, GitStatus, GitStatusParams, Hunk, HunkTarget, Request, Session,
    SessionFiles, SessionFilesParams, SessionState, ViewedFile,
};
use ulid::Ulid;

use crate::comments::{self, Comments, Selection};
use crate::git_actions::{CommitBox, Remotes};
use crate::git_graph::{self, GraphCell, GraphRow};
use crate::git_history::{Detail, History};
use crate::git_viewed::ViewedSet;
use crate::highlight::{self, Spans};
use crate::pick::Unit;
use crate::text_box::Input;
use crate::theme::{self, Theme};

/// The group a changed file is listed in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Group {
    Staged,
    Unstaged,
    Untracked,
    /// Against-base mode's one list.
    Base,
    /// The files of the History section's selected commit.
    Commit,
    /// A task's or a turn's changes ([`Since`]).
    Since,
}

impl Group {
    pub fn title(self) -> &'static str {
        match self {
            Group::Staged => "Staged",
            Group::Unstaged => "Changes",
            Group::Untracked => "Untracked",
            Group::Base | Group::Since => "Changed files",
            Group::Commit => "Files",
        }
    }
}

/// A changed file in its group (the same path can be both staged and unstaged).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Target {
    pub group: Group,
    pub path: String,
    /// The commit whose change it is ([`Group::Commit`]), or the checkpoint (a commit or a
    /// tree) it is compared from ([`Group::Since`]).
    pub commit: Option<String>,
}

impl Target {
    /// The `git.diff` showing this file (of a task worktree, if `worktree_task_id`; of child
    /// repository `repo`).
    pub fn params(
        &self,
        project_id: Ulid,
        worktree_task_id: Option<Ulid>,
        repo: Option<String>,
    ) -> GitDiffParams {
        let commit = |group| self.commit.clone().filter(|_| self.group == group);
        GitDiffParams {
            project_id,
            worktree_task_id,
            repo,
            path: self.path.clone(),
            mode: if matches!(self.group, Group::Base | Group::Since) {
                GitMode::Base
            } else {
                GitMode::Working
            },
            staged: self.group == Group::Staged,
            commit: commit(Group::Commit),
            since: commit(Group::Since),
        }
    }
}

/// What the Git view lists: one of the two `git.status` modes, the History, or a task's or a
/// turn's changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    Working,
    Base,
    History,
    /// A task's "View changes" or a turn's "Diff since" ([`GitView::since`]): from its
    /// checkpoint to the working tree.
    Since,
}

/// Whose changes a [`Since`] lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Task(Ulid),
    Turn { session_id: Ulid, n: u32 },
}

/// The changes since a checkpoint the Git view shows: a task's (SPEC §12B "Task changes") or
/// a turn's (§20C.3 "Since turn…").
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Since {
    pub origin: Origin,
    /// The header line saying what is compared.
    pub label: String,
    /// `task.checkpoint` (the HEAD before the task's run) or the turn's start tree.
    pub checkpoint: String,
}

impl Since {
    /// `Since abc1234 · task: Fix login`: the hash first, so a long title is cut, never what
    /// is compared.
    pub fn task(task_id: Ulid, title: &str, checkpoint: String) -> Since {
        Since {
            origin: Origin::Task(task_id),
            label: format!(
                "Since {} · task: {title}",
                crate::git_history::short_hash(&checkpoint)
            ),
            checkpoint,
        }
    }

    /// `Since turn 3 of claude #2`.
    pub fn turn(session: &Session, sessions: &[Session], n: u32, start_tree: String) -> Since {
        Since {
            origin: Origin::Turn {
                session_id: session.id,
                n,
            },
            label: format!("Since turn {n} of {}", session_label(session, sessions)),
            checkpoint: start_tree,
        }
    }
}

/// `session`'s name among `sessions`: its title or agent, numbered (`claude #2`, by start)
/// when another session of its workspace has the same name.
pub fn session_label(session: &Session, sessions: &[Session]) -> String {
    let name = crate::history::label(session);
    let mut namesakes: Vec<&Session> = sessions
        .iter()
        .filter(|s| s.project_id == session.project_id && crate::history::label(s) == name)
        .collect();
    if namesakes.len() < 2 {
        return name;
    }
    namesakes.sort_by_key(|s| (s.started_at, s.id));
    match namesakes.iter().position(|s| s.id == session.id) {
        Some(at) => format!("{name} #{}", at + 1),
        None => name,
    }
}

impl Section {
    fn of(mode: GitMode) -> Section {
        match mode {
            GitMode::Working => Section::Working,
            GitMode::Base => Section::Base,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    Loading,
    /// Boxed: far larger than the other variants (clippy `large_enum_variant`).
    Loaded(Box<GitStatus>),
    Failed(String),
}

/// One row of the changed-file list (a uniform list: every row has the same box).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ListRow {
    /// A group title with its file count (Working mode only).
    Header(Group, usize),
    File(Target, ChangedFile),
    /// A History commit; the selected one is expanded (its files follow it).
    Commit {
        commit: Commit,
        expanded: bool,
        /// Its row of the lane graph (SPEC §12B).
        graph: GraphRow,
    },
    /// Why the expanded commit lists no files (loading, failed, none changed).
    Note(String),
    /// A muted line under an empty Staged header (Working mode).
    Hint(&'static str),
}

/// One row of the diff viewer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DiffRow {
    /// Unchanged lines between hunks that the diff does not show (collapsed).
    Gap(u32),
    /// The header of hunk number `.0`.
    Hunk(usize),
    Line(DiffLine),
}

/// One row of the Split diff viewer; indices point into [`Shown::rows`] (its `spans` and line
/// data are reused).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitRow {
    /// A gap or hunk-header row (`rows[.0]`), drawn across both halves.
    Span(usize),
    /// An unchanged line (`rows[.0]`): old number on the left, new number on the right.
    Same(usize),
    /// Removed line `old` on the left, added line `new` on the right. Both present = the line
    /// was modified; one `None` = the other half is empty padding.
    Change {
        old: Option<usize>,
        new: Option<usize>,
    },
}

/// The Split rows of `rows`. Inside a hunk a run of removed lines and the run of added lines
/// after it are paired in order and the shorter side is padded; unchanged lines are on both
/// sides; gap and hunk rows end a run and span both halves.
pub fn split_rows(rows: &[DiffRow]) -> Vec<SplitRow> {
    fn flush(out: &mut Vec<SplitRow>, removed: &mut Vec<usize>, added: &mut Vec<usize>) {
        for i in 0..removed.len().max(added.len()) {
            out.push(SplitRow::Change {
                old: removed.get(i).copied(),
                new: added.get(i).copied(),
            });
        }
        removed.clear();
        added.clear();
    }
    let mut out = Vec::with_capacity(rows.len());
    let (mut removed, mut added) = (Vec::new(), Vec::new());
    for (at, row) in rows.iter().enumerate() {
        match row {
            DiffRow::Line(line) if matches!(line.kind, DiffLineKind::Del) => {
                // A removed line after added ones starts the next change.
                if !added.is_empty() {
                    flush(&mut out, &mut removed, &mut added);
                }
                removed.push(at);
            }
            DiffRow::Line(line) if matches!(line.kind, DiffLineKind::Add) => added.push(at),
            DiffRow::Line(_) => {
                flush(&mut out, &mut removed, &mut added);
                out.push(SplitRow::Same(at));
            }
            DiffRow::Gap(_) | DiffRow::Hunk(_) => {
                flush(&mut out, &mut removed, &mut added);
                out.push(SplitRow::Span(at));
            }
        }
    }
    flush(&mut out, &mut removed, &mut added);
    out
}

/// The row a diff list laid out again for `new` in `mode` starts at: a `pending` jump, else the
/// row that was on top, as far as it still exists, when `was` (the diff it showed in `mode`)
/// is of the same file, else the first row.
pub fn top_row(
    was: Option<(&Shown, usize)>,
    new: &Shown,
    mode: DiffMode,
    pending: Option<usize>,
) -> usize {
    pending.unwrap_or_else(|| {
        was.filter(|(old, _)| old.diff.path == new.diff.path)
            .map_or(0, |(_, top)| top.min(new.list_len(mode).saturating_sub(1)))
    })
}

/// What the shown diff compares, beside its file: a diff list laid out again keeps its row only
/// within one place. Staged and unstaged are both Working changes, so a stage keeps the row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiffPlace {
    section: Section,
    /// [`Target::commit`].
    commit: Option<String>,
    repo: Option<String>,
    worktree_task_id: Option<Ulid>,
}

/// A loaded diff and its rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Shown {
    pub diff: FileDiff,
    pub rows: Vec<DiffRow>,
    /// The Split layout of `rows` ([`split_rows`]); never longer than `rows`.
    pub split: Vec<SplitRow>,
    /// Per row, the bytes of its (tab-expanded) text that differ from its partner when the line
    /// is half of a removed + added pair (see [`SplitRow::Change`], [`changed_ranges`]).
    pub words: Vec<Option<Range<usize>>>,
    /// Per row, the syntax spans of its line (tabs expanded; empty for other rows).
    pub spans: Vec<Spans>,
    /// Some line has syntax spans (its other text is then drawn as plain text).
    pub highlighted: bool,
    /// Digits of the largest line number (both gutter columns are this wide).
    pub number_width: usize,
    /// Characters of the longest line, tabs expanded (the rows' width with Wrap off).
    pub longest: usize,
}

impl Shown {
    /// Lays out and syntax-highlights `diff` (slow on big diffs: run it off the UI thread).
    pub fn new(diff: FileDiff) -> Shown {
        let rows = rows(&diff);
        let mut lines = highlight::diff_spans(&diff.path, &diff.hunks)
            .into_iter()
            .flatten();
        // `rows` lists every hunk line once, in order.
        let spans: Vec<Spans> = rows
            .iter()
            .map(|row| match row {
                DiffRow::Line(_) => lines.next().unwrap_or_default(),
                DiffRow::Gap(_) | DiffRow::Hunk(_) => Vec::new(),
            })
            .collect();
        let highlighted = spans.iter().any(|line| !line.is_empty());
        let largest = diff
            .hunks
            .iter()
            .flat_map(|hunk| &hunk.lines)
            .flat_map(|line| [line.old_line, line.new_line])
            .flatten()
            .max()
            .unwrap_or(1);
        let split = split_rows(&rows);
        let longest = rows
            .iter()
            .filter_map(|row| match row {
                DiffRow::Line(line) => Some(
                    line.text.chars().count()
                        + line.text.matches('\t').count() * (highlight::TAB.len() - 1),
                ),
                DiffRow::Gap(_) | DiffRow::Hunk(_) => None,
            })
            .max()
            .unwrap_or(0);
        // Rows of a removed + added pair: the changed token of each gets an inline highlight.
        let mut words = vec![None; rows.len()];
        for row in &split {
            if let SplitRow::Change {
                old: Some(old),
                new: Some(new),
            } = *row
                && let (DiffRow::Line(removed), DiffRow::Line(added)) = (&rows[old], &rows[new])
                && let Some((gone, came)) = changed_ranges(
                    &removed.text.replace('\t', highlight::TAB),
                    &added.text.replace('\t', highlight::TAB),
                )
            {
                words[old] = Some(gone).filter(|range| !range.is_empty());
                words[new] = Some(came).filter(|range| !range.is_empty());
            }
        }
        Shown {
            split,
            words,
            number_width: largest.to_string().len(),
            longest,
            diff,
            rows,
            spans,
            highlighted,
        }
    }

    /// The number of rows the list draws in `mode`.
    pub fn list_len(&self, mode: DiffMode) -> usize {
        match mode {
            DiffMode::Unified => self.rows.len(),
            DiffMode::Split => self.split.len(),
        }
    }

    /// The list row of hunk `hunk`'s header in `mode` (what n / p scroll to).
    pub fn hunk_row(&self, hunk: usize, mode: DiffMode) -> Option<usize> {
        let at = self
            .rows
            .iter()
            .position(|row| *row == DiffRow::Hunk(hunk))?;
        match mode {
            DiffMode::Unified => Some(at),
            DiffMode::Split => self.split.iter().position(|row| *row == SplitRow::Span(at)),
        }
    }

    /// What Shift+↓ / Shift+↑ pick in the diff: the new-side lines it shows (added and
    /// unchanged ones), one unit each, in order; comments anchor on these.
    pub fn pick_units(&self) -> Vec<Unit> {
        (self.diff.hunks.iter())
            .flat_map(|hunk| &hunk.lines)
            .filter_map(|line| line.new_line)
            .map(|number| (number, number))
            .collect()
    }

    /// The index in [`Self::pick_units`] of the first new-side line of hunk `hunk` (of the next
    /// hunk that has one, when `hunk` only removes lines).
    pub fn hunk_unit(&self, hunk: usize) -> usize {
        (self.diff.hunks.iter().take(hunk))
            .flat_map(|hunk| &hunk.lines)
            .filter(|line| line.new_line.is_some())
            .count()
    }

    /// The list row that draws new-side line `number` in `mode` (what a pick scrolls to).
    pub fn line_row(&self, number: u32, mode: DiffMode) -> Option<usize> {
        let at = self
            .rows
            .iter()
            .position(|row| matches!(row, DiffRow::Line(line) if line.new_line == Some(number)))?;
        match mode {
            DiffMode::Unified => Some(at),
            DiffMode::Split => self.split.iter().position(|row| match *row {
                SplitRow::Same(index) => index == at,
                SplitRow::Change { new, .. } => new == Some(at),
                SplitRow::Span(_) => false,
            }),
        }
    }

    /// What a diff comment on new-side lines `selection` quotes: the shown new-side lines in
    /// it (added and unchanged ones, in order), trimmed; `None` when none is shown.
    pub fn quote(&self, selection: Selection) -> Option<String> {
        self.new_side_text(selection)
            .map(|text| text.trim().to_owned())
    }

    /// The shown new-side lines in `selection` as they are (indent kept), for "Send
    /// selection" (§20B.4); `None` when none is shown.
    pub fn new_side_text(&self, selection: Selection) -> Option<String> {
        let lines: Vec<&str> = self
            .rows
            .iter()
            .filter_map(|row| match row {
                DiffRow::Line(line) => line
                    .new_line
                    .filter(|&n| selection.contains(n, n))
                    .map(|_| line.text.as_str()),
                DiffRow::Gap(_) | DiffRow::Hunk(_) => None,
            })
            .collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    }
}

/// The selected file's diff.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Diff {
    /// No file selected.
    None,
    Loading,
    Shown(Rc<Shown>),
    Failed(String),
}

/// Git view keys (SPEC §13 "Git").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// ↑ / k: previous file.
    Up,
    /// ↓ / j: next file.
    Down,
    /// n: next hunk; past the last one, the next file that is not viewed.
    NextHunk,
    /// p: previous hunk; before the first one, the previous file that is not viewed.
    PreviousHunk,
    /// b: Working changes ↔ Against base (from History: back to the one it left).
    ToggleMode,
    /// h: History ↔ the changes it left.
    ToggleHistory,
    /// s / u: stage / unstage the selected file, or its current hunk (sent by the shell, see
    /// [`GitView::stage_key`]).
    Stage(Stage),
}

/// Staging moves a file (or hunk) from Unstaged / Untracked to Staged, unstaging back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Stage,
    Unstage,
}

impl Stage {
    /// What a file of `group` can do; Against-base, commit and task files can do neither.
    pub fn of(group: Group) -> Option<Stage> {
        match group {
            Group::Unstaged | Group::Untracked => Some(Stage::Stage),
            Group::Staged => Some(Stage::Unstage),
            Group::Base | Group::Commit | Group::Since => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Stage::Stage => "Stage",
            Stage::Unstage => "Unstage",
        }
    }
}

/// A `git.stage` / `git.unstage` of a file or one hunk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageRequest {
    pub stage: Stage,
    pub params: GitStageParams,
}

impl StageRequest {
    pub fn request(self) -> Request {
        match self.stage {
            Stage::Stage => Request::GitStage(self.params),
            Stage::Unstage => Request::GitUnstage(self.params),
        }
    }
}

/// The discard confirmation of one Unstaged / Untracked file, or of one hunk of an Unstaged
/// file; the dialog shows the file's diff (the view's shown diff once the file is selected),
/// or that hunk, as what is lost.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Discard {
    pub project_id: Ulid,
    pub worktree_task_id: Option<Ulid>,
    pub repo: Option<String>,
    pub target: Target,
    /// The same path also has staged changes (they stay).
    pub also_staged: bool,
    pub busy: bool,
    pub error: Option<String>,
    /// One hunk of the file instead of the whole file: its index in the shown diff and the
    /// hunk itself (what the dialog lists and the daemon reverses).
    pub hunk: Option<(usize, Hunk)>,
}

impl Discard {
    /// The dialog's title.
    pub fn title(&self) -> &'static str {
        if self.hunk.is_some() {
            "Discard this hunk?"
        } else {
            "Discard changes?"
        }
    }

    /// The danger button's label.
    pub fn confirm_label(&self) -> &'static str {
        if self.hunk.is_some() {
            "Discard hunk"
        } else {
            "Discard changes"
        }
    }

    /// What confirming does, in one sentence.
    pub fn sentence(&self) -> String {
        let path = &self.target.path;
        if self.target.group == Group::Untracked {
            return format!(
                "“{path}” is deleted. It was never committed, so it cannot be recovered."
            );
        }
        let staged = if self.also_staged {
            " Its staged changes stay."
        } else {
            ""
        };
        if self.hunk.is_some() {
            return format!(
                "This hunk of “{path}” is discarded and cannot be recovered. Its other changes stay.{staged}"
            );
        }
        format!(
            "The unstaged changes to “{path}” below are discarded and cannot be recovered.{staged}"
        )
    }

    /// The `git.discard` to send (only ever after the user confirmed): the file, or with a
    /// hunk only that hunk (`paths` is empty then).
    pub fn params(&self) -> GitDiscardParams {
        let hunk = self.hunk.as_ref().map(|(_, hunk)| HunkTarget {
            path: self.target.path.clone(),
            hunk: hunk.clone(),
        });
        GitDiscardParams {
            project_id: self.project_id,
            worktree_task_id: self.worktree_task_id,
            repo: self.repo.clone(),
            paths: if hunk.is_some() {
                vec![]
            } else {
                vec![self.target.path.clone()]
            },
            hunk,
            confirm: true,
        }
    }

    /// The rows of `shown` the dialog lists (at most [`DISCARD_PREVIEW_ROWS`]) and how many
    /// more there are: the whole diff, or the rows of the one hunk.
    pub fn preview_rows(&self, shown: &Shown) -> (Range<usize>, usize) {
        let Some((index, _)) = &self.hunk else {
            let listed = shown.rows.len().min(DISCARD_PREVIEW_ROWS);
            return (0..listed, shown.rows.len() - listed);
        };
        let Some(start) = shown
            .rows
            .iter()
            .position(|row| *row == DiffRow::Hunk(*index))
        else {
            return (0..0, 0);
        };
        let lines = shown.rows[start + 1..]
            .iter()
            .take_while(|row| matches!(row, DiffRow::Line(_)))
            .count();
        let end = start + 1 + lines;
        let stop = end.min(start + DISCARD_PREVIEW_ROWS);
        (start..stop, end - stop)
    }

    /// `shown` (the diff reloads while the dialog is open) still has this hunk at its place:
    /// confirming then discards what the dialog lists. A file discard has no hunk to check.
    pub fn hunk_is_current(&self, shown: &Shown) -> bool {
        self.hunk
            .as_ref()
            .is_none_or(|(index, hunk)| shown.diff.hunks.get(*index) == Some(hunk))
    }
}

/// The discard dialog shows at most this many diff rows.
pub const DISCARD_PREVIEW_ROWS: usize = 500;

/// What a change asks of the shell: a `git.status` of the shown mode, a `git.diff`, the
/// History's `git.log`, a commit's `git.show`.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Requests {
    pub status: bool,
    pub diff: Option<Target>,
    pub log: bool,
    pub show: Option<String>,
}

/// How far back "Changed by" looks for the sessions that changed files (SPEC §20C.4).
pub const CHANGED_BY_WINDOW_MS: i64 = 24 * 60 * 60 * 1000;

/// The "Repo" chips (ADR 0029): `(repo, label)` per repository of `git.repos`, `""` (the
/// workspace folder) labelled `workspace`; none with fewer than two (the row is hidden).
pub fn repo_choices<'a>(repos: &'a [String], workspace: &'a str) -> Vec<(Option<String>, &'a str)> {
    if repos.len() < 2 {
        return Vec::new();
    }
    repos
        .iter()
        .map(|repo| match repo.as_str() {
            "" => (None, workspace),
            name => (Some(name.to_owned()), name),
        })
        .collect()
}

/// The repository to show once `git.repos` answered: the shown one while it is listed, else
/// the workspace folder when it is one (listed first as `""`), else the first child one.
/// `None` = the workspace folder.
pub fn pick_repo(shown: Option<&str>, repos: &[String]) -> Option<String> {
    if let Some(shown) = shown
        && repos.iter().any(|repo| repo == shown)
    {
        return Some(shown.to_owned());
    }
    repos.first().filter(|first| !first.is_empty()).cloned()
}

/// [`GitView::at`]: task worktree, repository, view.
pub type At = (Option<Ulid>, Option<String>, u64);

/// Whether the answer to the view's `git.status` `asked` leaves the summary to be read.
/// The summary does not ask for the repository the view follows ([`GitView::followed_repo`]),
/// so a read that failed, or whose view was replaced or changed section, gives it back.
/// `view` is the one that asked, after it took the answer; `None` = replaced.
pub fn leaves_summary(view: Option<&GitView>, asked: &GitStatusParams) -> bool {
    let summarised =
        asked.worktree_task_id.is_none() && asked.mode == GitMode::Working && asked.since.is_none();
    let repo = asked.repo.as_deref().unwrap_or("");
    summarised && view.and_then(GitView::followed_repo) != Some(repo)
}

/// The "Changed by" filter: `session.files` of the last 24 h, and the session whose files are
/// kept (`None` = All).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ChangedBy {
    pub files: SessionFiles,
    pub session: Option<Ulid>,
    /// The last `session.files` asked for (an older, late answer is dropped).
    asked: u64,
    /// The unlisted sessions whose first edit asked for it already.
    noticed: HashSet<Ulid>,
}

/// One "Changed by" choice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changer {
    pub session_id: Ulid,
    /// [`session_label`], or `ended session` (numbered when several) once it is no longer
    /// listed.
    pub label: String,
}

/// Which hunk of the next file a cross-file `n` / `p` selects once that file's diff is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PendingHunk {
    First,
    Last,
}

/// Why the diff pane has no file to show. The pane stays open and says so (spec 4.4): a leaf
/// the user placed does not vanish when everything is committed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoFile {
    /// The changes are being read.
    Loading,
    /// The changes could not be read.
    Failed,
    /// Nothing changed: everything is committed, or nothing differs from the base.
    Clean,
    /// Files are listed, but "Filter files" or "Changed by" hides every one of them.
    Filtered,
    /// Files are listed and none is picked.
    Pick,
}

impl NoFile {
    /// The pane's sentence and the line under it (`Failed` has none: the shell shows the error).
    pub fn message(self, section: Section) -> (&'static str, Option<&'static str>) {
        match (self, section) {
            (NoFile::Loading, _) => ("Loading changes…", None),
            (NoFile::Failed, _) => ("Cannot read the changes.", None),
            (NoFile::Clean, Section::Base) => ("No changes against the base.", None),
            (NoFile::Clean, Section::Since) => ("No changes since then.", None),
            (NoFile::Clean, _) => (
                "Nothing to commit.",
                Some("The diff shows the next change you make."),
            ),
            (NoFile::Filtered, _) => (
                "No file matches the filter.",
                Some("Clear the filter or \"Changed by\" in the Git panel."),
            ),
            (NoFile::Pick, _) => (
                "Select a file to see its changes.",
                Some("Use ↑ ↓ (or j k) to move between files."),
            ),
        }
    }
}

/// One workspace's Git view.
#[derive(Debug)]
pub struct GitView {
    pub project_id: Ulid,
    /// Tells this view from the one it replaced: see [`Self::at`].
    id: u64,
    /// The task worktree shown instead of the project folder (SPEC §20E.1).
    pub worktree_task_id: Option<Ulid>,
    /// The child repository shown (ADR 0029); `None` = the workspace folder's. Set by
    /// `Shell::retarget_git` only: a repo change is a fresh view.
    pub repo: Option<String>,
    pub mode: GitMode,
    pub status: Status,
    pub selected: Option<Target>,
    pub diff: Diff,
    /// The current hunk of the shown diff (`n` / `p`).
    pub hunk: Option<usize>,
    /// `n` / `p` went on to another file: the hunk to select when its diff is shown. Cleared by
    /// any other selection change; a file without hunks keeps it.
    pending_hunk: Option<PendingHunk>,
    /// The hunk a pending target just selected, until the shell has scrolled to it.
    reveal_hunk: Option<usize>,
    /// Why the last "Open in Zed" failed.
    pub zed_error: Option<String>,
    /// Why the last refresh of the shown (kept) status failed.
    pub refresh_error: Option<String>,
    /// Why the last stage / unstage failed.
    pub stage_error: Option<String>,
    /// The commit message draft.
    pub commit: CommitBox,
    /// Fetch / Push.
    pub remotes: Remotes,
    /// The History section, while shown (`mode` is the changes it goes back to).
    pub history: Option<History>,
    /// The task's or turn's changes listed (`mode` is then [`GitMode::Base`]); kept while the
    /// History is shown, so leaving it goes back to them.
    pub since: Option<Since>,
    /// The "Changed by" filter (SPEC §20C.4).
    pub changed_by: ChangedBy,
    /// The diff comments of the selected file (anchored to new-side lines).
    pub comments: Comments,
    /// The side panel's "Filter files" text: keeps the files whose path matches it (fuzzy).
    pub filter: Input,
    /// Working groups folded in the list: their header stays (with its count), their files
    /// are not listed and ↑ ↓ skip them.
    pub collapsed: HashSet<Group>,
    /// The files marked as viewed (SPEC §12B, ADR 0065): the daemon's last answer, plus the
    /// user's toggles since. Shared with the list's render closure.
    pub viewed: Rc<ViewedSet>,
    /// The viewed file whose collapsed diff "Show diff" opened.
    unfolded: Option<Target>,
    /// Serial of the last `git.viewed` asked for or toggle made: an older answer is dropped.
    viewed_asked: u64,
    /// The diff `comments.selection` was picked on.
    commented: Option<Target>,
    /// The stage / unstage in flight, and the ones waiting for it; their files are listed in
    /// their new group already.
    staging: Option<StageRequest>,
    stage_queue: VecDeque<StageRequest>,
    /// A stage / unstage failed and no status was read since: the listed groups may be wrong.
    stage_unread: bool,
    /// The file (and group) the shown diff was read for: a stage moves the selection first.
    diff_of: Option<Target>,
    /// The `git.status` in flight was asked for before the last stage / unstage landed.
    status_outrun: bool,
    /// A status was ever asked for (the view loads when first shown).
    started: bool,
    /// The mode (and task checkpoint) of the `git.status` in flight, and whether another was
    /// asked for meanwhile.
    loading: Option<(GitMode, Option<String>)>,
    load_again: bool,
    /// A `git.diff` is in flight, and another was asked for meanwhile.
    reading: bool,
    read_again: bool,
    /// A History `git.log` is in flight (kept here: it outlives leaving the History), and
    /// another was asked for meanwhile.
    logging: bool,
    log_again: bool,
    /// How many commits the History's `git.log` asks for: [`GitLogParams::DEFAULT_LIMIT`],
    /// more after [`Self::show_commit`] so the picked commit is listed.
    log_limit: u32,
}

impl GitView {
    pub fn new(project_id: Ulid, worktree_task_id: Option<Ulid>) -> GitView {
        GitView {
            project_id,
            id: crate::git_summary::serial(),
            worktree_task_id,
            repo: None,
            mode: GitMode::Working,
            status: Status::Loading,
            selected: None,
            diff: Diff::None,
            hunk: None,
            pending_hunk: None,
            reveal_hunk: None,
            zed_error: None,
            refresh_error: None,
            stage_error: None,
            commit: CommitBox::default(),
            remotes: Remotes::default(),
            history: None,
            since: None,
            changed_by: ChangedBy::default(),
            comments: Comments::new(CommentContext::Diff),
            filter: Input::default(),
            collapsed: HashSet::new(),
            viewed: Rc::new(ViewedSet::default()),
            unfolded: None,
            viewed_asked: 0,
            commented: None,
            staging: None,
            stage_queue: VecDeque::new(),
            stage_unread: false,
            diff_of: None,
            status_outrun: false,
            started: false,
            loading: None,
            load_again: false,
            reading: false,
            read_again: false,
            logging: false,
            log_again: false,
            log_limit: GitLogParams::DEFAULT_LIMIT,
        }
    }

    /// The view as it carries over a lost connection (spec §8): a fresh one holding only the
    /// typed commit message (nothing in flight). `None` without one.
    pub fn into_commit_draft(self) -> Option<GitView> {
        if self.commit.text.text().is_empty() {
            return None;
        }
        let commit = CommitBox {
            text: self.commit.text,
            ..CommitBox::default()
        };
        Some(GitView {
            commit,
            ..GitView::new(self.project_id, self.worktree_task_id)
        })
    }

    /// What the view shows: the task worktree and the repository (late answers for another
    /// are dropped), and which view it is: the daemon may answer a replaced view's read after
    /// the new one's.
    pub fn at(&self) -> At {
        (self.worktree_task_id, self.repo.clone(), self.id)
    }

    /// The repository (`""` = the workspace folder) whose working changes each
    /// [`Self::refresh`] of this view reads, so the title bar's summary need not.
    pub fn followed_repo(&self) -> Option<&str> {
        let followed = self.worktree_task_id.is_none()
            && self.mode == GitMode::Working
            && self.since.is_none()
            && self.refresh_error.is_none()
            && matches!(self.status, Status::Loaded(_));
        followed.then(|| self.repo.as_deref().unwrap_or(""))
    }

    /// A `git.status` is about to be sent: its params, or `None` when one is in flight already
    /// (it is sent again once that one answers).
    pub fn begin_status(&mut self) -> Option<GitStatusParams> {
        self.started = true;
        if self.loading.is_some() {
            self.load_again = true;
            return None;
        }
        let listed = self.listed();
        self.loading = Some(listed.clone());
        Some(GitStatusParams {
            project_id: self.project_id,
            worktree_task_id: self.worktree_task_id,
            repo: self.repo.clone(),
            mode: listed.0,
            since: listed.1,
        })
    }

    /// The `git.status` the shown changes come from: the mode and the checkpoint.
    fn listed(&self) -> (GitMode, Option<String>) {
        let since = self.since.as_ref().map(|since| since.checkpoint.clone());
        (self.mode, since)
    }

    /// The `git.status` answer. An answer for other changes than the shown ones (another mode
    /// or task) is dropped (and the status asked again). The selection stays on the same file
    /// if it is still listed (in its group, else in another), else moves to the first file; a
    /// moved selection asks for its diff. A failed refresh of a loaded status keeps it (e.g. git's index lock while
    /// an agent commits) and only notes the error in [`Self::refresh_error`].
    pub fn status_loaded(&mut self, loaded: Result<GitStatus, String>) -> Requests {
        let listed = self.loading.take();
        let again = std::mem::take(&mut self.load_again);
        let outrun = std::mem::take(&mut self.status_outrun);
        if outrun || listed != Some(self.listed()) {
            return Requests {
                status: true,
                ..Requests::default()
            };
        }
        let status = match loaded {
            Ok(status) => status,
            Err(error) if matches!(self.status, Status::Loaded(_)) => {
                self.refresh_error = Some(error);
                return Requests {
                    status: again,
                    ..Requests::default()
                };
            }
            Err(error) => {
                self.status = Status::Failed(error);
                if self.history.is_none() {
                    self.select_none();
                }
                return Requests {
                    status: again,
                    ..Requests::default()
                };
            }
        };
        self.status = Status::Loaded(Box::new(status));
        self.stage_unread = false;
        let unanswered: Vec<StageRequest> = (self.staging.iter())
            .chain(&self.stage_queue)
            .cloned()
            .collect();
        for change in &unanswered {
            self.show_staged(change);
        }
        // The History lists commits; the status only feeds the header there.
        if self.history.is_some() {
            return Requests {
                status: again,
                ..Requests::default()
            };
        }
        self.refresh_error = None;
        // A refused stage moves the selection back with its file: its reason stays.
        let stage_error = self.stage_error.take();
        let diff = self.reselect();
        self.stage_error = stage_error;
        Requests {
            status: again,
            diff,
            ..Requests::default()
        }
    }

    /// Keeps the selection on the same file if it is still listed (in its group, else in
    /// another), else moves it to the first file; returns a moved selection (its diff is read).
    fn reselect(&mut self) -> Option<Target> {
        let files = self.files();
        let kept = self.selected.as_ref().and_then(|selected| {
            files
                .iter()
                .find(|(target, _)| target == selected)
                .or_else(|| {
                    files
                        .iter()
                        .find(|(target, _)| target.path == selected.path)
                })
        });
        let next = kept
            .or_else(|| files.first())
            .map(|(target, _)| target.clone());
        match next {
            Some(next) if Some(&next) == self.selected.as_ref() => None,
            Some(next) => self.select(next),
            None => {
                // No file left (committed, discarded, clean): nothing is selected; a Diff pane
                // shows the empty state (`no_file`) instead of closing (spec 4.4).
                self.select_none();
                None
            }
        }
    }

    /// Whether a status is followed by `session.files` (`menu_open`: its "Changed by" menu).
    pub fn wants_session_files(&self, menu_open: bool) -> bool {
        self.history.is_none() && (menu_open || self.changed_by.session.is_some())
    }

    /// Whether a `session.edited` of `session` asks for `session.files`: its first one while
    /// the files read do not list it, so that "Changed by" offers it.
    pub fn session_edited(&mut self, session: Ulid) -> bool {
        !self.changed_by.files.contains_key(&session) && self.changed_by.noticed.insert(session)
    }

    /// A `session.files` asking which sessions changed files in the last 24 h before `now_ms`
    /// is about to be sent: its params and its serial (given back with its answer).
    pub fn begin_session_files(&mut self, now_ms: i64) -> (SessionFilesParams, u64) {
        self.changed_by.asked += 1;
        let params = SessionFilesParams {
            project_id: self.project_id,
            since_ms: now_ms - CHANGED_BY_WINDOW_MS,
        };
        (params, self.changed_by.asked)
    }

    /// The `session.files` answer to request `serial` (dropped when a newer one was asked
    /// for): a filtered session without changed files any more falls back to All; the listed
    /// files (and so the selection) may change.
    pub fn session_files_loaded(&mut self, serial: u64, files: SessionFiles) -> Requests {
        if serial != self.changed_by.asked {
            return Requests::default();
        }
        self.changed_by.files = files;
        let session = self.changed_by.session;
        let gone = session.is_some_and(|id| {
            self.changed_by
                .files
                .get(&id)
                .is_none_or(|paths| paths.is_empty())
        });
        if gone {
            self.changed_by.session = None;
        }
        self.filtered()
    }

    /// "Changed by": keeps only `session`'s files (`None` = All).
    pub fn filter_changed_by(&mut self, session: Option<Ulid>) -> Requests {
        if self.changed_by.session == session {
            return Requests::default();
        }
        self.changed_by.session = session;
        self.filtered()
    }

    /// The listed files changed with the filter: the selection follows.
    fn filtered(&mut self) -> Requests {
        if self.history.is_some() || !matches!(self.status, Status::Loaded(_)) {
            return Requests::default();
        }
        Requests {
            diff: self.reselect(),
            ..Requests::default()
        }
    }

    /// The "Changed by" choices: the sessions with changed files, oldest first (none in the
    /// History, where the filter does not apply).
    pub fn changers(&self, sessions: &[Session]) -> Vec<Changer> {
        if self.history.is_some() {
            return vec![];
        }
        let mut changers: Vec<(i64, Changer)> = self
            .changed_by
            .files
            .iter()
            .filter(|(_, paths)| !paths.is_empty())
            .map(|(&session_id, _)| {
                let session = sessions.iter().find(|s| s.id == session_id);
                let label = session.map_or_else(
                    || "ended session".to_owned(),
                    |session| session_label(session, sessions),
                );
                let started = session.map_or(i64::MAX, |session| session.started_at);
                (started, Changer { session_id, label })
            })
            .collect();
        changers.sort_by_key(|(started, changer)| (*started, changer.session_id));
        // Several ended sessions (listed last, by id) are told apart by number.
        let ended = changers.iter().filter(|(started, _)| *started == i64::MAX);
        if ended.count() > 1 {
            let unlisted = changers
                .iter_mut()
                .filter(|(started, _)| *started == i64::MAX);
            for (at, (_, changer)) in unlisted.enumerate() {
                changer.label = format!("ended session #{}", at + 1);
            }
        }
        changers.into_iter().map(|(_, changer)| changer).collect()
    }

    /// The label of the filtered session, while filtering (its [`Changer`] label).
    pub fn changed_by_label(&self, sessions: &[Session]) -> Option<String> {
        let id = self.changed_by.session?;
        let changed = self
            .changed_by
            .files
            .get(&id)
            .is_some_and(|paths| !paths.is_empty());
        if self.history.is_some() || !changed {
            return None;
        }
        match sessions.iter().find(|s| s.id == id) {
            Some(session) => Some(session_label(session, sessions)),
            // An ended session's number depends on the other ended ones.
            None => self
                .changers(sessions)
                .into_iter()
                .find(|changer| changer.session_id == id)
                .map(|changer| changer.label),
        }
    }

    fn select_none(&mut self) {
        self.selected = None;
        self.diff = Diff::None;
        self.hunk = None;
        self.pending_hunk = None;
    }

    /// Why no file is selected while the changes (not the History) are listed.
    pub fn no_file(&self) -> NoFile {
        match &self.status {
            Status::Loading => NoFile::Loading,
            Status::Failed(_) => NoFile::Failed,
            Status::Loaded(_) if self.status_files(false).is_empty() => NoFile::Clean,
            Status::Loaded(_) if self.files().is_empty() => NoFile::Filtered,
            Status::Loaded(_) => NoFile::Pick,
        }
    }

    /// The [`DiffPlace`] of the selected file's diff.
    pub fn diff_place(&self) -> DiffPlace {
        DiffPlace {
            section: self.section(),
            commit: (self.selected.as_ref()).and_then(|target| target.commit.clone()),
            repo: self.repo.clone(),
            worktree_task_id: self.worktree_task_id,
        }
    }

    /// The listed section.
    pub fn section(&self) -> Section {
        if self.history.is_some() {
            Section::History
        } else {
            self.changes()
        }
    }

    /// The changes section the History goes back to.
    fn changes(&self) -> Section {
        if self.since.is_some() {
            Section::Since
        } else {
            Section::of(self.mode)
        }
    }

    /// Lists `section` (nothing if it is listed already): the status of a changes mode, or
    /// the History's log. [`Section::Since`] goes back to the kept changes (else Against
    /// base); [`Self::show_since`] picks them.
    pub fn show(&mut self, section: Section) -> Requests {
        if section == self.section() {
            return Requests::default();
        }
        self.select_none();
        if section != Section::History {
            self.log_limit = GitLogParams::DEFAULT_LIMIT;
        }
        if section == Section::History {
            self.history = Some(History::default());
            return Requests {
                log: true,
                ..Requests::default()
            };
        }
        let (mode, since) = match section {
            Section::Working | Section::History => (GitMode::Working, None),
            Section::Base => (GitMode::Base, None),
            Section::Since => (GitMode::Base, self.since.clone()),
        };
        self.list(mode, since)
    }

    /// Lists the changes since a checkpoint (a Review card's "View changes", a turn's "Diff
    /// since").
    pub fn show_since(&mut self, since: Since) -> Requests {
        if self.section() == Section::Since && self.since.as_ref() == Some(&since) {
            return Requests::default();
        }
        self.select_none();
        self.list(GitMode::Base, Some(since))
    }

    /// Lists the changes of `mode` (and `since`, base mode only) instead of the History.
    fn list(&mut self, mode: GitMode, since: Option<Since>) -> Requests {
        let listed = self.listed();
        self.history = None;
        self.mode = mode;
        self.since = since;
        // Back to the same changes: the kept status lists at once; its refresh selects a file.
        if listed != self.listed() {
            self.status = Status::Loading;
            // Another list has its own marks; the answer for it is asked after its status.
            self.viewed = Rc::new(ViewedSet::default());
            self.viewed_asked += 1;
        }
        self.refresh_error = None;
        Requests {
            status: true,
            ..Requests::default()
        }
    }

    /// The changed files of the shown section with their diff targets, in list order (Staged,
    /// Unstaged, Untracked; in the History, the selected commit's), kept by "Changed by" and
    /// by the "Filter files" text.
    pub fn files(&self) -> Vec<(Target, ChangedFile)> {
        self.file_refs()
            .map(|(group, file)| self.owned(group, file))
            .collect()
    }

    /// [`Self::files`] without the copies.
    fn file_refs(&self) -> impl Iterator<Item = (Group, &ChangedFile)> {
        let history = (self.history.iter())
            .flat_map(|history| history.files())
            .filter(|file| self.matches(&file.path))
            .map(|file| (Group::Commit, file));
        let status = (self.history.is_none())
            .then(|| self.status_refs(true))
            .into_iter()
            .flatten();
        history.chain(status)
    }

    /// The commit of the targets of `group` (see [`Target::commit`]).
    fn commit_of(&self, group: Group) -> Option<&String> {
        match group {
            Group::Commit => self.history.as_ref()?.selected.as_ref(),
            Group::Since => self.since.as_ref().map(|since| &since.checkpoint),
            Group::Staged | Group::Unstaged | Group::Untracked | Group::Base => None,
        }
    }

    fn owned(&self, group: Group, file: &ChangedFile) -> (Target, ChangedFile) {
        let target = Target {
            group,
            path: file.path.clone(),
            commit: self.commit_of(group).cloned(),
        };
        (target, file.clone())
    }

    /// The changed files of the loaded status in list order. `narrowed`: only those that pass
    /// "Changed by" and the "Filter files" text (what the list shows); else every file of the
    /// section (what `Viewed N/M` counts).
    fn status_files(&self, narrowed: bool) -> Vec<(Target, ChangedFile)> {
        self.status_refs(narrowed)
            .map(|(group, file)| self.owned(group, file))
            .collect()
    }

    /// [`Self::status_files`] without the copies.
    fn status_refs(&self, narrowed: bool) -> impl Iterator<Item = (Group, &ChangedFile)> {
        let none: (Group, &[ChangedFile]) = (Group::Base, &[]);
        let sections = match (&self.status, self.mode, &self.since) {
            (Status::Loaded(status), GitMode::Working, _) => [
                (Group::Staged, status.staged.as_slice()),
                (Group::Unstaged, status.unstaged.as_slice()),
                (Group::Untracked, status.untracked.as_slice()),
            ],
            (Status::Loaded(status), GitMode::Base, since) => {
                let group = if since.is_some() {
                    Group::Since
                } else {
                    Group::Base
                };
                [(group, status.against_base.as_slice()), none, none]
            }
            _ => [none; 3],
        };
        let kept = self.kept();
        (sections.into_iter())
            .flat_map(|(group, files)| files.iter().map(move |file| (group, file)))
            .filter(move |(_, file)| {
                !narrowed
                    || kept.is_none_or(|kept| kept.contains(&file.path)) && self.matches(&file.path)
            })
    }

    /// "Changed by": only the filtered session's files (`None` = All).
    fn kept(&self) -> Option<&[String]> {
        self.changed_by.session.map(|id| {
            self.changed_by
                .files
                .get(&id)
                .map_or(&[][..], Vec::as_slice)
        })
    }

    /// Whether `path` passes the "Filter files" text (an empty filter keeps every path).
    fn matches(&self, path: &str) -> bool {
        self.filter.is_empty() || crate::palette::fuzzy(&self.filter, path).is_some()
    }

    /// Whether the commit box is on screen: Working changes of a loaded status, with changes
    /// listed or a draft typed. (Asked every frame: no [`Self::files`] copy.)
    pub fn commit_box_shown(&self) -> bool {
        if self.section() != Section::Working {
            return false;
        }
        let Status::Loaded(status) = &self.status else {
            return false;
        };
        let kept = self.kept();
        let any_file = [&status.staged, &status.unstaged, &status.untracked]
            .into_iter()
            .flatten()
            .any(|file| kept.is_none_or(|kept| kept.contains(&file.path)));
        any_file || !self.commit.text.text().is_empty()
    }

    /// The changed-file list: in Working mode each non-empty group under its title; in the
    /// History the commits, the selected one followed by its files (or why there are none).
    pub fn list_rows(&self) -> Vec<ListRow> {
        let mut files = self.files();
        if let Some(history) = &self.history {
            let mut rows = Vec::new();
            for (commit, graph) in history.commits().iter().zip(&history.graph) {
                let expanded = history.selected.as_ref() == Some(&commit.hash);
                rows.push(ListRow::Commit {
                    commit: commit.clone(),
                    expanded,
                    graph: graph.clone(),
                });
                if !expanded {
                    continue;
                }
                match &history.detail {
                    Detail::Loaded(listed) if listed.is_empty() => {
                        rows.push(ListRow::Note("No files changed.".into()));
                    }
                    // Only the expanded commit lists its files: they move in once.
                    Detail::Loaded(_) => rows.extend(
                        files
                            .drain(..)
                            .map(|(target, file)| ListRow::File(target, file)),
                    ),
                    Detail::None | Detail::Loading => rows.push(ListRow::Note("Loading…".into())),
                    // The diff panel shows the error and Retry.
                    Detail::Failed(_) => {
                        rows.push(ListRow::Note("✕ Cannot list its files.".into()));
                    }
                }
            }
            return rows;
        }
        if self.mode == GitMode::Base {
            return files
                .into_iter()
                .map(|(target, file)| ListRow::File(target, file))
                .collect();
        }
        if files.is_empty() {
            return Vec::new();
        }
        // `files` lists the groups one after another (Staged, Unstaged, Untracked). Staged is
        // always listed, so where staged changes go stays visible.
        let mut counts: Vec<(Group, usize)> = files
            .chunk_by(|(a, _), (b, _)| a.group == b.group)
            .map(|members| (members[0].0.group, members.len()))
            .collect();
        if counts
            .first()
            .is_none_or(|(group, _)| *group != Group::Staged)
        {
            counts.insert(0, (Group::Staged, 0));
        }
        let mut rows = Vec::with_capacity(files.len() + counts.len() + 1);
        let mut files = files.into_iter();
        for (group, count) in counts {
            rows.push(ListRow::Header(group, count));
            let listed = files.by_ref().take(count);
            if self.collapsed.contains(&group) {
                listed.for_each(drop);
                continue;
            }
            if count == 0 {
                rows.push(ListRow::Hint("Nothing staged. Stage a file or a hunk."));
            }
            rows.extend(listed.map(|(target, file)| ListRow::File(target, file)));
        }
        rows
    }

    /// Width of the History's graph column in lanes (0 outside the History).
    pub fn graph_lanes(&self) -> usize {
        self.history
            .as_ref()
            .map_or(0, |history| git_graph::lanes(&history.graph))
    }

    /// Expands History commit `hash`; returns it when its files have to be read.
    pub fn select_commit(&mut self, hash: String) -> Option<String> {
        let show = self.history.as_mut()?.select(hash);
        if show.is_some() {
            self.select_none();
        }
        show
    }

    /// The palette's "Show commit": the History with `hash` expanded. The log is read with
    /// [`crate::palette::COMMIT_LIMIT`] commits (until the History is left), because the
    /// default 50 may not list the commit and the selection would jump to the first one.
    pub fn show_commit(&mut self, hash: String) -> Requests {
        self.log_limit = crate::palette::COMMIT_LIMIT;
        let mut requests = self.show(Section::History);
        // Already in the History: read the longer log now.
        requests.log = true;
        requests.show = self.select_commit(hash);
        requests
    }

    /// The History's `git.log` is about to be sent: its params, or `None` when one is in
    /// flight already (or the History is not shown).
    pub fn begin_log(&mut self) -> Option<GitLogParams> {
        self.history.as_ref()?;
        if self.logging {
            self.log_again = true;
            return None;
        }
        self.logging = true;
        Some(GitLogParams {
            project_id: self.project_id,
            worktree_task_id: self.worktree_task_id,
            repo: self.repo.clone(),
            limit: self.log_limit,
            path: None,
        })
    }

    /// The `git.log` answer (dropped if the History was left meanwhile). In the History the
    /// log owns [`Self::refresh_error`] (a status refresh does not clear it there).
    pub fn logged(&mut self, loaded: Result<Vec<Commit>, String>) -> Requests {
        self.logging = false;
        let again = std::mem::take(&mut self.log_again);
        let Some(history) = &mut self.history else {
            return Requests::default();
        };
        let logged = history.logged(loaded);
        if logged.show.is_some() || history.selected.is_none() {
            self.select_none();
        }
        self.refresh_error = logged.error;
        Requests {
            log: again,
            show: logged.show,
            ..Requests::default()
        }
    }

    /// The `git.show` of commit `hash`: if it is the expanded commit, its first file's diff
    /// is shown (unless a file of it is selected already).
    pub fn commit_shown(&mut self, hash: &str, loaded: Result<CommitDetail, String>) -> Requests {
        let Some(history) = &mut self.history else {
            return Requests::default();
        };
        if !history.shown(hash, loaded) || self.selected.is_some() {
            return Requests::default();
        }
        let first = self.files().into_iter().next();
        Requests {
            diff: first.and_then(|(target, _)| self.select(target)),
            ..Requests::default()
        }
    }

    /// The `git.show` of `hash`.
    pub fn show_params(&self, hash: String) -> GitShowParams {
        GitShowParams {
            project_id: self.project_id,
            worktree_task_id: self.worktree_task_id,
            repo: self.repo.clone(),
            commit: hash,
        }
    }

    /// Shows `target`'s diff. Returns it when it has to be read: another file, or the same
    /// one whose diff failed (a retry).
    pub fn select(&mut self, target: Target) -> Option<Target> {
        // Any click, arrow or refresh that picks a file drops a pending `n` / `p` target.
        self.pending_hunk = None;
        if self.selected.as_ref() == Some(&target) && !matches!(self.diff, Diff::Failed(_)) {
            return None;
        }
        self.selected = Some(target.clone());
        self.diff = Diff::Loading;
        self.hunk = None;
        self.unfolded = None;
        self.zed_error = None;
        self.stage_error = None;
        Some(target)
    }

    /// A `git.diff` is about to be sent; `false` = one is in flight already (the selected
    /// file's diff is read again once that one answers).
    pub fn begin_diff(&mut self) -> bool {
        if self.reading {
            self.read_again = true;
            return false;
        }
        self.reading = true;
        true
    }

    /// The `git.diff` answer for `target` (laid out by [`Shown::new`]); shown if `target` is
    /// still selected (the current hunk stays if it still exists, and an answer equal to the
    /// shown diff keeps its `Rc`: the diff list is not laid out again). Returns the file to
    /// read again (asked for meanwhile).
    pub fn diff_loaded(
        &mut self,
        target: &Target,
        loaded: Result<Shown, String>,
    ) -> Option<Target> {
        self.reading = false;
        let again = std::mem::take(&mut self.read_again);
        if self.selected.as_ref() == Some(target) {
            self.diff = match loaded {
                Ok(shown) => {
                    let count = shown.diff.hunks.len();
                    if self.hunk.is_some_and(|hunk| hunk >= count) {
                        self.hunk = None;
                    }
                    // A cross-file `n` / `p` picks its hunk now; a file without hunks keeps
                    // the target, so the next `n` / `p` moves on again.
                    if let Some(pending) = self.pending_hunk.filter(|_| count > 0) {
                        let hunk = match pending {
                            PendingHunk::First => 0,
                            PendingHunk::Last => count - 1,
                        };
                        self.hunk = Some(hunk);
                        self.reveal_hunk = Some(hunk);
                        self.pending_hunk = None;
                    }
                    let shown = match &self.diff {
                        Diff::Shown(old)
                            if self.diff_of.as_ref() == Some(target) && old.diff == shown.diff =>
                        {
                            Rc::clone(old)
                        }
                        _ => Rc::new(shown),
                    };
                    self.diff_of = Some(target.clone());
                    Diff::Shown(shown)
                }
                Err(error) => Diff::Failed(error),
            };
        }
        if again { self.selected.clone() } else { None }
    }

    /// The hunk a cross-file `n` / `p` just selected, once: the shell scrolls the diff to it.
    pub fn take_hunk_reveal(&mut self) -> Option<usize> {
        self.reveal_hunk.take()
    }

    /// Switches Working changes ↔ Against base (from a task's changes: Working; from the
    /// History: back to the changes it left): the list and diff load again.
    pub fn toggle_mode(&mut self) -> Requests {
        self.show(match self.section() {
            Section::Working => Section::Base,
            Section::Base | Section::Since => Section::Working,
            Section::History => self.changes(),
        })
    }

    /// Switches to the History, or back to the changes it left.
    pub fn toggle_history(&mut self) -> Requests {
        self.show(match self.section() {
            Section::History => self.changes(),
            Section::Working | Section::Base | Section::Since => Section::History,
        })
    }

    /// Moves the file selection or the current hunk, or switches the section.
    pub fn key(&mut self, key: Key) -> Requests {
        match key {
            Key::Up => self.step_file(-1),
            Key::Down => self.step_file(1),
            Key::NextHunk => self.step_hunk(true),
            Key::PreviousHunk => self.step_hunk(false),
            Key::ToggleMode => self.toggle_mode(),
            Key::ToggleHistory => self.toggle_history(),
            Key::Stage(_) => Requests::default(),
        }
    }

    /// The files ↑ ↓ move between: the listed ones outside folded groups.
    fn steppable(&self) -> Vec<(Target, ChangedFile)> {
        let mut files = self.files();
        files.retain(|(target, _)| !self.collapsed.contains(&target.group));
        files
    }

    /// The selected file's place among the files ↑ ↓ move between (1-based), their count and
    /// the file's change: the diff toolbar's status badge and "1 / 6".
    pub fn file_position(&self) -> Option<(usize, usize, ChangeKind)> {
        let selected = self.selected.as_ref()?;
        let (mut found, mut count) = (None, 0);
        let listed = self.file_refs();
        for (group, file) in listed.filter(|(group, _)| !self.collapsed.contains(group)) {
            count += 1;
            if group == selected.group
                && file.path == selected.path
                && self.commit_of(group) == selected.commit.as_ref()
            {
                found = Some((count, file.kind));
            }
        }
        found.map(|(at, kind)| (at, count, kind))
    }

    /// Folds or unfolds a Working group of the list.
    pub fn toggle_collapsed(&mut self, group: Group) {
        if !self.collapsed.remove(&group) {
            self.collapsed.insert(group);
        }
    }

    /// "Stage all" / "Unstage all" on a group header: one `git.stage` / `git.unstage` of every
    /// listed file of `group` (a rename also takes its old path, like [`Self::file_change`]).
    pub fn group_change(&self, group: Group) -> Option<StageRequest> {
        let stage = Stage::of(group)?;
        let paths: Vec<String> = self
            .files()
            .into_iter()
            .filter(|(target, _)| target.group == group)
            .flat_map(|(_, file)| [Some(file.path), file.old_path])
            .flatten()
            .collect();
        if paths.is_empty() {
            return None;
        }
        Some(StageRequest {
            stage,
            params: GitStageParams {
                project_id: self.project_id,
                worktree_task_id: self.worktree_task_id,
                repo: self.repo.clone(),
                paths,
                hunk: None,
            },
        })
    }

    /// "Stage all & commit": one `git.stage` of every Unstaged and Untracked file; `None` when
    /// there is nothing to stage.
    pub fn stage_all(&self) -> Option<StageRequest> {
        let mut groups = [Group::Unstaged, Group::Untracked]
            .into_iter()
            .filter_map(|group| self.group_change(group));
        let mut request = groups.next()?;
        for more in groups {
            request.params.paths.extend(more.params.paths);
        }
        Some(request)
    }

    /// Shift+S / Shift+U on the list. Stage: every file of the selected file's group, else (no
    /// selection, or a Staged file) every Unstaged and Untracked file. Unstage: every Staged
    /// file. `None` when there is nothing to change.
    pub fn stage_all_key(&self, stage: Stage) -> Option<StageRequest> {
        match stage {
            Stage::Unstage => self.group_change(Group::Staged),
            Stage::Stage => self
                .selected
                .as_ref()
                .map(|target| target.group)
                .filter(|&group| Stage::of(group) == Some(Stage::Stage))
                .and_then(|group| self.group_change(group))
                .or_else(|| self.stage_all()),
        }
    }

    /// The next / previous file; in the History, past the expanded commit's first / last file
    /// the previous / next commit (its first file once listed).
    fn step_file(&mut self, by: isize) -> Requests {
        let files = self.steppable();
        let at = self
            .selected
            .as_ref()
            .and_then(|selected| files.iter().position(|(target, _)| target == selected));
        let past_end = match at {
            Some(at) => at.checked_add_signed(by).is_none_or(|to| to >= files.len()),
            None => files.is_empty(),
        };
        if past_end && self.history.is_some() {
            let show = self.history.as_mut().and_then(|history| history.step(by));
            if show.is_some() {
                self.select_none();
            }
            return Requests {
                show,
                ..Requests::default()
            };
        }
        if files.is_empty() {
            return Requests::default();
        }
        let to = match at {
            Some(at) => at.saturating_add_signed(by).min(files.len() - 1),
            None => 0,
        };
        let target = files[to].0.clone();
        Requests {
            diff: self.select(target),
            ..Requests::default()
        }
    }

    /// The next / previous hunk of the shown diff (from none: the first / last). Past the last
    /// (first) hunk it goes on to the next (previous) file that is not viewed and, once that
    /// diff is shown, to its first (last) hunk ([`PendingHunk`]); no wrap at the list ends. A
    /// file without hunks, or whose diff failed to load, counts as past both ends (a diff still
    /// loading waits). On a collapsed (viewed) diff, whose hunks are hidden, the keys go
    /// straight to the next (previous) file.
    fn step_hunk(&mut self, forward: bool) -> Requests {
        if self.diff_collapsed() {
            return self.step_hunk_file(forward);
        }
        let shown = match &self.diff {
            Diff::Shown(shown) => shown,
            Diff::Failed(_) => return self.step_hunk_file(forward),
            _ => return Requests::default(),
        };
        let count = shown.diff.hunks.len();
        let next = match (self.hunk, forward) {
            _ if count == 0 => None,
            (None, true) => Some(0),
            (None, false) => Some(count - 1),
            (Some(hunk), true) => (hunk + 1 < count).then_some(hunk + 1),
            (Some(hunk), false) => hunk.checked_sub(1),
        };
        if next.is_some() {
            self.hunk = next;
            return Requests::default();
        }
        self.step_hunk_file(forward)
    }

    /// `n` / `p` ran out of hunks: selects the next / previous listed file that is not viewed
    /// (every file counts in the History, which has no marks and never leaves its commit) and
    /// remembers which of its hunks to select. `step_file` is not used: it cannot skip viewed
    /// files and would step to another commit.
    fn step_hunk_file(&mut self, forward: bool) -> Requests {
        let files = self.steppable();
        let Some(at) = self
            .selected
            .as_ref()
            .and_then(|selected| files.iter().position(|(target, _)| target == selected))
        else {
            return Requests::default();
        };
        let open = |(target, _): &&(Target, ChangedFile)| {
            self.history.is_some() || !self.viewed.contains(target.group, &target.path)
        };
        let next = if forward {
            files[at + 1..].iter().find(open)
        } else {
            files[..at].iter().rev().find(open)
        }
        .map(|(target, _)| target.clone());
        let Some(next) = next else {
            return Requests::default();
        };
        let diff = self.select(next);
        self.pending_hunk = Some(if forward {
            PendingHunk::First
        } else {
            PendingHunk::Last
        });
        Requests {
            diff,
            ..Requests::default()
        }
    }

    /// Follows `git.changed` of this workspace (sent for every file-watcher batch).
    pub fn apply(&mut self, event: &Event) -> Requests {
        let Event::GitChanged(changed) = event else {
            return Requests::default();
        };
        // A task worktree's changes (SPEC §20E.1) are only that worktree's.
        if changed.project_id != self.project_id
            || changed.worktree_task_id != self.worktree_task_id
            || !self.started
        {
            return Requests::default();
        }
        // Each stage in line changes the repository; everything is read after the last one.
        if self.staging.is_some() {
            return Requests::default();
        }
        self.refresh()
    }

    /// The status and the selected file's diff again (shown values stay until they answer);
    /// in the History the status (for the header) and the log (a commit's diff never changes).
    /// Also used when the view is shown again, since hidden views do not follow `git.changed`.
    pub fn refresh(&mut self) -> Requests {
        if self.history.is_some() {
            return Requests {
                status: true,
                log: true,
                ..Requests::default()
            };
        }
        Requests {
            status: true,
            diff: self.selected.clone(),
            ..Requests::default()
        }
    }

    /// The listed file `target` stands for (the same lookup as [`Self::files`], without
    /// copying the list: the render asks it every frame).
    pub fn file(&self, target: &Target) -> Option<&ChangedFile> {
        let (files, commit, kept) = if let Some(history) = &self.history {
            if target.group != Group::Commit {
                return None;
            }
            (history.files(), history.selected.as_ref(), None)
        } else {
            let Status::Loaded(status) = &self.status else {
                return None;
            };
            let files = match (self.mode, &self.since, target.group) {
                (GitMode::Working, _, Group::Staged) => &status.staged,
                (GitMode::Working, _, Group::Unstaged) => &status.unstaged,
                (GitMode::Working, _, Group::Untracked) => &status.untracked,
                (GitMode::Base, None, Group::Base) | (GitMode::Base, Some(_), Group::Since) => {
                    &status.against_base
                }
                _ => return None,
            };
            let checkpoint = self
                .since
                .as_ref()
                .map(|since| &since.checkpoint)
                .filter(|_| target.group == Group::Since);
            (files.as_slice(), checkpoint, self.kept())
        };
        if target.commit.as_ref() != commit {
            return None;
        }
        files
            .iter()
            .filter(|file| kept.is_none_or(|kept| kept.contains(&file.path)))
            .find(|file| file.path == target.path)
    }

    /// Stages / unstages the whole listed file `target` (new, deleted and untracked files can
    /// only go by path). A rename also takes its old path (else its deletion stays staged).
    pub fn file_change(&self, target: &Target) -> Option<StageRequest> {
        let stage = Stage::of(target.group)?;
        let file = self.file(target)?;
        Some(StageRequest {
            stage,
            params: GitStageParams {
                project_id: self.project_id,
                worktree_task_id: self.worktree_task_id,
                repo: self.repo.clone(),
                paths: [Some(file.path.clone()), file.old_path.clone()]
                    .into_iter()
                    .flatten()
                    .collect(),
                hunk: None,
            },
        })
    }

    /// Stages / unstages hunk `hunk` of the shown diff. Only modified files go by hunk: the
    /// daemon's patch has no file-mode headers (new / deleted / renamed files go by path).
    pub fn hunk_change(&self, hunk: usize) -> Option<StageRequest> {
        let selected = self.selected.as_ref()?;
        let stage = Stage::of(selected.group)?;
        if self.file(selected)?.kind != ChangeKind::Modified {
            return None;
        }
        let shown = self.shown_diff(selected)?;
        let hunk = shown.diff.hunks.get(hunk)?.clone();
        Some(StageRequest {
            stage,
            params: GitStageParams {
                project_id: self.project_id,
                worktree_task_id: self.worktree_task_id,
                repo: self.repo.clone(),
                paths: vec![],
                hunk: Some(HunkTarget {
                    path: selected.path.clone(),
                    hunk,
                }),
            },
        })
    }

    /// `s` / `u`: the current hunk if there is one (and it can go by hunk), else the selected
    /// file; nothing if the selected file cannot go that way, or for a hunk while a change is in
    /// flight.
    pub fn stage_key(&self, stage: Stage) -> Option<StageRequest> {
        let selected = self.selected.as_ref()?;
        if Stage::of(selected.group) != Some(stage) {
            return None;
        }
        // A collapsed diff hides its hunks: `s` / `u` take the whole file then.
        let hunk = (self.hunk)
            .filter(|_| !self.diff_collapsed())
            .and_then(|hunk| self.hunk_change(hunk));
        match hunk {
            Some(hunk) => (!self.staging()).then_some(hunk),
            None => self.file_change(selected),
        }
    }

    /// A stage / unstage was asked for: its files move to their new group at once. Returns it
    /// when it has to be sent now; while another one is in flight it waits in line, except a
    /// hunk, whose line numbers the one in flight may change (it is ignored).
    pub fn begin_stage(&mut self, change: StageRequest) -> Option<StageRequest> {
        if self.staging.is_some() && change.params.hunk.is_some() {
            return None;
        }
        self.stage_error = None;
        self.show_staged(&change);
        if self.staging.is_some() {
            self.stage_queue.push_back(change);
            return None;
        }
        self.staging = Some(change.clone());
        Some(change)
    }

    /// Whether a stage / unstage is in flight or waiting, or failed with the list not read
    /// again yet: a commit now could miss files listed as staged.
    pub fn staging(&self) -> bool {
        self.staging.is_some() || self.stage_unread
    }

    /// The stage / unstage in flight answered. Returns the next one to send, else what to read:
    /// the status and diff, also after a failure (which drops the ones waiting).
    pub fn staged(&mut self, result: Result<(), String>) -> (Option<StageRequest>, Requests) {
        match result {
            Ok(()) => self.staging = self.stage_queue.pop_front(),
            Err(error) => {
                self.staging = None;
                self.stage_queue.clear();
                self.stage_unread = true;
                self.stage_error = Some(error);
            }
        }
        if let Some(next) = &self.staging {
            return (Some(next.clone()), Requests::default());
        }
        // A status asked for earlier may predate this change.
        self.status_outrun = self.loading.is_some();
        (None, self.refresh())
    }

    /// Moves the files `change` names to the group it puts them in (nothing for a hunk); the
    /// selection follows its file, whose shown diff stays until it is read again.
    fn show_staged(&mut self, change: &StageRequest) {
        let Status::Loaded(status) = &mut self.status else {
            return;
        };
        let GitStatus {
            staged,
            unstaged,
            untracked,
            ..
        } = &mut **status;
        let named = |file: &ChangedFile| change.params.paths.contains(&file.path);
        let sources = match change.stage {
            Stage::Stage => vec![&mut *unstaged, &mut *untracked],
            Stage::Unstage => vec![&mut *staged],
        };
        let mut moved = Vec::new();
        for source in sources {
            let (gone, kept) = std::mem::take(source).into_iter().partition(named);
            *source = kept;
            moved.extend::<Vec<ChangedFile>>(gone);
        }
        for mut file in moved {
            let (group, list) = match (change.stage, file.kind) {
                (Stage::Stage, ChangeKind::Untracked) => {
                    file.kind = ChangeKind::Added;
                    (Group::Staged, &mut *staged)
                }
                (Stage::Stage, _) => (Group::Staged, &mut *staged),
                (Stage::Unstage, ChangeKind::Added) => {
                    file.kind = ChangeKind::Untracked;
                    (Group::Untracked, &mut *untracked)
                }
                (Stage::Unstage, _) => (Group::Unstaged, &mut *unstaged),
            };
            if let Some(selected) = &mut self.selected
                && selected.path == file.path
                && Stage::of(selected.group) == Some(change.stage)
            {
                selected.group = group;
                self.hunk = None;
            }
            // A file with staged and unstaged changes is listed in both groups already.
            if !list.iter().any(|listed| listed.path == file.path) {
                let at = list.partition_point(|listed| listed.path < file.path);
                list.insert(at, file);
            }
        }
    }

    /// Whether the shown list can ask which files are viewed: loaded changes, not the
    /// History (a commit's files are never marked).
    pub fn wants_viewed(&self) -> bool {
        self.history.is_none() && matches!(self.status, Status::Loaded(_))
    }

    /// A `git.viewed` is about to be sent: the params of the shown `git.status`, and its serial
    /// (given back with the answer).
    pub fn begin_viewed(&mut self) -> (GitStatusParams, u64) {
        self.viewed_asked += 1;
        let (mode, since) = self.listed();
        let params = GitStatusParams {
            project_id: self.project_id,
            worktree_task_id: self.worktree_task_id,
            repo: self.repo.clone(),
            mode,
            since,
        };
        (params, self.viewed_asked)
    }

    /// The `git.viewed` answer: kept unless a newer ask or a toggle came meanwhile, or other
    /// changes (`asked` = mode and checkpoint) are listed now. A failed ask keeps the last
    /// set (the shell never calls this for it).
    pub fn viewed_loaded(
        &mut self,
        serial: u64,
        asked: (GitMode, Option<String>),
        files: Vec<ViewedFile>,
    ) {
        if serial != self.viewed_asked || asked != self.listed() {
            return;
        }
        self.viewed = Rc::new(ViewedSet::new(files));
    }

    /// Marks `target` viewed, or clears the mark: shown at once; returns the `git.set_viewed`
    /// to send. `None` for a History file.
    pub fn toggle_viewed(&mut self, target: &Target) -> Option<GitSetViewedParams> {
        if target.group == Group::Commit || self.history.is_some() {
            return None;
        }
        let viewed = !self.viewed.contains(target.group, &target.path);
        Rc::make_mut(&mut self.viewed).set(target.group, &target.path, viewed);
        // An answer to an older `git.viewed` no longer holds.
        self.viewed_asked += 1;
        self.unfolded = None;
        // The hunk belongs to the diff that is about to collapse.
        if viewed && self.selected.as_ref() == Some(target) {
            self.hunk = None;
        }
        Some(GitSetViewedParams {
            diff: target.params(self.project_id, self.worktree_task_id, self.repo.clone()),
            viewed,
        })
    }

    /// After `v` marked `target` viewed: selects the next file below it that is not viewed,
    /// wrapping to the top (ADR 0103); the file's diff is in the returned requests, as for an
    /// arrow key. Nothing moves when `target` is not the selected file (a row's box), is not
    /// viewed (the mark was cleared), is a History file, or every file is viewed. Uses the
    /// local marks, so a fast second `v` does not jump back.
    pub fn next_unviewed(&mut self, target: &Target) -> Requests {
        let marked = self.viewed.contains(target.group, &target.path);
        if self.history.is_some() || self.selected.as_ref() != Some(target) || !marked {
            return Requests::default();
        }
        let files = self.steppable();
        let Some(at) = files.iter().position(|(listed, _)| listed == target) else {
            return Requests::default();
        };
        let next = (1..files.len())
            .map(|by| &files[(at + by) % files.len()].0)
            .find(|listed| !self.viewed.contains(listed.group, &listed.path))
            .cloned();
        Requests {
            diff: next.and_then(|next| self.select(next)),
            ..Requests::default()
        }
    }

    /// The selected file is viewed and its diff is shown collapsed ("Show diff" opens it).
    pub fn diff_collapsed(&self) -> bool {
        self.selected.as_ref().is_some_and(|selected| {
            self.viewed.contains(selected.group, &selected.path)
                && self.unfolded.as_ref() != Some(selected)
        })
    }

    /// "Show diff": opens the selected viewed file's diff (until another file is selected).
    pub fn unfold(&mut self) {
        self.unfolded = self.selected.clone();
    }

    /// `(viewed, listed)` for the header's `Viewed N/M`: every file of the shown list, whatever
    /// "Changed by" and the file filter hide; `None` in the History or with nothing listed.
    pub fn viewed_counter(&self) -> Option<(usize, usize)> {
        if !self.wants_viewed() {
            return None;
        }
        let (viewed, listed) = self.viewed.count(&self.status_files(false));
        (listed > 0).then_some((viewed, listed))
    }

    /// The discard confirmation of the listed Unstaged / Untracked file `target`.
    pub fn discard(&self, target: &Target) -> Option<Discard> {
        if !matches!(target.group, Group::Unstaged | Group::Untracked) {
            return None;
        }
        self.file(target)?;
        let also_staged = self.file(&Target {
            group: Group::Staged,
            path: target.path.clone(),
            commit: None,
        });
        Some(Discard {
            project_id: self.project_id,
            worktree_task_id: self.worktree_task_id,
            repo: self.repo.clone(),
            target: target.clone(),
            also_staged: also_staged.is_some(),
            busy: false,
            error: None,
            hunk: None,
        })
    }

    /// Hunk headers offer "Discard hunk": the selected file is a modified one of the Changes
    /// group and its diff is shown. (Only modified files go by hunk: the patch has no
    /// file-mode headers. Cheap: the render asks it every frame.)
    pub fn hunks_discardable(&self) -> bool {
        self.selected
            .as_ref()
            .filter(|selected| selected.group == Group::Unstaged)
            .is_some_and(|selected| {
                matches!(self.diff, Diff::Shown(_))
                    && self
                        .file(selected)
                        .is_some_and(|file| file.kind == ChangeKind::Modified)
            })
    }

    /// The discard confirmation of hunk `hunk` of the shown diff.
    pub fn hunk_discard(&self, hunk: usize) -> Option<Discard> {
        if !self.hunks_discardable() {
            return None;
        }
        let shown = self.shown_diff(self.selected.as_ref()?)?;
        let target = shown.diff.hunks.get(hunk)?.clone();
        Some(Discard {
            hunk: Some((hunk, target)),
            ..self.discard(self.selected.as_ref()?)?
        })
    }

    /// `x`: the current hunk's confirmation when there is one that can go by hunk (a folded
    /// diff hides its hunks), else the selected file's.
    pub fn discard_key(&self) -> Option<Discard> {
        let hunk = self
            .hunk
            .filter(|_| !self.diff_collapsed())
            .and_then(|hunk| self.hunk_discard(hunk));
        hunk.or_else(|| self.discard(self.selected.as_ref()?))
    }

    /// The shown diff of `target`, if it is the selected file and its diff is loaded (what a
    /// discard of it loses). After a stage the diff shown is still the old group's: none then.
    pub fn shown_diff(&self, target: &Target) -> Option<Rc<Shown>> {
        match &self.diff {
            Diff::Shown(shown)
                if self.selected.as_ref() == Some(target)
                    && self.diff_of.as_ref() == Some(target) =>
            {
                Some(Rc::clone(shown))
            }
            _ => None,
        }
    }

    /// `dialog`'s confirm may go ahead: no stage is running, its file still has these changes, their diff is shown
    /// and, for a hunk, still has it at its place (the diff reloads while the dialog is open).
    pub fn discard_ready(&self, dialog: &Discard) -> bool {
        !self.staging()
            && self.file(&dialog.target).is_some()
            && self
                .shown_diff(&dialog.target)
                .is_some_and(|shown| dialog.hunk_is_current(&shown))
    }

    /// The selected file's diff comments start over when it is another file: returns its path
    /// when `comment.list` has to be sent. Picked lines go with another diff of the same file
    /// too (staged vs unstaged numbers differ). The History keeps the comments it left.
    pub fn begin_comments(&mut self) -> Option<String> {
        if !self.can_comment() {
            return None;
        }
        let target = self.selected.clone()?;
        if self.commented.as_ref() != Some(&target) {
            self.comments.selection = None;
        }
        let path = target.path.clone();
        self.commented = Some(target);
        self.comments.begin_list(&path)
    }

    /// Diff lines can be commented on (and threads show) outside the History: a past
    /// commit's line numbers are not the current file's.
    pub fn can_comment(&self) -> bool {
        self.section() != Section::History
    }

    /// Opens a draft for a diff comment on the picked new-side lines, quoting them from the
    /// shown diff; `false` = nothing picked, no diff shown, or in the History.
    pub fn start_comment(&mut self) -> bool {
        if !self.can_comment() {
            return false;
        }
        let quoted = match (&self.diff, self.comments.selection) {
            (Diff::Shown(shown), Some(selection)) => shown.quote(selection),
            (Diff::Shown(_), None) => None,
            _ => return false,
        };
        self.comments.start_quoted(quoted)
    }

    /// Shift+↓ / Shift+↑ (SPEC §12B): picks the first new-side line of the current hunk (`n` /
    /// `p` choose it; the first hunk without one) when nothing is picked, else grows or shrinks
    /// the pick one line (see [`crate::pick::step`]). `false` = nothing to pick: no diff shown,
    /// the diff folded away, or the History.
    pub fn step_pick(&mut self, down: bool) -> bool {
        if !self.can_comment() || self.diff_collapsed() {
            return false;
        }
        let Diff::Shown(shown) = &self.diff else {
            return false;
        };
        let units = shown.pick_units();
        let start = shown.hunk_unit(self.hunk.unwrap_or(0));
        self.comments.step_pick(&units, down, start)
    }

    /// The comment margin shows beside the diff of a selected file while it has something to
    /// show: a draft, threads, or why they cannot be listed (a diff keeps its full width
    /// otherwise; picked lines get the inline selection bar).
    pub fn comments_shown(&self) -> bool {
        let listed = match &self.comments.list {
            comments::List::Loaded(list) => !list.is_empty(),
            comments::List::Failed(_) => true,
            comments::List::Loading => false,
        };
        self.selected.is_some() && self.can_comment() && (listed || self.comments.draft.is_some())
    }

    /// The session "Send to agent" offers first: in a turn's changes, its session; in a task's,
    /// the task's newest live session, else its newest one (the dialog falls back to the
    /// newest live session then).
    pub fn since_session(&self, sessions: &[Session]) -> Option<Ulid> {
        if self.section() != Section::Since {
            return None;
        }
        let task_id = match self.since.as_ref()?.origin {
            Origin::Task(task_id) => task_id,
            Origin::Turn { session_id, .. } => return Some(session_id),
        };
        sessions
            .iter()
            .filter(|session| session.task_id == Some(task_id))
            .max_by_key(|session| (session.state != SessionState::Exited, session.started_at))
            .map(|session| session.id)
    }
}

/// The graph column of row `index` of [`GitView::list_rows`]: a commit's own row; for the
/// files or the note listed under a commit, its lanes running on. `None` outside the History.
pub fn graph_cell(rows: &[ListRow], index: usize) -> Option<GraphCell> {
    match rows.get(index)? {
        ListRow::Commit { graph, .. } => Some(GraphCell::Commit(graph.clone())),
        ListRow::File(..) | ListRow::Note(_) => {
            rows[..index].iter().rev().find_map(|row| match row {
                ListRow::Commit { graph, .. } => Some(GraphCell::Through(graph.below())),
                ListRow::Header(..) => Some(GraphCell::Through(Vec::new())),
                _ => None,
            })
        }
        ListRow::Header(..) | ListRow::Hint(_) => None,
    }
    .filter(|cell| !matches!(cell, GraphCell::Through(lanes) if lanes.is_empty()))
}

/// The diff viewer rows of `diff`: each hunk's header then its lines, with a gap row for the
/// unchanged lines between two hunks (and before the first one; none after the last, as the
/// file's length is not known).
pub fn rows(diff: &FileDiff) -> Vec<DiffRow> {
    let mut rows = Vec::new();
    // Old-side lines before / through a hunk (`-N,0` names the line it comes after).
    let before = |old_start: u32, old_lines: u32| {
        if old_lines == 0 {
            old_start
        } else {
            old_start.saturating_sub(1)
        }
    };
    let mut through = 0;
    for (index, hunk) in diff.hunks.iter().enumerate() {
        let start = before(hunk.old_start, hunk.old_lines);
        let gap = start.saturating_sub(through);
        if gap > 0 {
            rows.push(DiffRow::Gap(gap));
        }
        through = start + hunk.old_lines;
        rows.push(DiffRow::Hunk(index));
        rows.extend(hunk.lines.iter().cloned().map(DiffRow::Line));
    }
    rows
}

/// The bytes that differ between a removed line and the added line paired with it: what is
/// left of each after their common prefix and suffix (on char boundaries). `None` when they
/// share neither, so the whole line would light up. A range is empty when that side only lost
/// (or gained) text.
pub fn changed_ranges(old: &str, new: &str) -> Option<(Range<usize>, Range<usize>)> {
    let common = |a: &str, b: &str, from_end: bool| -> usize {
        let same = |(a, b): &(char, char)| a == b;
        let len = |(a, _): (char, char)| a.len_utf8();
        if from_end {
            a.chars()
                .rev()
                .zip(b.chars().rev())
                .take_while(same)
                .map(len)
                .sum()
        } else {
            a.chars().zip(b.chars()).take_while(same).map(len).sum()
        }
    };
    let prefix = common(old, new, false);
    let suffix = common(&old[prefix..], &new[prefix..], true);
    (prefix + suffix > 0).then(|| (prefix..old.len() - suffix, prefix..new.len() - suffix))
}

/// "+3 −1" style counts of a changed file; `None` = binary or not counted.
pub fn counts(file: &ChangedFile) -> Option<(u32, u32)> {
    Some((file.added?, file.removed?))
}

/// How a changed file's status chip looks (the Git list and the diff toolbar): the letter in
/// `color`, the hue whose tint fills the chip (none for an untracked file) and the RGBA ring an
/// untracked file gets instead. R and C take the accent; `?` is an outline of `status_done`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChangeChip {
    pub letter: &'static str,
    pub color: u32,
    pub fill: Option<u32>,
    pub ring: Option<u32>,
    pub meaning: &'static str,
}

pub fn change_chip(kind: ChangeKind, theme: &Theme) -> ChangeChip {
    let tinted = |letter, color, meaning| ChangeChip {
        letter,
        color,
        fill: Some(color),
        ring: None,
        meaning,
    };
    let accent = |letter, meaning| ChangeChip {
        letter,
        color: theme.accent_text,
        fill: Some(theme.accent),
        ring: None,
        meaning,
    };
    match kind {
        ChangeKind::Added => tinted("A", theme.diff_add_text, "Added"),
        ChangeKind::Modified => tinted("M", theme.git_modified, "Modified"),
        ChangeKind::Deleted => tinted("D", theme.diff_del_text, "Deleted"),
        ChangeKind::Renamed => accent("R", "Renamed"),
        ChangeKind::Copied => accent("C", "Copied"),
        ChangeKind::TypeChanged => tinted("T", theme.git_modified, "File type changed"),
        ChangeKind::Untracked => ChangeChip {
            letter: "?",
            color: theme.success_text,
            fill: None,
            ring: Some(theme::with_alpha(
                theme.status_done,
                theme::STATUS_RING_ALPHA,
            )),
            meaning: "Untracked",
        },
        ChangeKind::Conflicted => tinted("!", theme.diff_del_text, "Conflicted"),
    }
}

/// The branch card's upstream line: "origin/main · 2 commits ahead", "… · up to date",
/// "… · 2 ahead, 1 behind", or "No upstream".
pub fn tracking(status: &GitStatus) -> String {
    let Some(upstream) = &status.upstream else {
        return "No upstream".to_owned();
    };
    let commits = |n: u32| if n == 1 { "commit" } else { "commits" };
    let state = match (status.ahead, status.behind) {
        (0, 0) => "up to date".to_owned(),
        (ahead, 0) => format!("{ahead} {} ahead", commits(ahead)),
        (0, behind) => format!("{behind} {} behind", commits(behind)),
        (ahead, behind) => format!("{ahead} ahead, {behind} behind"),
    };
    format!("{upstream} · {state}")
}

/// The file-moving key `keystroke` stands for (unmodified arrows, j / k). The other Git keys
/// are keymap commands (`keymap::GIT_CONTEXT`).
pub fn key(keystroke: &Keystroke) -> Option<Key> {
    if keystroke.modifiers.modified() {
        return None;
    }
    match keystroke.key.as_str() {
        "up" | "k" => Some(Key::Up),
        "down" | "j" => Some(Key::Down),
        _ => None,
    }
}

#[cfg(test)]
mod tests;
