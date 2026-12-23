//! The new / edit task dialog of the board (SPEC §10, §13): title, prompt and agent, and the
//! request saving them. The prompt is edited like the composer's ([`Prompt`]: `@` files,
//! library prompts, ✦). Pure and tested headlessly; `main.rs` renders it.

use gpui::Keystroke;
use mkrew_protocol::{
    AgentProfileInfo, AttachmentOwner, Request, SessionKind, Task, TaskCreateParams,
    TaskUpdateParams,
};
use ulid::Ulid;

use crate::composer::{self, Prompt, Trigger};
use crate::editor::{Motion, typed_text};
use crate::keymap::Os;
use crate::slash_picker::SlashKey;
use crate::text_box::Input;
use crate::workspace_menu::{AgentChoice, Agents, agent_choices};

/// Creating a task in a workspace, or editing one.
#[derive(Debug, Clone, PartialEq)]
pub enum Mode {
    New { project_id: Ulid },
    Edit(Box<Task>),
}

/// The text field keys go to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Title,
    Prompt,
}

/// What a key press in the dialog does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DialogKey {
    /// Esc.
    Cancel,
    /// Ctrl+Enter (Cmd+Enter on macOS) anywhere.
    Save,
    /// Enter: saves from the title, a new line in the prompt.
    Enter,
    /// Tab / Shift+Tab.
    SwitchField,
    Backspace,
    /// Ctrl+Backspace (Option+Backspace on macOS): delete the word before the caret.
    DeleteWord,
    /// Delete; with Ctrl (Option on macOS), the word after the caret.
    Delete {
        word: bool,
    },
    /// Cmd+Backspace / Cmd+Delete / Ctrl+K (macOS): the selection, else from the caret to its
    /// line's start (`forward: false`) or end.
    DeleteLine {
        forward: bool,
    },
    /// Arrows, Home/End (Ctrl: by word, to the text's start/end; macOS: Option by word, Cmd to
    /// the line's / text's ends); Shift extends the selection.
    /// Only fields that draw their caret ([`crate::text_box::Input::edit`]) use it.
    Move {
        motion: Motion,
        extend: bool,
    },
    /// Ctrl+C / Ctrl+X (Cmd): the caller puts the selection on the clipboard.
    Copy,
    Cut,
    /// Ctrl+V (Cmd+V): the caller inserts the clipboard text.
    Paste,
    /// Ctrl+A (Cmd+A): the next edit replaces the whole text.
    SelectAll,
    /// Ctrl+Z / Ctrl+Y (Cmd+Z / Cmd+Shift+Z on macOS): undo / redo the field's last edit.
    Undo,
    Redo,
    Insert(String),
}

/// The dialog meaning of `keystroke` on this OS; `None` = ignored.
pub fn dialog_key(keystroke: &Keystroke) -> Option<DialogKey> {
    dialog_key_for(keystroke, Os::CURRENT)
}

/// [`dialog_key`] with `os`'s text keys (SPEC §13): on macOS Option moves and deletes by word,
/// Cmd goes to the line's / text's ends, Cmd+Shift+Z redoes and the Emacs Ctrl keys work.
pub fn dialog_key_for(keystroke: &Keystroke, os: Os) -> Option<DialogKey> {
    let key = match os {
        Os::Mac => mac_dialog_key(keystroke),
        Os::Windows | Os::Linux => pc_dialog_key(keystroke),
    };
    key.or_else(|| typed_text(keystroke).map(DialogKey::Insert))
}

fn pc_dialog_key(keystroke: &Keystroke) -> Option<DialogKey> {
    let m = keystroke.modifiers;
    let command = m.platform || m.control;
    let plain_command = command && !m.alt && !m.shift;
    let caret = |plain, word| {
        (!m.alt).then_some(DialogKey::Move {
            motion: if command { word } else { plain },
            extend: m.shift,
        })
    };
    match keystroke.key.as_str() {
        "escape" => Some(DialogKey::Cancel),
        "enter" if command => Some(DialogKey::Save),
        "enter" => Some(DialogKey::Enter),
        "tab" => Some(DialogKey::SwitchField),
        "backspace" if command && !m.alt => Some(DialogKey::DeleteWord),
        "backspace" => Some(DialogKey::Backspace),
        "delete" if !m.alt => Some(DialogKey::Delete { word: command }),
        "left" => caret(Motion::Left, Motion::WordLeft),
        "right" => caret(Motion::Right, Motion::WordRight),
        "up" if !command => caret(Motion::Up, Motion::Up),
        "down" if !command => caret(Motion::Down, Motion::Down),
        "home" => caret(Motion::Home, Motion::DocStart),
        "end" => caret(Motion::End, Motion::DocEnd),
        "c" if plain_command => Some(DialogKey::Copy),
        "x" if plain_command => Some(DialogKey::Cut),
        "v" if plain_command => Some(DialogKey::Paste),
        "a" if plain_command => Some(DialogKey::SelectAll),
        "z" if plain_command => Some(DialogKey::Undo),
        "y" if plain_command => Some(DialogKey::Redo),
        _ => None,
    }
}

/// macOS: one modifier means one thing (Shift extends a selection); mixes go to the keymap.
fn mac_dialog_key(keystroke: &Keystroke) -> Option<DialogKey> {
    let m = keystroke.modifiers;
    let cmd = m.platform && !m.control && !m.alt;
    let opt = m.alt && !m.control && !m.platform;
    let plain = !m.platform && !m.control && !m.alt;
    let emacs = m.control && !m.alt && !m.platform && !m.shift;
    let plain_cmd = cmd && !m.shift;
    let to = |motion| {
        Some(DialogKey::Move {
            motion,
            extend: m.shift,
        })
    };
    match keystroke.key.as_str() {
        "escape" => Some(DialogKey::Cancel),
        "enter" if plain_cmd || emacs => Some(DialogKey::Save),
        "enter" if plain || opt => Some(DialogKey::Enter),
        "tab" if plain => Some(DialogKey::SwitchField),
        "backspace" if cmd => Some(DialogKey::DeleteLine { forward: false }),
        "backspace" if opt => Some(DialogKey::DeleteWord),
        "backspace" if plain => Some(DialogKey::Backspace),
        "delete" if cmd => Some(DialogKey::DeleteLine { forward: true }),
        "delete" if opt => Some(DialogKey::Delete { word: true }),
        "delete" if plain => Some(DialogKey::Delete { word: false }),
        "left" if cmd => to(Motion::Home),
        "left" if opt => to(Motion::WordLeft),
        "left" if plain => to(Motion::Left),
        "right" if cmd => to(Motion::End),
        "right" if opt => to(Motion::WordRight),
        "right" if plain => to(Motion::Right),
        "up" if cmd => to(Motion::DocStart),
        "up" if plain => to(Motion::Up),
        "down" if cmd => to(Motion::DocEnd),
        "down" if plain => to(Motion::Down),
        "home" if cmd => to(Motion::DocStart),
        "home" if plain => to(Motion::Home),
        "end" if cmd => to(Motion::DocEnd),
        "end" if plain => to(Motion::End),
        "c" if plain_cmd => Some(DialogKey::Copy),
        "x" if plain_cmd => Some(DialogKey::Cut),
        "v" if plain_cmd => Some(DialogKey::Paste),
        "a" if plain_cmd => Some(DialogKey::SelectAll),
        "z" if plain_cmd => Some(DialogKey::Undo),
        "z" if cmd => Some(DialogKey::Redo),
        "y" if plain_cmd => Some(DialogKey::Redo),
        "a" if emacs => to(Motion::Home),
        "e" if emacs => to(Motion::End),
        "b" if emacs => to(Motion::Left),
        "f" if emacs => to(Motion::Right),
        "p" if emacs => to(Motion::Up),
        "n" if emacs => to(Motion::Down),
        "d" if emacs => Some(DialogKey::Delete { word: false }),
        "h" if emacs => Some(DialogKey::Backspace),
        "k" if emacs => Some(DialogKey::DeleteLine { forward: true }),
        _ => None,
    }
}

/// What the dialog wants after a key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Keep it open (the draft may have changed).
    Edited,
    Cancel,
    Save,
}

/// The open dialog.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskDialog {
    pub mode: Mode,
    pub title: Input,
    /// The multi-line prompt (§20B.1).
    pub prompt: Prompt,
    /// `None` = the workspace's default agent at run time.
    pub agent: Option<String>,
    /// "Run in a worktree" (§20E.1, default off).
    pub worktree: bool,
    pub field: Field,
    /// The agent profiles (`agent.profiles`, fetched when the dialog opens).
    pub agents: Agents,
    /// A create/update/delete is in flight.
    pub busy: bool,
    /// Pasted images still being saved (`attachment.save`); the dialog cannot be saved before
    /// their paths are typed.
    pub images_saving: usize,
    /// Why the last save or delete failed (or the draft is invalid).
    pub error: Option<String>,
}

/// The rows of an agent picker: the workspace default first (named after `default_agent` when
/// set), then every agent profile; `current` = the picked profile, `None` = the default.
pub fn agent_rows(
    current: Option<&str>,
    profiles: &[AgentProfileInfo],
    default_agent: Option<&str>,
) -> Vec<AgentChoice> {
    let default_label = match default_agent {
        Some(agent) => format!("Workspace default ({agent})"),
        None => "Workspace default".to_owned(),
    };
    let mut choices = vec![AgentChoice {
        id: String::new(),
        label: default_label,
        selected: current.is_none(),
        icon: None,
    }];
    choices.extend(agent_choices(profiles, SessionKind::Agent, current));
    choices
}

impl TaskDialog {
    pub fn new(project_id: Ulid) -> Self {
        Self::open(Mode::New { project_id }, String::new(), String::new(), None)
    }

    pub fn edit(task: Task) -> Self {
        let (title, prompt, agent) = (
            task.title.clone(),
            task.prompt.clone(),
            task.agent_profile.clone(),
        );
        let worktree = task.worktree;
        Self {
            worktree,
            ..Self::open(Mode::Edit(Box::new(task)), title, prompt, agent)
        }
    }

    /// A new task pre-filled from a Jira issue (SPEC §20I): default agent, no worktree.
    pub fn from_draft(project_id: Ulid, draft: crate::jira::Draft) -> Self {
        Self::open(Mode::New { project_id }, draft.title, draft.prompt, None)
    }

    fn open(mode: Mode, title: String, text: String, agent: Option<String>) -> Self {
        Self {
            mode,
            title: title.into(),
            prompt: Prompt::new(&text),
            agent,
            worktree: false,
            field: Field::Title,
            agents: Agents::Loading,
            busy: false,
            images_saving: 0,
            error: None,
        }
    }

    pub fn project_id(&self) -> Ulid {
        match &self.mode {
            Mode::New { project_id } => *project_id,
            Mode::Edit(task) => task.project_id,
        }
    }

    /// Who owns an image pasted now (§20B.5): the dialog's project, because a new task has no
    /// id and no session before it is saved. `None` unless the Prompt box has the keys and
    /// nothing is being saved.
    pub fn attachment_owner(&self) -> Option<AttachmentOwner> {
        (self.field == Field::Prompt && !self.busy)
            .then(|| AttachmentOwner::Project(self.project_id()))
    }

    /// The edited task, if editing.
    pub fn task_id(&self) -> Option<Ulid> {
        match &self.mode {
            Mode::New { .. } => None,
            Mode::Edit(task) => Some(task.id),
        }
    }

    /// Applies a key to the focused field. Paste is the caller's (see [`TaskDialog::insert`]).
    pub fn key(&mut self, key: DialogKey) -> Outcome {
        match key {
            DialogKey::Cancel => return Outcome::Cancel,
            DialogKey::Save => return Outcome::Save,
            DialogKey::Enter => match self.field {
                Field::Title => return Outcome::Save,
                Field::Prompt if self.prompt.rewriting() => {}
                Field::Prompt => {
                    self.prompt.text.key(DialogKey::Enter);
                }
            },
            DialogKey::SwitchField => {
                self.field = match self.field {
                    Field::Title => Field::Prompt,
                    Field::Prompt => Field::Title,
                };
            }
            // Typing waits for the ✦ answer like the composer's (picks and pastes are held).
            DialogKey::Insert(_) if self.field == Field::Prompt && self.prompt.rewriting() => {}
            DialogKey::Insert(text) => self.insert(&text),
            // The caller puts the selection on the clipboard first (see `selected_text`).
            DialogKey::Paste | DialogKey::Copy => {}
            key => match self.field {
                Field::Title => {
                    self.title.edit(&key);
                }
                // Keys wait for the ✦ answer, like the composer's.
                Field::Prompt if self.prompt.rewriting() => {}
                Field::Prompt => {
                    self.prompt.text.edit(&key);
                }
            },
        }
        Outcome::Edited
    }

    /// The selected text of the focused field (Ctrl+C / Ctrl+X copy it).
    pub fn selected_text(&self) -> Option<&str> {
        match self.field {
            Field::Title => self.title.selected_text(),
            Field::Prompt => self.prompt.text.input().selected_text(),
        }
    }

    /// Tab (`forward`) / Shift+Tab has no field left in that direction: the keyboard leaves the
    /// text fields for the buttons ([`crate::dialog_focus::nav`]). Between the title and the
    /// prompt [`DialogKey::SwitchField`] switches fields as before.
    pub fn at_edge(&self, forward: bool) -> bool {
        matches!(
            (self.field, forward),
            (Field::Prompt, true) | (Field::Title, false)
        )
    }

    /// The keyboard came back to the text fields from the buttons: Tab lands on the title,
    /// Shift+Tab on the prompt.
    pub fn enter(&mut self, forward: bool) {
        self.field = if forward { Field::Title } else { Field::Prompt };
    }

    /// A press or drag at byte `at` of `field` (see `Input::click`): the field takes the keys
    /// and its caret goes there.
    pub fn click(&mut self, field: Field, at: usize, extend: bool, clicks: usize) {
        // A press in the other field starts there, not from that field's old anchor.
        let extend = extend && self.field == field;
        match field {
            Field::Title => self.title.click(at, extend, clicks),
            Field::Prompt => self.prompt.text.click(at, extend, clicks),
        }
        self.field = field;
    }

    /// Types `text` into the focused field; the title stays on one line.
    pub fn insert(&mut self, text: &str) {
        match self.field {
            Field::Title => {
                let line: String = text
                    .replace("\r\n", "\n")
                    .chars()
                    .map(|c| if c.is_control() { ' ' } else { c })
                    .collect();
                self.title.insert(&line);
            }
            Field::Prompt => self.prompt.insert(text),
        }
    }

    /// Types a pick (library prompt §20B.3, `@` file) at the prompt's caret; the prompt gets
    /// the keys.
    pub fn insert_prompt(&mut self, text: &str) {
        self.field = Field::Prompt;
        self.prompt.insert(text);
    }

    /// The picker typing `key` opens in the prompt (§20B.1, §20B.7): `@` files, `/` the agent's
    /// commands. The title types them as they are, and so does a dialog that is saving.
    pub fn trigger(&self, key: &DialogKey) -> Option<Trigger> {
        if self.field != Field::Prompt || self.busy {
            return None;
        }
        composer::trigger(key, self.prompt.text.input())
    }

    /// What the `/` picker lists for (§20B.7): the agent picked here, else the workspace's
    /// `default_agent`, in the project folder; or in the task's worktree when an edited task
    /// has one (a new task has none until it runs, §20E.1). `None`: no agent to ask about.
    pub fn slash_key(&self, default_agent: Option<&str>) -> Option<SlashKey> {
        let profile = self.agent.as_deref().or(default_agent)?;
        let worktree = match &self.mode {
            Mode::Edit(task) if task.worktree_path.is_some() => Some(task.id),
            _ => None,
        };
        Some((profile.to_owned(), self.project_id(), worktree))
    }

    /// Starts the ✦ rewrite of the prompt as generation `generation_id`; returns the text to
    /// improve, or `None` while saving or rewriting or when only blanks were typed.
    pub fn begin_enhance(&mut self, generation_id: Ulid) -> Option<String> {
        if self.busy {
            return None;
        }
        let input = self.prompt.begin_enhance(generation_id)?;
        self.error = None;
        Some(input)
    }

    /// The answer of generation `generation_id`, if it rewrites this prompt; a failure is
    /// shown as the dialog's error. `false` if the prompt did not ask for it.
    pub fn enhanced(&mut self, generation_id: Ulid, result: Result<String, String>) -> bool {
        if self.prompt.enhancing != Some(generation_id) {
            return false;
        }
        self.error = self.prompt.enhanced(result);
        true
    }

    /// The agent rows: the workspace default first (named after `default_agent` when set),
    /// then every agent profile.
    pub fn agent_choices(
        &self,
        profiles: &[AgentProfileInfo],
        default_agent: Option<&str>,
    ) -> Vec<AgentChoice> {
        agent_rows(self.agent.as_deref(), profiles, default_agent)
    }

    /// Picks an agent row ([`TaskDialog::agent_choices`]): `""` = the workspace default.
    pub fn choose_agent(&mut self, id: &str) {
        self.agent = (!id.is_empty()).then(|| id.to_owned());
    }

    /// "Run in a worktree" can't change while saving or once the task's worktree exists.
    pub fn worktree_locked(&self) -> bool {
        self.busy || matches!(&self.mode, Mode::Edit(task) if task.worktree_path.is_some())
    }

    pub fn toggle_worktree(&mut self) {
        if !self.worktree_locked() {
            self.worktree = !self.worktree;
        }
    }

    /// The request saving the draft:`Ok(None)` = nothing changed (just close); `Err` = an
    /// invalid draft, to show in the dialog.
    pub fn save_request(&self) -> Result<Option<Request>, &'static str> {
        let title = self.title.trim();
        if title.is_empty() {
            return Err("Give the task a title.");
        }
        if self.prompt.rewriting() {
            return Err("Wait for the improved prompt.");
        }
        if self.images_saving > 0 {
            return Err("Wait for the image to be attached.");
        }
        let prompt = self.prompt.text.text().trim();
        Ok(match &self.mode {
            Mode::New { project_id } => Some(Request::TaskCreate(TaskCreateParams {
                project_id: *project_id,
                title: title.to_owned(),
                prompt: prompt.to_owned(),
                agent_profile: self.agent.clone(),
                position: None,
                worktree: self.worktree,
            })),
            Mode::Edit(task) => {
                let params = TaskUpdateParams {
                    task_id: task.id,
                    title: (title != task.title).then(|| title.to_owned()),
                    prompt: (prompt != task.prompt).then(|| prompt.to_owned()),
                    agent_profile: (self.agent != task.agent_profile).then(|| self.agent.clone()),
                    worktree: (self.worktree != task.worktree).then_some(self.worktree),
                };
                let changed = params.title.is_some()
                    || params.prompt.is_some()
                    || params.agent_profile.is_some()
                    || params.worktree.is_some();
                changed.then_some(Request::TaskUpdate(params))
            }
        })
    }
}

/// The delete confirmation's answers, in `window.prompt` order.
pub const DELETE_ANSWERS: [&str; 2] = ["Delete", "Cancel"];

/// Whether the confirmation's answer (an index into [`DELETE_ANSWERS`]) deletes.
pub fn confirms_delete(answer: Option<usize>) -> bool {
    answer == Some(0)
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::TaskStatus;

    use super::*;

    #[test]
    fn a_jira_draft_opens_as_a_new_task_without_a_worktree() {
        let project_id = Ulid::new();
        let dialog = TaskDialog::from_draft(
            project_id,
            crate::jira::Draft {
                title: "PROJ-7 Fix login".into(),
                prompt: "PROJ-7: Fix login\nhttps://x/browse/PROJ-7".into(),
            },
        );
        assert_eq!(dialog.mode, Mode::New { project_id });
        assert_eq!(dialog.title.as_str(), "PROJ-7 Fix login");
        assert_eq!(
            dialog.prompt.text.text(),
            "PROJ-7: Fix login\nhttps://x/browse/PROJ-7"
        );
        assert_eq!(dialog.agent, None);
        assert!(!dialog.worktree);
    }

    fn key(spec: &str) -> Option<DialogKey> {
        let mut keystroke = Keystroke::parse(spec).unwrap();
        if keystroke.key_char.is_none() && keystroke.key.chars().count() == 1 {
            keystroke.key_char = Some(keystroke.key.clone());
        }
        dialog_key(&keystroke)
    }

    fn task() -> Task {
        Task {
            id: Ulid::new(),
            project_id: Ulid::new(),
            title: "Fix login".into(),
            prompt: "Fix the login bug".into(),
            agent_profile: Some("codex".into()),
            status: TaskStatus::Todo,
            position: 1.0,
            checkpoint: None,
            error_flag: false,
            worktree: false,
            worktree_path: None,
            branch: None,
            fanout_of: None,
            created_at: 1,
            updated_at: 1,
        }
    }

    fn type_text(dialog: &mut TaskDialog, text: &str) {
        for c in text.chars() {
            dialog.key(DialogKey::Insert(c.to_string()));
        }
    }

    fn profile(id: &str, kind: SessionKind) -> AgentProfileInfo {
        AgentProfileInfo {
            id: id.into(),
            name: id.to_uppercase(),
            kind,
            command: id.into(),
            icon: None,
            installed: true,
            ask: false,
            ask_web: false,
        }
    }

    #[test]
    fn tab_leaves_the_fields_from_the_prompt_and_shift_tab_from_the_title() {
        let mut dialog = TaskDialog::new(Ulid::new());
        assert!(!dialog.at_edge(true), "Title to Prompt stays in the fields");
        assert!(
            dialog.at_edge(false),
            "Shift+Tab from the first field leaves"
        );
        dialog.key(DialogKey::SwitchField);
        assert_eq!(dialog.field, Field::Prompt);
        assert!(dialog.at_edge(true), "Tab from the last field leaves");
        assert!(!dialog.at_edge(false));
        dialog.enter(true);
        assert_eq!(dialog.field, Field::Title, "Tab from the last button");
        dialog.enter(false);
        assert_eq!(
            dialog.field,
            Field::Prompt,
            "Shift+Tab from the first button"
        );
    }

    #[test]
    fn keys_map_to_dialog_actions() {
        assert_eq!(key("escape"), Some(DialogKey::Cancel));
        assert_eq!(key("enter"), Some(DialogKey::Enter));
        assert_eq!(key("ctrl-enter"), Some(DialogKey::Save));
        assert_eq!(key("cmd-enter"), Some(DialogKey::Save));
        assert_eq!(key("tab"), Some(DialogKey::SwitchField));
        assert_eq!(key("shift-tab"), Some(DialogKey::SwitchField));
        assert_eq!(key("backspace"), Some(DialogKey::Backspace));
        assert_eq!(key("ctrl-v"), Some(DialogKey::Paste));
        assert_eq!(key("a"), Some(DialogKey::Insert("a".into())));
        assert_eq!(key("ctrl-a"), Some(DialogKey::SelectAll));
        assert_eq!(key("cmd-a"), Some(DialogKey::SelectAll));
        assert_eq!(key("ctrl-backspace"), Some(DialogKey::DeleteWord));
        assert_eq!(key("cmd-backspace"), Some(DialogKey::DeleteWord));
        assert_eq!(
            key("alt-backspace"),
            Some(DialogKey::Backspace),
            "Alt+Backspace is not a Windows field key"
        );
        assert_eq!(key("ctrl-b"), None, "other Ctrl+letters still type nothing");
        let moved = |motion, extend| Some(DialogKey::Move { motion, extend });
        assert_eq!(key("left"), moved(Motion::Left, false));
        assert_eq!(key("ctrl-shift-right"), moved(Motion::WordRight, true));
        assert_eq!(key("shift-home"), moved(Motion::Home, true));
        assert_eq!(key("ctrl-end"), moved(Motion::DocEnd, false));
        assert_eq!(key("ctrl-up"), None);
        assert_eq!(key("delete"), Some(DialogKey::Delete { word: false }));
        assert_eq!(key("ctrl-delete"), Some(DialogKey::Delete { word: true }));
        assert_eq!(key("ctrl-c"), Some(DialogKey::Copy));
        assert_eq!(key("ctrl-x"), Some(DialogKey::Cut));
    }

    /// A macOS key as gpui-pre-macos reports it: no char with Cmd or Ctrl, the composed char
    /// with Option.
    fn mac(spec: &str, key_char: Option<&str>) -> Option<DialogKey> {
        let mut keystroke = Keystroke::parse(spec).unwrap();
        keystroke.key_char = key_char.map(str::to_owned);
        dialog_key_for(&keystroke, Os::Mac)
    }

    #[test]
    fn mac_fields_use_option_for_words_cmd_for_ends_and_the_emacs_keys() {
        let moved = |motion, extend| Some(DialogKey::Move { motion, extend });
        assert_eq!(mac("cmd-left", None), moved(Motion::Home, false));
        assert_eq!(mac("cmd-shift-right", None), moved(Motion::End, true));
        assert_eq!(mac("alt-left", None), moved(Motion::WordLeft, false));
        assert_eq!(mac("alt-shift-right", None), moved(Motion::WordRight, true));
        assert_eq!(mac("cmd-up", None), moved(Motion::DocStart, false));
        assert_eq!(mac("cmd-shift-down", None), moved(Motion::DocEnd, true));
        assert_eq!(mac("ctrl-left", None), None, "Ctrl+arrows switch Spaces");
        assert_eq!(mac("alt-backspace", None), Some(DialogKey::DeleteWord));
        assert_eq!(
            mac("cmd-backspace", None),
            Some(DialogKey::DeleteLine { forward: false })
        );
        assert_eq!(
            mac("alt-delete", None),
            Some(DialogKey::Delete { word: true })
        );
        assert_eq!(
            mac("cmd-delete", None),
            Some(DialogKey::DeleteLine { forward: true })
        );
        assert_eq!(mac("cmd-z", None), Some(DialogKey::Undo));
        assert_eq!(mac("cmd-shift-z", None), Some(DialogKey::Redo));
        assert_eq!(mac("cmd-a", None), Some(DialogKey::SelectAll));
        assert_eq!(mac("cmd-v", None), Some(DialogKey::Paste));
        assert_eq!(mac("cmd-enter", None), Some(DialogKey::Save));
        assert_eq!(mac("shift-enter", Some("\n")), Some(DialogKey::Enter));
        assert_eq!(mac("alt-enter", None), Some(DialogKey::Enter));
        assert_eq!(mac("cmd-shift-enter", None), None, "the composer key");
        assert_eq!(
            mac("cmd-alt-enter", None),
            None,
            "the Files find bar's Replace all key"
        );
        assert_eq!(mac("ctrl-a", None), moved(Motion::Home, false));
        assert_eq!(mac("ctrl-e", None), moved(Motion::End, false));
        assert_eq!(mac("ctrl-n", None), moved(Motion::Down, false));
        assert_eq!(mac("ctrl-d", None), Some(DialogKey::Delete { word: false }));
        assert_eq!(mac("ctrl-h", None), Some(DialogKey::Backspace));
        assert_eq!(
            mac("ctrl-k", None),
            Some(DialogKey::DeleteLine { forward: true })
        );
        assert_eq!(mac("ctrl-tab", None), None, "the tab switch");
        assert_eq!(mac("cmd-b", None), None);
        assert_eq!(
            mac("alt-b", Some("∫")),
            Some(DialogKey::Insert("∫".into())),
            "Option types the char macOS composed"
        );
        assert_eq!(
            mac("shift-a", Some("A")),
            Some(DialogKey::Insert("A".into()))
        );
    }

    #[test]
    fn typing_fills_the_focused_field_and_enter_saves_from_the_title() {
        let mut dialog = TaskDialog::new(Ulid::new());
        type_text(&mut dialog, "Add tests");
        assert_eq!(dialog.key(DialogKey::SwitchField), Outcome::Edited);
        type_text(&mut dialog, "Cover x");
        assert_eq!(dialog.key(DialogKey::Enter), Outcome::Edited);
        type_text(&mut dialog, "and yy");
        dialog.key(DialogKey::Backspace);
        assert_eq!(dialog.title, "Add tests");
        assert_eq!(dialog.prompt.text.text(), "Cover x\nand y");
        dialog.key(DialogKey::SwitchField);
        assert_eq!(dialog.key(DialogKey::Enter), Outcome::Save);
        assert_eq!(dialog.key(DialogKey::Save), Outcome::Save);
        assert_eq!(dialog.key(DialogKey::Cancel), Outcome::Cancel);
    }

    #[test]
    fn pasting_keeps_the_title_on_one_line() {
        let mut dialog = TaskDialog::new(Ulid::new());
        dialog.insert("a\r\nb");
        dialog.key(DialogKey::SwitchField);
        dialog.insert("one\r\ntwo");
        assert_eq!(dialog.title, "a b");
        assert_eq!(dialog.prompt.text.text(), "one\ntwo");
    }

    #[test]
    fn a_click_focuses_the_field_and_types_at_the_clicked_byte() {
        let mut dialog = TaskDialog::edit(task());
        dialog.click(Field::Prompt, 3, false, 1);
        assert_eq!(dialog.field, Field::Prompt);
        dialog.insert("X");
        assert_eq!(dialog.prompt.text.text(), "FixX the login bug");
        // Shift+click in the other field starts there, not from its old anchor.
        dialog.click(Field::Title, 3, true, 1);
        assert_eq!(dialog.title.selection(), None);
        dialog.click(Field::Title, 0, true, 1);
        assert_eq!(dialog.selected_text(), Some("Fix"));
    }

    #[test]
    fn the_title_takes_select_all_and_ctrl_backspace_and_the_prompt_keeps_its_own() {
        let mut dialog = TaskDialog::edit(task());
        assert_eq!(dialog.title, "Fix login");
        dialog.key(DialogKey::SelectAll);
        dialog.insert("Add tests");
        assert_eq!(dialog.title, "Add tests", "typing replaces the selection");
        dialog.key(DialogKey::DeleteWord);
        assert_eq!(dialog.title, "Add ");
        dialog.key(DialogKey::SelectAll);
        dialog.key(DialogKey::Backspace);
        assert_eq!(dialog.title, "");
        assert_eq!(dialog.prompt.text.text(), "Fix the login bug", "untouched");

        dialog.key(DialogKey::SwitchField);
        dialog.key(DialogKey::DeleteWord);
        assert_eq!(dialog.prompt.text.text(), "Fix the login ");
    }

    #[test]
    fn arrows_and_delete_edit_inside_both_fields() {
        let moved = |motion, extend| DialogKey::Move { motion, extend };
        let mut dialog = TaskDialog::edit(task());
        dialog.key(moved(Motion::Home, false));
        dialog.key(DialogKey::Delete { word: false });
        type_text(&mut dialog, "Re-f");
        assert_eq!(dialog.title, "Re-fix login");

        dialog.key(DialogKey::SwitchField);
        dialog.key(moved(Motion::WordLeft, false));
        dialog.key(moved(Motion::Left, false));
        dialog.key(DialogKey::Backspace);
        type_text(&mut dialog, "s");
        assert_eq!(dialog.prompt.text.text(), "Fix the logis bug");
        dialog.key(moved(Motion::End, true));
        assert_eq!(dialog.selected_text(), Some(" bug"));
        dialog.key(DialogKey::Cut);
        assert_eq!(
            dialog.prompt.text.text(),
            "Fix the logis",
            "the caller copied it first"
        );
    }

    #[test]
    fn a_picked_prompt_goes_to_the_end_of_the_prompt() {
        let mut dialog = TaskDialog::edit(task());
        assert_eq!(dialog.field, Field::Title);
        dialog.insert_prompt("\nReview it.\r\n");
        assert_eq!(dialog.field, Field::Prompt);
        assert_eq!(dialog.title, "Fix login");
        assert_eq!(dialog.prompt.text.text(), "Fix the login bug\nReview it.\n");
        assert_eq!(dialog.save_request().map(|r| r.is_some()), Ok(true));
    }

    /// The prompt takes `@` and ✦ like the composer: keys wait for the rewrite, picks made
    /// meanwhile follow it, and the task is not saved with the old text.
    #[test]
    fn the_prompt_is_improved_like_the_composer() {
        let mut dialog = TaskDialog::edit(task());
        dialog.key(DialogKey::SwitchField);
        assert_eq!(dialog.trigger(&DialogKey::Insert("a".into())), None);

        let id = Ulid::new();
        assert_eq!(
            dialog.begin_enhance(id).as_deref(),
            Some("Fix the login bug")
        );
        assert_eq!(dialog.begin_enhance(Ulid::new()), None, "one at a time");
        dialog.key(DialogKey::Insert("x".into()));
        dialog.insert_prompt(" @src/a.rs");
        assert_eq!(dialog.prompt.text.text(), "Fix the login bug");
        assert_eq!(dialog.save_request(), Err("Wait for the improved prompt."));
        dialog.key(DialogKey::SwitchField);
        type_text(&mut dialog, "!");
        assert_eq!(dialog.title, "Fix login!", "the title still takes keys");

        assert!(!dialog.enhanced(Ulid::new(), Ok("other".into())));
        assert!(dialog.enhanced(id, Ok("Fix the login crash.".into())));
        assert_eq!(dialog.prompt.text.text(), "Fix the login crash. @src/a.rs");
        assert_eq!(dialog.save_request().map(|r| r.is_some()), Ok(true));

        let failed = Ulid::new();
        assert!(dialog.begin_enhance(failed).is_some());
        assert!(dialog.enhanced(failed, Err("no answer".into())));
        assert_eq!(dialog.prompt.text.text(), "Fix the login crash. @src/a.rs");
        assert_eq!(
            dialog.error.as_deref(),
            Some("Cannot improve the prompt: no answer")
        );

        dialog.busy = true;
        assert_eq!(dialog.begin_enhance(Ulid::new()), None);
    }

    /// `@` and `/` open a picker in the prompt only where they start something, and only while
    /// the dialog takes typing.
    #[test]
    fn the_dialog_trigger_needs_the_prompt_field_and_an_idle_dialog() {
        let (at, slash) = (DialogKey::Insert("@".into()), DialogKey::Insert("/".into()));
        let mut dialog = TaskDialog::edit(task());
        assert_eq!(
            (dialog.trigger(&at), dialog.trigger(&slash)),
            (None, None),
            "the title types them"
        );
        dialog.key(DialogKey::SwitchField);
        assert_eq!(
            dialog.trigger(&slash),
            None,
            "after `bug`: a path or an address"
        );
        type_text(&mut dialog, " ");
        assert_eq!(
            (dialog.trigger(&at), dialog.trigger(&slash)),
            (Some(Trigger::File), Some(Trigger::Slash))
        );
        assert_eq!(dialog.trigger(&DialogKey::Insert("a".into())), None);
        dialog.busy = true;
        assert_eq!(dialog.trigger(&slash), None, "not while saving");
    }

    /// Which agent and folder the `/` list is for (§20B.7): the picked agent, else the workspace
    /// default; the project folder, or an edited task's worktree.
    #[test]
    fn the_slash_list_is_for_the_picked_agent_in_the_project_or_the_tasks_worktree() {
        let mut dialog = TaskDialog::new(Ulid::new());
        let project = dialog.project_id();
        assert_eq!(dialog.slash_key(None), None, "no agent to ask about");
        assert_eq!(
            dialog.slash_key(Some("claude")),
            Some(("claude".into(), project, None))
        );
        dialog.choose_agent("codex");
        assert_eq!(
            dialog.slash_key(Some("claude")),
            Some(("codex".into(), project, None)),
            "the picked agent wins"
        );

        let mut saved = task();
        let dialog = TaskDialog::edit(saved.clone());
        assert_eq!(
            dialog.slash_key(None),
            Some(("codex".into(), saved.project_id, None)),
            "no worktree yet"
        );
        saved.worktree_path = Some("C:/wt/app".into());
        let dialog = TaskDialog::edit(saved.clone());
        assert_eq!(
            dialog.slash_key(None),
            Some(("codex".into(), saved.project_id, Some(saved.id)))
        );
    }

    #[test]
    fn a_new_task_needs_a_title_and_goes_to_the_chosen_agent() {
        let project_id = Ulid::new();
        let mut dialog = TaskDialog::new(project_id);
        assert_eq!(dialog.save_request(), Err("Give the task a title."));
        type_text(&mut dialog, "  Ship it ");
        dialog.key(DialogKey::SwitchField);
        type_text(&mut dialog, " go \n");
        dialog.choose_agent("claude");
        assert_eq!(
            dialog.save_request(),
            Ok(Some(Request::TaskCreate(TaskCreateParams {
                project_id,
                title: "Ship it".into(),
                prompt: "go".into(),
                agent_profile: Some("claude".into()),
                position: None,
                worktree: false,
            })))
        );
        dialog.choose_agent("");
        dialog.worktree = true;
        let Ok(Some(Request::TaskCreate(params))) = dialog.save_request() else {
            panic!("expected task.create");
        };
        assert_eq!(params.agent_profile, None);
        assert!(params.worktree);
    }

    #[test]
    fn the_worktree_box_starts_from_the_task_and_is_sent_when_changed() {
        let mut task = task();
        task.worktree = true;
        let mut dialog = TaskDialog::edit(task.clone());
        assert!(dialog.worktree);
        assert!(!TaskDialog::new(Ulid::new()).worktree);
        dialog.toggle_worktree();
        let Ok(Some(Request::TaskUpdate(params))) = dialog.save_request() else {
            panic!("expected task.update");
        };
        assert_eq!(params.worktree, Some(false));
        assert_eq!(params.title, None);

        dialog.busy = true;
        dialog.toggle_worktree();
        assert!(!dialog.worktree);
        // Once the worktree exists the box stays as it is.
        task.worktree_path = Some("/wt".into());
        let mut dialog = TaskDialog::edit(task);
        assert!(dialog.worktree_locked());
        dialog.toggle_worktree();
        assert!(dialog.worktree);
    }

    #[test]
    fn editing_sends_only_the_changed_fields() {
        let task = task();
        let mut dialog = TaskDialog::edit(task.clone());
        assert_eq!(dialog.project_id(), task.project_id);
        assert_eq!(dialog.task_id(), Some(task.id));
        assert_eq!(dialog.save_request(), Ok(None));
        dialog.key(DialogKey::Insert("!".into()));
        dialog.choose_agent("");
        assert_eq!(
            dialog.save_request(),
            Ok(Some(Request::TaskUpdate(TaskUpdateParams {
                task_id: task.id,
                title: Some("Fix login!".into()),
                prompt: None,
                agent_profile: Some(None),
                worktree: None,
            })))
        );
    }

    #[test]
    fn agent_rows_start_with_the_workspace_default() {
        let profiles = [
            profile("claude", SessionKind::Agent),
            profile("pwsh", SessionKind::Shell),
        ];
        let mut dialog = TaskDialog::new(Ulid::new());
        let rows = |dialog: &TaskDialog, default| {
            dialog
                .agent_choices(&profiles, default)
                .into_iter()
                .map(|c| (c.id, c.label, c.selected))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            rows(&dialog, Some("claude")),
            [
                (String::new(), "Workspace default (claude)".into(), true),
                ("claude".into(), "CLAUDE".into(), false),
            ]
        );
        dialog.choose_agent("claude");
        assert_eq!(
            rows(&dialog, None),
            [
                (String::new(), "Workspace default".into(), false),
                ("claude".into(), "CLAUDE".into(), true),
            ]
        );
    }

    #[test]
    fn only_the_delete_answer_deletes() {
        assert!(confirms_delete(Some(0)));
        assert!(!confirms_delete(Some(1)));
        assert!(!confirms_delete(None));
    }

    /// Ctrl+V with an image: the project owns it (a new task has no id yet). The Title takes
    /// no image and a saving dialog is about to close (SPEC §20B.5).
    #[test]
    fn an_image_pasted_in_the_prompt_belongs_to_the_project() {
        let project_id = Ulid::new();
        let mut dialog = TaskDialog::new(project_id);
        assert_eq!(dialog.field, Field::Title);
        assert_eq!(dialog.attachment_owner(), None, "the title takes no image");

        dialog.key(DialogKey::SwitchField);
        assert_eq!(
            dialog.attachment_owner(),
            Some(AttachmentOwner::Project(project_id))
        );

        dialog.busy = true;
        assert_eq!(
            dialog.attachment_owner(),
            None,
            "saving: nothing to attach to"
        );

        let task = task();
        let mut edit = TaskDialog::edit(task.clone());
        edit.key(DialogKey::SwitchField);
        assert_eq!(
            edit.attachment_owner(),
            Some(AttachmentOwner::Project(task.project_id)),
            "an edited task's image goes to its project too"
        );
    }

    /// A path still being saved would be lost if the dialog closed first.
    #[test]
    fn saving_waits_for_a_pasted_image() {
        let mut dialog = TaskDialog::new(Ulid::new());
        type_text(&mut dialog, "Fix login");
        dialog.images_saving = 1;
        assert_eq!(
            dialog.save_request(),
            Err("Wait for the image to be attached.")
        );
        dialog.images_saving = 0;
        assert!(dialog.save_request().is_ok());
    }
}
