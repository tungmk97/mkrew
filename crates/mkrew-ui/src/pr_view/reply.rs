//! The reply field of a thread and what runs for that thread.

use crate::text_box::TextBox;

/// The daemon's words for a write whose answer was lost (`server/forge.rs`).
pub const CUT: &str = "The connection was cut. Check on the page whether it arrived.";
/// The words of a request that went to the daemon and was not answered (`client.rs`).
pub const DAEMON_LOST: &str = "the daemon connection closed before replying";

/// What the user typed for one thread, and the write that runs for it.
#[derive(Debug, Default)]
pub struct ReplyBox {
    pub text: TextBox,
    /// The field is in the card.
    pub open: bool,
    sending: bool,
    resolving: bool,
    /// A reply may be on the host already: the next one is asked about first.
    again: bool,
    error: Option<String>,
}

impl ReplyBox {
    /// A press on Reply; `false` while one is on its way and for a blank text.
    pub fn begin(&mut self) -> bool {
        if self.sending || self.text.is_blank() {
            return false;
        }
        self.sending = true;
        self.error = None;
        true
    }

    /// The host has the reply.
    pub fn sent(&mut self) {
        self.text.clear();
        self.open = false;
        self.sending = false;
        self.again = false;
        self.error = None;
    }

    /// The reply was not confirmed; the text stays.
    pub fn failed(&mut self, error: String) {
        self.sending = false;
        if error == CUT {
            self.again = true;
        } else if error == DAEMON_LOST {
            self.again = true;
            self.error = Some(CUT.to_owned());
            return;
        }
        self.error = Some(error);
    }

    /// A press on Resolve or Reopen; `false` while one is on its way.
    pub fn begin_resolve(&mut self) -> bool {
        if self.resolving {
            return false;
        }
        self.resolving = true;
        self.error = None;
        true
    }

    pub fn resolved(&mut self, got: Result<(), String>) {
        self.resolving = false;
        self.error = got.err().map(|error| match error.as_str() {
            DAEMON_LOST => CUT.to_owned(),
            _ => error,
        });
    }

    pub fn sending(&self) -> bool {
        self.sending
    }

    pub fn resolving(&self) -> bool {
        self.resolving
    }

    pub fn again(&self) -> bool {
        self.again
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(text: &str) -> ReplyBox {
        ReplyBox {
            text: TextBox::from(text),
            open: true,
            ..ReplyBox::default()
        }
    }

    #[test]
    fn a_double_press_sends_once_and_a_blank_field_nothing() {
        assert!(!typed("  \n").begin());
        let mut reply = typed("Done.");
        assert!(reply.begin());
        assert!(reply.sending());
        assert!(!reply.begin());
    }

    #[test]
    fn a_failed_reply_keeps_the_text_and_a_sent_one_clears_it() {
        let mut reply = typed("Done.");
        reply.begin();
        reply.failed("git.example.com cannot be reached".into());
        assert_eq!(reply.text.text(), "Done.");
        assert_eq!(reply.error(), Some("git.example.com cannot be reached"));
        assert!(!reply.sending() && !reply.again() && reply.open);
        assert!(reply.begin());
        assert_eq!(reply.error(), None);
        reply.sent();
        assert_eq!(reply.text.text(), "");
        assert!(!reply.open && !reply.sending());
    }

    #[test]
    fn a_cut_answer_asks_before_it_is_sent_again() {
        for lost in [CUT, DAEMON_LOST] {
            let mut reply = typed("Done.");
            reply.begin();
            reply.failed(lost.into());
            assert!(reply.again(), "{lost}");
            assert_eq!(reply.text.text(), "Done.");
            // A later refusal does not take the doubt away: the first try may be there.
            reply.begin();
            reply.failed("git.example.com cannot be reached".into());
            assert!(reply.again());
            reply.begin();
            reply.sent();
            assert!(!reply.again());
        }
    }

    #[test]
    fn a_thread_is_resolved_once_per_press_and_keeps_its_reply() {
        let mut reply = typed("Done.");
        assert!(reply.begin_resolve());
        assert!(!reply.begin_resolve());
        reply.resolved(Err("sign in to git.example.com again".into()));
        assert_eq!(reply.error(), Some("sign in to git.example.com again"));
        assert_eq!(reply.text.text(), "Done.");
        assert!(reply.begin_resolve());
        reply.resolved(Ok(()));
        assert_eq!((reply.resolving(), reply.error()), (false, None));
    }
}
