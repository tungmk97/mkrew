# 0010 — v2: turn snapshots and task worktrees under principle 5

- Date: 2026-10-06
- Status: accepted
- Milestone: M11, M13

## Context

v2 (SPEC §20) adds per-turn undo (§20C) and opt-in task worktrees (§20E). SPEC §2.5 says Mkrew
never auto-commits, never runs branch-changing git commands on its own and never loses user data.
Both features need git writes that are not a user-triggered stage/commit/push.

## Options

1. Per-turn undo via `git stash create` — touches nothing visible, but skips untracked files and
   stores a stash-shaped commit; restoring is awkward.
2. Per-turn undo via a temporary index (`GIT_INDEX_FILE` + `git add -A` + `git write-tree`) and a
   ref under `refs/mkrew/turns/` — includes untracked (non-ignored) files, leaves the user's index,
   HEAD and branches untouched; only adds objects and a non-branch ref.
3. Copy changed files into `<data>/mkrew/` ourselves — no git needed, but reinvents a content store
   and gets large on big edits.
4. Worktrees: none / always / opt-in per task.

## Decision

Snapshots use option 2: objects + refs outside `refs/heads` are not commits on the user's
branches and change nothing the user sees in `git status`, `git log` or their files. Refs of
sessions ended more than 7 days ago are deleted. Restoring uses a temporary index too and always
goes through a preview + fingerprint + explicit confirmation like `task.undo` (ADR 0005).

Worktrees are opt-in per task (§1 still says "no forced git worktrees"). `git worktree add -b
mkrew/…` creates a new branch but never switches the user's checkout, so it is not a
"branch-changing command" in the §2.5 sense. Merge back and worktree removal are user actions
with confirmation; merge only runs when both sides are clean and aborts on conflict; branches are
deleted with `-d` only, never `-D`.

## Consequences

- SPEC §2.5 names these two exceptions explicitly.
- Screen-detected turn starts (no hook) may snapshot after the agent's first edit; restore then
  misses those edits. Hook-driven agents (Claude Code) wait for the snapshot before the hook
  returns. Documented in §20C.1.
- Snapshot cost on huge repos is bounded by a perf criterion (< 300 ms on 10,000 files, M11);
  if it fails, the fix is to skip snapshots above a size limit, recorded in HUMAN_CHECKS.
- Real-git tests must assert HEAD, current branch, index and untouched files are unchanged.

## Update 2026-10-07 (M13) — the exact git writes for task worktrees

- `git worktree add --quiet -b mkrew/<slug>-<last 8 chars of the task id> <data>/worktrees/<project_id>/<task_id> HEAD`
  (`<data>` = the `…/mkrew` data dir), run from the project folder: adds one branch and one
  linked worktree; the user's HEAD, branch, index and files are untouched (real-git test in
  `crates/mkrew-daemon/src/worktree.rs`).
- `.worktreeinclude` copies are plain file copies into the new worktree, not git writes; only
  the read-only `git check-ignore` decides which entries qualify. Entries must be relative paths
  inside the repo (no `..`, not absolute), exist and be ignored, else they are skipped with a
  warning. A failure after `worktree add` keeps the worktree and only skips copies.
- Merge back and removal (T13.5): `git merge --no-ff --no-edit <branch>` and on conflict
  `git merge --abort`, in the main checkout; `git worktree remove` (never `--force`) and
  `git branch -d` (never `-D`). A worktree folder deleted by hand is forgotten with
  `git worktree prune` (only drops git's records of folders that no longer exist) before
  `branch -d`. "Clean" for a merge = no staged/unstaged changes anywhere in the user's
  checkout (untracked files allowed: git itself refuses a merge that would overwrite one) and
  none, untracked included, in the worktree (they would not be merged).
- Run (T13.3): the session's `cwd` is the project's folder inside the worktree (the worktree
  root when the project is the repo root; the same subfolder otherwise), so a project that is a
  repo subfolder sees the same layout. A worktree task whose project is not in a git repo runs in
  the project folder like any task (first output line says so). Undo of a worktree task and turn
  restore only ever write inside the worktree (turn restore is refused for worktree tasks until
  T13.4), never the user's checkout.

## Update 2026-12-27 (ADR 0139): the git writes for pull requests

- `git fetch --quiet --no-tags --no-write-fetch-head` with `--no-auto-gc`, `--no-recurse-submodules` and an empty `--refmap=` (no `gc`, no remote-tracking ref moves), of the pull request's head (`refs/pull/<n>/head` or `refs/merge-requests/<n>/head`) into `refs/mkrew/pr/<account id>-<path hash>/<n>/head`.
  The target branch goes into `base` beside it while the base commit is missing.
  HEAD, branches, remote-tracking refs, tags, the index, files and `FETCH_HEAD` stay (real-git test in `crates/mkrew-daemon/src/git.rs`).
  These refs are deleted when the pull request leaves the cache or its account is removed.
- Checkout runs `git worktree add -b mkrew/<…>` with the pull request's head as the start point, only when the user asks.
  It runs the repository's hooks and filters like any task worktree, on the files of the pull request.
- A checkout that fails takes back what it made: its folder, and its new branch with `git update-ref -d` at the commit it was made at.
  This is the one deletion of a branch that does not use `-d`, and it cannot drop a commit of the user.
