//! The reply field of a thread and what runs for that thread.

use std::io;
use std::path::{Path, PathBuf};

use mkrew_protocol::{ForgeSubmitParams, PrRef, Verdict};
use serde::{Deserialize, Serialize};
use ulid::Ulid;

use super::data::PrData;
use super::draft::KeptDraft;
use crate::client::CLOSED_BEFORE_REPLY;
use crate::text_box::TextBox;

/// The daemon's words for a write whose answer was lost (`server/forge.rs`).
pub const CUT: &str = "The connection was cut. Check on the page whether it arrived.";

/// One press of Reply or Send now, and what of it may have arrived.
#[derive(Debug, Default)]
pub(super) struct Post {
    pub running: bool,
    /// The texts whose answer was lost: one of them is asked about before it is sent again.
    maybe: Vec<String>,
    error: Option<String>,
}

impl Post {
    /// What the file kept of the field `text` and of its lost sends.
    pub fn restored(text: &str, maybe: Vec<String>) -> Post {
        let mut post = Post {
            running: false,
            maybe,
            error: None,
        };
        post.error = post.again(text).then(|| CUT.to_owned());
        post
    }

    pub fn begin(&mut self) {
        self.running = true;
        self.error = None;
    }

    /// `text` was not confirmed.
    pub fn failed(&mut self, text: &str, error: String) {
        self.running = false;
        if answer_lost(&error) && !self.again(text) {
            self.maybe.push(text.to_owned());
        }
        self.error = Some(shown(error));
    }

    /// Whether `text` may be on the host already.
    pub fn again(&self, text: &str) -> bool {
        let text = text.trim();
        !text.is_empty() && self.maybe.iter().any(|sent| sent.trim() == text)
    }

    /// Whether a send of some text was lost.
    pub fn lost(&self) -> bool {
        !self.maybe.is_empty()
    }

    /// The lost texts to keep in the file. `text` on its way counts as one of them.
    pub fn kept(&self, text: &str) -> Vec<String> {
        let mut maybe = self.maybe.clone();
        if self.running && !self.again(text) {
            maybe.push(text.to_owned());
        }
        maybe
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
}

/// What the user typed for one thread, and the write that runs for it.
#[derive(Debug, Default)]
pub struct ReplyBox {
    pub text: TextBox,
    /// The field is in the card.
    pub open: bool,
    post: Post,
    resolving: bool,
    resolve_error: Option<String>,
}

impl ReplyBox {
    /// A press on Reply; `false` while one is on its way and for a blank text.
    pub fn begin(&mut self) -> bool {
        if self.post.running || self.text.is_blank() {
            return false;
        }
        self.post.begin();
        true
    }

    /// The host has the reply.
    pub fn sent(&mut self) {
        self.text.clear();
        self.open = false;
        self.post = Post::default();
    }

    /// The reply was not confirmed; the text stays.
    pub fn failed(&mut self, error: String) {
        self.post.failed(self.text.text(), error);
    }

    /// A press on Resolve or Reopen; `false` while one is on its way.
    pub fn begin_resolve(&mut self) -> bool {
        if self.resolving {
            return false;
        }
        self.resolving = true;
        self.resolve_error = None;
        true
    }

    pub fn resolved(&mut self, got: Result<(), String>) {
        self.resolving = false;
        self.resolve_error = got.err().map(shown);
    }

    pub fn sending(&self) -> bool {
        self.post.running
    }

    pub fn resolving(&self) -> bool {
        self.resolving
    }

    /// Whether the text in the field may be on the host already.
    pub fn again(&self) -> bool {
        self.post.again(self.text.text())
    }

    pub fn reply_error(&self) -> Option<&str> {
        self.post.error()
    }

    pub fn resolve_error(&self) -> Option<&str> {
        self.resolve_error.as_deref()
    }

    /// The field or the card holds something of the user.
    pub fn keeps(&self) -> bool {
        self.open || !self.text.is_blank()
    }

    /// What the file keeps of it; `None` when there is nothing to lose. One on its way counts
    /// as one that may have arrived.
    pub(super) fn saved(&self) -> Option<(String, Vec<String>)> {
        if self.text.is_blank() && !self.post.lost() {
            return None;
        }
        let text = self.text.text();
        Some((text.to_owned(), self.post.kept(text)))
    }

    pub(super) fn restored(text: &str, maybe: Vec<String>) -> ReplyBox {
        let mut reply = ReplyBox {
            text: TextBox::from(text),
            post: Post::restored(text, maybe),
            ..ReplyBox::default()
        };
        reply.open = !reply.text.is_blank();
        reply
    }
}

/// Whether the refusal `error` leaves open that the write arrived: the daemon lost the host's
/// answer, or the UI the daemon's.
pub fn answer_lost(error: &str) -> bool {
    error == CUT || error == CLOSED_BEFORE_REPLY
}

/// What a refusal says in a card.
pub(super) fn shown(error: String) -> String {
    if answer_lost(&error) {
        CUT.to_owned()
    } else {
        error
    }
}

/// One unsent reply, as it is kept over a restart. No `Debug`: the text goes to no log.
#[derive(Serialize, Deserialize)]
pub struct SavedReply {
    pub account_id: Ulid,
    pub path: String,
    pub number: u64,
    pub thread: String,
    pub text: String,
    /// The texts that may be on the host already.
    #[serde(default)]
    pub maybe: Vec<String>,
}

/// One draft the daemon does not have as it is here.
#[derive(Serialize, Deserialize)]
pub struct SavedDraft {
    pub account_id: Ulid,
    pub path: String,
    pub number: u64,
    #[serde(flatten)]
    pub kept: KeptDraft,
}

/// The summary and verdict of a review the daemon does not have as they are here.
#[derive(Serialize, Deserialize)]
pub struct SavedSummary {
    pub account_id: Ulid,
    pub path: String,
    pub number: u64,
    pub summary: String,
    pub verdict: Verdict,
}

/// The unsent texts of one window. No `Debug`: they go to no log.
#[derive(Default, Serialize, Deserialize)]
pub struct Texts {
    #[serde(default)]
    pub summaries: Vec<SavedSummary>,
    #[serde(default)]
    pub replies: Vec<SavedReply>,
    #[serde(default)]
    pub drafts: Vec<SavedDraft>,
}

#[derive(Serialize, Deserialize)]
struct Saved {
    version: u32,
    #[serde(flatten)]
    texts: Texts,
}

const VERSION: u32 = 1;

/// The file of the unsent replies, beside `windows.json`: one for this computer's window
/// (`None`), one of its own for each machine window.
pub fn file_name(instance: Option<&str>) -> String {
    instance.map_or_else(
        || "replies.json".to_owned(),
        |id| format!("replies-{}.json", crate::desktop::instance_key("", id)),
    )
}

fn encode(texts: Texts) -> serde_json::Result<String> {
    let saved = Saved {
        version: VERSION,
        texts,
    };
    serde_json::to_string(&saved)
}

/// What [`Unsent::save`] wrote; nothing for no file. A broken one is set aside, so that the next save
/// does not write over it, and is logged without what it holds. An error: it could be neither
/// read nor set aside, so it must not be written.
pub fn load(file: &Path) -> io::Result<Texts> {
    let text = match std::fs::read(file) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Texts::default()),
        Err(error) => return Err(error),
    };
    match serde_json::from_slice::<Saved>(&text) {
        Ok(saved) if saved.version == VERSION => Ok(saved.texts),
        broken => {
            // The words of a parse error can quote the file.
            let at = broken.err().map(|e| (e.line(), e.column()));
            tracing::warn!(
                ?at,
                "the unsent replies cannot be read; the file is set aside"
            );
            let mut aside = file.as_os_str().to_owned();
            aside.push(".bad");
            std::fs::rename(file, aside)?;
            Ok(Texts::default())
        }
    }
}

/// The file of what is typed and not sent, and whether it was read.
pub struct Unsent {
    path: PathBuf,
    /// It could be neither read nor set aside: nothing is written over it.
    unread: bool,
    /// What was last written, so that nothing is written twice.
    written: Option<String>,
}

impl Unsent {
    /// Reads what the file kept into `prs`.
    pub fn open(path: PathBuf, prs: &mut PrData) -> Unsent {
        let mut file = Unsent {
            path,
            unread: true,
            written: None,
        };
        if let Err(error) = file.read(prs) {
            tracing::warn!("cannot read the unsent texts: {error}");
        }
        file
    }

    fn read(&mut self, prs: &mut PrData) -> io::Result<()> {
        if self.unread {
            prs.restore(load(&self.path)?);
            self.unread = false;
        }
        Ok(())
    }

    /// What `forge.submit` of `pr` goes out with, once the file is written without the summary
    /// and with the drafts that go out marked: after a crash neither comes back as unsaved
    /// when the host has published it. An error: the file cannot be written, nothing is sent.
    pub fn take_submit(
        &mut self,
        prs: &mut PrData,
        pr: &PrRef,
    ) -> Option<io::Result<ForgeSubmitParams>> {
        let params = prs.review_box_mut(pr).params.take()?;
        let at = prs.mark_submitted(pr);
        let written = self.save(prs);
        if written.is_err() {
            prs.unmark_submitted(pr, at);
        }
        Some(written.map(|()| params))
    }

    /// Writes what `prs` holds unsent, joined with a file that could not be read before.
    pub fn save(&mut self, prs: &mut PrData) -> io::Result<()> {
        self.read(prs)?;
        let texts = Texts {
            replies: prs.unsent(),
            drafts: prs.unsent_drafts(),
            summaries: prs.unsent_summaries(),
        };
        let text = encode(texts)?;
        if self.written.as_deref() != Some(text.as_str()) {
            crate::detached::write_atomic(&self.path, &text)?;
            self.written = Some(text);
        }
        Ok(())
    }
}

/// A text field of a pull request pane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PrField {
    /// The reply to a thread.
    Reply(String),
    Draft(Ulid),
}

/// Who gets the keyboard of a window whose focused pane is a pull request.
#[derive(Debug, PartialEq, Eq)]
pub enum PrFocus {
    /// The field that was held over a new connection.
    Field(PrField),
    /// It stays where it is: on a field or a button of the pane.
    Keep,
    Pane,
}

/// The fields that keep the keyboard of their window while a new connection has taken their
/// pane off the screen.
#[derive(Debug)]
pub struct HeldField<H>(Vec<(H, Ulid, PrField)>);

impl<H> Default for HeldField<H> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<H: Copy + PartialEq> HeldField<H> {
    /// `field` of `pane` is being typed in `window`.
    pub fn hold(&mut self, window: H, pane: Ulid, field: PrField) {
        self.release(window);
        self.0.push((window, pane, field));
    }

    pub fn get(&self, window: H) -> Option<(Ulid, &PrField)> {
        let held = self.0.iter().find(|(held, ..)| *held == window);
        held.map(|(_, pane, field)| (*pane, field))
    }

    /// Where a key of `window` goes while `focused` is the pane it has on screen: `None` when
    /// nothing is held there, or the held pane is back and takes its own keys.
    pub fn takes_key(&self, window: H, focused: Option<Ulid>) -> Option<(Ulid, PrField)> {
        let (pane, field) = self.get(window)?;
        (focused != Some(pane)).then(|| (pane, field.clone()))
    }

    /// The windows whose held pane `focus` found in the tabs that just arrived.
    pub fn restore(&self, mut focus: impl FnMut(Ulid) -> bool) -> Vec<H> {
        let found = self.0.iter().filter(|(_, pane, _)| focus(*pane));
        found.map(|(window, ..)| *window).collect()
    }

    /// The one decision who gets the keyboard of `window`, whose focused pane is `pane`.
    /// `typing`: a field of that pane has it. `inside`: the last frame had it in the pane.
    pub fn focus(&mut self, window: H, pane: Ulid, typing: bool, inside: bool) -> PrFocus {
        let held = self.get(window).filter(|(held, _)| *held == pane);
        let held = held.map(|(_, field)| field.clone());
        self.release(window);
        match held {
            Some(field) => PrFocus::Field(field),
            // A field focused since the last frame is not inside the pane yet as drawn.
            None if typing || inside => PrFocus::Keep,
            None => PrFocus::Pane,
        }
    }

    pub fn release(&mut self, window: H) {
        self.0.retain(|(held, ..)| *held != window);
    }
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::{ForgeSubmitParams, PrDraft, PrRef, RepoRef, SendState};

    use crate::pr_view::draft::{DraftBox, Save};
    use crate::pr_view::submit::{Drafts, Next};

    use super::*;

    /// What a crash leaves of a summary: before `forge.submit` is sent and from then on.
    #[test]
    fn a_crash_keeps_a_summary_the_daemon_lacks_and_none_that_was_sent() {
        let pr = PrRef {
            account_id: Ulid::from_parts(1, 1),
            path: "acme/shop".into(),
            number: 12,
        };
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("replies.json");
        let restart = || {
            let mut back = PrData::default();
            Unsent::open(path.clone(), &mut back);
            back.review_box(&pr).map(|r| r.text().to_owned())
        };
        let mut data = PrData::default();
        let mut file = Unsent::open(path.clone(), &mut data);
        let review = data.review_box_mut(&pr);
        review.edit(|field| field.insert("Looks good."));
        assert!(review.press(false));
        assert!(matches!(
            review.advance(Drafts::Settled),
            Some(Next::Set(..))
        ));
        // `forge.review_set` is on its way.
        file.save(&mut data).unwrap();
        assert_eq!(restart().as_deref(), Some("Looks good."));
        // It is answered: the file is written before the submit goes out.
        let next = data.review_box_mut(&pr).answered(Ok(()));
        assert_eq!(next, Some(Next::Submit));
        data.review_box_mut(&pr).params = Some(params(&pr));
        file.take_submit(&mut data, &pr).unwrap().unwrap();
        // There is nothing to send before the file is written.
        assert_eq!(restart(), None);
    }

    fn params(pr: &PrRef) -> ForgeSubmitParams {
        ForgeSubmitParams {
            at: RepoRef {
                project_id: Ulid::from_parts(1, 2),
                repo: String::new(),
            },
            pr: pr.clone(),
            head: "h1".into(),
            other_drafts: 0,
        }
    }

    #[test]
    fn a_file_that_cannot_be_written_stops_the_submit() {
        let (dir, file) = temp();
        // A folder under the name of the file.
        std::fs::create_dir(&file).unwrap();
        let mut prs = PrData::default();
        let mut unsent = Unsent::open(file, &mut prs);
        prs.review_box_mut(&pr()).params = Some(params(&pr()));
        assert!(unsent.take_submit(&mut prs, &pr()).unwrap().is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }

    /// A lost "Send now", then a submit whose answer never came, then a restart: the file has
    /// the draft, and it must not go back to the daemon that published it.
    #[test]
    fn a_submitted_draft_is_not_saved_back_after_a_restart() {
        let (dir, file) = temp();
        let mut prs = PrData::default();
        let mut unsent = Unsent::open(file.clone(), &mut prs);
        let draft = PrDraft {
            id: Ulid::from_parts(5, 5),
            author: "user".into(),
            body: "Cap the wait.".into(),
            finished: true,
            anchor: None,
            quote: String::new(),
            head: "h1".into(),
            diff_hash: None,
            outdated: false,
        };
        let id = draft.id;
        let asked = prs.tick();
        prs.merge_review(&pr(), &[draft], SendState::Draft, asked);
        let found = prs.draft_mut(&pr(), id).unwrap();
        found.begin_send();
        found.send_failed(CUT.into());
        let Some(Save::Put(sent)) = found.finish() else {
            panic!("no save");
        };
        found.answered(Ok(sent));
        prs.review_box_mut(&pr()).params = Some(params(&pr()));
        unsent.take_submit(&mut prs, &pr()).unwrap().unwrap();
        let mut after = PrData::default();
        let mut unsent = Unsent::open(file.clone(), &mut after);
        assert!(after.draft(&pr(), id).is_some());
        // Nothing goes out before the daemon has said whether it still has it.
        assert!(after.due_drafts().is_empty() && after.quit_saves().is_empty());
        let asked = after.tick();
        after.merge_review(&pr(), &[], SendState::Draft, asked);
        assert!(after.draft(&pr(), id).is_none());
        unsent.save(&mut after).unwrap();
        assert!(load(&file).unwrap().drafts.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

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
        assert_eq!(
            reply.reply_error(),
            Some("git.example.com cannot be reached")
        );
        assert!(!reply.sending() && !reply.again() && reply.open);
        assert!(reply.begin());
        assert_eq!(reply.reply_error(), None);
        reply.sent();
        assert_eq!(reply.text.text(), "");
        assert!(!reply.open && !reply.sending());
    }

    #[test]
    fn a_cut_answer_asks_before_it_is_sent_again() {
        for lost in [CUT, CLOSED_BEFORE_REPLY] {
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
        assert_eq!(
            reply.resolve_error(),
            Some("sign in to git.example.com again")
        );
        assert_eq!(reply.text.text(), "Done.");
        assert!(reply.begin_resolve());
        reply.resolved(Ok(()));
        assert_eq!((reply.resolving(), reply.resolve_error()), (false, None));
    }

    #[test]
    fn a_failed_resolve_and_a_failed_reply_say_so_apart() {
        let mut reply = typed("Done.");
        reply.begin();
        reply.failed("git.example.com cannot be reached".into());
        assert!(reply.begin_resolve());
        reply.resolved(Err("sign in to git.example.com again".into()));
        assert_eq!(
            reply.reply_error(),
            Some("git.example.com cannot be reached")
        );
        assert_eq!(
            reply.resolve_error(),
            Some("sign in to git.example.com again")
        );
        assert!(reply.begin_resolve());
        assert_eq!(
            reply.reply_error(),
            Some("git.example.com cannot be reached")
        );
        assert_eq!(reply.resolve_error(), None);
    }

    #[test]
    fn only_the_text_that_may_have_arrived_is_asked_about() {
        let mut reply = typed("Done.");
        reply.begin();
        reply.failed(CUT.into());
        reply.text = TextBox::from("Done, and tested.");
        assert!(!reply.again());
        reply.text = TextBox::default();
        assert!(!reply.again());
        reply.text = TextBox::from("Done.\n");
        assert!(reply.again());
    }

    #[test]
    fn a_cut_answer_is_known_by_the_daemons_words() {
        let daemon = include_str!("../../../mkrew-daemon/src/server/forge.rs");
        assert!(daemon.contains(&format!("const CUT: &str = \"{CUT}\";")));
        assert!(answer_lost(CUT) && answer_lost(CLOSED_BEFORE_REPLY));
        assert!(!answer_lost("git.example.com cannot be reached"));
    }

    fn temp() -> (std::path::PathBuf, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("mkrew-replies-{}", Ulid::new()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("replies.json");
        (dir, file)
    }

    fn pr() -> PrRef {
        PrRef {
            account_id: Ulid::from_parts(1, 1),
            path: "acme/shop".into(),
            number: 12,
        }
    }

    #[test]
    fn a_file_that_could_not_be_read_is_not_written_over() {
        let (dir, file) = temp();
        // A folder under the name of the file: it cannot be read.
        std::fs::create_dir(&file).unwrap();
        let mut prs = PrData::default();
        let mut unsent = Unsent::open(file.clone(), &mut prs);
        prs.reply_mut(&pr(), "t2").text = TextBox::from("typed now");
        assert!(unsent.save(&mut prs).is_err());
        // Readable again: what is in it joins what was typed since.
        std::fs::remove_dir(&file).unwrap();
        std::fs::write(
            &file,
            r#"{"version":1,"replies":[{"account_id":"00000000010000000000000001","path":"acme/shop","number":12,"thread":"t1","text":"typed before"}]}"#,
        )
        .unwrap();
        unsent.save(&mut prs).unwrap();
        let mut texts: Vec<String> = (load(&file).unwrap().replies.into_iter())
            .map(|reply| reply.text)
            .collect();
        texts.sort();
        assert_eq!(texts, ["typed before", "typed now"]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_unsent_draft_is_read_back_after_a_restart() {
        let (dir, file) = temp();
        let mut prs = PrData::default();
        let mut unsent = Unsent::open(file.clone(), &mut prs);
        let draft = mkrew_protocol::PrDraft {
            id: Ulid::from_parts(5, 5),
            author: "user".into(),
            body: String::new(),
            finished: false,
            anchor: None,
            quote: String::new(),
            head: "h1".into(),
            diff_hash: None,
            outdated: false,
        };
        let id = draft.id;
        prs.add_draft(&pr(), DraftBox::new(draft));
        prs.draft_mut(&pr(), id).unwrap().set("half a comment");
        unsent.save(&mut prs).unwrap();
        let mut after = PrData::default();
        Unsent::open(file.clone(), &mut after);
        assert_eq!(after.draft(&pr(), id).unwrap().text(), "half a comment");
        // The daemon takes it: the file drops it.
        let due = after.due_drafts();
        let [(_, Save::Put(sent))] = due.as_slice() else {
            panic!("{due:?}")
        };
        after
            .draft_mut(&pr(), id)
            .unwrap()
            .answered(Ok(sent.clone()));
        Unsent::open(file.clone(), &mut after)
            .save(&mut after)
            .unwrap();
        assert!(load(&file).unwrap().drafts.is_empty());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_broken_file_that_cannot_be_set_aside_is_not_written_over() {
        let (dir, file) = temp();
        std::fs::write(&file, "{broken").unwrap();
        // The place to set it aside is taken.
        std::fs::create_dir_all(dir.join("replies.json.bad/x")).unwrap();
        let mut prs = PrData::default();
        let mut unsent = Unsent::open(file.clone(), &mut prs);
        prs.reply_mut(&pr(), "t2").text = TextBox::from("typed now");
        assert!(unsent.save(&mut prs).is_err());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{broken");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unsent_replies_are_read_back_and_a_broken_file_is_set_aside() {
        let (dir, file) = temp();
        assert!(load(&file).unwrap().replies.is_empty());
        let mut prs = PrData::default();
        let mut unsent = Unsent::open(file.clone(), &mut prs);
        *prs.reply_mut(&pr(), "t1") =
            ReplyBox::restored("Done.\nSecond line.", vec!["Done.".into()]);
        prs.review_box_mut(&pr())
            .edit(|field| field.insert("Looks good."));
        unsent.save(&mut prs).unwrap();
        let summaries = load(&file).unwrap().summaries;
        assert_eq!(summaries[0].summary, "Looks good.");
        let read = load(&file).unwrap().replies;
        assert_eq!(read.len(), 1);
        assert_eq!((read[0].number, read[0].thread.as_str()), (12, "t1"));
        assert_eq!(read[0].text, "Done.\nSecond line.");
        assert_eq!(read[0].maybe, ["Done."]);
        std::fs::write(&file, "{\"version\":1,\"replies\":[{").unwrap();
        assert!(load(&file).unwrap().replies.is_empty());
        // Kept aside: the next save does not write over what was typed.
        assert!(dir.join("replies.json.bad").exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_file_is_written_only_when_what_it_holds_changed() {
        let (dir, file) = temp();
        let mut prs = PrData::default();
        let mut unsent = Unsent::open(file.clone(), &mut prs);
        prs.reply_mut(&pr(), "t1").text = TextBox::from("typed");
        unsent.save(&mut prs).unwrap();
        std::fs::remove_file(&file).unwrap();
        unsent.save(&mut prs).unwrap();
        assert!(!file.exists());
        prs.reply_mut(&pr(), "t1").text = TextBox::from("typed on");
        unsent.save(&mut prs).unwrap();
        assert!(file.exists());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_held_field_takes_the_keys_until_its_pane_is_back() {
        let (pane, other) = (Ulid::from_parts(1, 1), Ulid::from_parts(1, 2));
        let mut held = HeldField::default();
        assert_eq!(held.takes_key(0, None), None);
        held.hold(0, pane, PrField::Reply("t1".into()));
        // The tabs are being read again: no pane has the focus.
        let reply = Some((pane, PrField::Reply("t1".into())));
        assert_eq!(held.takes_key(0, None), reply);
        assert_eq!(held.takes_key(0, Some(other)), reply);
        assert_eq!(held.takes_key(1, None), None, "another window");
        assert_eq!(held.takes_key(0, Some(pane)), None, "the pane is back");
        // One field per window: the last one.
        let draft = PrField::Draft(Ulid::from_parts(2, 2));
        held.hold(0, pane, draft.clone());
        assert_eq!(held.get(0), Some((pane, &draft)));
        held.release(0);
        assert_eq!(held.get(0), None);
    }

    #[test]
    fn a_second_focus_call_without_a_frame_leaves_the_field_its_keyboard() {
        let pane = Ulid::from_parts(1, 1);
        let mut held = HeldField::default();
        held.hold(0, pane, PrField::Reply("t1".into()));
        // The tabs are back: the field is given the keyboard.
        let field = PrFocus::Field(PrField::Reply("t1".into()));
        assert_eq!(held.focus(0, pane, false, false), field);
        // Again before a frame: the last one had no pane, but the field has the keyboard.
        assert_eq!(held.focus(0, pane, true, false), PrFocus::Keep);
        assert_eq!(held.focus(0, pane, false, true), PrFocus::Keep);
        assert_eq!(held.focus(0, pane, false, false), PrFocus::Pane);
    }
}
