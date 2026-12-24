# Motion and optimistic UI - Design

- Date: 2026-12-23
- Status: direction approved in chat (motion level A), accepted; part 1 is ADR 0129, parts 2 and 3 are ADR 0130
- ADR: the next free number when the plan starts (master has 0128, calmer look; the meetings spec also names 0128 and has to move).
- Protocol and migration: none.
- SPEC sections to update with the implementation: §10, §11, §12, §14.

## 1. Goal

The user asked: "Motion maxing, optimistic ui update. Apply them for all screens, views, and flow in my app!"

Success:

- An edit that is safe to undo shows in the next frame, without waiting for the daemon.
- A refused edit goes back to the daemon's value and says why.
- Every screen uses the same short motion when something appears, switches or changes state.
- Nothing moves while nothing changes: idle CPU stays as it is (ADR 0086, ADR 0118).

Motion level A was chosen: every motion is short and ends.
Looping effects (a pulsing working dot, a loading shimmer) are out.

## 2. Facts that shape the design

| Fact | Source | Effect on the design |
|---|---|---|
| An animation frame notifies the view that draws it, and every `PaneView` observes `Shell` | gpui `request_animation_frame`, ADR 0114 | A motion drawn by `Shell` renders every pane for its duration, so it must be short and measured |
| A pane's new width resizes its PTY | `terminal/view.rs` `SessionResize` | Widths never animate: an agent would get a resize per frame |
| A dialog's state is dropped when it closes | `Shell` holds dialogs as `Option` | A closed panel cannot be drawn while it fades out |
| `with_animation` plays each time an element is mounted | gpui `AnimationElement` | Used on list rows as it is, it would play on load and on scrolling |
| `with_spring` starts at its target and moves only when the target changes | gpui `SpringAnimationElement` | Right for toggles: nothing plays on load |
| gpui draws the end state of both under reduce motion | gpui `animation.rs` | No separate code path is needed |
| Tab and session drags show at once, but a failure leaves the wrong order | `reorder.rs`, `sidebar.rs` `drop_row` | The new ledger fixes this |

## 3. Part 1: optimistic edits

### 3.1 The ledger

A new pure module `crates/mkrew-ui/src/optimistic.rs` holds the edits that wait for an answer.
The models (`Sidebar`, `Tabs`, `Board`, schedules, comments) keep holding the value that is shown, so their readers do not change.

For each pending (entity, field) the ledger keeps:

- `confirmed`: the last value the daemon is known to hold;
- `shown`: the value of the latest edit;
- `token`: the number of the latest edit.

Rules:

| Event | Result |
|---|---|
| The user edits | `confirmed` is recorded if no edit was pending; the model shows the new value; the request is sent |
| A daemon event brings the entity while the field is pending | `confirmed` takes the event's value; the model keeps `shown` for that field and takes every other field |
| Success of the latest edit | The entry is dropped; the shown value stays |
| Success of an older edit | `confirmed` takes that edit's value; the screen does not change |
| Failure of the latest edit | The model gets `confirmed` back, the entry is dropped, an error toast says why |
| Failure of an older edit | A toast; the screen does not change |
| The model is loaded again on the same connection | Like an event: the loaded value becomes `confirmed`, `shown` stays |
| The connection closes | The ledger is cleared; the next lists win |
| There is no connection | The edit is not shown; the existing "not connected" message is |

Known limit: replies and events reach the UI on separate paths, so an older echo can arrive after the last reply.
The old value may then show until the next echo, which carries the right one.

### 3.2 Which actions

**Shown at once, undone on failure**

| Area | Actions |
|---|---|
| Board | Move a card |
| Tabs | Rename, pin, reorder |
| Sessions | Rename, pin, color, reorder |
| Workspaces | Pin, color, reorder, run command order, default agent and shell |
| Comments | Resolve, reopen |
| Schedules | Turn on, turn off |
| Git | Stage and unstage of whole files |

Git "Viewed" already works this way and does not change.

A staged file moves to its new group at once.
Quick presses on several files are queued and sent in order; today the second press is ignored while the first runs.
The status is read again when the queue is empty, and on the first failure, which also drops the rest of the queue.
A hunk keeps waiting, because its line numbers depend on the new diff.

**Shown at once as pending**

| Action | Look | On failure |
|---|---|---|
| Send a prompt (composer, Chat, peek) | The field empties; the text shows as a "Sending…" row | The text returns to the field, before anything typed since; the error shows |
| Add or reply to a comment | The comment shows muted with "Sending…" | The draft opens again with its text |
| New tab or session, run a task | The existing starting marks, shown on the press | The mark goes; the error shows |

**Still waits for the daemon**

Commit, push, pull, checkout, discard, delete, archive, close, kill, database writes, file saves and the task dialog (closing it early could lose the typed prompt).
A commit is refused while a stage is running, because it could miss a file.
Showing success early there could hide lost work.
Their button shows its busy state on the press.

### 3.3 Existing code

`Shell::send_edit`, `update_project`, `move_cards`, `set_comment_status` and `set_schedule_enabled` go through the ledger.
Their own apply-on-reply code is removed.
No second way of sending an edit stays.

## 4. Part 2 and 3: motion

### 4.1 Tokens and helpers

`theme::motion` keeps `FAST` (120 ms) and `SLOW` (180 ms) and gains one critically damped spring, `SPRING`, that settles within `SLOW`.
Distances stay at `PANEL_RISE` (4 px).

A new file `shell/motion.rs` holds every helper; `appear` and the `+` row's animation move there:

| Helper | Use |
|---|---|
| `appear`, `enter_left` | A floating panel; one that opens to the right of its button |
| `leave` | A hidden toast, the scrim of a closed dialog: fade out |
| `enter` | The content of a view, tab page or opened section: fade and 4 px slide, keyed by what is shown |
| `arrive` | A row or card that is new: fade in |
| `follow` | A value that follows a state (spring): switch knob, segment highlight, check |

Components never call `with_animation` or `with_spring` themselves, except the voice ring, which follows sound.

`arrive` needs to know what is new.
A small `Arrivals` map records the time an id first came from an event, not from a load, and forgets it after `SLOW`.
Loading a list, scrolling it or filtering it therefore plays nothing.
An optimistic row that gets its real id does not arrive twice.

### 4.2 Where

| Part | Place | Motion |
|---|---|---|
| 2 | Dialogs, palette, pickers, confirmations | `appear`; on close the panel goes at once and a dialog's scrim fades out (a detached window's palette and confirmations close at once) |
| 2 | Menus, popovers | `appear` without scrim; close at once |
| 2 | Toasts | Slide and fade in; fade out |
| 2 | Sidebar, right panel | The width changes in one step; the content enters with `enter` |
| 2 | Workspace, view and panel tab switches, Settings pages | `enter` |
| 2 | Switches, segments, check boxes | The knob follows its state; the lifted segment and the check fade |
| 3 | Board cards | `arrive`; a card that moved column fades in at its new place |
| 3 | Sidebar sessions, Inbox, tabs | `arrive` |
| 3 | Git file rows | `arrive`, also after a stage |
| 3 | Files tree, sidebar workspaces | The rows of an opened folder or workspace use `arrive` together (the trees are flat virtual lists) |
| 3 | Comments, schedules | `arrive` (Jira and History are read again as whole lists: they come in with their view) |
| 3 | Chat | A new message uses `arrive`; streamed text does not |

A terminal tab switch moves nothing inside the terminal: its text must be readable in the first frame.

### 4.3 What never moves

- Terminal and omp surfaces, typed text, carets, scrolling, the database grid, editor and diff lines.
- Pane and panel sizes.
- Anything while the user drags it.

### 4.4 Input during motion

Motion never delays input.
A new panel takes the keyboard in its first frame.
A fading scrim or toast takes no clicks.

## 5. Changes from the chat proposal

- Closing a dialog fades only the scrim, not the panel.
  Fading the panel would need a copy of every dialog's state, and its buttons would show old data.
- The sidebar and right panel do not animate their width, because of the PTY resizes.

## 6. Performance limits

- No frame is requested when no motion runs.
- With six panes open, one of them printing, a view switch adds no frame longer than 16 ms in a release build.
- `measure.rs` `ui_cpu_with_six_omp_panes_two_working` stays under its budget.

## 7. Tests

| What | How |
|---|---|
| Ledger rules of 3.1, one test per row | Unit tests in `optimistic.rs` |
| Two quick edits where the first, the second or both fail | Unit tests |
| Stage queue: order, failure in the middle | Unit tests in `git_view.rs` |
| A prompt that fails while the user types the next one | Unit test in `composer.rs` |
| `Arrivals`: load, event, filter, replaced id | Unit tests |
| `SPRING` settles within `SLOW` without overshoot | Unit test in `theme.rs` |
| How it looks, dark and light, with Windows "Animation effects" on and off | `docs/HUMAN_CHECKS.md` |

No test calls a real agent or the network.
The implementation needs `cargo clippy` and `cargo test -p mkrew-ui`: reading code is not enough evidence for the ledger.
It never needs a release build or an installer, except the measurements of section 6, which the user can run.

## 8. Delivery

Three plans, each merged on its own:

1. Optimistic edits (section 3).
2. Motion helpers, app frame, overlays and controls.
3. Motion of each screen's rows and cards.

Part 1 comes first because it changes how the app feels the most and does not depend on motion.
Part 3 depends on part 2 for its helpers and on part 1 for rows that show before the daemon answers.
