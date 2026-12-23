# Optimistic edits Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: use superpowers:executing-plans (the user chose native execution). Steps use checkbox (`- [ ]`) syntax.

**Goal:** Show every safe edit in the next frame, and put the daemon's value back when it refuses.

**Architecture:** A pure ledger (`optimistic.rs`) remembers, per edited field, what the daemon holds and what is shown.
Each model gets one `swap(Edit)` that writes a field and returns the old value.
`Shell::send_edit` is the only way to send such an edit.
Git staging and prompt sending have their own small state, because they move files and text, not fields.

**Tech Stack:** Rust, gpui-pre 0.3.7, `mkrew-protocol`. No new dependency.

**Spec:** `docs/superpowers/specs/2026-12-23-motion-optimistic-design.md` section 3 (part 1 of 3).

## Global Constraints

- No protocol change, no migration, no daemon change.
- No release build and no installer.
- Checks: `cargo fmt --all -- --check`, `cargo clippy -p mkrew-ui --all-targets -- -D warnings`, `cargo test -p mkrew-ui --lib --bins -j 2`, with `CARGO_TARGET_DIR` set to the main checkout's `target` and `INSTA_UPDATE=no`.
- Stop when drive C has less than 15 GB free.
- No em dash in new text. No test calls a real agent or the network.

## Decisions taken while planning

| Spec says | Plan does | Why |
|---|---|---|
| The ledger is cleared when a model is loaded again | It is applied again over the loaded values; only a lost connection clears it | The lists are read again whenever a session starts, so clearing would flash the old value and lose the undo |
| "Change a task's fields" shows at once | The task dialog keeps waiting with its text | Closing it early would lose the typed prompt when the save fails |
| Rename a workspace | Nothing | The app has no such action |
| Nothing about commit | Commit is refused while a stage is running | The daemon could commit before the last file is staged |

## Review Focus

1. Two quick edits of one field where the first fails, the second fails, or both do.
2. `project.list` and `session.list` answers that arrive while an edit is pending.
3. A prompt that fails after the user typed the next one, or closed the peek or the card field.
4. A stage that fails in the middle of a queue, and a `git.status` that was asked for before the last stage landed.
5. A pending edit of an entity that is deleted meanwhile.

---

### Task 1: The ledger and the models' swap

**Files:**
- Create: `crates/mkrew-ui/src/optimistic.rs`
- Modify: `crates/mkrew-ui/src/lib.rs`, `sidebar.rs`, `tabs.rs`, `board.rs`, `comments.rs`, `schedules.rs` and the tests of `sidebar`, `tabs`

**Interfaces:**
- Produces: `Edit`, `Edit::of_project(&ProjectUpdateParams) -> Vec<Edit>`, `Edits::{begin(before, shown) -> u64, answered(token, &Edit, ok) -> Option<Edit>, reapply(impl FnMut(Edit) -> Option<Edit>), clear()}`.
- Produces: `swap(&mut self, edit: Edit) -> Option<Edit>` on `Sidebar`, `Tabs`, `Board`, `Comments`, `SchedulesView`; `None` = the entity is not there.
- Changes: `Tabs::{move_tab, move_tab_before, move_active}` take `&self` and only compute the params.
- Removes: `Sidebar::{set_title, set_color, set_position, set_project_position}`.

- [ ] **Step 1:** Create `optimistic.rs` with its tests

```rust
//! Edits shown before the daemon answers (SPEC §14). Every edited field remembers what the
//! daemon holds, so a refusal puts it back. Pure: the models write the values (`swap`), the
//! shell sends the requests (`Shell::send_edit`).

use std::mem::{Discriminant, discriminant};

use mkrew_protocol::{CommentId, CommentStatus, ProjectUpdateParams, RunCommand, TaskStatus};
use ulid::Ulid;

/// One field of one entity and a value for it.
#[derive(Debug, Clone, PartialEq)]
pub enum Edit {
    SessionTitle(Ulid, Option<String>),
    SessionPinned(Ulid, bool),
    SessionColor(Ulid, Option<String>),
    SessionPosition(Ulid, f64),
    TabTitle(Ulid, String),
    TabPinned(Ulid, bool),
    TabPosition(Ulid, f64),
    /// A card's column and its place there.
    TaskPlace(Ulid, TaskStatus, f64),
    ProjectAgent(Ulid, Option<String>),
    ProjectShell(Ulid, Option<String>),
    ProjectCommands(Ulid, Vec<RunCommand>),
    ProjectColor(Ulid, Option<String>),
    ProjectPinned(Ulid, bool),
    ProjectPosition(Ulid, i64),
    CommentStatus(CommentId, CommentStatus),
    ScheduleEnabled(Ulid, bool),
}

impl Edit {
    /// The fields a `project.update` changes that the window shows.
    pub fn of_project(params: &ProjectUpdateParams) -> Vec<Edit> {
        let id = params.project_id;
        let agent = params.default_agent.clone();
        let shell = params.default_shell.clone();
        let commands = params.run_commands.clone();
        let color = params.color.clone();
        [
            agent.map(|agent| Edit::ProjectAgent(id, agent)),
            shell.map(|shell| Edit::ProjectShell(id, shell)),
            commands.map(|commands| Edit::ProjectCommands(id, commands)),
            color.map(|color| Edit::ProjectColor(id, color)),
            params.pinned.map(|pinned| Edit::ProjectPinned(id, pinned)),
            (params.position).map(|position| Edit::ProjectPosition(id, position)),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    /// Which field of which entity it is about.
    fn field(&self) -> (Discriminant<Edit>, Ulid) {
        let id = match self {
            Edit::SessionTitle(id, _)
            | Edit::SessionPinned(id, _)
            | Edit::SessionColor(id, _)
            | Edit::SessionPosition(id, _)
            | Edit::TabTitle(id, _)
            | Edit::TabPinned(id, _)
            | Edit::TabPosition(id, _)
            | Edit::TaskPlace(id, _, _)
            | Edit::ProjectAgent(id, _)
            | Edit::ProjectShell(id, _)
            | Edit::ProjectCommands(id, _)
            | Edit::ProjectColor(id, _)
            | Edit::ProjectPinned(id, _)
            | Edit::ProjectPosition(id, _)
            | Edit::ScheduleEnabled(id, _) => *id,
            Edit::CommentStatus(id, _) => id.0,
        };
        (discriminant(self), id)
    }
}

/// A field with an edit the daemon has not answered.
#[derive(Debug)]
struct Pending {
    /// What the daemon is known to hold.
    confirmed: Edit,
    /// What the window shows: the latest edit.
    shown: Edit,
    /// The latest edit's number.
    token: u64,
}

/// The edits waiting for an answer, at most one entry per field.
#[derive(Debug, Default)]
pub struct Edits {
    last: u64,
    pending: Vec<Pending>,
}

impl Edits {
    /// `shown` was just written over `before`; returns its number, for [`Self::answered`].
    pub fn begin(&mut self, before: Edit, shown: Edit) -> u64 {
        self.last += 1;
        let token = self.last;
        match self.entry(&shown) {
            Some(at) => {
                self.pending[at].shown = shown;
                self.pending[at].token = token;
            }
            None => self.pending.push(Pending {
                confirmed: before,
                shown,
                token,
            }),
        }
        token
    }

    /// The daemon answered edit `token`, which sent `edit`. Returns the value to put back: only
    /// when the latest edit of the field was refused.
    pub fn answered(&mut self, token: u64, edit: &Edit, ok: bool) -> Option<Edit> {
        let at = self.entry(edit)?;
        let latest = self.pending[at].token == token;
        match (latest, ok) {
            (true, true) => {
                self.pending.swap_remove(at);
                None
            }
            (true, false) => Some(self.pending.swap_remove(at).confirmed),
            (false, true) => {
                self.pending[at].confirmed = edit.clone();
                None
            }
            (false, false) => None,
        }
    }

    /// Events or a fresh list wrote the daemon's values into the models: what they wrote over a
    /// pending field is what the daemon holds, and the edit is shown again. `swap` writes a
    /// value and returns the one it replaced, `None` when the entity is gone.
    pub fn reapply(&mut self, mut swap: impl FnMut(Edit) -> Option<Edit>) {
        self.pending
            .retain_mut(|pending| match swap(pending.shown.clone()) {
                None => false,
                Some(held) => {
                    if held != pending.shown {
                        pending.confirmed = held;
                    }
                    true
                }
            });
    }

    /// The connection is gone: its answers no longer matter.
    pub fn clear(&mut self) {
        self.pending.clear();
    }

    fn entry(&self, edit: &Edit) -> Option<usize> {
        let field = edit.field();
        (self.pending.iter()).position(|pending| pending.shown.field() == field)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: Ulid = Ulid(1);

    fn title(text: &str) -> Edit {
        Edit::TabTitle(ID, text.to_owned())
    }

    /// One tab title and the ledger, driven like the shell does.
    struct Window {
        held: Option<Edit>,
        edits: Edits,
    }

    impl Window {
        fn new() -> Self {
            Window {
                held: Some(title("old")),
                edits: Edits::default(),
            }
        }

        fn edit(&mut self, text: &str) -> u64 {
            let before = self.held.replace(title(text)).unwrap();
            self.edits.begin(before, title(text))
        }

        fn answer(&mut self, token: u64, text: &str, ok: bool) {
            if let Some(back) = self.edits.answered(token, &title(text), ok) {
                self.held = Some(back);
            }
        }

        /// The daemon's value arrives (an event or a list).
        fn event(&mut self, text: &str) {
            self.held = Some(title(text));
            let held = &mut self.held;
            self.edits
                .reapply(|edit| held.as_mut().map(|held| std::mem::replace(held, edit)));
        }

        fn shows(&self, text: &str) -> bool {
            self.held == Some(title(text))
        }
    }

    #[test]
    fn a_refused_edit_goes_back_and_an_accepted_one_stays() {
        let mut window = Window::new();
        let token = window.edit("new");
        assert!(window.shows("new"), "before any answer");
        window.answer(token, "new", false);
        assert!(window.shows("old"));

        let token = window.edit("new");
        window.answer(token, "new", true);
        assert!(window.shows("new"));
        window.event("other");
        assert!(window.shows("other"), "nothing is pending any more");
    }

    #[test]
    fn an_event_under_a_pending_edit_is_what_a_refusal_goes_back_to() {
        let mut window = Window::new();
        let token = window.edit("new");
        window.event("renamed by mk");
        assert!(window.shows("new"));
        window.answer(token, "new", false);
        assert!(window.shows("renamed by mk"));
    }

    #[test]
    fn of_two_quick_edits_the_last_accepted_one_is_shown() {
        // First accepted, second refused.
        let mut window = Window::new();
        let (one, two) = (window.edit("one"), window.edit("two"));
        window.answer(one, "one", true);
        assert!(window.shows("two"));
        window.answer(two, "two", false);
        assert!(window.shows("one"));

        // First refused, second accepted.
        let mut window = Window::new();
        let (one, two) = (window.edit("one"), window.edit("two"));
        window.answer(one, "one", false);
        assert!(window.shows("two"));
        window.answer(two, "two", true);
        assert!(window.shows("two"));

        // Both refused.
        let mut window = Window::new();
        let (one, two) = (window.edit("one"), window.edit("two"));
        window.answer(one, "one", false);
        window.answer(two, "two", false);
        assert!(window.shows("old"));
    }

    #[test]
    fn the_echo_of_an_older_edit_does_not_show() {
        let mut window = Window::new();
        window.edit("one");
        let two = window.edit("two");
        window.event("one");
        assert!(window.shows("two"));
        window.answer(two, "two", false);
        assert!(window.shows("one"));
    }

    #[test]
    fn a_gone_entity_or_connection_forgets_the_edit() {
        let mut window = Window::new();
        let token = window.edit("new");
        window.held = None;
        window.edits.reapply(|_| None);
        window.answer(token, "new", false);
        assert_eq!(window.held, None);

        let mut window = Window::new();
        let token = window.edit("new");
        window.edits.clear();
        window.answer(token, "new", false);
        assert!(window.shows("new"), "the next list decides");
    }

    #[test]
    fn fields_and_entities_are_independent() {
        let mut edits = Edits::default();
        let pin = edits.begin(Edit::TabPinned(ID, false), Edit::TabPinned(ID, true));
        edits.begin(title("old"), title("new"));
        edits.begin(
            Edit::TabPinned(Ulid(2), false),
            Edit::TabPinned(Ulid(2), true),
        );
        assert_eq!(
            edits.answered(pin, &Edit::TabPinned(ID, true), false),
            Some(Edit::TabPinned(ID, false))
        );
        assert_eq!(edits.pending.len(), 2);
    }

    #[test]
    fn a_project_update_edits_only_the_fields_it_names() {
        let params = crate::workspace_menu::set_color(ID, None);
        assert_eq!(Edit::of_project(&params), [Edit::ProjectColor(ID, None)]);
        let params = crate::workspace_menu::set_position(ID, 3);
        assert_eq!(Edit::of_project(&params), [Edit::ProjectPosition(ID, 3)]);
    }
}
```

- [ ] **Step 2:** Add `pub mod optimistic;` to `lib.rs` (alphabetical)

- [ ] **Step 3:** The `swap` functions

`sidebar.rs`, instead of the four setters:

```rust
    /// Writes the value of a session's or workspace's field and returns the one it replaced;
    /// `None` = not listed (or not a field of either).
    pub fn swap(&mut self, edit: Edit) -> Option<Edit> {
        let mut session = |id: Ulid| self.sessions.iter_mut().find(|s| s.id == id);
        match edit {
            Edit::SessionTitle(id, title) => {
                let held = replace(&mut session(id)?.title, title);
                return Some(Edit::SessionTitle(id, held));
            }
            Edit::SessionPinned(id, pinned) => {
                let held = replace(&mut session(id)?.pinned, pinned);
                return Some(Edit::SessionPinned(id, held));
            }
            Edit::SessionColor(id, color) => {
                let held = replace(&mut session(id)?.color, color);
                return Some(Edit::SessionColor(id, held));
            }
            Edit::SessionPosition(id, position) => {
                let held = replace(&mut session(id)?.position, position);
                return Some(Edit::SessionPosition(id, held));
            }
            _ => {}
        }
        let mut project = |id: Ulid| self.projects.iter_mut().find(|p| p.id == id);
        let held = match edit {
            Edit::ProjectAgent(id, agent) => {
                Edit::ProjectAgent(id, replace(&mut project(id)?.default_agent, agent))
            }
            Edit::ProjectShell(id, shell) => {
                Edit::ProjectShell(id, replace(&mut project(id)?.default_shell, shell))
            }
            Edit::ProjectCommands(id, commands) => {
                Edit::ProjectCommands(id, replace(&mut project(id)?.run_commands, commands))
            }
            Edit::ProjectColor(id, color) => {
                Edit::ProjectColor(id, replace(&mut project(id)?.color, color))
            }
            Edit::ProjectPinned(id, pinned) => {
                Edit::ProjectPinned(id, replace(&mut project(id)?.pinned, pinned))
            }
            Edit::ProjectPosition(id, position) => {
                Edit::ProjectPosition(id, replace(&mut project(id)?.position, position))
            }
            _ => return None,
        };
        self.sort_projects();
        Some(held)
    }
```

`tabs.rs`, after `write_failed`:

```rust
    /// Writes the value of a tab's field and returns the one it replaced; `None` = not a tab of
    /// this workspace (or not a tab field).
    pub fn swap(&mut self, edit: Edit) -> Option<Edit> {
        let held = match edit {
            Edit::TabTitle(id, title) => {
                Edit::TabTitle(id, replace(&mut self.tab_mut(id)?.title, title))
            }
            Edit::TabPinned(id, pinned) => {
                Edit::TabPinned(id, replace(&mut self.tab_mut(id)?.pinned, pinned))
            }
            Edit::TabPosition(id, position) => {
                Edit::TabPosition(id, replace(&mut self.tab_mut(id)?.position, position))
            }
            _ => return None,
        };
        self.sort();
        Some(held)
    }
```

`board.rs`, after `apply`:

```rust
    /// Moves a card and returns the place it had; `None` = no such card.
    pub fn swap(&mut self, edit: Edit) -> Option<Edit> {
        let Edit::TaskPlace(id, status, position) = edit else {
            return None;
        };
        let task = self.tasks.iter_mut().find(|task| task.id == id)?;
        Some(Edit::TaskPlace(
            id,
            replace(&mut task.status, status),
            replace(&mut task.position, position),
        ))
    }
```

`comments.rs`, after `apply`:

```rust
    /// Writes a listed comment's status and returns the one it had; `None` = not listed here.
    pub fn swap(&mut self, edit: Edit) -> Option<Edit> {
        let (Edit::CommentStatus(id, status), List::Loaded(comments)) = (edit, &mut self.list)
        else {
            return None;
        };
        let comment = comments.iter_mut().find(|comment| comment.id == id)?;
        let held = std::mem::replace(&mut comment.status, status);
        Some(Edit::CommentStatus(id, held))
    }
```

`schedules.rs`, after `toggle_expanded`:

```rust
    /// Turns a listed schedule on or off and returns what it was; `None` = not listed here.
    pub fn swap(&mut self, edit: Edit) -> Option<Edit> {
        let (Edit::ScheduleEnabled(id, enabled), Some(Ok(list))) = (edit, &mut self.list) else {
            return None;
        };
        let schedule = list.iter_mut().find(|schedule| schedule.id == id)?;
        let held = std::mem::replace(&mut schedule.enabled, enabled);
        Some(Edit::ScheduleEnabled(id, held))
    }
```

- [ ] **Step 4:** `Tabs::move_tab`, `move_tab_before` and `move_active` take `&self`; `move_tab` ends with `Some(TabMoveParams { tab_id, position })` right after computing `position`, once `tab_id` is known to exist. Their tests write the move with `swap`, as the shell does.

- [ ] **Step 5:** Run the checks. Expected: clippy fails only in `src/shell` (the removed setters), fixed by Task 2. Commit with Task 2.

---

### Task 2: One way to send an edit

**Files:** Modify `main.rs`, `shell/tabs.rs`, `shell/connection.rs`, `shell/sidebar.rs`, `shell/reorder.rs`, `shell/detached_actions.rs`, `shell/board.rs`, `shell/workspace_actions.rs`, `shell/comments.rs`, `shell/schedules.rs`, `shell/workspace.rs`, `comments.rs`

**Interfaces:**
- Consumes: Task 1.
- Produces: `Shell::send_edit(edits: Vec<Edit>, request: Request, failure: &'static str, window, cx)`, `Shell::reapply_edits()`, field `Shell::edits: Edits`.
- Removes: `Comments::error`.

- [ ] **Step 1:** The core, in `shell/tabs.rs`

```rust
    /// Shows `edits` at once and sends `request`, which saves them; a refusal puts the daemon's
    /// values back and toasts after `failure` (SPEC §14).
    pub(crate) fn send_edit(
        &mut self,
        edits: Vec<Edit>,
        request: Request,
        failure: &'static str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        let mut sent = Vec::with_capacity(edits.len());
        for edit in edits {
            // Not listed any more: nothing to show, the daemon decides.
            if let Some(before) = self.swap_edit(edit.clone()) {
                sent.push((self.edits.begin(before, edit.clone()), edit));
            }
        }
        cx.notify();
        let answer = connection.call::<IgnoredAny>(request);
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |shell, cx| {
                for (token, edit) in &sent {
                    if let Some(back) = shell.edits.answered(*token, edit, answer.is_ok()) {
                        shell.swap_edit(back);
                    }
                }
                if let Err(error) = answer {
                    tracing::warn!("{failure}: {error:#}");
                    shell.toast_error(format!("{failure}: {error:#}"), cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Writes `edit` into the model that holds its field; returns the value it replaced.
    fn swap_edit(&mut self, edit: Edit) -> Option<Edit> {
        match edit {
            Edit::TabTitle(..) | Edit::TabPinned(..) | Edit::TabPosition(..) => {
                (self.tabs.values_mut()).find_map(|tabs| tabs.swap(edit.clone()))
            }
            Edit::TaskPlace(..) => self.board.swap(edit),
            Edit::CommentStatus(..) => (self.docs.values_mut())
                .map(|docs| &mut docs.comments)
                .chain(self.git.values_mut().map(|view| &mut view.comments))
                .find_map(|comments| comments.swap(edit.clone())),
            Edit::ScheduleEnabled(..) => {
                (self.schedules.values_mut()).find_map(|view| view.swap(edit.clone()))
            }
            _ => self.sidebar.swap(edit),
        }
    }

    /// Shows the unanswered edits over values the daemon just sent (events, a fresh list).
    pub(crate) fn reapply_edits(&mut self) {
        let mut edits = std::mem::take(&mut self.edits);
        edits.reapply(|edit| self.swap_edit(edit));
        self.edits = edits;
    }
```

- [ ] **Step 2:** `reapply_edits` runs after the event loop of `dispatch`, after `board.load`, after `sidebar.load`, at the end of the early events in `tabs_loaded`, after `comments.listed` and after `view.loaded` of the schedules. `reset_connection_state` calls `self.edits.clear()`.

- [ ] **Step 3:** Every caller passes its `Edit`; the replies' own apply code goes. `move_cards` sends one edit per move and no longer writes `card_error`. `drop_workspace` and `drop_row` no longer write positions themselves. `set_comment_status` sends `Edit::CommentStatus` with `Resolved` or `Open`, and `Comments::error` with its margin line is deleted.

- [ ] **Step 4:** Run the checks, all green, and commit

```bash
git commit -m "feat(ui): show edits at once and undo refused ones"
```

---

### Task 3: Staging files

**Files:** Modify `git_view.rs`, `git_view/tests.rs`, `shell/git.rs`

**Interfaces:**
- Produces: `GitView::begin_stage(&mut self, change: StageRequest) -> Option<StageRequest>` (what to send now), `GitView::staged(&mut self, result) -> (Option<StageRequest>, Requests)` (the next to send, else what to read), `GitView::staging(&self) -> bool`.

- [ ] **Step 1:** Tests in `git_view/tests.rs`, replacing `one_stage_at_a_time_and_failures_are_shown`

```rust
/// The paths listed as staged, unstaged and untracked.
fn listed(view: &GitView) -> [Vec<&str>; 3] {
    let Status::Loaded(status) = &view.status else {
        panic!("not loaded");
    };
    [&status.staged, &status.unstaged, &status.untracked]
        .map(|files| files.iter().map(|file| file.path.as_str()).collect())
}

#[test]
fn staged_files_move_at_once_and_wait_in_line() {
    let mut view = loaded();
    let b = view.file_change(&target(Group::Unstaged, "b.rs")).unwrap();
    let new = view
        .file_change(&target(Group::Untracked, "new.txt"))
        .unwrap();
    view.select(target(Group::Unstaged, "b.rs"));

    assert_eq!(view.begin_stage(b.clone()), Some(b.clone()));
    assert_eq!(listed(&view), [vec!["a.rs", "b.rs"], vec!["a.rs"], vec!["new.txt"]]);
    assert_eq!(view.selected, Some(target(Group::Staged, "b.rs")));
    // The second one shows too, and is sent after the first.
    assert_eq!(view.begin_stage(new.clone()), None);
    assert_eq!(listed(&view), [vec!["a.rs", "b.rs", "new.txt"], vec!["a.rs"], vec![]]);
    assert!(view.staging());

    // A status read between the two still shows both as staged.
    view.begin_status();
    view.status_loaded(Ok(working()));
    assert_eq!(listed(&view), [vec!["a.rs", "b.rs", "new.txt"], vec!["a.rs"], vec![]]);

    assert_eq!(view.staged(Ok(())), (Some(new), Requests::default()));
    let (next, requests) = view.staged(Ok(()));
    assert_eq!(next, None);
    assert!(requests.status && !view.staging());
}

#[test]
fn a_failed_stage_drops_the_line_and_reads_the_truth() {
    let mut view = loaded();
    let b = view.file_change(&target(Group::Unstaged, "b.rs")).unwrap();
    let new = view
        .file_change(&target(Group::Untracked, "new.txt"))
        .unwrap();
    view.select(target(Group::Unstaged, "b.rs"));
    view.begin_stage(b);
    view.begin_stage(new);
    let (next, requests) = view.staged(Err("index.lock exists".into()));
    assert_eq!(next, None);
    assert!(requests.status && !view.staging());
    view.begin_status();
    view.status_loaded(Ok(working()));
    assert_eq!(listed(&view), [vec!["a.rs"], vec!["a.rs", "b.rs"], vec!["new.txt"]]);
    assert_eq!(view.selected, Some(target(Group::Unstaged, "b.rs")));
    assert_eq!(view.stage_error.as_deref(), Some("index.lock exists"));
}

#[test]
fn a_status_asked_for_before_the_last_stage_landed_is_dropped() {
    let mut view = loaded();
    let b = view.file_change(&target(Group::Unstaged, "b.rs")).unwrap();
    view.begin_stage(b);
    view.begin_status();
    view.staged(Ok(()));
    let again = view.status_loaded(Ok(working()));
    assert!(again.status, "asked again");
    assert_eq!(listed(&view)[0], ["a.rs", "b.rs"], "no step back");
}

#[test]
fn unstaging_splits_new_files_from_changed_ones() {
    let mut view = loaded();
    let new = view
        .file_change(&target(Group::Untracked, "new.txt"))
        .unwrap();
    view.begin_stage(new);
    view.staged(Ok(()));
    let all = view.group_change(Group::Staged).unwrap();
    view.begin_stage(all);
    assert_eq!(listed(&view), [vec![], vec!["a.rs", "b.rs"], vec!["new.txt"]]);
}

#[test]
fn a_hunk_waits_for_the_change_in_flight() {
    let mut view = loaded();
    let a = target(Group::Staged, "a.rs");
    view.select(a.clone());
    view.begin_diff();
    view.diff_loaded(&a, Ok(laid_out(vec![hunk(1, 1, 1, 1)])));
    view.key(Key::NextHunk);
    let one = view.stage_key(Stage::Unstage).unwrap();
    assert!(one.params.hunk.is_some());
    assert!(view.begin_stage(one.clone()).is_some());
    assert_eq!(view.stage_key(Stage::Unstage), None, "never the whole file instead");
    assert_eq!(view.begin_stage(one), None);
    assert_eq!(view.staged(Ok(())).0, None, "and it is not queued");
}
```

- [ ] **Step 2:** `git_view.rs`: `staging: bool` becomes `staging: Option<StageRequest>` with `stage_queue: VecDeque<StageRequest>` and `status_outrun: bool`

```rust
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

    /// Whether a stage / unstage is in flight or waiting: a commit now could miss its files.
    pub fn staging(&self) -> bool {
        self.staging.is_some()
    }

    /// The stage / unstage in flight answered. Returns the next one to send, else what to read:
    /// the status and diff, also after a failure (which drops the ones waiting).
    pub fn staged(&mut self, result: Result<(), String>) -> (Option<StageRequest>, Requests) {
        match result {
            Ok(()) => self.staging = self.stage_queue.pop_front(),
            Err(error) => {
                self.staging = None;
                self.stage_queue.clear();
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
```

In `status_loaded`, a status that was outrun is asked for again like one of another mode, the changes in flight are shown over a fresh one, and `stage_error` survives the selection moving back.
`stage_key` returns `None` for a hunk while something is in flight, never the whole file instead.

- [ ] **Step 3:** `shell/git.rs`: `stage_git` begins and calls a new `send_stage`, which sends the next in line on each answer; `commit_git` starts with

```rust
        if self.git_view(project_id).staging() {
            self.toast_info("Still staging. Commit again in a moment.", cx);
            return;
        }
```

- [ ] **Step 4:** Run the checks, all green, and commit

```bash
git commit -m "feat(ui): move staged files at once and queue the next ones"
```

---

### Task 4: Sending text

**Files:** Modify `text_box.rs`, `composer.rs`, `peek.rs`, `follow_up.rs`, `shell/composer.rs`, `shell/peek.rs`, `shell/board.rs`, `shell/comments.rs`

**Interfaces:**
- Produces: `Input::put_back(&mut self, sent: &str, separator: &str)`; `sending: String` beside `busy` on `composer::Draft`, `Peek` and `FollowUp`; `Peek::begin_send(draft: bool)`, `Peek::sent(result)`, `FollowUp::begin_send() -> Option<SessionSendParams>`, `FollowUp::sent(result)`.

- [ ] **Step 1:** `text_box.rs`

```rust
    /// `sent` could not be sent: it is back in the field, before anything typed since.
    pub fn put_back(&mut self, sent: &str, separator: &str) {
        if sent.is_empty() {
            return;
        }
        let text = if self.text.trim().is_empty() {
            sent.to_owned()
        } else {
            format!("{sent}{separator}{}", self.text)
        };
        self.replace_all(&text, text.len());
    }
```

- [ ] **Step 2:** The three fields empty on the press and take typing while the send runs. One send at a time stays: Enter during a send does nothing and keeps the text. A failure puts the text back and shows the reason. If the peek or the card field is gone by then, a toast says it.

- [ ] **Step 3:** The composer's status line reads `Sending… {first line}`; its field is dimmed only while an agent rewrites it. The peek moves on to the next session only when nothing was typed meanwhile. A comment being saved is dimmed and reads "Sending…".

- [ ] **Step 4:** Tests: a failure with and without text typed since, for the composer, the peek and the follow-up; `into_draft` of a follow-up keeps a text whose answer was lost.

- [ ] **Step 5:** Run the checks, all green, and commit

```bash
git commit -m "feat(ui): empty the prompt field as soon as it is sent"
```

---

### Task 5: Docs and final review

- [ ] ADR (next free number) `optimistic-edits.md`; SPEC §14 gets the rules of the spec's 3.1 and 3.2, and the SPEC lines that say "without waiting for the echo" or "the field empties once it is written" are corrected; the spec document gets the four decisions above.
- [ ] `docs/HUMAN_CHECKS.md`: what to try by hand. `docs/PROGRESS.md`: one note.
- [ ] Final whole-branch review by `final-reviewer`, fix pass, checks green.

```bash
git commit -m "docs(ui): record optimistic edits"
```
