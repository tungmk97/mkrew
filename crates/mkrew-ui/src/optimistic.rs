//! Edits shown before the daemon answers (SPEC §14). Every edited field remembers what the
//! daemon holds, so a refusal puts it back. Pure: the models write the values (`swap`), the
//! shell sends the requests (`Shell::send_edit`).

use std::mem::{Discriminant, discriminant};

use mkrew_protocol::{
    CommentId, CommentStatus, ProjectUpdateParams, RunCommand, TabGroup, TaskStatus,
};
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
    /// A tab's place and its group there.
    TabPlace(Ulid, f64, Option<TabGroup>),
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
            | Edit::TabPlace(id, _, _)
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
