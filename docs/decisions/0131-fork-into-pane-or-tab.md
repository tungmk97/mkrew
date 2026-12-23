# 0131 - Fork an omp conversation into a pane or tab

- Date: 2026-12-23
- Status: accepted (SPEC §6, §7, §9)
- Protocol: 68 (`session.fork`, `session.forked`). Migration: none.

## Context

omp has `/fork pane`, `/fork window` and `/fork tab`, but opens them only in the terminals it knows (tmux, Zellij, Herdr, CMUX, Orca, Tern).
In a Mkrew pane they fail with an error.
The user wants them to open a Mkrew pane or tab with a copy of the conversation.

## Decision

- **The Mkrew extension takes the command.** Its `input` handler, which omp runs before its built-in commands, matches exactly `/fork pane|tab|window`, runs `mk session fork` and reports the command as handled.
  Bare `/fork` stays omp's own fork in place.
  The extension passes the current omp session id, because the last id the hooks reported can be older.
- **The daemon forks and places.** `session.fork` runs the profile's `fork` command as a new session and writes the layout: a split right of the source's pane, or a tab after the source's.
  Then it sends `session.forked`, and the UI focuses the pane.
- **Profile key `fork`.** A template like `resume`.
  An omp profile without the key gets `<command> --fork {session_id}`, so installed profiles work without an edit; a blank value turns it off.
- **A fork is a free session.** It runs in the source's folder, a task's worktree included, but does not belong to the task: its state would move the task's card.

## Consequences

- Both agents work in the same folder and can overwrite each other's edits.
- A fork taken while omp answers can lack the unfinished reply.
- The extension file must be installed again (`mk integration install omp`) and open omp panes restarted.

## Rejected

- Pose as Tern or tmux through the environment: omp would then use the rest of that terminal's interface, which Mkrew does not have.
- Let the UI place the pane: a fork started from the CLI, or while no UI runs, would have no pane.
