//! Submitting a review: what blocks it, what the footer says, and the summary with its verdict,
//! which stay with the pull request until the daemon or the host has them.
//!
//! The order of a submit: every draft save and removal is answered, then `forge.review_set`,
//! then `forge.submit`. The shell sends; [`ReviewBox`] says what is next.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::ScrollHandle;
use mkrew_protocol::{
    ForgeKind, ForgeMergeParams, ForgeSubmitParams, MergeMethod, PrDraft, PrLimits, PrRef,
    PrReview, PrState, SendState, Verdict,
};
use ulid::Ulid;

use super::data::PrData;
use super::long_noun;
use super::pane::HEAD_MOVED;
use super::reply::shown;
use crate::client::{CUT, answer_lost};
use crate::text_box::TextBox;

/// The daemon's words when a comment is on an older head than the pull request
/// (`forge/submit.rs`).
pub const FILES_CHANGED: &str = "The pull request changed. Load its files again.";

/// What the dialog says when the host has newer commits than the ones the comments are on.
pub const NEW_COMMITS: &str = "New commits arrived. Your comments were placed again.";

/// What the dialog says when the daemon's answer to a submit was lost.
pub const LOST: &str = "The connection to the daemon was lost. Nothing is sent again; the state \
                        of the review shows once it is back.";

/// What the dialog says when the connection was lost before `forge.submit` went out.
pub const NOT_SENT: &str = "The connection to the daemon was lost before the review went out. \
                            Nothing was sent.";

/// Why Merge waits after its dialog opened.
pub const CHECKING: &str = "Checking your review…";

/// The warning of a Merge dialog whose `forge.review` failed.
pub const NOT_CHECKED: &str = "Mkrew could not check whether you have an unsent review.";

/// Why the open Merge dialog cannot merge any more.
pub const NEW_HEAD: &str = "New commits arrived.";
pub const NEW_TARGET: &str = "The target branch changed.";

/// What the Merge dialog calls `method`. A fast-forward project of GitLab makes no merge
/// commit, so it is only "Merge" there.
pub fn method_name(method: MergeMethod, kind: ForgeKind) -> &'static str {
    match (method, kind) {
        (MergeMethod::Merge, ForgeKind::Github) => "Merge commit",
        (MergeMethod::Merge, ForgeKind::Gitlab) => "Merge",
        (MergeMethod::Squash, _) => "Squash and merge",
        (MergeMethod::Rebase, _) => "Rebase and merge",
    }
}

/// Why nothing went out when the file of unsent texts cannot be written.
pub const UNSAVED: &str = "Nothing was sent: Mkrew could not save your unsent texts first";
pub const SENT: &str = "Review sent";
pub const NOT_SURE: &str = "Mkrew does not know whether everything arrived.";

pub fn verb(verdict: Verdict) -> &'static str {
    match verdict {
        Verdict::Comment => "Comment",
        Verdict::Approve => "Approve",
        Verdict::RequestChanges => "Request changes",
    }
}

/// Why nothing is sent to a pull request that is merged or closed.
pub fn over(state: PrState, kind: ForgeKind) -> Option<String> {
    let word = match state {
        PrState::Open => return None,
        PrState::Merged => "merged",
        PrState::Closed => "closed",
    };
    Some(format!("This {} is {word}.", long_noun(kind)))
}

/// What a merge leaves behind: a review of `pr` that did not arrive, as the UI knows it, with
/// the drafts and the summary the daemon does not have yet. `daemon` is its last `forge.review`.
pub fn merge_warning(prs: &PrData, pr: &PrRef, daemon: Option<&PrReview>) -> Option<String> {
    let text = match prs.send_state(pr, daemon) {
        SendState::Unknown => "Mkrew does not know whether your review arrived.",
        SendState::Sending => "Your review is still being sent.",
        SendState::Partial => "The verdict of your review is not sent.",
        SendState::Draft => match prs.tally(pr).total {
            0 if (prs.review_box(pr)).is_none_or(|r| r.text().trim().is_empty()) => return None,
            0 => "Your review is not sent.",
            1 => "Your review with 1 comment is not sent.",
            n => return Some(format!("Your review with {n} comments is not sent.")),
        },
    };
    Some(text.to_owned())
}

/// What an answer of `forge.merge` does.
#[derive(Debug, PartialEq, Eq)]
pub enum AfterMerge {
    Done,
    /// The user has not seen that head: the dialog goes, the pane says this and reads again.
    NewCommits(String),
    /// It may have arrived: the dialog goes and the pane says this. Nothing is sent again.
    Cut(String),
    /// A refusal the open dialog shows, to be pressed again.
    InDialog(String),
    /// The same with the dialog closed meanwhile.
    InPane(String),
}

/// `open`: the dialog that sent it is still there.
pub fn after_merge(got: Result<(), String>, open: bool, kind: ForgeKind) -> AfterMerge {
    match got {
        Ok(()) => AfterMerge::Done,
        Err(error) if error == HEAD_MOVED => {
            AfterMerge::NewCommits(format!("The {} has new commits.", long_noun(kind)))
        }
        Err(error) if answer_lost(&error) => AfterMerge::Cut(CUT.to_owned()),
        Err(error) if open => AfterMerge::InDialog(error),
        Err(error) => AfterMerge::InPane(error),
    }
}

/// Why the host does not allow a merge now.
pub fn merge_refused(limits: &PrLimits) -> Option<&str> {
    let none =
        || (limits.merge_methods.is_empty()).then_some("The repository allows no way of merging.");
    limits.merge.as_deref().or_else(none)
}

/// The open Merge dialog: the head it was opened with, and how to merge.
pub struct MergeDialog {
    /// What the user saw when the dialog opened; the only commit it asks to merge.
    pub head: String,
    /// The same for the branch it goes into.
    pub target: String,
    /// What the host allows, never empty.
    pub methods: Vec<MergeMethod>,
    pub method: MergeMethod,
    pub delete_branch: bool,
    /// Why the last merge was refused.
    pub error: Option<String>,
    sending: bool,
    /// Whether `forge.review`, asked as the dialog opened, was answered: `false` = it failed.
    checked: Option<bool>,
}

impl MergeDialog {
    /// `None` while the host does not allow a merge.
    pub fn new(head: String, target: String, limits: &PrLimits) -> Option<MergeDialog> {
        if merge_refused(limits).is_some() {
            return None;
        }
        Some(MergeDialog {
            head,
            target,
            methods: limits.merge_methods.clone(),
            method: *limits.merge_methods.first()?,
            delete_branch: limits.delete_branch,
            error: None,
            sending: false,
            checked: None,
        })
    }

    pub fn sending(&self) -> bool {
        self.sending
    }

    /// The review was answered (`true`) or could not be asked.
    pub fn review_heard(&mut self, ok: bool) {
        self.checked = Some(ok);
    }

    /// The warning over the buttons; none while the review is asked.
    pub fn warning(&self, prs: &PrData, pr: &PrRef, daemon: Option<&PrReview>) -> Option<String> {
        match self.checked? {
            true => merge_warning(prs, pr, daemon),
            false => Some(NOT_CHECKED.to_owned()),
        }
    }

    /// One press, one request: `None` while one is on its way.
    pub fn begin(&mut self, pr: &PrRef) -> Option<ForgeMergeParams> {
        if self.sending {
            return None;
        }
        self.sending = true;
        self.error = None;
        Some(ForgeMergeParams {
            pr: pr.clone(),
            head: self.head.clone(),
            target: self.target.clone(),
            method: self.method,
            delete_branch: self.delete_branch,
        })
    }

    pub fn failed(&mut self, error: String) {
        self.sending = false;
        self.error = Some(error);
    }

    /// Why Merge cannot be pressed: `down` stops every write, `head`, `target` and `limits`
    /// are what the pane knows now.
    pub fn blocked(
        &self,
        head: &str,
        target: &str,
        limits: &PrLimits,
        down: Option<&str>,
    ) -> Option<String> {
        down.or_else(|| (head != self.head).then_some(NEW_HEAD))
            .or_else(|| (target != self.target).then_some(NEW_TARGET))
            .or_else(|| merge_refused(limits))
            .or_else(|| self.checked.is_none().then_some(CHECKING))
            .map(str::to_owned)
    }
}

/// Why `verdict` with `summary` cannot be sent now; `down` says why nothing can.
pub fn blocked_by(
    state: SendState,
    tally: &Tally,
    limits: &PrLimits,
    verdict: Verdict,
    summary: &str,
    down: Option<&str>,
) -> Option<String> {
    if let Some(down) = down {
        return Some(down.to_owned());
    }
    match state {
        SendState::Sending => return Some("This review is being sent.".into()),
        // The daemon first asks the host what arrived.
        SendState::Unknown => return None,
        SendState::Draft | SendState::Partial => {}
    }
    match tally.unfinished {
        0 => {}
        1 => return Some("1 comment is not finished. Add it to the review or discard it.".into()),
        n => {
            return Some(format!(
                "{n} comments are not finished. Add them to the review or discard them."
            ));
        }
    }
    match tally.outdated {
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
    let nothing = verdict == Verdict::Comment && tally.total == 0 && state != SendState::Partial;
    (summary.trim().is_empty() && (nothing || limits.summary_for.contains(&verdict)))
        .then(|| SUMMARY_NEEDED.into())
}

/// Why Submit is off while the host wants a summary: the field says it too.
pub const SUMMARY_NEEDED: &str = "Write a summary first.";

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

/// The line beside the Submit button of a pane, for `comments` that are not sent.
pub fn footer_of(state: SendState, comments: usize) -> String {
    match state {
        SendState::Sending => "Sending...".into(),
        SendState::Unknown => "Not sure what arrived".into(),
        SendState::Partial => "Comments sent, verdict missing".into(),
        SendState::Draft => match comments {
            // Not "no comments": the pull request may have many; these are the unsent ones.
            0 => "No draft comments".into(),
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

/// What the footer and the dialog need of the comments: made when they change, not on each
/// draw.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub total: usize,
    pub unfinished: usize,
    pub outdated: usize,
    /// The files the comments are on with how many each has, by path; `None` last: those on no
    /// line.
    pub files: Vec<(Option<String>, usize)>,
}

impl Tally {
    pub fn of<'a>(drafts: impl Iterator<Item = &'a PrDraft>) -> Tally {
        let mut tally = Tally::default();
        let mut files = BTreeMap::<&str, usize>::new();
        let mut general = 0;
        for draft in drafts {
            tally.total += 1;
            tally.unfinished += usize::from(!draft.finished);
            tally.outdated += usize::from(draft.outdated);
            match &draft.anchor {
                Some(anchor) => *files.entry(&anchor.new_path).or_default() += 1,
                None => general += 1,
            }
        }
        tally.files = (files.into_iter())
            .map(|(path, n)| (Some(path.to_owned()), n))
            .chain((general > 0).then_some((None, general)))
            .collect();
        tally
    }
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
    /// It saw a review of the daemon: before that it may not know what the daemon holds, so
    /// it sends nothing.
    adopted: bool,
    /// The summary that went out with the last `forge.submit`, until the daemon says what became
    /// of it.
    sent_text: Option<String>,
    /// `forge.unlock` is on its way, with or without a dialog.
    unlocking: bool,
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

    /// Marks an Unlock as on its way; `false` while one already is.
    pub fn begin_unlock(&mut self) -> bool {
        !std::mem::replace(&mut self.unlocking, true)
    }

    /// It was answered.
    pub fn unlocked(&mut self) {
        self.unlocking = false;
    }

    pub fn unlocking(&self) -> bool {
        self.unlocking
    }

    pub fn adopted(&self) -> bool {
        self.adopted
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
        let idle = self.adopted && self.phase == Phase::Idle && self.in_flight.is_none();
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
                    // Nothing was typed since the save: the box holds what the submit sends.
                    self.sent_text = Some(self.field.text().to_owned());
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
        let lost = self.sending() && self.phase != Phase::Submit && answer_lost(&error);
        if self.phase != Phase::Submit {
            self.phase = Phase::Idle;
        }
        self.error = Some(if lost {
            NOT_SENT.to_owned()
        } else {
            shown(error)
        });
    }

    /// `forge.submit` did not go out.
    pub fn not_sent(&mut self, error: String) {
        self.phase = Phase::Idle;
        self.sent_text = None;
        self.error = Some(error);
    }

    /// Everything arrived. Text the daemon never had stays, as the start of the next review.
    pub fn sent(&mut self) {
        let had = self.version == self.saved || self.holds_sent();
        self.sent_text = None;
        if had {
            self.field = TextBox::default();
            self.verdict = Verdict::Comment;
            self.saved = self.version;
        }
        self.phase = Phase::Idle;
        self.error = None;
    }

    fn holds_sent(&self) -> bool {
        self.sent_text.as_deref() == Some(self.field.text())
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
        self.unlocking = false;
        self.in_flight = None;
        self.refused = None;
        if self.sending() {
            self.error = Some(match self.phase {
                Phase::Submit => LOST.to_owned(),
                _ => NOT_SENT.to_owned(),
            });
            self.phase = Phase::Idle;
        }
    }

    /// The daemon's summary and verdict in a review asked for at `asked`: they replace what it
    /// has, never what it has not.
    pub fn adopt(&mut self, review: &PrReview, asked: u64) {
        self.adopted = true;
        if !self.sending() {
            match review.state {
                // The sent summary is on the host: it must not be posted again.
                SendState::Partial => {
                    if self.holds_sent() {
                        self.field = TextBox::default();
                        // The daemon dropped it too; only a changed verdict is left to save.
                        if self.verdict == review.verdict {
                            self.saved = self.version;
                        }
                    }
                    self.sent_text = None;
                }
                SendState::Draft => self.sent_text = None,
                SendState::Sending | SendState::Unknown => {}
            }
        }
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
    pub waits: bool,
    /// Why it did not come; asking again is offered.
    pub failed: Option<String>,
    /// The host has new commits: the files of the whole pull request are listed before the
    /// review is asked.
    pub relist: bool,
    /// `forge.unlock` is on its way.
    pub unlocking: bool,
    /// A new connection asks again for a review that was here: the summary takes keys
    /// meanwhile.
    typable: bool,
    /// Of the summary field.
    pub scroll: ScrollHandle,
    pub reveal: Rc<Cell<bool>>,
}

impl SubmitDialog {
    pub fn new(pane: Ulid, pr: PrRef) -> SubmitDialog {
        SubmitDialog {
            pane,
            pr,
            waits: true,
            failed: None,
            relist: false,
            unlocking: false,
            typable: false,
            scroll: ScrollHandle::new(),
            reveal: Rc::default(),
        }
    }

    /// The review is asked again: Submit, the summary and the verdicts are locked until it
    /// is here.
    pub fn ask(&mut self) {
        self.waits = true;
        self.failed = None;
    }

    /// A new connection: the review is asked again, and the summary that was being typed
    /// stays open to the keyboard.
    pub fn reconnected(&mut self) {
        self.unlocking = false;
        self.typable |= !self.waits;
        self.ask();
    }

    /// Whether the summary and the verdicts are off; `locked` while the review is on its way.
    pub fn summary_off(&self, locked: bool) -> bool {
        (self.waits && !self.typable) || locked
    }

    /// The answer to it. A failed one keeps the lock; asking again is offered. Not yet while
    /// Unlock runs or the files of new commits are not listed: what is known is old.
    pub fn answered(&mut self, got: Result<(), String>) {
        if !self.waits {
            return;
        }
        match got {
            Ok(()) if !self.relist && !self.unlocking => {
                self.waits = false;
                self.typable = false;
                self.failed = None;
            }
            Ok(()) => {}
            Err(error) => self.failed = Some(shown(error)),
        }
    }
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::{
        ForgeKind, LineRef, MergeMethod, PrAnchor, PrDraft, PrLimits, PrRef, PrReview, PrState,
        SendState, Verdict,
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

    fn blocked(
        review: &PrReview,
        limits: &PrLimits,
        verdict: Verdict,
        summary: &str,
        down: Option<&str>,
    ) -> Option<String> {
        let tally = Tally::of(review.drafts.iter());
        blocked_by(review.state, &tally, limits, verdict, summary, down)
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
            footer_of(review.state, review.drafts.len())
        };
        assert_eq!(in_state(0, SendState::Draft), "No draft comments");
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
        review.adopt(&review_with(0), 0);
        review.edit(|field| field.insert(text));
        review
    }

    fn partial(summary: &str) -> PrReview {
        let mut review = review_with(0);
        review.summary = summary.into();
        review.state = SendState::Partial;
        review
    }

    /// A box whose submit of "Good." went out.
    fn submitted() -> ReviewBox {
        let mut review = typed("Good.");
        review.press(false);
        review.advance(Drafts::Settled);
        review.answered(Ok(()));
        review
    }

    #[test]
    fn a_published_summary_is_not_kept_to_be_posted_again() {
        let mut review = submitted();
        review.failed("Comments sent. Approve failed: no.".into());
        review.adopt(&partial(""), 1);
        assert_eq!((review.text(), review.saved()), ("", None));
        // Also when the verdict was changed before the daemon's review came.
        let mut review = submitted();
        review.failed("no".into());
        review.set_verdict(Verdict::Approve);
        review.adopt(&partial(""), 1);
        assert_eq!(review.text(), "");
        assert_eq!(review.saved(), Some((String::new(), Verdict::Approve)));
        // Text written after the send is a new summary.
        let mut review = submitted();
        review.failed("no".into());
        review.edit(|field| field.insert(" More."));
        review.adopt(&partial(""), 1);
        assert_eq!(review.text(), "Good. More.");
        // A refusal that published nothing keeps the text.
        let mut review = submitted();
        review.failed("no".into());
        let mut draft = review_with(0);
        draft.summary = "Good.".into();
        review.adopt(&draft, 1);
        assert_eq!(review.text(), "Good.");
    }

    #[test]
    fn a_box_that_never_saw_the_daemons_review_sends_nothing() {
        let mut review = ReviewBox::restored("From the file", Verdict::Comment);
        assert_eq!(review.due(), None);
        let mut daemon = review_with(0);
        daemon.summary = "Older".into();
        review.adopt(&daemon, 1);
        assert_eq!(review.text(), "From the file");
        assert_eq!(
            review.due(),
            Some(("From the file".to_owned(), Verdict::Comment))
        );
    }

    #[test]
    fn a_sent_review_clears_only_what_the_daemon_had() {
        // A review that was only checked and finished: what was typed never reached it.
        let mut review = typed("Not saved yet.");
        review.press(true);
        review.advance(Drafts::Settled);
        review.sent();
        assert_eq!(review.text(), "Not saved yet.");
        assert!(review.saved().is_some());
    }

    #[test]
    fn a_summary_that_never_went_out_with_a_submit_is_not_taken_for_published() {
        for lost in [false, true] {
            let mut review = typed("");
            review.adopt(&partial(""), 1);
            review.edit(|field| field.insert("New."));
            review.press(false);
            review.advance(Drafts::Settled);
            if lost {
                review.reconnected();
            } else {
                review.answered(Err("no".into()));
            }
            review.adopt(&partial(""), 2);
            assert_eq!(review.text(), "New.", "lost: {lost}");
        }
    }

    #[test]
    fn check_and_finish_keeps_a_summary_that_was_never_saved() {
        let mut review = typed("Newer.");
        review.press(false);
        review.advance(Drafts::Settled);
        review.answered(Err("no".into()));
        review.press(true);
        review.advance(Drafts::Settled);
        review.sent();
        assert_eq!(review.text(), "Newer.");
    }

    #[test]
    fn a_connection_lost_before_the_submit_says_nothing_was_sent() {
        for at in 0..3 {
            let mut review = typed("Good.");
            review.press(at == 2);
            if at == 1 {
                review.advance(Drafts::Settled);
            }
            review.reconnected();
            assert_eq!(review.error(), Some(NOT_SENT), "{at}");
        }
        // The same when the save before it lost its answer.
        let mut review = typed("Good.");
        review.press(false);
        review.advance(Drafts::Settled);
        review.answered(Err(crate::client::CLOSED_BEFORE_REPLY.into()));
        assert_eq!(review.error(), Some(NOT_SENT));
    }

    #[test]
    fn the_dialog_stays_locked_until_the_review_it_asked_for() {
        let mut dialog = SubmitDialog::new(Ulid::from_parts(9, 9), review_with(0).pr);
        assert!(dialog.waits);
        // A failure keeps the lock and says why; asking again forgets it.
        dialog.answered(Err("git.example.com is offline".into()));
        assert!(dialog.waits);
        assert_eq!(dialog.failed.as_deref(), Some("git.example.com is offline"));
        dialog.ask();
        assert_eq!(dialog.failed, None);
        dialog.answered(Ok(()));
        assert!(!dialog.waits);
        // A failed reload of the open dialog locks nothing.
        dialog.answered(Err("late".into()));
        assert!(!dialog.waits && dialog.failed.is_none());
        // Not before the files are listed again, nor while Unlock runs.
        dialog.ask();
        dialog.relist = true;
        dialog.answered(Ok(()));
        assert!(dialog.waits);
        dialog.relist = false;
        dialog.unlocking = true;
        dialog.answered(Ok(()));
        assert!(dialog.waits);
        dialog.unlocking = false;
        dialog.answered(Ok(()));
        assert!(!dialog.waits);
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
        back.adopt(&review_with(0), 1);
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
        let tally = Tally::of(review.drafts.iter());
        assert_eq!((tally.total, tally.unfinished, tally.outdated), (3, 0, 0));
        assert_eq!(tally.files, [(Some("src/a.rs".to_owned()), 2), (None, 1)]);
    }

    fn pr(number: u64) -> PrRef {
        PrRef {
            number,
            ..review_with(0).pr
        }
    }

    #[test]
    fn a_merge_warns_about_a_review_that_is_not_sent() {
        let pr = pr(12);
        let with = |daemon: &PrReview| {
            let mut prs = PrData::default();
            prs.merge_review(&daemon.pr, &daemon.drafts, daemon.state, 1);
            prs.review_box_mut(&daemon.pr).adopt(daemon, 1);
            merge_warning(&prs, &daemon.pr, Some(daemon))
        };
        assert_eq!(merge_warning(&PrData::default(), &pr, None), None);
        assert_eq!(with(&review_with(0)), None);
        assert_eq!(
            with(&review_with(2)).unwrap(),
            "Your review with 2 comments is not sent."
        );
        let mut unknown = review_with(1);
        unknown.state = SendState::Unknown;
        assert_eq!(
            with(&unknown).unwrap(),
            "Mkrew does not know whether your review arrived."
        );
        // A summary the daemon does not have yet.
        let mut prs = PrData::default();
        prs.review_box_mut(&pr).edit(|field| field.insert("Good."));
        assert_eq!(
            merge_warning(&prs, &pr, None).unwrap(),
            "Your review is not sent."
        );
    }

    #[test]
    fn a_merge_waits_for_the_review_and_says_when_it_could_not_look() {
        let limits = PrLimits {
            merge_methods: vec![MergeMethod::Merge],
            ..PrLimits::default()
        };
        let prs = PrData::default();
        let mut dialog = MergeDialog::new("h1".into(), "main".into(), &limits).unwrap();
        assert_eq!(
            dialog.blocked("h1", "main", &limits, None).as_deref(),
            Some("Checking your review…")
        );
        assert_eq!(dialog.warning(&prs, &pr(12), None), None);
        dialog.review_heard(false);
        assert_eq!(dialog.blocked("h1", "main", &limits, None), None);
        assert_eq!(
            dialog.warning(&prs, &pr(12), None).unwrap(),
            "Mkrew could not check whether you have an unsent review."
        );
        dialog.review_heard(true);
        assert_eq!(dialog.warning(&prs, &pr(12), None), None);
    }

    #[test]
    fn what_a_merge_answer_does() {
        let github = ForgeKind::Github;
        let after = |got: &str, open| after_merge(Err(got.into()), open, github);
        assert_eq!(after_merge(Ok(()), true, github), AfterMerge::Done);
        assert_eq!(
            after(HEAD_MOVED, true),
            AfterMerge::NewCommits("The pull request has new commits.".into())
        );
        for lost in [crate::client::CUT, crate::client::CLOSED_BEFORE_REPLY] {
            assert_eq!(
                after(lost, true),
                AfterMerge::Cut(crate::client::CUT.into())
            );
        }
        let why = "It needs more approvals.";
        assert_eq!(after(why, true), AfterMerge::InDialog(why.into()));
        // The dialog was closed while the merge ran.
        assert_eq!(after(why, false), AfterMerge::InPane(why.into()));
    }

    #[test]
    fn a_merge_is_sent_once_with_the_head_on_screen() {
        let limits = PrLimits {
            merge_methods: vec![MergeMethod::Squash],
            delete_branch: true,
            ..PrLimits::default()
        };
        let mut dialog = MergeDialog::new("h1".into(), "main".into(), &limits).unwrap();
        assert_eq!(
            (dialog.method, dialog.delete_branch),
            (MergeMethod::Squash, true)
        );
        let sent = dialog.begin(&pr(12)).unwrap();
        assert_eq!((sent.head.as_str(), sent.target.as_str()), ("h1", "main"));
        assert!(dialog.begin(&pr(12)).is_none());
        dialog.failed("It needs more approvals.".into());
        assert!(dialog.begin(&pr(12)).is_some());
    }

    #[test]
    fn a_head_that_moved_while_the_dialog_is_open_blocks_the_merge() {
        let mut limits = PrLimits {
            merge_methods: vec![MergeMethod::Merge],
            ..PrLimits::default()
        };
        let mut dialog = MergeDialog::new("h1".into(), "main".into(), &limits).unwrap();
        dialog.review_heard(true);
        assert_eq!(dialog.blocked("h1", "main", &limits, None), None);
        assert_eq!(
            dialog.blocked("h2", "main", &limits, None).as_deref(),
            Some("New commits arrived.")
        );
        assert_eq!(
            dialog.blocked("h1", "release", &limits, None).as_deref(),
            Some("The target branch changed.")
        );
        limits.merge = Some("It needs more approvals.".into());
        assert_eq!(
            dialog.blocked("h1", "main", &limits, None).as_deref(),
            Some("It needs more approvals.")
        );
        // What stops every write is said first.
        assert_eq!(
            dialog
                .blocked("h2", "main", &limits, Some("This pull request is merged."))
                .as_deref(),
            Some("This pull request is merged.")
        );
        assert!(MergeDialog::new("h1".into(), "main".into(), &limits).is_none());
    }

    #[test]
    fn a_gitlab_merge_promises_no_merge_commit() {
        let named = |kind| method_name(MergeMethod::Merge, kind);
        assert_eq!(named(ForgeKind::Github), "Merge commit");
        assert_eq!(named(ForgeKind::Gitlab), "Merge");
    }

    #[test]
    fn a_merged_or_closed_pull_request_says_why_nothing_is_sent() {
        assert_eq!(over(PrState::Open, ForgeKind::Github), None);
        assert_eq!(
            over(PrState::Merged, ForgeKind::Github).unwrap(),
            "This pull request is merged."
        );
        assert_eq!(
            over(PrState::Closed, ForgeKind::Gitlab).unwrap(),
            "This merge request is closed."
        );
    }

    #[test]
    fn one_unlock_runs_however_often_the_dialog_is_opened() {
        let mut review = ReviewBox::default();
        assert!(review.begin_unlock());
        assert!(!review.begin_unlock());
        review.unlocked();
        assert!(review.begin_unlock());
        review.reconnected();
        assert!(review.begin_unlock());
    }

    #[test]
    fn a_new_connection_leaves_the_summary_open_to_the_keyboard() {
        let mut dialog = SubmitDialog::new(Ulid::from_parts(9, 9), review_with(0).pr);
        // Before the first review nothing is known to type into.
        dialog.reconnected();
        assert!(dialog.summary_off(false));
        dialog.answered(Ok(()));
        dialog.reconnected();
        assert!(dialog.waits, "Submit stays off");
        assert!(!dialog.summary_off(false));
        assert!(dialog.summary_off(true));
        dialog.answered(Ok(()));
        dialog.ask();
        assert!(dialog.summary_off(false), "another ask locks it as before");
    }
}
