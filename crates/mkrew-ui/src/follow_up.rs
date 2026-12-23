//! The follow-up field of a running / needs-input card (SPEC §10, §20B.1): the multi-line text
//! box typed on the board and sent to the card's session with `session.send`. Pure and tested
//! headlessly; `main.rs` renders it and reads keys with [`crate::task_dialog::dialog_key`].

use mkrew_protocol::SessionSendParams;
use ulid::Ulid;

use crate::task_dialog::DialogKey;
use crate::text_box::{self, TextBox};

/// What a key press in the field does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Keep it open (the draft may have changed).
    Edited,
    /// Esc: leave the field; a typed draft stays on its card (like the composer).
    Leave,
    /// Ctrl+Enter: send the draft.
    Send,
}

/// The draft of the one card whose follow-up field has the keyboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FollowUp {
    pub task_id: Ulid,
    /// The card's session when the field was opened.
    pub session_id: Ulid,
    pub text: TextBox,
    /// A `session.send` is in flight (typing goes on).
    pub busy: bool,
    /// What it sends: back in the field if it fails.
    sending: String,
    /// The send in flight: a field opened again meanwhile does not take its answer.
    pub send_id: Ulid,
    pub error: Option<String>,
}

impl FollowUp {
    pub fn new(task_id: Ulid, session_id: Ulid) -> Self {
        Self {
            task_id,
            session_id,
            text: TextBox::default(),
            busy: false,
            sending: String::new(),
            send_id: Ulid::nil(),
            error: None,
        }
    }

    /// The draft as it carries over a lost connection (spec §8): typed text, and the text whose
    /// answer was lost; nothing in flight.
    pub fn into_draft(mut self) -> Option<FollowUp> {
        self.put_back();
        if self.text.text().is_empty() {
            return None;
        }
        self.busy = false;
        self.error = None;
        Some(self)
    }

    /// Enter types a new line, Ctrl+Enter sends, Esc leaves.
    pub fn key(&mut self, key: DialogKey) -> Outcome {
        match key {
            DialogKey::Cancel => Outcome::Leave,
            DialogKey::Save => Outcome::Send,
            key => {
                if self.text.key(key) == text_box::Outcome::Edited {
                    self.error = None;
                }
                Outcome::Edited
            }
        }
    }

    /// Appends typed or pasted text.
    pub fn insert(&mut self, text: &str) {
        self.text.insert(text);
        self.error = None;
    }

    /// Empties the field and returns its `session.send` (text + Enter); `None` while one is in
    /// flight or when nothing but blanks was typed.
    pub fn begin_send(&mut self) -> Option<SessionSendParams> {
        if self.busy || self.text.is_blank() {
            return None;
        }
        self.busy = true;
        self.send_id = Ulid::new();
        self.error = None;
        self.sending = self.text.text().to_owned();
        self.text.clear();
        Some(SessionSendParams {
            session_id: self.session_id,
            text: self.sending.trim().to_owned(),
            submit: true,
        })
    }

    /// The send finished; a failure is shown and puts its text back, before what was typed since.
    pub fn sent(&mut self, result: Result<(), String>) {
        self.busy = false;
        match result {
            Ok(()) => self.sending.clear(),
            Err(error) => {
                self.put_back();
                self.error = Some(format!("Cannot send: {error}"));
            }
        }
    }

    fn put_back(&mut self) {
        let sent = std::mem::take(&mut self.sending);
        self.text.input_mut().put_back(&sent, "\n");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enter_types_a_new_line_and_ctrl_enter_sends_the_trimmed_text() {
        let session = Ulid::new();
        let mut draft = FollowUp::new(Ulid::new(), session);
        assert_eq!(draft.begin_send(), None, "nothing typed");
        for key in [
            DialogKey::Insert(" fix".into()),
            DialogKey::Enter,
            DialogKey::Insert("the testz".into()),
            DialogKey::Backspace,
            DialogKey::Insert("s ".into()),
            DialogKey::SwitchField,
        ] {
            assert_eq!(draft.key(key), Outcome::Edited);
        }
        assert_eq!(draft.key(DialogKey::Save), Outcome::Send);
        assert_eq!(
            draft.begin_send(),
            Some(SessionSendParams {
                session_id: session,
                text: "fix\nthe tests".into(),
                submit: true,
            })
        );
        assert_eq!(draft.key(DialogKey::Cancel), Outcome::Leave);
    }

    #[test]
    fn a_send_empties_the_field_and_a_failure_puts_it_back() {
        let mut draft = FollowUp::new(Ulid::new(), Ulid::new());
        draft.error = Some("Cannot send".into());
        draft.insert("one\r\ntwo");
        assert_eq!(draft.text.text(), "one\ntwo");
        assert_eq!(draft.error, None, "typing again clears the failure");

        assert!(draft.begin_send().is_some());
        assert_eq!(draft.text.text(), "", "empty before the answer");
        draft.insert("more");
        assert_eq!(draft.begin_send(), None, "one send at a time");
        draft.sent(Err("session exited".into()));
        assert_eq!(draft.text.text(), "one\ntwo\nmore");
        assert_eq!(draft.error.as_deref(), Some("Cannot send: session exited"));

        assert!(draft.begin_send().is_some());
        draft.sent(Ok(()));
        draft.insert(" \n ");
        assert_eq!(draft.begin_send(), None, "blanks only");
    }

    #[test]
    fn into_draft_keeps_typed_text_only_and_nothing_in_flight() {
        let (task, session) = (Ulid::new(), Ulid::new());
        assert_eq!(FollowUp::new(task, session).into_draft(), None);
        let mut draft = FollowUp::new(task, session);
        draft.insert("fix it");
        draft.begin_send();
        let kept = draft
            .into_draft()
            .expect("a text without an answer is kept");
        assert_eq!((kept.task_id, kept.session_id), (task, session));
        assert_eq!(kept.text.text(), "fix it");
        assert!(!kept.busy && kept.error.is_none());
    }
}
