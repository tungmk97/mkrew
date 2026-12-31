//! Peek + quick reply (SPEC §20A.1): a popover next to a sidebar session row with the
//! session's last screen lines (`session.read`, never attaching) and a one-line reply. Hovering
//! a row for [`crate::theme::PEEK_HOVER_DELAY`] opens it; the Peek shortcut opens the first
//! session that needs you with the keyboard in it (↑ / ↓ cycle those sessions, Alt+Y / Alt+N
//! answer, Ctrl+O opens the pane, Esc closes). Pure and tested headlessly; `main.rs` renders it.

use std::collections::HashMap;

use gpui::Keystroke;
use mkrew_protocol::{SessionReadParams, SessionSendParams, SessionState};
use ulid::Ulid;

use crate::inbox::Entry;
use crate::task_dialog::{DialogKey, dialog_key};
use crate::text_box::Input;
use crate::tsp::PaneView;

/// Screen lines shown.
pub const LINES: u16 = 8;

/// The session's screen as last read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Screen {
    Reading,
    Read(Vec<String>),
    Failed(String),
}

/// What a key press in the popover means.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Keep it open (the draft may have changed).
    Edited,
    /// Esc.
    Close,
    /// Enter: send the draft.
    Send,
    /// ↑ / ↓ (-1 / +1): peek the previous / next session that needs you.
    Cycle(i32),
    /// Ctrl+V: the caller inserts the clipboard text.
    Paste,
    /// Alt+Y / Alt+N: send that letter (only while the session needs input, [`Peek::answer`]).
    Answer(char),
    /// Ctrl+O: open the session's pane and close the popover.
    Open,
}

/// The open popover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Peek {
    pub session_id: Ulid,
    pub screen: Screen,
    /// The reply being typed.
    pub text: Input,
    /// A `session.send` is in flight (typing goes on).
    pub busy: bool,
    /// The reply it sends (empty for `y` / `n`): back in the field if it fails.
    sending: String,
    /// The send in flight: a field opened again meanwhile does not take its answer.
    pub send_id: Ulid,
    pub error: Option<String>,
    /// The keyboard is in the popover (opened with the shortcut, or clicked).
    pub focused: bool,
    /// The mouse is over the popover.
    pub hovered: bool,
    /// The reply came from [`Drafts`] and the keyboard has not been here since.
    restored: bool,
    /// Number of the last `session.read`; older answers are dropped.
    reading: u64,
}

impl Peek {
    pub fn new(session_id: Ulid, focused: bool) -> Self {
        Self {
            session_id,
            screen: Screen::Reading,
            text: Input::default(),
            busy: false,
            sending: String::new(),
            send_id: Ulid::nil(),
            error: None,
            focused,
            hovered: false,
            restored: false,
            reading: 0,
        }
    }

    /// The `session.read` of the screen as it is now, with its number for [`Self::read`].
    /// The lines shown so far stay until the answer.
    pub fn read_params(&mut self) -> (u64, SessionReadParams) {
        self.reading += 1;
        let params = SessionReadParams {
            session_id: self.session_id,
            lines: LINES,
        };
        (self.reading, params)
    }

    /// The answer to read number `serial`; ignored if a newer read was sent.
    pub fn read(&mut self, serial: u64, read: Result<Vec<String>, String>) {
        if serial == self.reading {
            self.screen = match read {
                Ok(lines) => Screen::Read(lines),
                Err(error) => Screen::Failed(error),
            };
        }
    }

    /// Applies a key press while the popover has the keyboard.
    pub fn key(&mut self, keystroke: &Keystroke) -> Outcome {
        let modifiers = &keystroke.modifiers;
        if !modifiers.modified() {
            match keystroke.key.as_str() {
                "up" => return Outcome::Cycle(-1),
                "down" => return Outcome::Cycle(1),
                _ => {}
            }
        }
        // Alt alone: Ctrl+Alt is AltGr on Windows, which types characters.
        if modifiers.alt && !modifiers.control && !modifiers.platform && !modifiers.shift {
            match keystroke.key.as_str() {
                "y" => return Outcome::Answer('y'),
                "n" => return Outcome::Answer('n'),
                _ => {}
            }
        }
        if modifiers.secondary() && !modifiers.alt && !modifiers.shift && keystroke.key == "o" {
            return Outcome::Open;
        }
        match dialog_key(keystroke) {
            Some(DialogKey::Cancel) => Outcome::Close,
            Some(DialogKey::Enter | DialogKey::Save) => Outcome::Send,
            Some(DialogKey::Paste) => Outcome::Paste,
            Some(DialogKey::Insert(text)) => {
                self.insert(&text);
                Outcome::Edited
            }
            Some(DialogKey::SwitchField | DialogKey::Copy) | None => Outcome::Edited,
            // The caller copies the selection before Cut.
            Some(key) => {
                self.text.edit(&key);
                Outcome::Edited
            }
        }
    }

    /// Appends typed or pasted text; line breaks become spaces (Enter sends).
    pub fn insert(&mut self, text: &str) {
        let line: String = text
            .chars()
            .map(|c| if c == '\r' || c == '\n' { ' ' } else { c })
            .collect();
        self.text.insert(&line);
        self.error = None;
    }

    /// The `session.send` (text + submit) of the draft; `None` while one is in flight or when
    /// nothing but blanks was typed.
    pub fn send_params(&self) -> Option<SessionSendParams> {
        (!self.busy && !self.text.trim().is_empty()).then(|| SessionSendParams {
            session_id: self.session_id,
            text: self.text.trim().to_owned(),
            submit: true,
        })
    }

    /// The `session.send` of a `y` / `n` button: only while the session needs input.
    pub fn answer(&self, letter: char, state: SessionState) -> Option<SessionSendParams> {
        (!self.busy && state == SessionState::NeedsInput).then(|| SessionSendParams {
            session_id: self.session_id,
            text: letter.to_string(),
            submit: true,
        })
    }

    /// A `session.send` goes out; a sent `draft` empties the field at once.
    pub fn begin_send(&mut self, draft: bool) {
        self.busy = true;
        self.send_id = Ulid::new();
        self.error = None;
        if draft {
            self.sending = self.text.as_str().to_owned();
            self.text.clear();
        }
    }

    /// The send finished; a failure is shown and puts the reply back, before what was typed
    /// since.
    pub fn sent(&mut self, result: Result<(), String>) {
        self.busy = false;
        let sent = std::mem::take(&mut self.sending);
        if let Err(error) = result {
            self.text.put_back(&sent, " ");
            self.error = Some(format!("Cannot send: {error}"));
        }
    }

    /// The keyboard moves into the popover.
    pub fn focus(&mut self) {
        self.focused = true;
        self.restored = false;
    }

    /// Whether a hover over another row may replace it: not while it has the keyboard or holds
    /// a reply that closing would put out of sight. One only brought back does not count.
    pub fn yields_to_hover(&self) -> bool {
        !self.focused && !self.busy && (self.restored || self.text.is_empty())
    }

    /// Whether it stays open now that the mouse is elsewhere (`row_hovered`: still over its
    /// row).
    pub fn stays(&self, row_hovered: bool) -> bool {
        row_hovered || self.hovered || !self.yields_to_hover()
    }
}

/// Half-typed replies of popovers that are not open, per session, in memory only. One being
/// sent is not here: its field is empty, and a failure goes to the pane's composer.
#[derive(Debug, Default)]
pub struct Drafts(HashMap<Ulid, Input>);

impl Drafts {
    /// Takes the reply of a popover that closes or moves on.
    pub fn keep(&mut self, peek: Peek) {
        if !peek.text.trim().is_empty() {
            self.0.insert(peek.session_id, peek.text);
        }
    }

    /// Puts the reply of `peek`'s session back into its field.
    pub fn restore(&mut self, peek: &mut Peek) {
        if let Some(text) = self.0.remove(&peek.session_id) {
            peek.text = text;
            peek.restored = !peek.focused;
        }
    }

    /// Drops the replies of sessions that are gone.
    pub fn retain(&mut self, live: impl Fn(Ulid) -> bool) {
        self.0.retain(|id, _| live(*id));
    }
}

/// The row under the mouse, and the serial of its pending hover delay.
#[derive(Debug, Default)]
pub struct Hover {
    row: Option<Ulid>,
    serial: u64,
}

impl Hover {
    /// The mouse entered a row: returns the serial to pass to [`Hover::fire`] after the delay.
    pub fn enter(&mut self, session_id: Ulid) -> u64 {
        self.serial += 1;
        self.row = Some(session_id);
        self.serial
    }

    /// The mouse left a row (ignored if it is already over another one).
    pub fn leave(&mut self, session_id: Ulid) {
        if self.row == Some(session_id) {
            self.row = None;
        }
    }

    /// The delay of hover `serial` ran out: the row to peek, if the mouse stayed on it.
    pub fn fire(&self, serial: u64) -> Option<Ulid> {
        self.row.filter(|_| serial == self.serial)
    }

    pub fn is_over(&self, session_id: Ulid) -> bool {
        self.row == Some(session_id)
    }
}

/// The Inbox entry `by` steps from `current`, wrapping; an unlisted `current` goes to the
/// first entry (↓) or the last (↑). `None` if the Inbox is empty.
pub fn cycle(entries: &[Entry], current: Ulid, by: i32) -> Option<Ulid> {
    let count = i64::try_from(entries.len()).ok().filter(|n| *n > 0)?;
    let at = match entries.iter().position(|e| e.session_id == current) {
        Some(at) => i64::try_from(at).ok()? + i64::from(by),
        None if by < 0 => count - 1,
        None => 0,
    };
    let at = usize::try_from(at.rem_euclid(count)).ok()?;
    entries.get(at).map(|e| e.session_id)
}

/// What the preview says instead of the screen for a pane omp draws natively (the starting
/// state, the surface or the read-only document): its terminal grid is hidden and empty, so
/// reading it shows nothing. An exited session, `off` and a fallback show the grid.
pub fn native_notice(view: PaneView) -> Option<&'static str> {
    (view != PaneView::Terminal).then_some("omp draws this session natively. Open it to see it.")
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::StateSource;

    use super::*;

    fn keystroke(keys: &str) -> Keystroke {
        Keystroke::parse(keys).unwrap()
    }

    fn typed(peek: &mut Peek, text: &str) {
        for c in text.chars() {
            let mut key = keystroke(if c == ' ' { "space" } else { "a" });
            key.key = c.to_string();
            key.key_char = Some(c.to_string());
            assert_eq!(peek.key(&key), Outcome::Edited);
        }
    }

    fn entry(at: i64) -> Entry {
        Entry {
            session_id: Ulid::new(),
            project_id: Ulid::new(),
            workspace: "api".into(),
            agent: "claude".into(),
            title: None,
            state: SessionState::NeedsInput,
            state_source: StateSource::Hook,
            state_changed_at: at,
        }
    }

    #[test]
    fn a_natively_drawn_session_has_a_notice_instead_of_a_screen() {
        assert!(native_notice(PaneView::Surface).is_some());
        assert_eq!(
            native_notice(PaneView::Surface),
            native_notice(PaneView::Starting)
        );
        assert!(native_notice(PaneView::ReadOnly).is_some());
        assert_eq!(
            native_notice(PaneView::Terminal),
            None,
            "the grid shows (off, fallback, or an exited session)"
        );
    }

    #[test]
    fn reads_the_last_lines_and_keeps_only_the_newest_answer() {
        let session = Ulid::new();
        let mut peek = Peek::new(session, true);
        assert_eq!(peek.screen, Screen::Reading);
        let (first, params) = peek.read_params();
        assert_eq!(
            params,
            SessionReadParams {
                session_id: session,
                lines: 8
            }
        );
        let (second, _) = peek.read_params();
        peek.read(first, Ok(vec!["old".into()]));
        assert_eq!(peek.screen, Screen::Reading, "a stale answer is dropped");
        peek.read(second, Ok(vec!["Apply edit? (y/n)".into()]));
        assert_eq!(peek.screen, Screen::Read(vec!["Apply edit? (y/n)".into()]));
        let (third, _) = peek.read_params();
        peek.read(third, Err("session is not live".into()));
        assert_eq!(peek.screen, Screen::Failed("session is not live".into()));
    }

    #[test]
    fn keys_edit_the_reply_send_cycle_and_close() {
        let session = Ulid::new();
        let mut peek = Peek::new(session, true);
        assert_eq!(peek.send_params(), None, "nothing typed");
        typed(&mut peek, " go on!");
        assert_eq!(peek.key(&keystroke("backspace")), Outcome::Edited);
        assert_eq!(peek.text, " go on");
        assert_eq!(peek.key(&keystroke("up")), Outcome::Cycle(-1));
        assert_eq!(peek.key(&keystroke("down")), Outcome::Cycle(1));
        assert_eq!(peek.key(&keystroke("ctrl-v")), Outcome::Paste);
        assert_eq!(peek.key(&keystroke("escape")), Outcome::Close);
        assert_eq!(peek.key(&keystroke("enter")), Outcome::Send);
        assert_eq!(peek.key(&keystroke("alt-y")), Outcome::Answer('y'));
        assert_eq!(peek.key(&keystroke("alt-n")), Outcome::Answer('n'));
        assert_eq!(peek.key(&keystroke("ctrl-o")), Outcome::Open);
        // AltGr (Ctrl+Alt) types into the reply instead of answering.
        assert_eq!(peek.key(&keystroke("ctrl-alt-y")), Outcome::Edited);
        assert_eq!(
            peek.send_params(),
            Some(SessionSendParams {
                session_id: session,
                text: "go on".into(),
                submit: true,
            })
        );

        peek.begin_send(true);
        assert_eq!(peek.text, "", "empty before the answer");
        peek.insert("more");
        assert_eq!(peek.send_params(), None, "one send at a time");
        peek.sent(Err("session ended".into()));
        assert_eq!(peek.error.as_deref(), Some("Cannot send: session ended"));
        assert_eq!(peek.text, " go on more", "a failed reply comes back first");
        peek.insert("\r\nnow");
        assert_eq!(peek.text, " go on more  now");
        assert_eq!(peek.error, None, "typing again clears the failure");
        peek.begin_send(true);
        peek.sent(Ok(()));
        assert_eq!((peek.busy, peek.text.as_str()), (false, ""));
    }

    #[test]
    fn the_reply_takes_select_all_and_ctrl_backspace() {
        let mut peek = Peek::new(Ulid::new(), true);
        peek.insert("go on now");
        assert_eq!(peek.key(&keystroke("ctrl-backspace")), Outcome::Edited);
        assert_eq!(peek.text, "go on ");
        assert_eq!(peek.key(&keystroke("ctrl-a")), Outcome::Edited);
        peek.insert("y");
        assert_eq!(peek.text, "y");
    }

    #[test]
    fn y_and_n_answer_only_a_session_that_needs_input() {
        let session = Ulid::new();
        let mut peek = Peek::new(session, false);
        assert_eq!(
            peek.answer('y', SessionState::NeedsInput),
            Some(SessionSendParams {
                session_id: session,
                text: "y".into(),
                submit: true,
            })
        );
        assert_eq!(peek.answer('n', SessionState::Working), None);
        peek.text = "draft".into();
        peek.begin_send(false);
        assert_eq!(peek.answer('n', SessionState::NeedsInput), None);
        peek.sent(Err("busy".into()));
        assert_eq!(peek.text, "draft", "a button keeps the draft");
    }

    #[test]
    fn a_hover_peek_closes_unless_it_is_in_use() {
        let mut peek = Peek::new(Ulid::new(), false);
        assert!(peek.stays(true), "still over its row");
        assert!(!peek.stays(false));
        peek.hovered = true;
        assert!(peek.stays(false), "over the popover");
        peek.hovered = false;
        peek.text = "y".into();
        assert!(
            peek.stays(false) && !peek.yields_to_hover(),
            "holds a reply"
        );
        peek.text.clear();
        peek.focused = true;
        assert!(
            peek.stays(false) && !peek.yields_to_hover(),
            "has the keyboard"
        );
        peek.focused = false;
        assert!(peek.yields_to_hover());
    }

    /// The peek of `session` as the shell opens it: with what `drafts` kept for it.
    fn opened(drafts: &mut Drafts, session: Ulid) -> Peek {
        let mut peek = Peek::new(session, false);
        drafts.restore(&mut peek);
        peek
    }

    #[test]
    fn a_half_typed_reply_comes_back_after_moving_away_or_closing() {
        let (a, b) = (Ulid::new(), Ulid::new());
        let mut drafts = Drafts::default();
        let mut peek = opened(&mut drafts, a);
        peek.insert("go on");
        drafts.keep(peek);
        let other = opened(&mut drafts, b);
        assert_eq!(other.text, "", "another session has its own");
        drafts.keep(other);
        let back = opened(&mut drafts, a);
        assert_eq!(back.text, "go on");
        drafts.keep(back);
        assert_eq!(
            opened(&mut drafts, a).text,
            "go on",
            "closed and opened again"
        );
    }

    #[test]
    fn a_reply_that_was_sent_or_emptied_is_not_kept() {
        let session = Ulid::new();
        let mut drafts = Drafts::default();
        let mut peek = opened(&mut drafts, session);
        peek.insert("go on");
        drafts.keep(peek);
        let mut peek = opened(&mut drafts, session);
        peek.begin_send(true);
        drafts.keep(peek);
        assert_eq!(opened(&mut drafts, session).text, "", "it is on its way");

        let mut peek = opened(&mut drafts, session);
        peek.insert("  ");
        drafts.keep(peek);
        assert_eq!(opened(&mut drafts, session).text, "");
    }

    #[test]
    fn the_draft_of_a_session_that_is_gone_is_dropped() {
        let (gone, live) = (Ulid::new(), Ulid::new());
        let mut drafts = Drafts::default();
        for session in [gone, live] {
            let mut peek = opened(&mut drafts, session);
            peek.insert("hi");
            drafts.keep(peek);
        }
        drafts.retain(|id| id == live);
        assert_eq!(opened(&mut drafts, gone).text, "");
        assert_eq!(opened(&mut drafts, live).text, "hi");
    }

    #[test]
    fn a_restored_draft_holds_the_popover_only_once_it_takes_the_keyboard() {
        let session = Ulid::new();
        let mut drafts = Drafts::default();
        let mut peek = opened(&mut drafts, session);
        peek.insert("go on");
        drafts.keep(peek);
        let mut hovered = opened(&mut drafts, session);
        assert!(
            hovered.yields_to_hover() && !hovered.stays(false),
            "closing it loses nothing"
        );
        hovered.focus();
        hovered.focused = false;
        assert!(!hovered.yields_to_hover(), "in use now");
    }

    #[test]
    fn hover_fires_only_while_the_mouse_stays_on_the_row() {
        let (a, b) = (Ulid::new(), Ulid::new());
        let mut hover = Hover::default();
        let first = hover.enter(a);
        assert_eq!(hover.fire(first), Some(a));
        assert!(hover.is_over(a));
        assert!(!hover.is_over(b));

        // Moving to another row: the old delay is void; a late leave of the old row is ignored.
        let second = hover.enter(b);
        hover.leave(a);
        assert_eq!(hover.fire(first), None);
        assert_eq!(hover.fire(second), Some(b));

        hover.leave(b);
        assert_eq!(hover.fire(second), None);
        assert!(!hover.is_over(b));
    }

    #[test]
    fn cycling_wraps_through_the_inbox() {
        let entries = [entry(3), entry(2), entry(1)];
        let id = |i: usize| entries[i].session_id;
        assert_eq!(cycle(&entries, id(0), 1), Some(id(1)));
        assert_eq!(cycle(&entries, id(2), 1), Some(id(0)));
        assert_eq!(cycle(&entries, id(0), -1), Some(id(2)));
        // A peeked session that left the Inbox: ↓ starts at the first entry, ↑ at the last.
        assert_eq!(cycle(&entries, Ulid::new(), 1), Some(id(0)));
        assert_eq!(cycle(&entries, Ulid::new(), -1), Some(id(2)));
        assert_eq!(cycle(&[], id(0), 1), None);
    }
}
