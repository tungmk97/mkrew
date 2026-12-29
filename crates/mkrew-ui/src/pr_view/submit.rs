//! Submitting a review: what blocks it, what the footer says, and the summary with its verdict,
//! which stay with the pull request until the daemon or the host has them.
//!
//! The order of a submit: every draft save and removal is answered, then `forge.review_set`,
//! then `forge.submit`. The shell sends; [`ReviewBox`] says what is next.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::ScrollHandle;
use mkrew_protocol::{ForgeSubmitParams, PrDraft, PrLimits, PrRef, PrReview, SendState, Verdict};
use ulid::Ulid;

use super::pane::HEAD_MOVED;
use super::reply::{answer_lost, shown};
use crate::text_box::TextBox;

/// The daemon's words when a comment is on an older head than the pull request
/// (`forge/submit.rs`).
pub const FILES_CHANGED: &str = "The pull request changed. Load its files again.";

/// What the dialog says when the host has newer commits than the ones the comments are on.
pub const NEW_COMMITS: &str = "New commits arrived. Your comments were placed again.";

/// What the dialog says when the daemon's answer to a submit was lost.
pub const LOST: &str = "The connection to the daemon was lost. Nothing is sent again; the state \
                        of the review shows once it is back.";

pub const SENT: &str = "Review sent";
pub const NOT_SURE: &str = "Mkrew does not know whether everything arrived.";

pub fn verb(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Comment => "Comment",
        Verdict::Approve => "Approve",
        Verdict::RequestChanges => "Request changes",
    }
}

/// Why `verdict` with `summary` cannot be sent now; `down` says why nothing can.
pub fn blocked(
    review: &PrReview,
    limits: &PrLimits,
    verdict: Verdict,
    summary: &str,
    down: Option<&str>,
) -> Option<String> {
    if let Some(down) = down {
        return Some(down.to_owned());
    }
    match review.state {
        SendState::Sending => return Some("This review is being sent.".into()),
        // The daemon first asks the host what arrived.
        SendState::Unknown => return None,
        SendState::Draft | SendState::Partial => {}
    }
    let count = |test: fn(&PrDraft) -> bool| review.drafts.iter().filter(|d| test(d)).count();
    match count(|d| !d.finished) {
        0 => {}
        1 => return Some("1 comment is not finished. Add it to the review or discard it.".into()),
        n => {
            return Some(format!(
                "{n} comments are not finished. Add them to the review or discard them."
            ));
        }
    }
    match count(|d| d.outdated) {
        0 => {}
        1 => return Some("The lines of 1 comment moved away. Move, change or discard it.".into()),
        n => {
            return Some(format!(
                "The lines of {n} comments moved away. Move, change or discard them."
            ));
        }
    }
    if let Some(reason) = refused(limits, verdict) {
        return Some(reason.to_owned());
    }
    let nothing = verdict == Verdict::Comment
        && review.drafts.is_empty()
        && review.state != SendState::Partial;
    (summary.trim().is_empty() && (nothing || limits.summary_for.contains(&verdict)))
        .then(|| "Write a summary first.".into())
}

/// Why the host does not allow `verdict`.
pub fn refused(limits: &PrLimits, verdict: Verdict) -> Option<&str> {
    match verdict {
        Verdict::Approve => limits.approve.as_deref(),
        Verdict::RequestChanges => limits.request_changes.as_deref(),
        Verdict::Comment => None,
    }
}

/// What is said about the comments written on the web, which a submit publishes too.
pub fn web_drafts(count: Option<u32>) -> Option<String> {
    match count {
        Some(0) => None,
        Some(1) => Some(
            "1 pending comment on GitLab will be published too. It may be from an earlier try."
                .into(),
        ),
        Some(n) => Some(format!(
            "{n} pending comments on GitLab will be published too. Some may be from an earlier \
             try."
        )),
        None => Some("Mkrew could not check for pending comments on the host.".into()),
    }
}

/// The line beside the Submit button of a pane.
pub fn footer(review: &PrReview) -> String {
    match review.state {
        SendState::Sending => "Sending...".into(),
        SendState::Unknown => "Not sure what arrived".into(),
        SendState::Partial => "Comments sent, verdict missing".into(),
        SendState::Draft => match review.drafts.len() {
            0 => "No comments yet".into(),
            1 => "1 comment, not sent".into(),
            n => format!("{n} comments, not sent"),
        },
    }
}

/// "Comments sent. <verdict> failed: <reason>", also when the daemon's last try says only why.
pub fn partial_note(review: &PrReview) -> String {
    match review.message.as_deref() {
        Some(message) if message.starts_with("Comments sent.") => message.to_owned(),
        Some(message) => format!("Comments sent. {} failed: {message}", verb(review.verdict)),
        None => format!("Comments sent. {} is missing.", verb(review.verdict)),
    }
}

/// The files the comments are on with how many each has, by path; `None` last: those on no line.
pub fn files<'a>(drafts: impl Iterator<Item = &'a PrDraft>) -> Vec<(Option<&'a str>, usize)> {
    let mut files = BTreeMap::<&str, usize>::new();
    let mut general = 0;
    for draft in drafts {
        match &draft.anchor {
            Some(anchor) => *files.entry(&anchor.new_path).or_default() += 1,
            None => general += 1,
        }
    }
    (files.into_iter().map(|(path, n)| (Some(path), n)))
        .chain((general > 0).then_some((None, general)))
        .collect()
}

/// What the drafts of the pull request wait for before a submit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Drafts {
    /// A save or removal is due or on its way.
    Pending,
    /// The daemon did not take one, and why.
    Refused(String),
    Settled,
}

/// The request a submit sends next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Next {
    /// `forge.review_set` with these.
    Set(String, Verdict),
    /// `forge.submit`.
    Submit,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Phase {
    #[default]
    Idle,
    /// Pressed; the drafts are not all answered yet.
    Drafts,
    /// Pressed for a review the daemon does not take changes of: only the submit is left.
    Resume,
    /// `forge.review_set` is on its way.
    Set,
    /// `forge.submit` is on its way.
    Submit,
}

/// The summary and verdict of one pull request, what of them the daemon has, and the submit
/// that runs. Saved with the rules of the drafts: one `forge.review_set` at a time, and a
/// refused one keeps the text.
#[derive(Default)]
pub struct ReviewBox {
    field: TextBox,
    verdict: Verdict,
    /// Counts the changes of the user; `saved` is the one the daemon has.
    version: u64,
    saved: u64,
    in_flight: Option<u64>,
    /// The version the daemon refused: it is not sent again until the next change or press.
    refused: Option<u64>,
    /// The last time the daemon answered a save.
    answered_at: u64,
    phase: Phase,
    error: Option<String>,
    /// What the running submit sends: taken from the screen at the press.
    pub params: Option<ForgeSubmitParams>,
}

impl ReviewBox {
    /// One the file kept.
    pub fn restored(summary: &str, verdict: Verdict) -> ReviewBox {
        ReviewBox {
            field: TextBox::from(summary),
            verdict,
            version: 1,
            ..ReviewBox::default()
        }
    }

    /// What the file keeps; `None` when the daemon has it.
    pub fn saved(&self) -> Option<(String, Verdict)> {
        (self.version != self.saved).then(|| (self.field.text().to_owned(), self.verdict))
    }

    /// The daemon never took it, and it says something.
    pub fn only_here(&self) -> bool {
        self.saved == 0 && !self.field.is_blank()
    }

    pub fn text(&self) -> &str {
        self.field.text()
    }

    pub fn field(&self) -> &TextBox {
        &self.field
    }

    pub fn verdict(&self) -> Verdict {
        self.verdict
    }

    /// A submit runs.
    pub fn sending(&self) -> bool {
        self.phase != Phase::Idle
    }

    /// Why the last save or submit did not work.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// Shows why something else of the review did not work.
    pub fn show_error(&mut self, error: String) {
        self.error = Some(shown(error));
    }

    /// A key or a click in the summary. The caller lets no key change it while a submit runs.
    pub fn edit<T>(&mut self, edit: impl FnOnce(&mut TextBox) -> T) -> T {
        let before = self.field.text().to_owned();
        let got = edit(&mut self.field);
        if self.field.text() != before {
            self.version += 1;
        }
        got
    }

    pub fn set_verdict(&mut self, verdict: Verdict) {
        if !self.sending() && verdict != self.verdict {
            self.verdict = verdict;
            self.version += 1;
        }
    }

    /// The `forge.review_set` of the typing that rested; it counts as on its way.
    pub fn due(&mut self) -> Option<(String, Verdict)> {
        let idle = self.phase == Phase::Idle && self.in_flight.is_none();
        if !idle || self.version == self.saved || self.refused == Some(self.version) {
            return None;
        }
        self.in_flight = Some(self.version);
        Some((self.field.text().to_owned(), self.verdict))
    }

    /// The answer of `forge.review_set`; the submit, when it waited for this one.
    pub fn answered(&mut self, got: Result<(), String>) -> Option<Next> {
        let flight = self.in_flight.take()?;
        match got {
            Ok(()) => {
                self.saved = flight;
                self.refused = None;
                if self.phase == Phase::Set {
                    self.phase = Phase::Submit;
                    return Some(Next::Submit);
                }
            }
            Err(error) => {
                self.refused = Some(flight);
                self.stop(error);
            }
        }
        None
    }

    /// When the answer of the last save came: a review asked for before it may be older.
    pub fn answered_at(&mut self, tick: u64) {
        self.answered_at = tick;
    }

    /// A press on Submit; `false` while one runs. `resume`: the daemon takes no changes of the
    /// review, it only checks and finishes it.
    pub fn press(&mut self, resume: bool) -> bool {
        if self.sending() {
            return false;
        }
        self.error = None;
        self.refused = None;
        self.phase = if resume { Phase::Resume } else { Phase::Drafts };
        true
    }

    /// What the running submit sends now, when the drafts are as `drafts` says.
    pub fn advance(&mut self, drafts: Drafts) -> Option<Next> {
        match self.phase {
            Phase::Resume => {
                self.phase = Phase::Submit;
                Some(Next::Submit)
            }
            Phase::Drafts => match drafts {
                Drafts::Pending => None,
                Drafts::Refused(error) => {
                    self.stop(error);
                    None
                }
                // One of the typing is on its way: its answer comes first.
                Drafts::Settled if self.in_flight.is_some() => None,
                Drafts::Settled => {
                    self.phase = Phase::Set;
                    self.in_flight = Some(self.version);
                    Some(Next::Set(self.field.text().to_owned(), self.verdict))
                }
            },
            Phase::Idle | Phase::Set | Phase::Submit => None,
        }
    }

    /// A save before the submit was refused. A running `forge.submit` is not stopped by it.
    fn stop(&mut self, error: String) {
        if self.phase != Phase::Submit {
            self.phase = Phase::Idle;
        }
        self.error = Some(shown(error));
    }

    /// Everything arrived: nothing of the review is left.
    pub fn sent(&mut self) {
        self.field = TextBox::default();
        self.verdict = Verdict::Comment;
        self.saved = self.version;
        self.phase = Phase::Idle;
        self.error = None;
    }

    /// The submit did not finish; the text stays.
    pub fn failed(&mut self, error: String) {
        self.phase = Phase::Idle;
        self.error = Some(match error.as_str() {
            HEAD_MOVED | FILES_CHANGED => NEW_COMMITS.to_owned(),
            lost if answer_lost(lost) => LOST.to_owned(),
            _ => error,
        });
    }

    /// The daemon's review can be changed again: what it refused goes out once more.
    pub fn retry(&mut self) {
        self.refused = None;
        self.error = None;
    }

    /// The connection is new: a save on its way is sent again, a submit is not.
    pub fn reconnected(&mut self) {
        self.in_flight = None;
        self.refused = None;
        if self.sending() {
            self.phase = Phase::Idle;
            self.error = Some(LOST.to_owned());
        }
    }

    /// The daemon's summary and verdict in a review asked for at `asked`: they replace what it
    /// has, never what it has not.
    pub fn adopt(&mut self, review: &PrReview, asked: u64) {
        let clean = self.version == self.saved && self.in_flight.is_none();
        if !clean || self.sending() || self.answered_at > asked {
            return;
        }
        if review.summary != self.field.text() {
            self.field = TextBox::from(review.summary.as_str());
        }
        self.verdict = review.verdict;
    }
}

/// The open Submit dialog; what was typed in it is in the [`ReviewBox`] of its pull request.
pub struct SubmitDialog {
    /// The pane it was opened from: its review, limits and head.
    pub pane: Ulid,
    pub pr: PrRef,
    /// The `forge.review` whose answer is waited for; Submit is off until it came.
    pub waits: Option<u64>,
    /// `forge.unlock` is on its way.
    pub unlocking: bool,
    /// Of the summary field.
    pub scroll: ScrollHandle,
    pub reveal: Rc<Cell<bool>>,
}

impl SubmitDialog {
    pub fn new(pane: Ulid, pr: PrRef) -> SubmitDialog {
        SubmitDialog {
            pane,
            pr,
            waits: Some(0),
            unlocking: false,
            scroll: ScrollHandle::new(),
            reveal: Rc::default(),
        }
    }

    /// The answer of the review request `serial` came.
    pub fn answered(&mut self, serial: u64) {
        if self.waits.is_some_and(|since| serial >= since) {
            self.waits = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::{
        LineRef, PrAnchor, PrDraft, PrLimits, PrRef, PrReview, SendState, Verdict,
    };
    use ulid::Ulid;

    use super::*;

    fn draft(n: u64) -> PrDraft {
        let line = LineRef {
            old: None,
            new: Some(3),
        };
        PrDraft {
            id: Ulid::from_parts(n, 1),
            author: "user".into(),
            body: "Cap the wait.".into(),
            finished: true,
            anchor: Some(PrAnchor {
                old_path: "src/a.rs".into(),
                new_path: "src/a.rs".into(),
                start: line,
                end: line,
                start_at: None,
                end_at: None,
            }),
            quote: String::new(),
            head: "h1".into(),
            diff_hash: None,
            outdated: false,
        }
    }

    fn review_with(drafts: u64) -> PrReview {
        PrReview {
            pr: PrRef {
                account_id: Ulid::from_parts(1, 1),
                path: "acme/shop".into(),
                number: 12,
            },
            summary: String::new(),
            verdict: Verdict::Comment,
            state: SendState::Draft,
            message: None,
            drafts: (0..drafts).map(draft).collect(),
            other_drafts: Some(0),
        }
    }

    #[test]
    fn what_blocks_a_submit() {
        let limits = PrLimits {
            approve: Some("You already approved it.".into()),
            ..PrLimits::default()
        };
        let review = |change: &dyn Fn(&mut PrReview)| {
            let mut r = review_with(1);
            change(&mut r);
            r
        };
        let ask = |r: &PrReview, verdict, summary| blocked(r, &limits, verdict, summary, None);
        let plain = review(&|_| ());
        assert_eq!(ask(&plain, Verdict::Comment, ""), None);
        assert_eq!(
            ask(&plain, Verdict::Approve, "").as_deref(),
            Some("You already approved it.")
        );
        assert_eq!(
            blocked(
                &plain,
                &limits,
                Verdict::Comment,
                "",
                Some("git.example.com is offline.")
            )
            .as_deref(),
            Some("git.example.com is offline.")
        );
        assert_eq!(
            ask(
                &review(&|r| r.drafts[0].finished = false),
                Verdict::Comment,
                ""
            )
            .as_deref(),
            Some("1 comment is not finished. Add it to the review or discard it.")
        );
        assert_eq!(
            ask(
                &review(&|r| r.drafts[0].outdated = true),
                Verdict::Comment,
                ""
            )
            .as_deref(),
            Some("The lines of 1 comment moved away. Move, change or discard it.")
        );
        assert_eq!(
            ask(&review(&|r| r.drafts.clear()), Verdict::Comment, " ").as_deref(),
            Some("Write a summary first.")
        );
        assert_eq!(
            ask(
                &review(&|r| r.state = SendState::Sending),
                Verdict::Comment,
                ""
            )
            .as_deref(),
            Some("This review is being sent.")
        );
    }

    #[test]
    fn an_unknown_or_partial_review_can_always_be_tried() {
        let mut review = review_with(1);
        review.drafts[0].outdated = true;
        review.state = SendState::Unknown;
        assert_eq!(
            blocked(&review, &PrLimits::default(), Verdict::Comment, "", None),
            None
        );
        let mut review = review_with(0);
        review.state = SendState::Partial;
        assert_eq!(
            blocked(&review, &PrLimits::default(), Verdict::Comment, "", None),
            None
        );
    }

    #[test]
    fn a_host_that_needs_a_summary_says_so() {
        let limits = PrLimits {
            summary_for: vec![Verdict::RequestChanges],
            ..PrLimits::default()
        };
        assert!(blocked(&review_with(2), &limits, Verdict::RequestChanges, "", None).is_some());
        assert!(
            blocked(
                &review_with(2),
                &limits,
                Verdict::RequestChanges,
                "Please split it",
                None
            )
            .is_none()
        );
    }

    #[test]
    fn pending_comments_of_the_web_are_named() {
        assert_eq!(web_drafts(Some(0)), None);
        assert_eq!(
            web_drafts(Some(2)).unwrap(),
            "2 pending comments on GitLab will be published too. Some may be from an earlier try."
        );
        assert_eq!(
            web_drafts(Some(1)).unwrap(),
            "1 pending comment on GitLab will be published too. It may be from an earlier try."
        );
        assert_eq!(
            web_drafts(None).unwrap(),
            "Mkrew could not check for pending comments on the host."
        );
    }

    #[test]
    fn the_footer_says_where_the_review_is() {
        let in_state = |drafts, state| {
            let mut review = review_with(drafts);
            review.state = state;
            footer(&review)
        };
        assert_eq!(in_state(0, SendState::Draft), "No comments yet");
        assert_eq!(in_state(1, SendState::Draft), "1 comment, not sent");
        assert_eq!(in_state(2, SendState::Draft), "2 comments, not sent");
        assert_eq!(in_state(2, SendState::Sending), "Sending...");
        assert_eq!(in_state(2, SendState::Unknown), "Not sure what arrived");
        assert_eq!(
            in_state(0, SendState::Partial),
            "Comments sent, verdict missing"
        );
    }

    #[test]
    fn a_partial_send_names_the_verdict_that_is_missing() {
        let mut review = review_with(0);
        review.verdict = Verdict::Approve;
        review.message = Some("Comments sent. Approve failed: no.".into());
        assert_eq!(partial_note(&review), "Comments sent. Approve failed: no.");
        // A later try says only why.
        review.message = Some("git.example.com answered 422".into());
        assert_eq!(
            partial_note(&review),
            "Comments sent. Approve failed: git.example.com answered 422"
        );
    }

    fn typed(text: &str) -> ReviewBox {
        let mut review = ReviewBox::default();
        review.edit(|field| field.insert(text));
        review
    }

    #[test]
    fn one_press_sends_one_submit() {
        let mut review = typed("Good.");
        assert!(review.press(false));
        assert!(!review.press(false));
        assert!(matches!(
            review.advance(Drafts::Settled),
            Some(Next::Set(..))
        ));
        assert_eq!(review.answered(Ok(())), Some(Next::Submit));
        assert!(!review.press(false));
        assert_eq!(review.advance(Drafts::Settled), None);
        review.sent();
        assert!(!review.sending());
        assert_eq!((review.text(), review.saved()), ("", None));
    }

    #[test]
    fn drafts_then_the_summary_then_the_submit() {
        let mut review = typed("Good.");
        // A save of the typing is on its way at the press.
        assert!(review.due().is_some());
        assert!(review.press(false));
        assert_eq!(review.advance(Drafts::Pending), None);
        // Its answer does not submit: the drafts are not there yet.
        assert_eq!(review.answered(Ok(())), None);
        assert_eq!(review.advance(Drafts::Pending), None);
        assert_eq!(
            review.advance(Drafts::Settled),
            Some(Next::Set("Good.".into(), Verdict::Comment))
        );
        assert_eq!(review.advance(Drafts::Settled), None);
        assert_eq!(review.answered(Ok(())), Some(Next::Submit));
    }

    #[test]
    fn a_refusal_stops_the_submit_and_keeps_the_text() {
        let mut review = typed("Good.");
        review.set_verdict(Verdict::Approve);
        review.press(false);
        review.advance(Drafts::Settled);
        assert_eq!(review.answered(Err("locked".into())), None);
        assert_eq!(
            (review.text(), review.verdict(), review.error()),
            ("Good.", Verdict::Approve, Some("locked"))
        );
        assert!(!review.sending());
        // Not sent again by itself, sent again by the next press.
        assert_eq!(review.due(), None);
        assert!(review.press(false));
        assert!(matches!(
            review.advance(Drafts::Settled),
            Some(Next::Set(..))
        ));
        review.answered(Ok(()));
        // The same for a draft that was refused, and for the submit itself.
        review.failed("git.example.com is offline".into());
        assert_eq!(review.text(), "Good.");
        review.press(false);
        assert_eq!(review.advance(Drafts::Refused("too long".into())), None);
        assert_eq!(review.error(), Some("too long"));
        assert!(!review.sending());
    }

    #[test]
    fn a_review_that_is_not_sure_goes_out_at_once() {
        // The daemon refuses changes of it, so nothing is saved first.
        let mut review = typed("Good.");
        assert!(review.press(true));
        assert_eq!(review.advance(Drafts::Pending), Some(Next::Submit));
    }

    #[test]
    fn a_lost_connection_sends_no_submit_again() {
        let mut review = typed("Good.");
        review.press(false);
        review.advance(Drafts::Settled);
        review.answered(Ok(()));
        review.reconnected();
        assert!(!review.sending());
        assert_eq!(review.advance(Drafts::Settled), None);
        assert_eq!(review.error(), Some(LOST));
        // A typed text the daemon has not confirmed goes out again.
        review.edit(|field| field.insert("!"));
        assert!(review.due().is_some());
        review.reconnected();
        assert_eq!(review.due(), Some(("Good.!".to_owned(), Verdict::Comment)));
    }

    #[test]
    fn the_daemons_summary_replaces_only_what_it_has() {
        let mut daemon = review_with(0);
        daemon.summary = "From the daemon".into();
        daemon.verdict = Verdict::Approve;
        let mut review = ReviewBox::default();
        review.adopt(&daemon, 1);
        assert_eq!(
            (review.text(), review.verdict()),
            ("From the daemon", Verdict::Approve)
        );
        review.edit(|field| field.insert("!"));
        review.adopt(&daemon, 2);
        assert_eq!(review.text(), "From the daemon!");
        // An answer asked for before the save was confirmed is older than it.
        assert!(review.due().is_some());
        review.answered(Ok(()));
        review.answered_at(5);
        review.adopt(&daemon, 4);
        assert_eq!(review.text(), "From the daemon!");
    }

    #[test]
    fn an_unsaved_summary_is_kept_and_sent_after_a_restart() {
        let mut review = typed("Good.");
        review.set_verdict(Verdict::RequestChanges);
        let (text, verdict) = review.saved().unwrap();
        let mut back = ReviewBox::restored(&text, verdict);
        assert_eq!(
            back.due(),
            Some(("Good.".to_owned(), Verdict::RequestChanges))
        );
        back.answered(Ok(()));
        assert_eq!(back.saved(), None);
    }

    #[test]
    fn the_dialog_lists_the_files_of_the_comments() {
        let mut review = review_with(3);
        review.drafts[2].anchor = None;
        assert_eq!(
            files(review.drafts.iter()),
            [(Some("src/a.rs"), 2), (None, 1)]
        );
    }
}
