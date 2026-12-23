# 0129 - Edits show before the daemon answers

- Date: 2026-12-23
- Status: accepted (SPEC §14)
- Spec: `docs/superpowers/specs/2026-12-23-motion-optimistic-design.md` section 3
- Protocol: none. Migration: none.

## Context

Moving a card, pinning, resolving a comment and staging a file waited for the daemon before the window changed.
Tab, session and workspace drags already showed at once, but a refused one left the wrong order on screen.
A second stage pressed while the first ran was ignored, and a sent prompt stayed in its field, locked, until the daemon answered.

## Decision

- `mkrew_ui::optimistic::Edits` keeps, per edited field, the value the daemon holds and the value shown.
  `Shell::send_edit` is the one way to send such an edit: it writes the value, sends the request, and puts the daemon's value back when it is refused, with a toast.
- Events and fresh lists write the daemon's values into the models; `Shell::reapply_edits` then records them as the values to go back to and shows the pending edits again.
  A lost connection clears the ledger.
- Files move between the Git groups at once and wait in line; hunks do not queue, because their line numbers depend on the change in flight.
  A commit, a generated commit message and a discard wait while a stage runs, or after one failed until the list is read again.
  A diff counts only for the group it was read for, so a discard never confirms on changes nobody saw.
- A sent prompt (composer, Chat, peek, card follow-up) leaves its field at once and comes back, before what was typed since, when the send fails; if that field is gone, it waits in the pane's composer.
- Commit, push, pull, checkout, discard, delete, archive, kill, database writes, file saves and the task dialog still wait: an early success there could hide lost work.

## Options not taken

- Clear the ledger on every list: the lists are read again whenever a session starts, so a pending edit would flash back and could not be undone.
- A copy of each whole entity instead of a field: a refusal would also undo state events that arrived meanwhile.

## Consequences

- A new edit of a field needs an `Edit` variant and an arm in its model's `swap`.
- Replies and events travel separately, so the echo of an older edit can show for a moment after the last reply.
- Changing the Git view's repository or worktree while files wait in line drops the ones not sent yet.
- A conflict warning can disappear when a card is moved out of Running and the move is refused; it returns with the next report.
