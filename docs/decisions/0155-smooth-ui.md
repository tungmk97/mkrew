# 0155 - Smoother typing, scrolling and waiting

- Date: 2027-01-01
- Status: accepted (amends ADR 0015, 0114, 0118 and 0141; SPEC §7, §8, §10, §11, §13, §15)
- Spec: `docs/superpowers/specs/2027-01-01-smooth-ui-design.md`
- Protocol: none. Migration: none.

## Context

A review of v0.16.0 found stutter, lost text and repeated work.
One slow request of a client held back its next ones, keys included, because the daemon answered them one at a time.
The 500 ms status tick, each composer key and each `git.changed` redrew more than they changed.

## Decision

### The daemon answers slow requests beside the read loop

- Git, transcript, log, document, find, slash and port reads run as jobs (`server/slow.rs`).
  Input, attach, resize and edits stay on the loop, in order.
- A client's git writes keep their order.
  A fetch or a push waits for the earlier writes and holds back no later one: a push gives up its place once it has read the branch and its upstream.
  It pushes by branch name, so `pre-push` hooks and `push.recurseSubmodules` work.
- At most four git reads of one connection run at once, and callers of `fs.find` share one folder walk.
- A watch is registered on the loop, so a late job never brings back a watch that was released.

### The UI redraws only what changed

- `ChromeTick` is observed by the window roots and the sidebar, not by panes. The running arc and the meeting clock of the title bar use it.
- `redraw::tick_redraw` is the one pure decision of the status tick. A new reason for a redraw gets a field there.
- A key that only changes a composer's draft notifies that session's panes.
- The right panel is a cached view, one per window, like the sidebar.
- A frame of omp without ops redraws nothing.
- A cached view made during a frame renders once more after it (`shell/cached_view.rs`).
  GPUI left such a view out of what it tracks, so after the next reused frame its `notify` did nothing until a focus change.
  Seen on the right panel; the sidebar and the panes had the same cause.

### Reads that repeat

- The title bar's git summary runs at most once per 2 s per workspace, at once after the user's own git action, and takes the Git view's answer where both read the same.
- `session.files` is no longer read with every status.
- The store uses `synchronous=NORMAL`, raw hook events are not stored, and the daily backup has its own connection.
- Found transcripts are remembered, and a `set` of omp that changes nothing is not forwarded, except on nodes where a repeated value has a meaning.

### Nothing typed or shown is lost

- A diff keeps its top row while its file changes, in the same section and repository only.
- Broadcast, Ask AI, Run setup, the schedule and the database dialogs stay open over a reconnect. Peek keeps a draft per session. Both live in memory only.
- A resize is not activity: for two scan gaps the screen only sets the baseline, then one scan classifies the settled screen.

### Long views

- The Markdown Split page is built 300 ms after the last key; a save, a mode or tab switch and a task box build it at once. It follows the source again when a late page lands.
- Chat is a virtual list, one item per turn. Measured with 50 long turns (release build, hidden desktop, time from the start of the Chat render to the paint after its last turn): a scroll step took 184 ms median (275 ms worst) with every turn drawn, over the 16 ms frame; the list takes 8 ms median (13 ms worst), and opening the pane fell from 227 ms to 26 ms.
  Tab's order comes from the model, so it reaches turns that are not drawn and scrolls to them. A turn with a focused control stays drawn.
- The Board's Done column draws the 30 cards that changed last, in board order, then "Show all (N)".
  The choice is one for all workspaces and lasts until the app restarts.

## Measured against v0.16.0

`tests/measure.rs`, release builds on one Windows PC, hidden desktop, two alternating runs each, UI CPU as a share of one core over 10 s:

| Scenario | v0.16.0 | This change |
|---|---|---|
| Six panes in two windows, one working agent, right panel open | 8.9%, 9.2% | 7.5%, 7.3% |
| Six omp panes, three working | 7.5%, 9.8% | 9.7%, 8.7% |
| Omp transcript of 2,000 rows beside a printing pane | 4.7%, 6.4% | 6.1%, 6.4% |
| Six idle sessions | 2.0%, 2.3% | 1.4%, 2.2% |

Only the first row shows a difference larger than the noise.
Memory did not change (UI 86 to 90 MiB, daemon 23 to 25 MiB).
The first frame took 1.4 s in both warm runs, over its budget in both versions.
The Chat numbers above were taken before its last fixes (`93118c58` and later) and not repeated.
The latency of a key during a slow git request has tests for the order of replies, not a time.

## Options not taken

- One connection per kind of request: ordering between them would need a protocol.
- Splitting `Shell` into entities: the right end state, too large for this change.
- Pushing by commit id: it breaks submodules that are pushed on demand.
- Changing the 16 ms pacing of the terminal path: it needs its own measurements.

## Consequences

- Code that draws something new from the clock must name its reason in `tick_redraw`, or it stands still.
- A new view embedded with `.cached` must call `cached_view::track` in its `new`.
- A power cut can lose the last commits of the database, never its consistency.
- Work that starts right after a resize shows as `working` up to 500 ms late.
- A hidden `git.fetch` no longer delays a commit, so both can run at once.
- Restarting run commands, relaunching a session, and creating, removing or merging a worktree stay on the read loop, as before.
  Keys typed in other panes can wait up to 10 s while one of them runs. Moving a restart would let a later Stop overtake it.
