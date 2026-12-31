//! The field of a draft comment and what of it the daemon has.
//!
//! The daemon keeps drafts; this keeps what it has not accepted yet. One `draft_save` or
//! `draft_remove` of a draft is on its way at a time.

use std::hash::{DefaultHasher, Hash, Hasher};

use mkrew_core::forge::reanchor;
use mkrew_protocol::files::FileDiff;
use mkrew_protocol::{DiffSide, PrAnchor, PrDraft};
use serde::{Deserialize, Serialize};
use ulid::Ulid;

use super::reply::{Post, answer_lost};
use crate::text_box::TextBox;

/// What to send for one draft.
// Made to be sent at once and dropped: boxing the draft only adds noise.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Save {
    Put(PrDraft),
    Remove(Ulid),
}

/// Why nothing of a draft can be pressed while Send now is on its way.
pub const SENDING: &str = "Sending…";

/// The mark of the diff a draft was written on, kept in its `diff_hash`: while the diff has the
/// same mark, its line numbers hold. `None` for a diff that shows no lines. The daemon puts its
/// own hash over it once it has the draft.
pub fn diff_mark(diff: &FileDiff) -> Option<String> {
    if diff.hunks.is_empty() {
        return None;
    }
    let mut hasher = DefaultHasher::new();
    for line in diff.hunks.iter().flat_map(|hunk| &hunk.lines) {
        (line.old_line, line.new_line, &line.text).hash(&mut hasher);
    }
    Some(format!("here:{:x}", hasher.finish()))
}

/// Whether the pane takes the keyboard back: it is on the field of a draft (`focused`), and the
/// draft has no field any more.
pub fn field_left(draft: Option<&DraftBox>, focused: bool) -> bool {
    focused && draft.is_none_or(|draft| !draft.open)
}

/// The fields the diff follows after a push or a reconnect: the one that has the keyboard, in the
/// window of the answer (`here`) and in every other one, if the last drawing of its diff list
/// showed its card. A user who scrolled away to read is left there.
pub fn to_follow<T>(
    here: Option<T>,
    elsewhere: impl IntoIterator<Item = T>,
    was_on_screen: impl Fn(&T) -> bool,
) -> impl Iterator<Item = T> {
    (here.into_iter())
        .chain(elsewhere)
        .filter(move |field| was_on_screen(field))
}

/// What is on its way.
#[derive(Debug, Clone, Copy)]
struct Flight {
    version: u64,
    finished: bool,
}

/// What the file keeps of a draft the daemon does not have as it is. No `Debug`: the text goes
/// to no log.
#[derive(Clone, Serialize, Deserialize)]
pub struct KeptDraft {
    pub draft: PrDraft,
    /// The user put it somewhere else, which wins over the daemon's place.
    #[serde(default)]
    pub placed: bool,
    /// Discarded or sent: only its removal is left.
    #[serde(default)]
    pub removed: bool,
    /// Removed because it was posted.
    #[serde(default)]
    pub posted: bool,
    /// The texts of Send now that may be on the host already.
    #[serde(default)]
    pub maybe: Vec<String>,
    /// The text that went out with a `forge.submit`.
    #[serde(default)]
    pub submitted: Option<String>,
}

/// A draft that went out with `forge.submit`.
struct Sent {
    text: String,
    /// The tick of the submit: a review asked for before says nothing about it.
    at: u64,
    /// A review asked for since lists it, so the daemon still has it.
    listed: bool,
}

pub struct DraftBox {
    /// Its `body` is the text of `field`.
    draft: PrDraft,
    field: TextBox,
    /// The field is in the card.
    pub open: bool,
    /// Counts the changes of the user; `saved` is the one the daemon has.
    version: u64,
    saved: u64,
    /// The version of the last change of the place.
    placed: u64,
    in_flight: Option<Flight>,
    refused: Option<(u64, String)>,
    /// The daemon has it, or may have it.
    known: bool,
    /// Add to review was pressed: the field closes once the daemon has it.
    closing: bool,
    removed: bool,
    /// Removed because it was posted: a refused removal does not bring it back.
    posted: bool,
    /// The last time the daemon answered a save of it.
    answered_at: u64,
    moved: bool,
    send: Post,
    submitted: Option<Sent>,
}

impl DraftBox {
    /// A new field, or a draft the daemon has.
    pub fn new(draft: PrDraft) -> DraftBox {
        DraftBox {
            field: TextBox::from(draft.body.as_str()),
            known: !draft.body.is_empty(),
            draft,
            open: false,
            version: 0,
            saved: 0,
            placed: 0,
            in_flight: None,
            refused: None,
            closing: false,
            removed: false,
            posted: false,
            answered_at: 0,
            moved: false,
            send: Post::default(),
            submitted: None,
        }
    }

    /// One the file kept.
    pub fn restored(kept: KeptDraft) -> DraftBox {
        let mut back = DraftBox::new(kept.draft);
        back.version = 1;
        back.placed = u64::from(kept.placed);
        back.known = true;
        back.removed = kept.removed;
        back.posted = kept.posted;
        back.send = Post::restored(&back.draft.body, kept.maybe);
        back.submitted = kept.submitted.map(|text| Sent {
            text,
            at: 0,
            listed: false,
        });
        // A lost Send now asks again: another client may have submitted the daemon's copy.
        back.draft.finished &= !back.send.lost() || back.submitted.is_some();
        back
    }

    /// What the file keeps; `None` when the daemon has it all.
    pub fn saved(&self) -> Option<KeptDraft> {
        let removal = self.removed && self.known;
        let unsent = !self.removed
            && (self.version != self.saved
                || self.in_flight.is_some()
                || self.send.running
                || self.send.lost())
            && (self.known || !self.field.is_blank());
        if !removal && !unsent {
            return None;
        }
        let mut draft = self.draft.clone();
        // A quit during Send now: it may be on the host, so it is not part of a review.
        draft.finished &= !self.send.running;
        Some(KeptDraft {
            draft,
            placed: self.placed > self.saved,
            removed: self.removed,
            posted: self.posted,
            maybe: self.send.kept(&self.draft.body),
            submitted: self.submitted.as_ref().map(|sent| sent.text.clone()),
        })
    }

    /// `forge.submit` goes out at the tick `at`: a finished draft the daemon has as it is here
    /// is part of it.
    pub fn went_out(&mut self, at: u64) {
        let settled = self.version == self.saved && self.in_flight.is_none();
        if self.known && !self.removed && self.draft.finished && settled {
            self.submitted = Some(Sent {
                text: self.draft.body.clone(),
                at,
                listed: false,
            });
        }
    }

    /// The submit of the tick `at` did not go out after all.
    pub fn stayed(&mut self, at: u64) {
        if self.submitted.as_ref().is_some_and(|sent| sent.at == at) {
            self.submitted = None;
        }
    }

    /// A review asked for at `asked` lists it, and no submit runs on it.
    pub fn listed(&mut self, asked: u64) {
        if let Some(sent) = &mut self.submitted
            && asked >= sent.at
        {
            sent.listed = true;
        }
    }

    /// A review asked for at `asked` does not list it. `true`: it went out with a submit and
    /// is published, so it goes. Text changed since then stays, as a new unfinished draft.
    pub fn published(&mut self, asked: u64) -> bool {
        let Some(sent) = &self.submitted else {
            return false;
        };
        let busy = self.send.running || self.in_flight.is_some() || self.answered_at > asked;
        if self.removed || busy || asked < sent.at {
            return false;
        }
        if sent.text == self.draft.body {
            return true;
        }
        self.submitted = None;
        self.known = false;
        self.draft.finished = false;
        self.closing = false;
        self.refused = None;
        self.version += 1;
        false
    }

    /// Its text went out with a submit and no review has listed it since: a save could put a
    /// published comment back.
    fn held(&self) -> bool {
        let unlisted = |sent: &Sent| !sent.listed && sent.text == self.draft.body;
        !self.removed && self.submitted.as_ref().is_some_and(unlisted)
    }

    pub fn id(&self) -> Ulid {
        self.draft.id
    }

    pub fn draft(&self) -> &PrDraft {
        &self.draft
    }

    pub fn text(&self) -> &str {
        self.field.text()
    }

    pub fn field(&self) -> &TextBox {
        &self.field
    }

    /// Why the daemon did not take the last save or removal.
    pub fn error(&self) -> Option<&str> {
        self.refused.as_ref().map(|(_, error)| error.as_str())
    }

    /// Whether a save or removal of it is due or on its way.
    pub fn unsettled(&self) -> bool {
        let refused = self.refused.as_ref().map(|(version, _)| *version);
        self.in_flight.is_some() || (refused != Some(self.version) && self.quit_save().is_some())
    }

    /// A press on Submit: what the daemon refused goes out once more.
    pub fn retry(&mut self) {
        self.refused = None;
    }

    /// Discarded or sent: it is not drawn any more.
    pub fn hidden(&self) -> bool {
        self.removed
    }

    /// Nothing of it is left to keep or to send.
    pub fn done(&self) -> bool {
        let empty = !self.open && self.field.is_blank() && !self.send.lost();
        !self.known && self.in_flight.is_none() && (self.removed || empty)
    }

    /// The daemon never heard of it, and it says something.
    pub fn only_here(&self) -> bool {
        !self.known && !self.removed && !self.field.is_blank()
    }

    /// New commits moved it since it was written.
    pub fn moved_by_push(&self) -> bool {
        self.moved
    }

    /// A key or a click in the field.
    pub fn edit<T>(&mut self, edit: impl FnOnce(&mut TextBox) -> T) -> T {
        let got = edit(&mut self.field);
        if self.field.text() != self.draft.body {
            self.field.text().clone_into(&mut self.draft.body);
            self.draft.finished = false;
            self.closing = false;
            self.version += 1;
        }
        got
    }

    /// Types `text` over the whole field.
    pub fn set(&mut self, text: &str) {
        self.edit(|field| *field = TextBox::from(text));
    }

    /// What to send now; it counts as on its way from here on.
    pub fn due(&mut self) -> Option<Save> {
        let refused = self.refused.as_ref().map(|(version, _)| *version);
        if self.in_flight.is_some() || refused == Some(self.version) || self.held() {
            return None;
        }
        let blank = self.field.is_blank();
        let save = if self.removed || (blank && self.version != self.saved) {
            self.known.then_some(Save::Remove(self.draft.id))?
        } else if self.version != self.saved {
            self.known = true;
            Save::Put(self.draft.clone())
        } else {
            return None;
        };
        self.in_flight = Some(Flight {
            version: self.version,
            finished: self.draft.finished,
        });
        Some(save)
    }

    /// What a quit sends: all the daemon has not confirmed, also what is newer than a save on
    /// its way.
    pub fn quit_save(&self) -> Option<Save> {
        if self.held() {
            return None;
        }
        let unsaved = self.version != self.saved;
        if self.removed || (unsaved && self.field.is_blank()) {
            return self.known.then_some(Save::Remove(self.draft.id));
        }
        unsaved.then(|| Save::Put(self.draft.clone()))
    }

    /// Hashes what decides how tall its card is.
    pub fn drawn(&self, state: &mut impl Hasher) {
        let flags = (
            self.open,
            self.draft.finished,
            self.moved,
            self.send.running,
        );
        let texts = (&self.draft.body, &self.draft.quote);
        (self.draft.id, flags, texts, self.error(), self.send_error()).hash(state);
    }

    /// The answer of `forge.draft_save`. It never changes the text; the place and whether it is
    /// outdated follow, unless the user moved it since.
    pub fn answered(&mut self, got: Result<PrDraft, String>) {
        let Some(flight) = self.in_flight.take() else {
            return;
        };
        match got {
            Ok(daemon) => {
                self.saved = flight.version;
                self.refused = None;
                // The daemon has another text now than the one that was submitted.
                if (self.submitted.as_ref()).is_some_and(|sent| sent.text != daemon.body) {
                    self.submitted = None;
                }
                if self.placed <= flight.version {
                    self.take_place(&daemon);
                }
                if self.closing && flight.finished && self.version == flight.version {
                    self.open = false;
                    self.closing = false;
                }
            }
            Err(error) => {
                self.closing = false;
                self.refused = Some((flight.version, error));
            }
        }
    }

    /// When the answer of the last save came: a review asked for before it may be older.
    pub fn answered_at(&mut self, tick: u64) {
        self.answered_at = tick;
    }

    /// The answer of `forge.draft_remove`.
    pub fn removed(&mut self, got: Result<(), String>) {
        let Some(flight) = self.in_flight.take() else {
            return;
        };
        match got {
            Ok(()) => {
                self.known = false;
                self.saved = flight.version;
                self.refused = None;
            }
            Err(error) => {
                // Refused by the daemon, not lost on the way: a discarded card comes back.
                if self.removed && !self.posted && !answer_lost(&error) {
                    self.removed = false;
                }
                self.refused = Some((self.version, error));
            }
        }
    }

    /// The connection is new: what was on its way is sent again.
    pub fn reconnected(&mut self) {
        self.in_flight = None;
        self.refused = None;
        self.closing = false;
    }

    /// Add to review: the save with `finished` set, or `None` while one is on its way.
    pub fn finish(&mut self) -> Option<Save> {
        if self.send.running || self.removed || self.field.is_blank() {
            return None;
        }
        self.refused = None;
        if !self.draft.finished {
            self.draft.finished = true;
            self.version += 1;
        }
        if self.version == self.saved {
            self.open = false;
            return None;
        }
        self.closing = true;
        self.due()
    }

    /// Discard: from here on only its removal is sent.
    pub fn discard(&mut self) {
        if self.send.running {
            return;
        }
        self.removed = true;
        self.open = false;
        self.closing = false;
        self.refused = None;
        self.send = Post::default();
    }

    /// Puts it on other lines, of the diff at `head` with the [`diff_mark`] `mark`.
    pub fn place(&mut self, anchor: PrAnchor, quote: String, head: String, mark: Option<String>) {
        if self.send.running {
            return;
        }
        self.draft.anchor = Some(anchor);
        self.draft.quote = quote;
        self.draft.head = head;
        self.draft.outdated = false;
        self.draft.diff_hash = mark;
        self.moved = false;
        self.version += 1;
        self.placed = self.version;
    }

    /// Makes it a comment on no line: the path, the lines and the quote go into the text.
    pub fn make_general(&mut self) {
        if self.send.running {
            return;
        }
        let Some(anchor) = self.draft.anchor.take() else {
            return;
        };
        let path = match anchor.end.side() {
            DiffSide::New => &anchor.new_path,
            DiffSide::Old => &anchor.old_path,
        };
        let (from, to) = (anchor.start.number(), anchor.end.number());
        let lines = if from == to {
            format!("line {from}")
        } else {
            format!("lines {from}-{to}")
        };
        let removed = match anchor.end.side() {
            DiffSide::New => "",
            DiffSide::Old => " (removed)",
        };
        let quote: String = (self.draft.quote.split('\n'))
            .map(|line| format!("> {line}\n"))
            .collect();
        let body = format!(
            "On {path}, {lines}{removed}:\n\n{quote}\n{}",
            self.draft.body
        );
        let finished = self.draft.finished;
        self.set(&body);
        self.draft.finished = finished;
        self.draft.quote.clear();
        self.draft.outdated = false;
        self.draft.diff_hash = None;
        self.moved = false;
        self.placed = self.version;
    }

    /// Takes the place of `daemon`, and says so when its lines are others now.
    fn take_place(&mut self, daemon: &PrDraft) {
        let lines = |a: &Option<PrAnchor>| a.as_ref().map(|a| (a.start, a.end));
        if daemon.head != self.draft.head && lines(&daemon.anchor) != lines(&self.draft.anchor) {
            self.moved = true;
        }
        self.draft.anchor.clone_from(&daemon.anchor);
        self.draft.quote.clone_from(&daemon.quote);
        self.draft.head.clone_from(&daemon.head);
        self.draft.diff_hash.clone_from(&daemon.diff_hash);
        self.draft.outdated = daemon.outdated;
    }

    /// The daemon's copy in a review asked for at `asked`.
    pub fn adopt(&mut self, daemon: &PrDraft, asked: u64) {
        if self.removed || self.in_flight.is_some() || self.answered_at > asked {
            return;
        }
        self.known = true;
        let clean = self.version == self.saved;
        if self.placed <= self.saved {
            self.take_place(daemon);
        }
        // Changed by another client: an open field keeps what it shows.
        if clean && !self.open {
            if daemon.body != self.draft.body {
                self.field = TextBox::from(daemon.body.as_str());
                self.draft.body.clone_from(&daemon.body);
            }
            self.draft.finished = daemon.finished;
        }
    }

    /// Whether the daemon had it and has it no more, as a review asked for at `asked` says:
    /// sent with the review, or removed by another client.
    pub fn gone_from_daemon(&self, asked: u64) -> bool {
        self.known
            && !self.removed
            && !self.open
            && self.version == self.saved
            && self.in_flight.is_none()
            && self.answered_at <= asked
            && !self.send.running
            && !self.send.lost()
    }

    /// Moves a field the daemon never saw onto the diff of `head`. On an unchanged diff its
    /// numbers stay; else the quote must be there exactly once, or it is outdated.
    pub fn follow(&mut self, diff: &FileDiff, head: &str) {
        let here = (self.draft.anchor.as_ref()).is_some_and(|a| a.new_path == diff.path);
        if self.known || self.removed || !here || self.draft.head == head {
            return;
        }
        let next = reanchor(&self.draft, diff, diff_mark(diff).as_deref(), head);
        self.take_place(&next);
        head.clone_into(&mut self.draft.head);
        if !self.draft.body.is_empty() {
            self.version += 1;
        }
    }

    /// A press on Send now; the text to post. `None` while one is on its way, for a blank one
    /// and for one whose lines moved away.
    pub fn begin_send(&mut self) -> Option<String> {
        if self.send.running || self.removed || self.field.is_blank() || self.draft.outdated {
            return None;
        }
        self.send.begin();
        Some(self.draft.body.clone())
    }

    /// The host has the comment: the draft is removed.
    pub fn sent(&mut self) {
        self.send.running = false;
        self.discard();
        self.posted = true;
    }

    pub fn send_failed(&mut self, error: String) {
        // It may be on the host: a submit would post it again without asking.
        if answer_lost(&error) && self.draft.finished {
            self.draft.finished = false;
            self.closing = false;
            self.version += 1;
        }
        self.send.failed(&self.draft.body, error);
    }

    pub fn sending(&self) -> bool {
        self.send.running
    }

    /// Whether the text in the field may be on the host already.
    pub fn again(&self) -> bool {
        self.send.again(&self.draft.body)
    }

    pub fn send_error(&self) -> Option<&str> {
        self.send.error()
    }
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::{LineRef, PrAnchor, PrDraft};
    use ulid::Ulid;

    use super::*;

    fn line(n: u32) -> LineRef {
        LineRef {
            old: None,
            new: Some(n),
        }
    }

    fn anchor(start: u32, end: u32) -> PrAnchor {
        PrAnchor {
            old_path: "src/a.rs".into(),
            new_path: "src/a.rs".into(),
            start: line(start),
            end: line(end),
            start_at: None,
            end_at: None,
        }
    }

    fn empty_draft() -> PrDraft {
        PrDraft {
            id: Ulid::from_parts(7, 7),
            author: "user".into(),
            body: String::new(),
            finished: false,
            anchor: Some(anchor(3, 4)),
            quote: "a\nb".into(),
            head: "h1".into(),
            diff_hash: None,
            outdated: false,
        }
    }

    fn typed(text: &str) -> DraftBox {
        let mut field = DraftBox::new(empty_draft());
        field.set(text);
        field
    }

    fn put(field: &mut DraftBox) -> PrDraft {
        match field.due() {
            Some(Save::Put(draft)) => draft,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn the_diff_follows_the_typed_field_of_any_window_only_while_it_was_on_screen() {
        let follow = |here, there: &[u8], on_screen: &[u8]| -> Vec<u8> {
            to_follow(here, there.iter().copied(), |field| {
                on_screen.contains(field)
            })
            .collect()
        };
        // The answer runs for one window; the field is typed in another.
        assert_eq!(follow(None, &[2], &[2]), [2]);
        assert_eq!(follow(Some(1), &[2], &[1, 2]), [1, 2]);
        // Scrolled away from: it stays there.
        assert_eq!(follow(Some(1), &[2], &[2]), [2]);
        assert_eq!(follow(Some(1), &[], &[]), Vec::<u8>::new());
    }

    #[test]
    fn typing_is_saved_once_at_a_time_and_ends_with_the_last_text() {
        let mut field = typed("a");
        let first = put(&mut field);
        assert_eq!((first.body.as_str(), first.finished), ("a", false));
        field.set("ab");
        assert_eq!(field.due(), None);
        field.answered(Ok(first));
        let second = put(&mut field);
        assert_eq!(second.body, "ab");
        field.answered(Ok(second));
        assert_eq!(field.due(), None);
    }

    #[test]
    fn a_refused_save_keeps_the_text_and_is_tried_after_the_next_edit() {
        let mut field = typed("a");
        field.due();
        field.answered(Err(
            "this review is being sent; wait until Mkrew has checked what arrived".into(),
        ));
        assert_eq!(field.text(), "a");
        assert!(
            field
                .error()
                .unwrap()
                .starts_with("this review is being sent")
        );
        assert_eq!(field.due(), None);
        field.set("ab");
        assert!(field.due().is_some());
    }

    #[test]
    fn a_lost_connection_saves_again() {
        let mut field = typed("a");
        field.due();
        field.reconnected();
        assert!(field.due().is_some());
    }

    #[test]
    fn an_answer_never_changes_the_typed_text_but_brings_the_new_place() {
        let mut field = typed("a");
        let mut sent = put(&mut field);
        field.set("abc");
        sent.outdated = true;
        field.answered(Ok(sent));
        assert_eq!(field.text(), "abc");
        assert!(field.draft().outdated);
    }

    #[test]
    fn an_emptied_draft_is_removed_and_blank_text_never_saved() {
        assert_eq!(typed("  ").due(), None);
        let mut field = typed("a");
        let sent = put(&mut field);
        field.answered(Ok(sent.clone()));
        field.set("");
        assert_eq!(field.due(), Some(Save::Remove(sent.id)));
    }

    #[test]
    fn add_to_review_saves_it_finished_and_closes_after_a_good_answer() {
        let mut field = typed("a");
        field.open = true;
        let first = put(&mut field);
        // One is on its way: the finished one follows it.
        assert_eq!(field.finish(), None);
        field.answered(Ok(first));
        assert!(field.open);
        let second = put(&mut field);
        assert!(second.finished);
        field.answered(Err("cannot write".into()));
        assert!(field.open);
        // Another press tries the same text again.
        let Some(Save::Put(third)) = field.finish() else {
            panic!()
        };
        assert!(third.finished);
        field.answered(Ok(third));
        assert!(!field.open);
        assert!(field.draft().finished);
        // Editing it makes it unfinished again.
        field.set("ab");
        assert!(!put(&mut field).finished);
        assert_eq!(typed(" ").finish(), None);
    }

    #[test]
    fn a_draft_discarded_while_it_is_saved_is_removed_after_and_never_saved_again() {
        let mut field = typed("a");
        let first = put(&mut field);
        field.discard();
        assert!(field.hidden() && !field.done());
        assert_eq!(field.due(), None);
        field.answered(Ok(first.clone()));
        assert_eq!(field.due(), Some(Save::Remove(first.id)));
        assert_eq!(field.due(), None);
        field.removed(Ok(()));
        assert!(field.done());
        field.set("late");
        assert_eq!(field.due(), None);
        // One the daemon never heard of just goes.
        let mut never = typed("a");
        never.discard();
        assert!(never.done());
        assert_eq!(never.due(), None);
    }

    #[test]
    fn a_refused_removal_brings_the_card_back_but_not_after_send_now() {
        let mut field = typed("a");
        let first = put(&mut field);
        field.answered(Ok(first));
        field.discard();
        field.due();
        field.removed(Err("this review is being sent".into()));
        assert!(!field.hidden());
        assert_eq!(field.error(), Some("this review is being sent"));
        assert!(field.begin_send().is_some());
        field.sent();
        field.due();
        field.removed(Err("this review is being sent".into()));
        assert!(field.hidden());
        assert_eq!(field.due(), None);
        field.reconnected();
        assert!(matches!(field.due(), Some(Save::Remove(_))));
    }

    #[test]
    fn send_now_runs_once_per_press_and_asks_after_a_lost_answer() {
        let mut field = typed("a");
        assert_eq!(field.begin_send().as_deref(), Some("a"));
        assert!(field.sending());
        assert_eq!(field.begin_send(), None);
        field.send_failed(crate::pr_view::reply::CUT.into());
        assert!(field.again() && !field.hidden());
        assert_eq!(field.text(), "a");
        field.begin_send();
        field.sent();
        assert!(field.hidden());
        assert_eq!(typed(" ").begin_send(), None);
    }

    #[test]
    fn a_lost_send_now_leaves_a_finished_draft_unfinished() {
        let mut field = typed("a");
        field.finish();
        let mut sent = empty_draft();
        sent.body = "a".into();
        sent.finished = true;
        field.answered(Ok(sent));
        assert!(field.draft().finished);
        field.begin_send();
        // Quit while it runs: the file keeps it unfinished.
        assert!(!field.saved().unwrap().draft.finished);
        field.send_failed(crate::pr_view::reply::CUT.into());
        assert!(!field.draft().finished);
        assert!(!put(&mut field).finished);
        // A refusal the host gave leaves it as it was.
        let mut refused = typed("a");
        refused.finish();
        refused.begin_send();
        refused.send_failed("git.example.com cannot be reached".into());
        assert!(refused.draft().finished);
    }

    #[test]
    fn a_lost_send_now_comes_back_unfinished_unless_it_was_submitted_since() {
        let mut field = typed("a");
        field.begin_send();
        field.send_failed(crate::pr_view::reply::CUT.into());
        field.finish();
        let kept = field.saved().unwrap();
        assert!(kept.draft.finished);
        let back = DraftBox::restored(kept.clone());
        assert!(!back.draft().finished && back.again());
        let submitted = KeptDraft {
            submitted: Some("a".into()),
            ..kept
        };
        assert!(DraftBox::restored(submitted).draft().finished);
    }

    #[test]
    fn a_general_comment_says_where_it_was() {
        let mut draft = empty_draft();
        draft.body = "Rename this.".into();
        draft.outdated = true;
        let mut field = DraftBox::new(draft);
        field.make_general();
        let saved = put(&mut field);
        assert_eq!(saved.anchor, None);
        assert_eq!((saved.quote.as_str(), saved.outdated), ("", false));
        assert_eq!(
            saved.body,
            "On src/a.rs, lines 3-4:\n\n> a\n> b\n\nRename this."
        );
    }

    #[test]
    fn a_new_place_is_saved_and_an_older_answer_does_not_undo_it() {
        let mut draft = empty_draft();
        draft.body = "a".into();
        draft.outdated = true;
        let mut field = DraftBox::new(draft);
        assert_eq!(field.due(), None);
        field.place(anchor(8, 8), "c".into(), "h2".into(), None);
        let saved = put(&mut field);
        assert_eq!((saved.outdated, saved.head.as_str()), (false, "h2"));
        field.place(anchor(9, 9), "d".into(), "h2".into(), None);
        field.answered(Ok(saved));
        assert_eq!(field.draft().quote, "d");
    }

    /// What the daemon moved on a push; `asked` is when the review was asked for.
    #[test]
    fn a_review_brings_the_new_place_and_never_the_text_of_an_open_field() {
        let mut field = typed("a");
        field.open = true;
        let sent = put(&mut field);
        field.answered(Ok(sent.clone()));
        field.answered_at(5);
        let mut moved = sent.clone();
        moved.anchor = Some(anchor(5, 6));
        moved.head = "h2".into();
        // Asked before the save was answered: it may be older than what the daemon has.
        field.adopt(&moved, 4);
        assert_eq!(field.draft().head, "h1");
        field.set("ab");
        moved.body = "stale".into();
        field.adopt(&moved, 6);
        assert_eq!(field.text(), "ab");
        assert_eq!(field.draft().anchor, moved.anchor);
        assert_eq!(put(&mut field).head, "h2");
        assert!(field.moved_by_push());
    }

    #[test]
    fn unsent_text_is_kept_over_a_restart_and_wins_over_the_daemons() {
        let mut field = typed("half a sentence");
        let kept = field.saved().unwrap();
        let mut back = DraftBox::restored(kept);
        assert_eq!(back.text(), "half a sentence");
        let mut daemons = empty_draft();
        daemons.body = "half".into();
        daemons.anchor = Some(anchor(5, 6));
        back.adopt(&daemons, 1);
        assert_eq!(back.text(), "half a sentence");
        let saved = put(&mut back);
        assert_eq!(saved.anchor, Some(anchor(5, 6)));
        back.answered(Ok(saved));
        // The daemon has it now: nothing is kept here.
        assert!(back.saved().is_none());
        field.due();
        // One on its way is kept until the answer.
        assert!(field.saved().is_some());
        // A removal that did not arrive is kept too.
        field.discard();
        assert!(field.saved().unwrap().removed);
        assert!(DraftBox::restored(field.saved().unwrap()).hidden());
    }

    #[test]
    fn a_field_the_daemon_never_saw_moves_with_a_push_by_its_quote() {
        use mkrew_protocol::files::{DiffLine, DiffLineKind, FileDiff, Hunk};
        let added = |n, text: &str| DiffLine {
            kind: DiffLineKind::Add,
            text: text.into(),
            old_line: None,
            new_line: Some(n),
            no_newline: false,
            crlf: false,
        };
        let diff = FileDiff {
            path: "src/a.rs".into(),
            old_path: None,
            binary: false,
            too_large: false,
            added: 3,
            removed: 0,
            hunks: vec![Hunk {
                old_start: 0,
                old_lines: 0,
                new_start: 5,
                new_lines: 3,
                header: String::new(),
                lines: vec![added(5, "x"), added(6, "a"), added(7, "b")],
            }],
        };
        let mut field = typed("");
        field.follow(&diff, "h2");
        assert_eq!(field.draft().anchor.as_ref().unwrap().start, line(6));
        assert_eq!(field.draft().head, "h2");
        assert!(field.moved_by_push() && !field.draft().outdated);
        // The daemon moves what it has.
        let mut known = typed("a");
        known.due();
        known.follow(&diff, "h2");
        assert_eq!(known.draft().head, "h1");
    }

    /// A diff of `src/a.rs` that adds `lines` as they are numbered.
    fn added(lines: &[(u32, &str)]) -> mkrew_protocol::files::FileDiff {
        use mkrew_protocol::files::{DiffLine, DiffLineKind, FileDiff, Hunk};
        FileDiff {
            path: "src/a.rs".into(),
            old_path: None,
            binary: false,
            too_large: false,
            added: lines.len() as u32,
            removed: 0,
            hunks: vec![Hunk {
                old_start: 0,
                old_lines: 0,
                new_start: lines[0].0,
                new_lines: lines.len() as u32,
                header: String::new(),
                lines: (lines.iter())
                    .map(|&(n, text)| DiffLine {
                        kind: DiffLineKind::Add,
                        text: text.into(),
                        old_line: None,
                        new_line: Some(n),
                        no_newline: false,
                        crlf: false,
                    })
                    .collect(),
            }],
        }
    }

    #[test]
    fn a_quote_that_is_there_twice_does_not_keep_its_numbers_after_a_push() {
        let mut draft = empty_draft();
        draft.anchor = Some(anchor(3, 3));
        draft.quote = "}".into();
        let mut field = DraftBox::new(draft);
        field.open = true;
        field.follow(&added(&[(3, "}"), (4, "new"), (9, "}")]), "h2");
        assert!(field.draft().outdated);
        assert!(field.open);
    }

    #[test]
    fn nothing_but_send_touches_a_draft_while_it_is_sent() {
        let mut field = typed("Done.");
        assert!(field.begin_send().is_some());
        field.discard();
        assert!(!field.hidden());
        field.make_general();
        assert_eq!(field.text(), "Done.");
        field.place(anchor(8, 8), "c".into(), "h2".into(), None);
        assert_eq!(field.draft().head, "h1");
        assert_eq!(field.finish(), None);
        field.sent();
        assert!(field.hidden());
    }

    #[test]
    fn a_sent_comment_stays_gone_after_a_restart_and_a_refused_removal() {
        let mut field = typed("Done.");
        field.due();
        field.begin_send();
        field.sent();
        let mut back = DraftBox::restored(field.saved().unwrap());
        back.due();
        back.removed(Err("this review is being sent".into()));
        assert!(back.hidden());
    }

    #[test]
    fn an_unchanged_diff_keeps_the_numbers_of_a_line_that_is_there_twice() {
        let diff = added(&[(3, "}"), (9, "}")]);
        let mut draft = empty_draft();
        draft.anchor = Some(anchor(3, 3));
        draft.quote = "}".into();
        draft.diff_hash = diff_mark(&diff);
        let mut field = DraftBox::new(draft);
        field.follow(&diff, "h2");
        assert!(!field.draft().outdated && !field.moved_by_push());
        assert_eq!(field.draft().anchor.as_ref().unwrap().start, line(3));
        assert_eq!(field.draft().head, "h2");
    }

    #[test]
    fn a_quit_sends_what_is_newer_than_the_save_on_its_way() {
        let mut field = typed("a");
        put(&mut field);
        field.set("ab");
        assert_eq!(field.due(), None);
        assert!(matches!(field.quit_save(), Some(Save::Put(draft)) if draft.body == "ab"));
        field.discard();
        assert_eq!(field.quit_save(), Some(Save::Remove(field.id())));
    }

    #[test]
    fn the_keyboard_leaves_a_field_that_closed_and_nothing_else() {
        let mut field = typed("Done.");
        field.open = true;
        let Some(Save::Put(sent)) = field.finish() else {
            panic!("no save");
        };
        assert!(!field_left(Some(&field), true));
        field.answered(Ok(sent));
        assert!(field_left(Some(&field), true));
        // The user went on to something else.
        assert!(!field_left(Some(&field), false));
    }
}
