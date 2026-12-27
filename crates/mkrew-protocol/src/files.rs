//! Params, results and events of the Files & Git requests (SPEC §7 `fs.*`/`git.*`, §12A, §12B).
//!
//! Paths are relative to the project root with `/` separators. Commit ids are full hex
//! hashes. `worktree_task_id` (SPEC §20E.1): work on that task's worktree (the project's
//! folder inside it) instead of the project folder; paths are then relative to that folder.
//! `repo` (ADR 0029): run in that direct child folder of the project folder, a git repository
//! of its own; paths in requests and replies stay relative to the project folder (`fe/src/a.ts`).

use serde::{Deserialize, Serialize};
use ulid::Ulid;

/// Params of requests that only name a project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectRef {
    pub project_id: Ulid,
}

/// Params of `watch.release`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WatchReleaseParams {
    pub project_id: Ulid,
    /// The task worktree whose watcher is released; `None` = the project folder.
    #[serde(default)]
    pub worktree_task_id: Option<Ulid>,
}

/// Params of `git.fetch` and `git.push`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitRemoteParams {
    pub project_id: Ulid,
    #[serde(default)]
    pub worktree_task_id: Option<Ulid>,
    /// A direct child folder of the project folder that is its own git repository (ADR 0029);
    /// `None` = the project folder. Not with `worktree_task_id`.
    #[serde(default)]
    pub repo: Option<String>,
}

// ---- git ----

/// What the Git view compares (SPEC §12B "Two modes").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitMode {
    /// Uncommitted changes: Staged / Unstaged / Untracked.
    #[default]
    Working,
    /// Everything on this branch since `git merge-base HEAD <base>`, up to the working tree.
    Base,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitStatusParams {
    pub project_id: Ulid,
    #[serde(default)]
    pub worktree_task_id: Option<Ulid>,
    /// A direct child folder of the project folder that is its own git repository (ADR 0029);
    /// `None` = the project folder. Not with `worktree_task_id`.
    #[serde(default)]
    pub repo: Option<String>,
    #[serde(default)]
    pub mode: GitMode,
    /// [`GitMode::Base`] only: compare from this commit instead of the merge-base (a task's
    /// "View changes" from `task.checkpoint`) or from this tree (a turn's `start_tree`);
    /// `merge_base` is then this commit or tree.
    #[serde(default)]
    pub since: Option<String>,
}

/// `git.status` result: the Git view header plus the changed files of the requested mode.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct GitStatus {
    /// `None` = detached HEAD.
    pub branch: Option<String>,
    /// `None` = no commit yet.
    pub head: Option<String>,
    /// e.g. `origin/main`; `None` = no upstream configured.
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    /// The base used for comparison: `project.base_ref` if set, else the auto-detected one
    /// (`origin/HEAD` → `main` → `master`); `None` = no base found.
    pub base_ref: Option<String>,
    /// True when `base_ref` was auto-detected (`project.base_ref` is `null`).
    pub base_auto: bool,
    /// `git merge-base HEAD <base_ref>`; only computed in [`GitMode::Base`].
    pub merge_base: Option<String>,
    /// [`GitMode::Working`]: changes in the index.
    pub staged: Vec<ChangedFile>,
    /// [`GitMode::Working`]: changes in the working tree not staged, incl. conflicted files.
    pub unstaged: Vec<ChangedFile>,
    /// [`GitMode::Working`]: untracked files (not ignored).
    pub untracked: Vec<ChangedFile>,
    /// [`GitMode::Base`]: changes from `merge_base` to the working tree.
    pub against_base: Vec<ChangedFile>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Copied,
    /// File type changed (e.g. file ↔ symlink).
    TypeChanged,
    Untracked,
    /// Unmerged (merge conflict).
    Conflicted,
}

/// One entry of a changed-file list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChangedFile {
    pub path: String,
    /// The source path of a rename or copy.
    #[serde(default)]
    pub old_path: Option<String>,
    pub kind: ChangeKind,
    /// Added lines; `None` = binary or not counted.
    #[serde(default)]
    pub added: Option<u32>,
    /// Removed lines; `None` = binary or not counted.
    #[serde(default)]
    pub removed: Option<u32>,
}

/// `git.diff`: the diff of one file, computed on demand.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitDiffParams {
    pub project_id: Ulid,
    #[serde(default)]
    pub worktree_task_id: Option<Ulid>,
    /// A direct child folder of the project folder that is its own git repository (ADR 0029);
    /// `None` = the project folder. Not with `worktree_task_id`.
    #[serde(default)]
    pub repo: Option<String>,
    pub path: String,
    #[serde(default)]
    pub mode: GitMode,
    /// [`GitMode::Working`] only: the staged (index vs HEAD) side instead of the unstaged one.
    #[serde(default)]
    pub staged: bool,
    /// The diff this commit introduced (history); `mode`/`staged` are then ignored.
    #[serde(default)]
    pub commit: Option<String>,
    /// [`GitMode::Base`] only: the diff from this commit or tree to the working tree instead
    /// of from the merge-base (a task's "View changes", a turn's `start_tree`).
    #[serde(default)]
    pub since: Option<String>,
}

/// `git.diff` result.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct FileDiff {
    pub path: String,
    #[serde(default)]
    pub old_path: Option<String>,
    /// Binary file: no hunks.
    pub binary: bool,
    /// The diff is over 1 MB: only the counts are sent, no hunks (UI offers "Open in Zed").
    pub too_large: bool,
    pub added: u32,
    pub removed: u32,
    pub hunks: Vec<Hunk>,
}

/// `git.set_viewed` (ADR 0065): marks the file of `diff` as viewed, or clears the mark, for the
/// diff `diff` describes (`mode`, `staged`, `since` as in `git.diff`; `commit` must be `None`:
/// a commit's files are never marked). The daemon hashes that diff's text as it is now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitSetViewedParams {
    #[serde(flatten)]
    pub diff: GitDiffParams,
    pub viewed: bool,
}

/// One file of a `git.viewed` answer whose mark still stands.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewedFile {
    /// Project-relative, like [`ChangedFile::path`].
    pub path: String,
    /// `true` = the staged (index) side of Working changes; `false` = every other list (the
    /// unstaged side, untracked, against base, since a checkpoint), as in `git.diff`.
    #[serde(default)]
    pub staged: bool,
}

/// One `@@ -old_start,old_lines +new_start,new_lines @@ header` block.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Hunk {
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
    /// Text after the closing `@@` (often the enclosing function); may be empty.
    #[serde(default)]
    pub header: String,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiffLineKind {
    Context,
    Add,
    Del,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiffLine {
    pub kind: DiffLineKind,
    /// Without the leading ` `/`+`/`-` and without the line ending.
    pub text: String,
    /// 1-based; `None` for added lines.
    pub old_line: Option<u32>,
    /// 1-based; `None` for deleted lines.
    pub new_line: Option<u32>,
    /// Followed by `\ No newline at end of file`.
    #[serde(default)]
    pub no_newline: bool,
    /// The line ended with `\r\n` (the `\r` is not in `text`); kept so a hunk patch for
    /// `git apply` reproduces the file exactly.
    #[serde(default)]
    pub crlf: bool,
}

/// `git.stage` / `git.unstage`: whole files (`paths`) or one hunk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitStageParams {
    pub project_id: Ulid,
    #[serde(default)]
    pub worktree_task_id: Option<Ulid>,
    /// A direct child folder of the project folder that is its own git repository (ADR 0029);
    /// `None` = the project folder. Not with `worktree_task_id`.
    #[serde(default)]
    pub repo: Option<String>,
    #[serde(default)]
    pub paths: Vec<String>,
    #[serde(default)]
    pub hunk: Option<HunkTarget>,
}

/// A hunk as shown by `git.diff`; the daemon builds the patch for `git apply` from it:
/// `--cached` to stage, `--cached -R` to unstage, `-R` on the working tree to discard.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HunkTarget {
    pub path: String,
    pub hunk: Hunk,
}

/// `git.discard`: destructive; `invalid_request` unless `confirm` is true. Whole files
/// (`paths`) or, with `paths` empty, one hunk of a tracked file's unstaged diff (`hunk`),
/// which the daemon reverses in the working tree only (the index is kept).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitDiscardParams {
    pub project_id: Ulid,
    #[serde(default)]
    pub worktree_task_id: Option<Ulid>,
    /// A direct child folder of the project folder that is its own git repository (ADR 0029);
    /// `None` = the project folder. Not with `worktree_task_id`.
    #[serde(default)]
    pub repo: Option<String>,
    pub paths: Vec<String>,
    #[serde(default)]
    pub hunk: Option<HunkTarget>,
    #[serde(default)]
    pub confirm: bool,
}

/// `git.commit` of the staged changes (no amend in v1).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitCommitParams {
    pub project_id: Ulid,
    #[serde(default)]
    pub worktree_task_id: Option<Ulid>,
    /// A direct child folder of the project folder that is its own git repository (ADR 0029);
    /// `None` = the project folder. Not with `worktree_task_id`.
    #[serde(default)]
    pub repo: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitCommitResult {
    pub commit: String,
}

/// `git.log`: newest first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitLogParams {
    pub project_id: Ulid,
    #[serde(default)]
    pub worktree_task_id: Option<Ulid>,
    /// A direct child folder of the project folder that is its own git repository (ADR 0029);
    /// `None` = the project folder. Not with `worktree_task_id`.
    #[serde(default)]
    pub repo: Option<String>,
    #[serde(default = "GitLogParams::default_limit")]
    pub limit: u32,
    /// Only commits touching this path.
    #[serde(default)]
    pub path: Option<String>,
}

impl GitLogParams {
    /// History length shown by the Git view (SPEC §12B).
    pub const DEFAULT_LIMIT: u32 = 50;

    fn default_limit() -> u32 {
        Self::DEFAULT_LIMIT
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Commit {
    pub hash: String,
    /// In `git.log` rewritten to the listed commits (a path-filtered History hides the commits
    /// in between); in `git.show` the real parents.
    pub parents: Vec<String>,
    pub author_name: String,
    pub author_email: String,
    /// Unix ms.
    pub authored_at: i64,
    /// First line of the message.
    pub summary: String,
    /// The rest of the message; may be empty.
    #[serde(default)]
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitShowParams {
    pub project_id: Ulid,
    #[serde(default)]
    pub worktree_task_id: Option<Ulid>,
    /// A direct child folder of the project folder that is its own git repository (ADR 0029);
    /// `None` = the project folder. Not with `worktree_task_id`.
    #[serde(default)]
    pub repo: Option<String>,
    pub commit: String,
}

/// `git.show` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommitDetail {
    pub commit: Commit,
    pub files: Vec<ChangedFile>,
}

/// `git.set_base`: `None` (JSON `null`) = auto-detect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitSetBaseParams {
    pub project_id: Ulid,
    #[serde(default)]
    pub base_ref: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitChangedEvent {
    pub project_id: Ulid,
    /// Something changed in this task's worktree; `None` = in the project folder.
    #[serde(default)]
    pub worktree_task_id: Option<Ulid>,
    /// Working files changed (code, not only e2e reports). `false` = as far as this event
    /// knows only the git state did: the daemon's own git requests leave the files to the
    /// watcher.
    #[serde(default)]
    pub files: bool,
}

// ---- ai ----

/// What `ai.generate` writes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AiKind {
    /// A Conventional Commits message for the staged changes (else the unstaged ones).
    CommitMessage,
    /// A clearer version of `input`, a prompt for a coding agent.
    EnhancePrompt,
    /// The answer to `input`, any question, outside every project (ADR 0061).
    Ask,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiGenerateParams {
    /// Chosen by the client, so it knows the id before the answer can arrive.
    pub generation_id: Ulid,
    /// Required except for `ask`, which runs outside every project.
    #[serde(default)]
    pub project_id: Option<Ulid>,
    /// Run in this task's worktree instead of the project folder.
    #[serde(default)]
    pub worktree_task_id: Option<Ulid>,
    /// A direct child folder of the project folder that is its own git repository (ADR 0029);
    /// `None` = the project folder. Not with `worktree_task_id`.
    #[serde(default)]
    pub repo: Option<String>,
    /// Agent profile id; `None` = the project's default agent. Required for `ask`.
    #[serde(default)]
    pub agent_profile: Option<String>,
    pub kind: AiKind,
    /// The prompt to improve (`enhance_prompt`) or the question (`ask`); unused for
    /// `commit_message`.
    #[serde(default)]
    pub input: String,
    /// `ask` only: run the profile's `ask_web` command instead of `ask`.
    #[serde(default)]
    pub web: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AiGeneratedEvent {
    pub generation_id: Ulid,
    /// The request's `project_id`.
    pub project_id: Option<Ulid>,
    /// The agent's answer, trimmed; `None` on failure.
    pub text: Option<String>,
    /// Why there is no text.
    pub error: Option<String>,
}

// ---- fs ----

/// `fs.list`: the direct children of one folder (the tree loads lazily).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsListParams {
    pub project_id: Ulid,
    #[serde(default)]
    pub worktree_task_id: Option<Ulid>,
    /// `""` = the project root.
    #[serde(default)]
    pub dir: String,
    #[serde(default)]
    pub show_ignored: bool,
}

/// Git marker next to a file name (SPEC §12A).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GitMarker {
    Modified,
    Added,
    Deleted,
    Untracked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsEntry {
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    /// Git-ignored (only listed with `show_ignored`).
    #[serde(default)]
    pub ignored: bool,
    /// Files only.
    #[serde(default)]
    pub marker: Option<GitMarker>,
    /// Folders only: something below has a git marker.
    #[serde(default)]
    pub has_changes: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsReadParams {
    pub project_id: Ulid,
    #[serde(default)]
    pub worktree_task_id: Option<Ulid>,
    pub path: String,
    /// Also return the file's text in the git index ([`FsContent::index_text`]): the Files
    /// editor's change gutter (SPEC §12A, ADR 0047).
    #[serde(default)]
    pub index_text: bool,
}

/// `fs.read` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsContent {
    pub path: String,
    /// `None` when `binary` or `too_large`.
    pub content: Option<String>,
    /// Bytes.
    pub size: u64,
    pub binary: bool,
    /// Over the 2 MB viewer limit.
    pub too_large: bool,
    /// Syntax name guessed from the extension (e.g. `rust`); `None` = plain text.
    pub language: Option<String>,
    /// Opaque hash of the bytes read, `Some` exactly when `content` is: `fs.write` saves only
    /// over this version (ADR 0028).
    #[serde(default)]
    pub hash: Option<String>,
    /// Asked for with `index_text`: the file's text in the index of the repository holding it
    /// (a child repository's for a file inside one, ADR 0029). `None` = not asked, untracked,
    /// not in a repository, not UTF-8 or over 2 MB (ADR 0047).
    #[serde(default)]
    pub index_text: Option<String>,
}

/// Largest `len` of one `fs.read_bytes` (8 MiB: about 10.7 MiB of base64, under the 16 MiB
/// frame cap).
pub const FS_READ_BYTES_MAX: u32 = 8 * 1024 * 1024;

/// `fs.read_bytes` (ADR 0122): `len` bytes of a project (or task worktree) file from `offset`,
/// for media previews (SPEC §12A). Same path rules as `fs.read`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsReadBytesParams {
    pub project_id: Ulid,
    #[serde(default)]
    pub worktree_task_id: Option<Ulid>,
    pub path: String,
    pub offset: u64,
    /// At most [`FS_READ_BYTES_MAX`]; `0` asks only for `size` and `version`.
    pub len: u32,
}

/// `fs.read_bytes` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsBytes {
    /// The bytes read (fewer than asked at the end of the file), base64 on the wire.
    #[serde(with = "crate::message::base64_bytes")]
    pub data: Vec<u8>,
    /// The file's size in bytes.
    pub size: u64,
    /// The file's size and modification time: another value means the file changed.
    pub version: String,
}

/// `fs.write` (ADR 0028): replaces the text of an existing file of the project (or task
/// worktree) if it still has the version that was read.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsWriteParams {
    pub project_id: Ulid,
    #[serde(default)]
    pub worktree_task_id: Option<Ulid>,
    pub path: String,
    /// The whole new text, line endings as they should be on disk.
    pub content: String,
    /// `FsContent::hash` of the version the edit started from.
    pub expected_hash: String,
}

/// `fs.write` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsWritten {
    /// `false`: the file on disk no longer has `expected_hash`, so nothing was written.
    pub saved: bool,
    /// The hash of the file on disk now: the new text's if saved, else the other version's
    /// (sending it as `expected_hash` overwrites that version: "Keep mine").
    pub hash: String,
}

/// `fs.create` (spec 2026-10-29 §5): a new empty file or folder in the project (or task
/// worktree).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsCreateParams {
    pub project_id: Ulid,
    #[serde(default)]
    pub worktree_task_id: Option<Ulid>,
    /// `/`-separated, relative to the root; `""` = the root.
    #[serde(default)]
    pub dir: String,
    /// May hold `/` (or `\`): missing folders on the way are created.
    pub name: String,
    pub folder: bool,
}

/// `fs.create` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsCreated {
    /// The new entry, `/`-separated, relative to the root; `fs.new_note` answers an absolute
    /// `/`-separated path for a note outside the root (inside the notes folder).
    pub path: String,
}

/// `fs.new_note` (Tern panes spec 2026-11-23 section 7.2): a new empty note file,
/// `note-YYYYMMDD-HHMMSS.md` in the daemon's local time (`-2`, `-3`, ... when taken), in the
/// notes folder of the daemon's `settings.toml` (`[notes] folder`; empty = the root of the
/// project or task worktree). Returns [`FsCreated`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsNewNoteParams {
    pub project_id: Ulid,
    #[serde(default)]
    pub worktree_task_id: Option<Ulid>,
}

/// `fs.ignore` (spec 2026-10-29 §5): adds one path to the root's `.gitignore`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsIgnoreParams {
    pub project_id: Ulid,
    #[serde(default)]
    pub worktree_task_id: Option<Ulid>,
    /// `/`-separated, relative to the root.
    pub path: String,
    pub is_dir: bool,
}

/// `fs.find`: quick open over the project's files.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsFindParams {
    pub project_id: Ulid,
    #[serde(default)]
    pub worktree_task_id: Option<Ulid>,
    pub query: String,
    #[serde(default = "FsFindParams::default_limit")]
    pub limit: u32,
}

impl FsFindParams {
    pub const DEFAULT_LIMIT: u32 = 50;

    fn default_limit() -> u32 {
        Self::DEFAULT_LIMIT
    }
}

/// One `fs.find` result, best first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsMatch {
    pub path: String,
    pub score: u32,
    /// Char indices of `path` that matched the query (for highlighting).
    pub indices: Vec<u32>,
}

/// `git.branches`: the repository's local and remote-tracking branches, newest commit first.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitBranchesParams {
    pub project_id: Ulid,
    #[serde(default)]
    pub worktree_task_id: Option<Ulid>,
    /// A direct child folder of the project folder that is its own git repository (ADR 0029);
    /// `None` = the project folder. Not with `worktree_task_id`.
    #[serde(default)]
    pub repo: Option<String>,
}

/// One `git.branches` row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Branch {
    /// `main`, or `origin/feature-x` for a remote-tracking branch.
    pub name: String,
    pub remote: bool,
    /// HEAD is on it.
    pub current: bool,
    /// The remote-tracking branch a local branch follows (`origin/main`).
    pub upstream: Option<String>,
    /// Unix ms of the branch's last commit.
    pub last_commit_at: i64,
    /// First line of that commit's message.
    pub subject: String,
}

/// `git.checkout`: `git switch <branch>`; a remote-tracking branch with no local namesake
/// gets a tracking branch (`git switch --track`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GitCheckoutParams {
    pub project_id: Ulid,
    #[serde(default)]
    pub worktree_task_id: Option<Ulid>,
    /// As in [`GitBranchesParams`].
    #[serde(default)]
    pub repo: Option<String>,
    pub branch: String,
}

/// `fs.search`: the text of the project's files (ripgrep's engine, no index).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsSearchParams {
    pub project_id: Ulid,
    #[serde(default)]
    pub worktree_task_id: Option<Ulid>,
    pub query: String,
    /// `false`: the query is plain text. Smart case either way: an all-lowercase query ignores
    /// case.
    #[serde(default)]
    pub regex: bool,
    /// Hits after which the search stops and sets `truncated`.
    #[serde(default = "FsSearchParams::default_limit")]
    pub limit: u32,
}

impl FsSearchParams {
    pub const DEFAULT_LIMIT: u32 = 200;

    fn default_limit() -> u32 {
        Self::DEFAULT_LIMIT
    }
}

/// One `fs.search` hit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchHit {
    /// Relative to the searched folder, `/`-separated.
    pub path: String,
    /// 1-based.
    pub line: u32,
    /// The matching line, trimmed and cut to 200 characters.
    pub preview: String,
    /// Byte ranges (start, end) of the matches in `preview`.
    pub ranges: Vec<(u32, u32)>,
}

/// `fs.search` result: hits ordered by path, then line.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsSearchResult {
    pub hits: Vec<SearchHit>,
    /// More than `limit` hits exist.
    pub truncated: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Event, Message, Outcome, Request};
    use serde_json::json;

    fn sid() -> Ulid {
        Ulid::from_parts(1_700_000_000_000, 7)
    }

    fn round_trip(message: &Message) -> serde_json::Value {
        let value = serde_json::to_value(message).unwrap();
        let back: Message = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(&back, message);
        value
    }

    fn hunk() -> Hunk {
        Hunk {
            old_start: 1,
            old_lines: 2,
            new_start: 1,
            new_lines: 2,
            header: "fn main()".into(),
            lines: vec![
                DiffLine {
                    kind: DiffLineKind::Context,
                    text: "a".into(),
                    old_line: Some(1),
                    new_line: Some(1),
                    no_newline: false,
                    crlf: false,
                },
                DiffLine {
                    kind: DiffLineKind::Del,
                    text: "b".into(),
                    old_line: Some(2),
                    new_line: None,
                    no_newline: false,
                    crlf: false,
                },
                DiffLine {
                    kind: DiffLineKind::Add,
                    text: "c".into(),
                    old_line: None,
                    new_line: Some(2),
                    no_newline: true,
                    crlf: true,
                },
            ],
        }
    }

    #[test]
    fn every_files_and_git_request_round_trips() {
        let project_id = sid();
        // Every request but `git.set_base` (a project setting) can target a worktree.
        let wt = Some(Ulid::from_parts(1_700_000_000_001, 9));
        let requests = vec![
            Request::GitStatus(GitStatusParams {
                project_id,
                worktree_task_id: wt,
                repo: Some("fe".into()),
                mode: GitMode::Base,
                since: Some("abc".into()),
            }),
            Request::GitDiff(GitDiffParams {
                project_id,
                worktree_task_id: wt,
                repo: None,
                path: "src/a.rs".into(),
                mode: GitMode::Working,
                staged: true,
                commit: Some("abc".into()),
                since: None,
            }),
            Request::GitViewed(GitStatusParams {
                project_id,
                worktree_task_id: wt,
                repo: Some("fe".into()),
                mode: GitMode::Working,
                since: None,
            }),
            Request::GitSetViewed(GitSetViewedParams {
                diff: GitDiffParams {
                    project_id,
                    worktree_task_id: wt,
                    repo: None,
                    path: "src/a.rs".into(),
                    mode: GitMode::Base,
                    staged: false,
                    commit: None,
                    since: Some("abc".into()),
                },
                viewed: true,
            }),
            Request::GitStage(GitStageParams {
                project_id,
                worktree_task_id: wt,
                repo: None,
                paths: vec!["a".into()],
                hunk: None,
            }),
            Request::GitUnstage(GitStageParams {
                project_id,
                worktree_task_id: None,
                repo: None,
                paths: vec![],
                hunk: Some(HunkTarget {
                    path: "a".into(),
                    hunk: hunk(),
                }),
            }),
            Request::GitDiscard(GitDiscardParams {
                project_id,
                worktree_task_id: wt,
                repo: None,
                paths: vec!["a".into()],
                hunk: None,
                confirm: true,
            }),
            Request::GitCommit(GitCommitParams {
                project_id,
                worktree_task_id: wt,
                repo: None,
                message: "feat: x\n\nbody".into(),
            }),
            Request::GitLog(GitLogParams {
                project_id,
                worktree_task_id: wt,
                repo: None,
                limit: 10,
                path: Some("a".into()),
            }),
            Request::GitShow(GitShowParams {
                project_id,
                worktree_task_id: wt,
                repo: None,
                commit: "abc".into(),
            }),
            Request::GitRepos(ProjectRef { project_id }),
            Request::GitBranches(GitBranchesParams {
                project_id,
                worktree_task_id: wt,
                repo: Some("fe".into()),
            }),
            Request::GitCheckout(GitCheckoutParams {
                project_id,
                worktree_task_id: None,
                repo: None,
                branch: "origin/feature-x".into(),
            }),
            Request::GitSetBase(GitSetBaseParams {
                project_id,
                base_ref: Some("develop".into()),
            }),
            Request::GitFetch(GitRemoteParams {
                project_id,
                worktree_task_id: wt,
                repo: None,
            }),
            Request::GitPush(GitRemoteParams {
                project_id,
                worktree_task_id: None,
                repo: None,
            }),
            Request::FsList(FsListParams {
                project_id,
                worktree_task_id: wt,
                dir: "src".into(),
                show_ignored: true,
            }),
            Request::FsRead(FsReadParams {
                project_id,
                worktree_task_id: wt,
                path: "src/a.rs".into(),
                index_text: true,
            }),
            Request::FsReadBytes(FsReadBytesParams {
                project_id,
                worktree_task_id: wt,
                path: "img/a.png".into(),
                offset: 8,
                len: 16,
            }),
            Request::FsWrite(FsWriteParams {
                project_id,
                worktree_task_id: wt,
                path: "src/a.rs".into(),
                content: "fn a() {}\n".into(),
                expected_hash: "0123456789abcdef".into(),
            }),
            Request::FsFind(FsFindParams {
                project_id,
                worktree_task_id: wt,
                query: "mai".into(),
                limit: 20,
            }),
            Request::FsSearch(FsSearchParams {
                project_id,
                worktree_task_id: wt,
                query: "needle".into(),
                regex: true,
                limit: 200,
            }),
            Request::AiGenerate(AiGenerateParams {
                generation_id: sid(),
                project_id: Some(project_id),
                worktree_task_id: wt,
                repo: None,
                agent_profile: Some("claude".into()),
                kind: AiKind::EnhancePrompt,
                input: "fix it".into(),
                web: false,
            }),
        ];
        let methods = [
            "git.status",
            "git.diff",
            "git.viewed",
            "git.set_viewed",
            "git.stage",
            "git.unstage",
            "git.discard",
            "git.commit",
            "git.log",
            "git.show",
            "git.repos",
            "git.branches",
            "git.checkout",
            "git.set_base",
            "git.fetch",
            "git.push",
            "fs.list",
            "fs.read",
            "fs.read_bytes",
            "fs.write",
            "fs.find",
            "fs.search",
            "ai.generate",
        ];
        assert_eq!(requests.len(), methods.len());
        for (id, (request, method)) in requests.into_iter().zip(methods).enumerate() {
            let value = round_trip(&Message::Request {
                id: id as u64,
                request,
            });
            assert_eq!(value["method"], method);
        }
    }

    #[test]
    fn set_viewed_flattens_the_diff_params_and_a_viewed_file_defaults_to_the_unstaged_side() {
        let id = sid().to_string();
        let set: GitSetViewedParams =
            serde_json::from_value(json!({"project_id": id, "path": "a", "viewed": true})).unwrap();
        assert_eq!(
            (
                set.diff.path.as_str(),
                set.diff.mode,
                set.diff.staged,
                set.viewed
            ),
            ("a", GitMode::Working, false, true)
        );
        assert_eq!(serde_json::to_value(&set).unwrap()["path"], "a");
        let file: ViewedFile = serde_json::from_value(json!({"path": "a"})).unwrap();
        assert!(!file.staged);
    }

    #[test]
    fn optional_params_default_when_missing() {
        let id = sid().to_string();
        let status: GitStatusParams = serde_json::from_value(json!({"project_id": id})).unwrap();
        assert_eq!(
            (status.mode, status.worktree_task_id),
            (GitMode::Working, None)
        );
        let diff: GitDiffParams =
            serde_json::from_value(json!({"project_id": id, "path": "a"})).unwrap();
        assert_eq!(
            (diff.mode, diff.staged, diff.commit),
            (GitMode::Working, false, None)
        );
        let discard: GitDiscardParams =
            serde_json::from_value(json!({"project_id": id, "paths": ["a"]})).unwrap();
        assert!(!discard.confirm);
        let log: GitLogParams = serde_json::from_value(json!({"project_id": id})).unwrap();
        assert_eq!((log.limit, log.path), (50, None));
        let stage: GitStageParams = serde_json::from_value(json!({"project_id": id})).unwrap();
        assert_eq!((stage.paths.len(), stage.hunk), (0, None));
        let list: FsListParams = serde_json::from_value(json!({"project_id": id})).unwrap();
        assert_eq!((list.dir.as_str(), list.show_ignored), ("", false));
        let find: FsFindParams =
            serde_json::from_value(json!({"project_id": id, "query": "x"})).unwrap();
        assert_eq!(find.limit, 50);
        // `null` and a missing base both mean auto-detect.
        let auto: GitSetBaseParams =
            serde_json::from_value(json!({"project_id": id, "base_ref": null})).unwrap();
        assert_eq!(auto.base_ref, None);
        let missing: GitSetBaseParams = serde_json::from_value(json!({"project_id": id})).unwrap();
        assert_eq!(missing, auto);
    }

    #[test]
    fn a_discard_may_name_one_hunk() {
        let id = sid().to_string();
        // The old shape still reads: no hunk.
        let plain: GitDiscardParams =
            serde_json::from_value(json!({"project_id": id, "paths": ["a"], "confirm": true}))
                .unwrap();
        assert_eq!(plain.hunk, None);
        let params = GitDiscardParams {
            project_id: sid(),
            worktree_task_id: None,
            repo: None,
            paths: vec![],
            hunk: Some(HunkTarget {
                path: "a".into(),
                hunk: hunk(),
            }),
            confirm: true,
        };
        let wire = serde_json::to_value(&params).unwrap();
        assert_eq!(wire["hunk"]["path"], "a");
        assert_eq!(
            serde_json::from_value::<GitDiscardParams>(wire).unwrap(),
            params
        );
        let value = round_trip(&Message::Request {
            id: 1,
            request: Request::GitDiscard(params),
        });
        assert_eq!(value["method"], "git.discard");
    }

    #[test]
    fn palette_requests_default_and_keep_their_wire_shapes() {
        let id = sid().to_string();
        let branches: GitBranchesParams =
            serde_json::from_value(json!({"project_id": id})).unwrap();
        assert_eq!((branches.worktree_task_id, branches.repo), (None, None));
        let checkout: GitCheckoutParams =
            serde_json::from_value(json!({"project_id": id, "branch": "main"})).unwrap();
        assert_eq!((checkout.repo, checkout.branch.as_str()), (None, "main"));
        let search: FsSearchParams =
            serde_json::from_value(json!({"project_id": id, "query": "x"})).unwrap();
        assert_eq!(
            (search.regex, search.limit, search.worktree_task_id),
            (false, 200, None)
        );

        let result = FsSearchResult {
            hits: vec![SearchHit {
                path: "src/a.rs".into(),
                line: 3,
                preview: "let x = 1;".into(),
                ranges: vec![(4, 5)],
            }],
            truncated: true,
        };
        assert_eq!(
            serde_json::to_value(&result).unwrap(),
            json!({
                "hits": [{"path": "src/a.rs", "line": 3, "preview": "let x = 1;", "ranges": [[4, 5]]}],
                "truncated": true
            })
        );
        let branch = Branch {
            name: "origin/x".into(),
            remote: true,
            current: false,
            upstream: None,
            last_commit_at: 1_700_000_000_000,
            subject: "fix".into(),
        };
        let back: Branch = serde_json::from_value(serde_json::to_value(&branch).unwrap()).unwrap();
        assert_eq!(back, branch);
    }

    #[test]
    fn results_and_event_wire_shapes() {
        let status = GitStatus {
            branch: Some("feature".into()),
            head: Some("abc".into()),
            upstream: Some("origin/feature".into()),
            ahead: 2,
            behind: 1,
            base_ref: Some("origin/main".into()),
            base_auto: true,
            merge_base: None,
            staged: vec![ChangedFile {
                path: "new.rs".into(),
                old_path: Some("old.rs".into()),
                kind: ChangeKind::Renamed,
                added: Some(3),
                removed: Some(1),
            }],
            unstaged: vec![],
            untracked: vec![ChangedFile {
                path: "x.bin".into(),
                old_path: None,
                kind: ChangeKind::Untracked,
                added: None,
                removed: None,
            }],
            against_base: vec![],
        };
        let value = serde_json::to_value(&status).unwrap();
        assert_eq!(value["staged"][0]["kind"], "renamed");
        assert_eq!(value["untracked"][0]["kind"], "untracked");
        let decoded: GitStatus = Outcome::ok(&status).unwrap().into_result().unwrap();
        assert_eq!(decoded, status);

        let diff = FileDiff {
            path: "a.rs".into(),
            added: 1,
            removed: 1,
            hunks: vec![hunk()],
            ..FileDiff::default()
        };
        let value = serde_json::to_value(&diff).unwrap();
        assert_eq!(value["hunks"][0]["lines"][1]["kind"], "del");
        assert_eq!(value["hunks"][0]["lines"][1]["new_line"], json!(null));
        let decoded: FileDiff = Outcome::ok(&diff).unwrap().into_result().unwrap();
        assert_eq!(decoded, diff);

        let detail = CommitDetail {
            commit: Commit {
                hash: "abc".into(),
                parents: vec!["def".into()],
                author_name: "A".into(),
                author_email: "a@example.com".into(),
                authored_at: 1,
                summary: "feat: x".into(),
                body: String::new(),
            },
            files: status.staged.clone(),
        };
        let decoded: CommitDetail = Outcome::ok(&detail).unwrap().into_result().unwrap();
        assert_eq!(decoded, detail);

        let content = FsContent {
            path: "a.png".into(),
            content: None,
            size: 10,
            binary: true,
            too_large: false,
            language: None,
            hash: None,
            index_text: None,
        };
        let decoded: FsContent = Outcome::ok(&content).unwrap().into_result().unwrap();
        assert_eq!(decoded, content);
        // A v26 daemon's answer has no hash: the file shows, but it cannot be saved.
        let old: FsContent = serde_json::from_value(json!({
            "path": "a", "content": "x", "size": 1, "binary": false, "too_large": false,
            "language": null
        }))
        .unwrap();
        assert_eq!(old.hash, None);
        assert_eq!(old.index_text, None);
        let written = FsWritten {
            saved: false,
            hash: "abc".into(),
        };
        let decoded: FsWritten = Outcome::ok(&written).unwrap().into_result().unwrap();
        assert_eq!(decoded, written);
        let entry: FsEntry =
            serde_json::from_value(json!({"name": "src", "path": "src", "is_dir": true})).unwrap();
        assert_eq!(
            (entry.ignored, entry.marker, entry.has_changes),
            (false, None, false)
        );

        let changed = round_trip(&Message::Event(Event::GitChanged(GitChangedEvent {
            project_id: sid(),
            worktree_task_id: None,
            files: true,
        })));
        assert_eq!(changed["event"], "git.changed");
        assert_eq!(changed["data"]["project_id"], sid().to_string());
        assert_eq!(changed["data"]["worktree_task_id"], json!(null));

        let generated = round_trip(&Message::Event(Event::AiGenerated(AiGeneratedEvent {
            generation_id: sid(),
            project_id: None,
            text: Some("feat: x".into()),
            error: None,
        })));
        assert_eq!(generated["event"], "ai.generated");
        let params: AiGenerateParams = serde_json::from_value(json!({
            "generation_id": sid().to_string(),
            "project_id": sid().to_string(),
            "kind": "commit_message",
        }))
        .unwrap();
        assert_eq!(
            (params.worktree_task_id, params.agent_profile, params.input),
            (None, None, String::new())
        );
        // A question needs no project; `web` defaults to off.
        let ask: AiGenerateParams = serde_json::from_value(json!({
            "generation_id": sid().to_string(),
            "agent_profile": "claude",
            "kind": "ask",
            "input": "why?",
        }))
        .unwrap();
        assert_eq!(
            (ask.project_id, ask.kind, ask.web),
            (None, AiKind::Ask, false)
        );
    }
}
