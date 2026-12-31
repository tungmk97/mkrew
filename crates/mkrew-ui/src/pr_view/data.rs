//! What the daemon said about accounts, repositories and lists, and what each workspace's tab
//! shows of it. Nothing is asked here: the shell sends the requests and hands the answers in.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::rc::Rc;

use gpui::UniformListScrollHandle;
use mkrew_protocol::{
    AccountState, ForgeAccount, ForgeKind, ForgeRepo, PrAnchor, PrDraft, PrList, PrRef, PrReview,
    SendState, Verdict,
};
use ulid::Ulid;

use super::draft::{DraftBox, Save};
use super::list::{self, Pick, Row};
use super::page::{self, PrPage};
use super::reply::{ReplyBox, SavedDraft, SavedReply, SavedSummary, Texts};
use super::submit::{Drafts, ReviewBox, Tally};
use crate::text_box::Input;

/// The lines a comment field is asked for, as the diff on screen has them.
pub struct Spot {
    pub anchor: PrAnchor,
    pub quote: String,
    pub head: String,
    /// The `diff_mark` of the file's diff.
    pub mark: Option<String>,
}

/// Whether both name the same lines of one file.
fn same_lines(a: &PrAnchor, b: &PrAnchor) -> bool {
    a.new_path == b.new_path && (a.start, a.end) == (b.start, b.end)
}

/// One workspace's tab; what the user did in it is kept over a reconnect.
#[derive(Default)]
pub struct PrView {
    pub filter: Input,
    /// The filter has the keyboard; it shares the focus with the list.
    pub typing: bool,
    /// The repository chip; `None` shows all.
    pub repo: Option<String>,
    pub others_open: bool,
    pub picked: Option<Pick>,
    pub scroll: UniformListScrollHandle,
    /// The lines of the list, rebuilt when what they are made of changes.
    rows: Vec<Row>,
}

/// When a request was sent, to tell what has overtaken its answer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    generation: u64,
    seq: u64,
}

/// What an answer changed of what is drawn.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Change {
    /// Workspaces whose tab shows something else.
    tabs: Vec<Ulid>,
    /// Workspaces whose "Needs my review" count differs.
    counts: Vec<Ulid>,
    accounts: bool,
    /// The first account came or the last one went.
    connected: bool,
}

/// What of the pull requests the windows draw.
#[derive(Debug, Default)]
pub struct Screen {
    /// Workspaces whose tab is on screen.
    pub tabs: Vec<Ulid>,
    /// Workspaces whose right panel is on screen: the badge of its tab strip.
    pub panels: Vec<Ulid>,
    /// The full sidebar is drawn: the count of each workspace.
    pub full_sidebar: bool,
    /// The Settings page of the accounts is open.
    pub settings: bool,
    /// A pull request pane is on screen: it names its account's state.
    pub panes: bool,
    /// The page of all pull requests is on screen.
    pub page: bool,
}

impl Change {
    fn tab(project_id: Ulid) -> Change {
        Change {
            tabs: vec![project_id],
            ..Change::default()
        }
    }

    pub fn counts(&self) -> bool {
        !self.counts.is_empty()
    }

    /// Whether the windows show something else now.
    pub fn visible(&self, screen: &Screen) -> bool {
        self.tabs.iter().any(|id| screen.tabs.contains(id))
            || self.counts.iter().any(|id| screen.panels.contains(id))
            || (screen.full_sidebar && self.counts())
            || (screen.page && (self.accounts || !self.tabs.is_empty()))
            // The title bar shows the page's icon only with an account.
            || self.connected
            || (self.accounts && (screen.settings || screen.panes || !screen.tabs.is_empty()))
    }
}

/// An account as drawn: when it last synced shows only while it does not answer.
fn same_account(a: &ForgeAccount, b: &ForgeAccount) -> bool {
    a.id == b.id
        && a.state == b.state
        && (a.state == AccountState::Ok || a.synced_at == b.synced_at)
        && (&a.base_url, &a.login, &a.version) == (&b.base_url, &b.login, &b.version)
}

/// Lists as drawn: when they were loaded is not shown.
fn same_lists<'a>(
    a: impl Iterator<Item = &'a PrList>,
    b: impl Iterator<Item = &'a PrList>,
) -> bool {
    let drawn = |l: &'a PrList| (&l.at, l.account_id, &l.path, &l.prs);
    a.map(drawn).eq(b.map(drawn))
}

fn of(lists: &[PrList], project_id: Ulid) -> impl Iterator<Item = &PrList> {
    lists.iter().filter(move |l| l.at.project_id == project_id)
}

/// The lists the repository chip lets through; a chip of a repository that is gone shows all.
fn shown<'a>(
    lists: &'a [PrList],
    repos: Option<&'a Vec<ForgeRepo>>,
    project_id: Ulid,
    chip: Option<&'a str>,
) -> impl Iterator<Item = &'a PrList> {
    let chip = chip.filter(|chip| repos.is_some_and(|r| r.iter().any(|r| r.at.repo == *chip)));
    of(lists, project_id).filter(move |l| chip.is_none_or(|repo| l.at.repo == repo))
}

#[derive(Default)]
pub struct PrData {
    accounts: Vec<ForgeAccount>,
    /// The accounts were read on this connection.
    listed: bool,
    lists: Vec<PrList>,
    /// The repositories of the workspaces whose tab was on screen.
    repos: HashMap<Ulid, Vec<ForgeRepo>>,
    repo_errors: HashMap<Ulid, String>,
    list_errors: HashMap<Ulid, String>,
    /// "Needs my review" by workspace; no entry for none.
    reviews: HashMap<Ulid, usize>,
    views: HashMap<Ulid, PrView>,
    page: PrPage,
    /// Workspaces whose list is asked from the host now.
    refreshing: HashSet<Ulid>,
    /// List requests on their way, by workspace.
    asked: HashMap<Ulid, u32>,
    removing: HashSet<Ulid>,
    /// Accounts removed here: a list of them asked for before the removal is late.
    removed_accounts: HashSet<Ulid>,
    /// Address, login and kind of every account that was listed, also of those that are gone.
    seen_accounts: HashMap<Ulid, (String, String, ForgeKind)>,
    /// The reply field of each thread: outside the panes, so what was typed stays.
    replies: HashMap<PrRef, HashMap<String, ReplyBox>>,
    /// The draft comments of each pull request, oldest first, outside the panes too.
    drafts: HashMap<PrRef, Vec<DraftBox>>,
    /// The summary and verdict of each pull request, and the submit that runs.
    reviews_of: HashMap<PrRef, ReviewBox>,
    /// What the footer and the dialog need of the drafts, made again after a change.
    tallies: RefCell<HashMap<PrRef, Rc<Tally>>>,
    /// The ids that were removed: a review asked for before cannot bring one back.
    removed_drafts: HashSet<Ulid>,
    /// When the last merged review of each pull request was asked for.
    reviewed: HashMap<PrRef, u64>,
    /// Orders the answers of saves against the reviews asked for.
    tick: u64,
    /// Counts the reconnects.
    generation: u64,
    /// Counts the links; `linked` has the last one of each workspace.
    seq: u64,
    linked: HashMap<Ulid, u64>,
    /// The accounts and cached lists are being read; `again` asks for one more round.
    loading: bool,
    again: bool,
}

impl PrData {
    /// Everything of the lost connection is gone; the views stay.
    pub fn reset(&mut self) {
        let mut views = std::mem::take(&mut self.views);
        let mut page = std::mem::take(&mut self.page);
        page.lines.clear();
        page.counts = Default::default();
        // What was typed is never lost.
        let replies = std::mem::take(&mut self.replies);
        let mut drafts = std::mem::take(&mut self.drafts);
        for draft in drafts.values_mut().flatten() {
            draft.reconnected();
        }
        let removed_drafts = std::mem::take(&mut self.removed_drafts);
        // A removal prompt can stay open over the reconnect.
        let removing = std::mem::take(&mut self.removing);
        let removed_accounts = std::mem::take(&mut self.removed_accounts);
        let seen_accounts = std::mem::take(&mut self.seen_accounts);
        let mut reviews_of = std::mem::take(&mut self.reviews_of);
        for review in reviews_of.values_mut() {
            review.reconnected();
        }
        for view in views.values_mut() {
            view.rows.clear();
        }
        *self = PrData {
            views,
            page,
            replies,
            drafts,
            removed_drafts,
            reviews_of,
            removing,
            removed_accounts,
            seen_accounts,
            tick: self.tick,
            generation: self.generation + 1,
            ..PrData::default()
        };
    }

    pub fn reply(&self, pr: &PrRef, thread: &str) -> Option<&ReplyBox> {
        self.replies.get(pr)?.get(thread)
    }

    /// What is typed and not sent, for the file.
    pub fn unsent(&self) -> Vec<SavedReply> {
        let mut saved: Vec<SavedReply> = (self.replies.iter())
            .flat_map(|(pr, threads)| {
                (threads.iter()).filter_map(|(thread, reply)| {
                    let (text, maybe) = reply.saved()?;
                    Some(SavedReply {
                        account_id: pr.account_id,
                        path: pr.path.clone(),
                        number: pr.number,
                        thread: thread.clone(),
                        text,
                        maybe,
                    })
                })
            })
            .collect();
        // The same texts give the same file.
        saved.sort_by(|a, b| {
            (a.account_id, &a.path, a.number, &a.thread).cmp(&(
                b.account_id,
                &b.path,
                b.number,
                &b.thread,
            ))
        });
        saved
    }

    /// The texts of the file. What was typed since wins over them.
    pub fn restore(&mut self, saved: Texts) {
        for saved in saved.drafts {
            let pr = PrRef {
                account_id: saved.account_id,
                path: saved.path,
                number: saved.number,
            };
            let id = saved.kept.draft.id;
            if self.draft(&pr, id).is_none() {
                self.add_draft(&pr, DraftBox::restored(saved.kept));
            }
        }
        for saved in saved.summaries {
            let pr = PrRef {
                account_id: saved.account_id,
                path: saved.path,
                number: saved.number,
            };
            (self.reviews_of.entry(pr))
                .or_insert_with(|| ReviewBox::restored(&saved.summary, saved.verdict));
        }
        for reply in saved.replies {
            let pr = PrRef {
                account_id: reply.account_id,
                path: reply.path,
                number: reply.number,
            };
            let restored = ReplyBox::restored(&reply.text, reply.maybe);
            (self.replies.entry(pr).or_default())
                .entry(reply.thread)
                .or_insert(restored);
        }
    }

    /// The drafts the daemon does not have as they are here, for the file.
    pub fn unsent_drafts(&self) -> Vec<SavedDraft> {
        let mut saved: Vec<SavedDraft> = (self.drafts.iter())
            .flat_map(|(pr, drafts)| {
                drafts.iter().filter_map(|draft| {
                    Some(SavedDraft {
                        account_id: pr.account_id,
                        path: pr.path.clone(),
                        number: pr.number,
                        kept: draft.saved()?,
                    })
                })
            })
            .collect();
        saved.sort_by_key(|saved| saved.kept.draft.id);
        saved
    }

    /// The summaries and verdicts the daemon does not have, for the file.
    pub fn unsent_summaries(&self) -> Vec<SavedSummary> {
        let mut saved: Vec<SavedSummary> = (self.reviews_of.iter())
            .filter_map(|(pr, review)| {
                let (summary, verdict) = review.saved()?;
                Some(SavedSummary {
                    account_id: pr.account_id,
                    path: pr.path.clone(),
                    number: pr.number,
                    summary,
                    verdict,
                })
            })
            .collect();
        saved.sort_by(|a, b| {
            (a.account_id, &a.path, a.number).cmp(&(b.account_id, &b.path, b.number))
        });
        saved
    }

    /// Those of [`Self::unsent_summaries`] a quit sends: not of a box that never saw the
    /// daemon's review. The file keeps them all.
    pub fn quit_summaries(&self) -> Vec<SavedSummary> {
        let mut saved = self.unsent_summaries();
        saved.retain(|saved| {
            let pr = PrRef {
                account_id: saved.account_id,
                path: saved.path.clone(),
                number: saved.number,
            };
            self.review_box(&pr).is_some_and(ReviewBox::adopted)
        });
        saved
    }

    pub fn review_box(&self, pr: &PrRef) -> Option<&ReviewBox> {
        self.reviews_of.get(pr)
    }

    pub fn review_box_mut(&mut self, pr: &PrRef) -> &mut ReviewBox {
        self.reviews_of.entry(pr.clone()).or_default()
    }

    /// Whether a submit of `pr` runs.
    pub fn submitting(&self, pr: &PrRef) -> bool {
        self.review_box(pr).is_some_and(ReviewBox::sending)
    }

    /// The `forge.review_set` requests to send now; each counts as on its way from here on.
    pub fn due_summaries(&mut self) -> Vec<(PrRef, String, Verdict)> {
        (self.reviews_of.iter_mut())
            .filter_map(|(pr, review)| {
                let (summary, verdict) = review.due()?;
                Some((pr.clone(), summary, verdict))
            })
            .collect()
    }

    /// What the drafts of `pr` wait for before a submit.
    pub fn drafts_state(&self, pr: &PrRef) -> Drafts {
        let drafts = || self.drafts.get(pr).into_iter().flatten();
        if drafts().any(DraftBox::unsettled) {
            Drafts::Pending
        } else {
            match drafts().find_map(DraftBox::error) {
                Some(error) => Drafts::Refused(error.to_owned()),
                None => Drafts::Settled,
            }
        }
    }

    /// A press on Submit: what the daemon refused of the drafts of `pr` goes out once more.
    pub fn retry_drafts(&mut self, pr: &PrRef) {
        self.drafts_mut(pr).for_each(DraftBox::retry);
    }

    /// Where the review is: a submit of this window wins over what the daemon last said.
    pub fn send_state(&self, pr: &PrRef, daemon: Option<&PrReview>) -> SendState {
        if self.submitting(pr) {
            SendState::Sending
        } else {
            daemon.map_or_else(SendState::default, |review| review.state)
        }
    }

    /// The drafts of `pr` that say something, counted; also those the daemon does not know
    /// yet.
    pub fn tally(&self, pr: &PrRef) -> Rc<Tally> {
        let mut tallies = self.tallies.borrow_mut();
        if let Some(tally) = tallies.get(pr) {
            return Rc::clone(tally);
        }
        let drafts = self.drafts(pr).filter(|draft| !draft.field().is_blank());
        let tally = Rc::new(Tally::of(drafts.map(DraftBox::draft)));
        tallies.insert(pr.clone(), Rc::clone(&tally));
        tally
    }

    /// The drafts of `pr` that are not discarded or sent, oldest first.
    pub fn drafts(&self, pr: &PrRef) -> impl Iterator<Item = &DraftBox> {
        (self.drafts.get(pr).into_iter().flatten()).filter(|draft| !draft.hidden())
    }

    pub fn draft(&self, pr: &PrRef, id: Ulid) -> Option<&DraftBox> {
        self.drafts.get(pr)?.iter().find(|draft| draft.id() == id)
    }

    /// The draft a command of the palette acts on: the one whose field had the keyboard last,
    /// else the only one there is.
    pub fn draft_for_command(&self, pr: &PrRef, last: Option<Ulid>) -> Option<Ulid> {
        let had = last.and_then(|id| self.drafts(pr).find(|draft| draft.id() == id));
        had.or_else(|| {
            let mut all = self.drafts(pr);
            all.next().filter(|_| all.next().is_none())
        })
        .map(DraftBox::id)
    }

    pub fn draft_mut(&mut self, pr: &PrRef, id: Ulid) -> Option<&mut DraftBox> {
        self.tallies.get_mut().remove(pr);
        (self.drafts.get_mut(pr)?.iter_mut()).find(|draft| draft.id() == id)
    }

    /// The drafts of `pr`, the discarded ones too.
    pub fn drafts_mut(&mut self, pr: &PrRef) -> impl Iterator<Item = &mut DraftBox> {
        self.tallies.get_mut().remove(pr);
        self.drafts.get_mut(pr).into_iter().flatten()
    }

    /// The draft whose field opens on the lines of `spot`. `grown` is the pick before a
    /// Shift+click and the field that had the keyboard last: when the new pick keeps one of its
    /// ends and that field is open on it, the field moves to the new lines with its text. Else it
    /// is the unfinished draft on these lines, or a new one. Every other field with nothing in it
    /// closes, so that it goes, unless it is in `held`: the fields that have the keyboard in
    /// another window.
    pub fn field_on(
        &mut self,
        pr: &PrRef,
        grown: Option<(&PrAnchor, Ulid)>,
        held: &[Ulid],
        spot: Spot,
    ) -> Ulid {
        let Spot {
            anchor,
            quote,
            head,
            mark,
        } = spot;
        let typing = |draft: &&DraftBox| {
            let draft = draft.draft();
            !draft.finished && !draft.outdated && draft.head == head
        };
        let on = |draft: &DraftBox, lines: &PrAnchor| {
            (draft.draft().anchor.as_ref()).is_some_and(|a| same_lines(a, lines))
        };
        let grown = grown.filter(|(from, _)| {
            from.new_path == anchor.new_path
                && (from.start == anchor.start || from.end == anchor.end)
        });
        // The draft already on these lines; one that says something before an empty one.
        let there = (self.drafts(pr).filter(typing))
            .filter(|draft| on(draft, &anchor))
            .min_by_key(|draft| draft.field().is_blank());
        let written = there.is_some_and(|draft| !draft.field().is_blank());
        let moves = grown.and_then(|(from, had)| {
            (self.drafts(pr).filter(typing))
                .find(|draft| draft.id() == had)
                .filter(|draft| draft.open && !draft.sending() && on(draft, from))
                // An empty field gives way to the text that is there.
                .filter(|draft| !(written && draft.field().is_blank()))
                .map(DraftBox::id)
        });
        let there = there.map(DraftBox::id);
        let id = match moves.or(there) {
            Some(id) => id,
            None => {
                let draft = PrDraft {
                    id: Ulid::new(),
                    author: "user".into(),
                    body: String::new(),
                    finished: false,
                    anchor: Some(anchor.clone()),
                    quote: quote.clone(),
                    head: head.clone(),
                    diff_hash: mark.clone(),
                    outdated: false,
                };
                let id = draft.id;
                self.add_draft(pr, DraftBox::new(draft));
                id
            }
        };
        for draft in self.drafts_mut(pr) {
            if draft.id() == id {
                if moves == Some(id) {
                    draft.place(anchor.clone(), quote.clone(), head.clone(), mark.clone());
                }
                draft.open = true;
            } else if draft.field().is_blank() && !draft.sending() && !held.contains(&draft.id()) {
                draft.open = false;
            }
        }
        id
    }

    pub fn add_draft(&mut self, pr: &PrRef, draft: DraftBox) {
        self.tallies.get_mut().remove(pr);
        self.drafts.entry(pr.clone()).or_default().push(draft);
    }

    /// What is to be sent for the drafts now; each counts as on its way from here on.
    pub fn due_drafts(&mut self) -> Vec<(PrRef, Save)> {
        (self.drafts.iter_mut())
            .flat_map(|(pr, drafts)| {
                (drafts.iter_mut()).filter_map(move |draft| Some((pr.clone(), draft.due()?)))
            })
            .collect()
    }

    /// What a quit sends for the drafts, also over a save on its way.
    pub fn quit_saves(&self) -> Vec<(PrRef, Save)> {
        (self.drafts.iter())
            .flat_map(|(pr, drafts)| {
                (drafts.iter()).filter_map(move |draft| Some((pr.clone(), draft.quit_save()?)))
            })
            .collect()
    }

    /// Forgets the drafts with nothing left to keep or send.
    pub fn drop_done_drafts(&mut self) {
        self.tallies.get_mut().clear();
        let removed = &mut self.removed_drafts;
        for drafts in self.drafts.values_mut() {
            drafts.retain(|draft| {
                if draft.done() {
                    removed.insert(draft.id());
                }
                !draft.done()
            });
        }
        self.drafts.retain(|_, drafts| !drafts.is_empty());
    }

    /// The next number in the order of answers and reviews.
    pub fn tick(&mut self) -> u64 {
        self.tick += 1;
        self.tick
    }

    /// `forge.submit` of `pr` goes out: the drafts that are in it are marked. Returns its tick.
    pub fn mark_submitted(&mut self, pr: &PrRef) -> u64 {
        let at = self.tick();
        self.drafts_mut(pr).for_each(|draft| draft.went_out(at));
        at
    }

    /// The submit marked at `at` did not go out.
    pub fn unmark_submitted(&mut self, pr: &PrRef, at: u64) {
        self.drafts_mut(pr).for_each(|draft| draft.stayed(at));
    }

    /// The drafts of a review that was asked for at `asked`, with the review in `state`.
    pub fn merge_review(&mut self, pr: &PrRef, daemon: &[PrDraft], state: SendState, asked: u64) {
        let last = self.reviewed.entry(pr.clone()).or_default();
        if asked < *last {
            return;
        }
        *last = asked;
        self.tallies.get_mut().remove(pr);
        let drafts = self.drafts.entry(pr.clone()).or_default();
        let removed = &mut self.removed_drafts;
        drafts.retain_mut(|draft| {
            if daemon.iter().any(|d| d.id == draft.id()) {
                if matches!(state, SendState::Draft | SendState::Partial) {
                    draft.listed(asked);
                }
                return true;
            }
            if draft.published(asked) {
                removed.insert(draft.id());
                return false;
            }
            !draft.gone_from_daemon(asked)
        });
        for new in daemon {
            match drafts.iter_mut().find(|draft| draft.id() == new.id) {
                Some(draft) => draft.adopt(new, asked),
                None if !self.removed_drafts.contains(&new.id) => {
                    drafts.push(DraftBox::new(new.clone()));
                }
                None => {}
            }
        }
        if drafts.is_empty() {
            self.drafts.remove(pr);
        }
    }

    /// The typed replies, and the drafts only this window has, that removing the account would
    /// delete.
    pub fn unsent_of_account(&self, id: Ulid) -> (usize, usize) {
        let replies = (self.replies.iter())
            .filter(|(pr, _)| pr.account_id == id)
            .flat_map(|(_, threads)| threads.values())
            .filter(|reply| !reply.text.is_blank())
            .count();
        let drafts = (self.drafts.iter())
            .filter(|(pr, _)| pr.account_id == id)
            .flat_map(|(_, drafts)| drafts)
            .filter(|draft| draft.only_here())
            .count();
        // A summary counts as one comment, as in the daemon.
        let summaries = (self.reviews_of.iter())
            .filter(|(pr, review)| pr.account_id == id && review.only_here())
            .count();
        (replies, drafts + summaries)
    }

    pub fn forget_account_replies(&mut self, id: Ulid) {
        self.replies.retain(|pr, _| pr.account_id != id);
        self.drafts.retain(|pr, _| pr.account_id != id);
        self.tallies.get_mut().clear();
        self.reviews_of.retain(|pr, _| pr.account_id != id);
    }

    /// A hash of what the reply fields of `pr` show: a card drawn off screen may have another
    /// height once it changed, in this window or in another.
    pub fn replies_drawn(&self, pr: &PrRef) -> u64 {
        (self.replies.get(pr).into_iter().flatten())
            .map(|(thread, reply)| {
                let mut hasher = DefaultHasher::new();
                let shown = reply.open.then(|| reply.text.text());
                (thread, shown, reply.text.is_blank()).hash(&mut hasher);
                hasher.finish()
            })
            // The map has no order.
            .fold(0, u64::wrapping_add)
    }

    /// The threads of `pr` with a typed reply, by id.
    pub fn replies_of(&self, pr: &PrRef) -> Vec<(&str, &ReplyBox)> {
        let mut typed: Vec<(&str, &ReplyBox)> = (self.replies.get(pr).into_iter().flatten())
            .filter(|(_, reply)| !reply.text.is_blank())
            .map(|(thread, reply)| (thread.as_str(), reply))
            .collect();
        typed.sort_by_key(|(thread, _)| *thread);
        typed
    }

    pub fn discard_reply(&mut self, pr: &PrRef, thread: &str) {
        if let Some(threads) = self.replies.get_mut(pr) {
            threads.remove(thread);
        }
    }

    pub fn reply_mut(&mut self, pr: &PrRef, thread: &str) -> &mut ReplyBox {
        let threads = self.replies.entry(pr.clone()).or_default();
        threads.entry(thread.to_owned()).or_default()
    }

    /// Removed workspaces take their tabs with them.
    pub fn retain_views(&mut self, known: impl Fn(&Ulid) -> bool) {
        self.views.retain(|id, _| known(id));
    }

    pub fn accounts(&self) -> &[ForgeAccount] {
        &self.accounts
    }

    pub fn account(&self, id: Ulid) -> Option<&ForgeAccount> {
        self.accounts.iter().find(|a| a.id == id)
    }

    /// The accounts were read on this connection.
    pub fn listed(&self) -> bool {
        self.listed
    }

    /// Whether `id` is known not to be connected.
    pub fn account_gone(&self, id: Ulid) -> bool {
        self.listed && self.account(id).is_none()
    }

    /// The one account that has the address and login of the removed account `gone`: the host
    /// was connected again.
    pub fn replacement(&self, gone: Ulid) -> Option<Ulid> {
        let (base_url, login, _) =
            (self.seen_accounts.get(&gone)).filter(|_| self.account_gone(gone))?;
        let mut same =
            (self.accounts.iter()).filter(|a| a.base_url == *base_url && a.login == *login);
        same.next().filter(|_| same.next().is_none()).map(|a| a.id)
    }

    /// The address and kind of an account that was listed, also of one that is gone.
    pub fn seen_host(&self, account_id: Ulid) -> Option<(&str, ForgeKind)> {
        let (base_url, _, kind) = self.seen_accounts.get(&account_id)?;
        Some((base_url, *kind))
    }

    /// Every list that failed, by workspace; `None` is the list of all of them.
    pub fn list_failures(&self) -> Vec<(Option<Ulid>, &str)> {
        let mut failed: Vec<(Option<Ulid>, &str)> = (self.list_errors.iter())
            .map(|(&id, error)| ((id != Ulid::nil()).then_some(id), error.as_str()))
            .collect();
        failed.sort_unstable();
        failed
    }

    pub fn lists(&self) -> &[PrList] {
        &self.lists
    }

    pub fn repos(&self, project_id: Ulid) -> Option<&[ForgeRepo]> {
        self.repos.get(&project_id).map(Vec::as_slice)
    }

    /// Why the repositories, else the list, of a workspace could not be read.
    pub fn error(&self, project_id: Ulid) -> Option<&str> {
        let repos = self.repo_errors.get(&project_id);
        repos
            .or_else(|| self.list_errors.get(&project_id))
            .map(String::as_str)
    }

    /// Why the page may miss pull requests: the list of every workspace failed, or that of a
    /// workspace which has none to show.
    pub fn page_error(&self) -> Option<&str> {
        (self.list_errors.get(&Ulid::nil()))
            .or_else(|| {
                (self.list_errors.iter())
                    .filter(|&(&id, _)| of(&self.lists, id).next().is_none())
                    .min_by_key(|&(&id, _)| id)
                    .map(|(_, error)| error)
            })
            .map(String::as_str)
    }

    pub fn reviews(&self, project_id: Ulid) -> usize {
        self.reviews.get(&project_id).copied().unwrap_or(0)
    }

    pub fn all_reviews(&self) -> &HashMap<Ulid, usize> {
        &self.reviews
    }

    pub fn page(&self) -> &PrPage {
        &self.page
    }

    /// For what changes no line of the page: the pick, the keyboard, the caret.
    pub fn page_mut(&mut self) -> &mut PrPage {
        &mut self.page
    }

    /// For the segment and the filter: the lines follow.
    pub fn change_page(&mut self, change: impl FnOnce(&mut PrPage)) {
        let before = (self.page.section, self.page.filter.as_str().to_owned());
        change(&mut self.page);
        if before.0 != self.page.section || before.1 != self.page.filter.as_str() {
            self.rebuild_page();
        }
    }

    fn rebuild_page(&mut self) {
        let text = self.page.filter.as_str();
        (self.page.lines, self.page.counts) = page::lines(&self.lists, self.page.section, text);
    }

    pub fn view(&self, project_id: Ulid) -> Option<&PrView> {
        self.views.get(&project_id)
    }

    /// For what changes no line of the list: the pick, the keyboard, the caret.
    pub fn view_mut(&mut self, project_id: Ulid) -> &mut PrView {
        self.views.entry(project_id).or_default()
    }

    /// For the filter, the folding and the chip: the lines follow.
    pub fn change_view(&mut self, project_id: Ulid, change: impl FnOnce(&mut PrView)) {
        let view = self.views.entry(project_id).or_default();
        let before = (view.filter.as_str().to_owned(), view.others_open);
        let chip = view.repo.clone();
        change(view);
        if before.0 != view.filter.as_str() || before.1 != view.others_open || chip != view.repo {
            self.rebuild(project_id);
        }
    }

    pub fn rows(&self, project_id: Ulid) -> &[Row] {
        self.views.get(&project_id).map_or(&[], |v| &v.rows)
    }

    /// The repository chip in use.
    pub fn chip(&self, project_id: Ulid) -> Option<&str> {
        let chosen = self.views.get(&project_id)?.repo.as_deref()?;
        let repos = self.repos(project_id)?;
        repos.iter().any(|r| r.at.repo == chosen).then_some(chosen)
    }

    pub fn shown_lists(&self, project_id: Ulid) -> impl Iterator<Item = &PrList> {
        shown(
            &self.lists,
            self.repos.get(&project_id),
            project_id,
            self.chip(project_id),
        )
    }

    fn rebuild(&mut self, project_id: Ulid) {
        let view = self.views.entry(project_id).or_default();
        let lists: Vec<&PrList> = shown(
            &self.lists,
            self.repos.get(&project_id),
            project_id,
            view.repo.as_deref(),
        )
        .collect();
        view.rows = list::rows(&lists, view.filter.as_str(), view.others_open);
    }

    /// The lines and counts after the lists changed; returns the counts that differ.
    fn recount(&mut self) -> Vec<Ulid> {
        let mut counts = HashMap::new();
        // Two checkouts of one repository count its PRs once.
        let mut seen = HashSet::new();
        for l in &self.lists {
            if seen.insert((l.at.project_id, l.account_id, &l.path)) {
                *counts.entry(l.at.project_id).or_insert(0) += list::needs_me(&l.prs);
            }
        }
        counts.retain(|_, count| *count > 0);
        let differ = (self.reviews.keys())
            .chain(counts.keys().filter(|id| !self.reviews.contains_key(id)))
            .filter(|id| self.reviews.get(id) != counts.get(id))
            .copied()
            .collect();
        self.reviews = counts;
        differ
    }

    /// Puts `lists` in place and says which tabs and counts differ.
    fn put_lists(&mut self, lists: Vec<PrList>) -> Change {
        let old = std::mem::replace(&mut self.lists, lists);
        let projects: HashSet<Ulid> = (old.iter().chain(&self.lists))
            .map(|l| l.at.project_id)
            .collect();
        let tabs: Vec<Ulid> = projects
            .into_iter()
            .filter(|&id| !same_lists(of(&old, id), of(&self.lists, id)))
            .collect();
        for &id in &tabs {
            self.rebuild(id);
        }
        if !tabs.is_empty() {
            self.rebuild_page();
        }
        Change {
            counts: self.recount(),
            tabs,
            ..Change::default()
        }
    }

    pub fn stamp(&self) -> Stamp {
        Stamp {
            generation: self.generation,
            seq: self.seq,
        }
    }

    /// Whether the connection the request was sent on is still the one.
    pub fn current(&self, stamp: Stamp) -> bool {
        stamp.generation == self.generation
    }

    /// A link of the workspace was answered after the request was sent.
    fn overtaken(&self, project_id: Ulid, stamp: Stamp) -> bool {
        self.linked
            .get(&project_id)
            .is_some_and(|&at| at > stamp.seq)
    }

    /// The stamp of a new round; `None` while one runs, which then is followed by another.
    pub fn begin_round(&mut self) -> Option<Stamp> {
        if self.loading {
            self.again = true;
            return None;
        }
        self.loading = true;
        Some(self.stamp())
    }

    /// Whether another round was asked for meanwhile.
    pub fn end_round(&mut self) -> bool {
        self.loading = false;
        std::mem::take(&mut self.again)
    }

    /// Also whether these are the first accounts since the start or the reconnect. Lists of
    /// accounts that are gone go too.
    pub fn set_accounts(&mut self, mut accounts: Vec<ForgeAccount>) -> (Change, bool) {
        accounts.retain(|a| !self.removed_accounts.contains(&a.id));
        for a in &accounts {
            let at = (a.base_url.clone(), a.login.clone(), a.kind);
            self.seen_accounts.insert(a.id, at);
        }
        let arrived = self.accounts.is_empty() && !accounts.is_empty();
        let connected = self.accounts.is_empty() != accounts.is_empty();
        let same = self.accounts.len() == accounts.len()
            && (self.accounts.iter().zip(&accounts)).all(|(a, b)| same_account(a, b));
        self.accounts = accounts;
        let first = !std::mem::replace(&mut self.listed, true);
        let gone = self
            .lists
            .iter()
            .any(|l| self.account(l.account_id).is_none());
        let mut change = Change::default();
        if gone {
            let mut lists = self.lists.clone();
            lists.retain(|l| self.account(l.account_id).is_some());
            change = self.put_lists(lists);
        }
        change.accounts = !same || first;
        change.connected = connected;
        (change, arrived)
    }

    /// The account was removed: it goes at once, and no late answer brings it back.
    pub fn removed(&mut self, id: Ulid) -> Change {
        self.removed_accounts.insert(id);
        let rest = (self.accounts.iter())
            .filter(|a| a.id != id)
            .cloned()
            .collect();
        self.set_accounts(rest).0
    }

    /// The answer of `forge.list` for one workspace, or for all.
    pub fn set_lists(
        &mut self,
        project: Option<Ulid>,
        mut lists: Vec<PrList>,
        stamp: Stamp,
    ) -> Change {
        if !self.current(stamp) || project.is_some_and(|id| self.overtaken(id, stamp)) {
            return Change::default();
        }
        lists.retain(|l| {
            self.account(l.account_id).is_some() && !self.overtaken(l.at.project_id, stamp)
        });
        // Errors of workspaces the answer speaks for are over.
        let mut cleared = Vec::new();
        self.list_errors.retain(|&id, _| {
            let keep = project.is_some_and(|p| p != id);
            if !keep {
                cleared.push(id);
            }
            keep
        });
        lists.extend(
            (self.lists.iter())
                .filter(|l| {
                    let id = l.at.project_id;
                    project.map_or_else(|| self.overtaken(id, stamp), |p| p != id)
                })
                .cloned(),
        );
        let mut change = self.put_lists(lists);
        change.tabs.extend(cleared);
        change
    }

    pub fn list_failed(&mut self, project_id: Ulid, error: String, stamp: Stamp) -> Change {
        if !self.current(stamp) || self.overtaken(project_id, stamp) {
            return Change::default();
        }
        if self.list_errors.get(&project_id) == Some(&error) {
            return Change::default();
        }
        self.list_errors.insert(project_id, error);
        Change::tab(project_id)
    }

    /// A list request goes out; `None` when the host is asked for this one already. Without a
    /// project the key is the nil id.
    pub fn begin_list(&mut self, project: Option<Ulid>, refresh: bool) -> Option<(Stamp, Change)> {
        let key = project.unwrap_or_default();
        if refresh && !self.refreshing.insert(key) {
            return None;
        }
        let was = self.busy(key);
        *self.asked.entry(key).or_insert(0) += 1;
        let change = if refresh || !was {
            Change::tab(key)
        } else {
            Change::default()
        };
        Some((self.stamp(), change))
    }

    pub fn end_list(&mut self, project: Option<Ulid>, refresh: bool, stamp: Stamp) -> Change {
        if !self.current(stamp) {
            return Change::default();
        }
        let key = project.unwrap_or_default();
        if refresh {
            self.refreshing.remove(&key);
        }
        if let Some(asked) = self.asked.get_mut(&key) {
            *asked -= 1;
            if *asked == 0 {
                self.asked.remove(&key);
            }
        }
        if refresh || !self.busy(key) {
            Change::tab(key)
        } else {
            Change::default()
        }
    }

    /// Whether a list of `project_id` is on its way.
    pub fn busy(&self, project_id: Ulid) -> bool {
        self.loading || self.asked.contains_key(&project_id)
    }

    pub fn refreshing(&self, project_id: Ulid) -> bool {
        self.refreshing.contains(&project_id)
    }

    /// The answer of `forge.repos`; `None` when a link overtook it: ask again.
    pub fn set_repos(
        &mut self,
        project_id: Ulid,
        reply: Result<Vec<ForgeRepo>, String>,
        stamp: Stamp,
    ) -> Option<Change> {
        if !self.current(stamp) {
            return Some(Change::default());
        }
        if self.overtaken(project_id, stamp) {
            return None;
        }
        let changed = match reply {
            Ok(repos) => {
                let cleared = self.repo_errors.remove(&project_id).is_some();
                let same = self.repos.get(&project_id) == Some(&repos);
                if !same {
                    self.repos.insert(project_id, repos);
                    self.rebuild(project_id);
                }
                cleared || !same
            }
            Err(error) => {
                let same = self.repo_errors.get(&project_id) == Some(&error);
                self.repo_errors.insert(project_id, error);
                !same
            }
        };
        Some(if changed {
            Change::tab(project_id)
        } else {
            Change::default()
        })
    }

    /// Repositories that are not on screen are asked again when they come back.
    pub fn retain_repos(&mut self, shown: &[Ulid]) {
        self.repos.retain(|id, _| shown.contains(id));
        self.repo_errors.retain(|id, _| shown.contains(id));
    }

    /// The answer of `forge.link`: the repository changes and the rows of its old choice go.
    pub fn linked(&mut self, repo: ForgeRepo, stamp: Stamp) -> Change {
        if !self.current(stamp) {
            return Change::default();
        }
        let project_id = repo.at.project_id;
        self.seq += 1;
        self.linked.insert(project_id, self.seq);
        // They spoke of the old choice.
        self.list_errors.remove(&project_id);
        self.repo_errors.remove(&project_id);
        let mut lists = self.lists.clone();
        lists.retain(|l| l.at != repo.at);
        let repos = self.repos.get_mut(&project_id);
        if let Some(old) = repos.and_then(|all| all.iter_mut().find(|r| r.at == repo.at)) {
            *old = repo;
        }
        let mut change = self.put_lists(lists);
        change.tabs.push(project_id);
        change
    }

    /// `false` while a removal of the account runs.
    pub fn begin_remove(&mut self, id: Ulid) -> bool {
        self.removing.insert(id)
    }

    pub fn end_remove(&mut self, id: Ulid) {
        self.removing.remove(&id);
    }

    pub fn removing(&self, id: Ulid) -> bool {
        self.removing.contains(&id)
    }
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::{
        AccountState, CiState, ForgeKind, LineRef, PrRef, PrState, PrSummary, RepoRef, TokenSource,
    };

    use super::*;

    const WS: Ulid = Ulid::from_parts(1, 9);
    const OTHER: Ulid = Ulid::from_parts(1, 8);
    const ACCOUNT: Ulid = Ulid::from_parts(1, 1);

    fn account() -> ForgeAccount {
        ForgeAccount {
            id: ACCOUNT,
            kind: ForgeKind::Gitlab,
            base_url: "https://git.example.com".into(),
            login: "lan".into(),
            version: None,
            source: TokenSource::Keyring,
            created_at: 0,
            state: AccountState::Ok,
            message: None,
            synced_at: Some(1),
        }
    }

    fn at(project_id: Ulid, repo: &str) -> RepoRef {
        RepoRef {
            project_id,
            repo: repo.into(),
        }
    }

    fn list(project_id: Ulid, repo: &str, path: &str, numbers: &[u64]) -> PrList {
        PrList {
            at: at(project_id, repo),
            account_id: ACCOUNT,
            path: path.into(),
            prs: numbers
                .iter()
                .map(|&number| PrSummary {
                    pr: PrRef {
                        account_id: ACCOUNT,
                        path: path.into(),
                        number,
                    },
                    title: format!("Change {number}"),
                    author: Some("minh".into()),
                    url: String::new(),
                    state: PrState::Open,
                    draft: false,
                    source_branch: "fix".into(),
                    target_branch: "main".into(),
                    head: "h".into(),
                    updated_at: 0,
                    ci: CiState::None,
                    open_threads: None,
                    needs_me: true,
                    mine: false,
                })
                .collect(),
            loaded_at: 0,
        }
    }

    fn repo(project_id: Ulid, name: &str, remote: &str) -> ForgeRepo {
        ForgeRepo {
            at: at(project_id, name),
            remotes: Vec::new(),
            remote: Some(remote.into()),
            accounts: vec![ACCOUNT],
            account_id: Some(ACCOUNT),
        }
    }

    fn connected() -> PrData {
        let mut data = PrData::default();
        data.set_accounts(vec![account()]);
        data
    }

    fn numbers(data: &PrData, project_id: Ulid) -> Vec<u64> {
        data.rows(project_id)
            .iter()
            .filter_map(|row| match row {
                Row::Pr(pr) => Some(pr.pr.number),
                Row::Heading { .. } => None,
            })
            .collect()
    }

    fn put(data: &mut PrData, lists: Vec<PrList>) -> Change {
        let stamp = data.stamp();
        data.set_lists(None, lists, stamp)
    }

    #[test]
    fn a_late_answer_does_not_undo_what_came_after() {
        let mut data = connected();
        let before = data.stamp();
        let linked = repo(WS, "", "upstream");
        // A link for a workspace that has no repository list makes none.
        data.linked(linked.clone(), before);
        assert!(data.repos(WS).is_none());

        data.set_repos(WS, Ok(vec![repo(WS, "", "origin")]), data.stamp());
        let before = data.stamp();
        data.linked(linked.clone(), before);
        // Both were asked before the link's answer.
        assert!(
            data.set_repos(WS, Ok(vec![repo(WS, "", "origin")]), before)
                .is_none()
        );
        data.set_lists(Some(WS), vec![list(WS, "", "old/shop", &[1])], before);
        data.set_lists(None, vec![list(WS, "", "old/shop", &[1])], before);
        assert_eq!(data.repos(WS), Some(&[linked][..]));
        assert_eq!(numbers(&data, WS), Vec::<u64>::new());

        // An account that was removed stays gone.
        put(&mut data, vec![list(WS, "", "acme/shop", &[2])]);
        let before = data.stamp();
        data.removed(ACCOUNT);
        data.set_lists(Some(WS), vec![list(WS, "", "acme/shop", &[2])], before);
        assert_eq!((numbers(&data, WS), data.reviews(WS)), (Vec::new(), 0));

        // Nothing of an earlier connection lands.
        let mut data = connected();
        data.set_repos(WS, Ok(vec![repo(WS, "", "origin")]), data.stamp());
        let before = data.stamp();
        data.reset();
        data.set_accounts(vec![account()]);
        data.linked(repo(WS, "", "upstream"), before);
        data.set_lists(None, vec![list(WS, "", "acme/shop", &[3])], before);
        assert!(data.repos(WS).is_none() && data.lists().is_empty());
    }

    #[test]
    fn after_a_link_the_old_rows_go_and_the_new_list_is_loading() {
        let mut data = connected();
        data.set_repos(WS, Ok(vec![repo(WS, "", "origin")]), data.stamp());
        put(&mut data, vec![list(WS, "", "acme/shop", &[1])]);
        data.linked(repo(WS, "", "upstream"), data.stamp());
        let (stamp, _) = data.begin_list(Some(WS), false).unwrap();
        assert_eq!(numbers(&data, WS), Vec::<u64>::new());
        assert!(data.busy(WS));
        data.end_list(Some(WS), false, stamp);
        assert!(!data.busy(WS));
    }

    #[test]
    fn the_page_says_that_a_list_failed() {
        let mut data = connected();
        assert_eq!(data.page_error(), None);
        // The request for every workspace.
        data.list_failed(Ulid::nil(), "offline".into(), data.stamp());
        assert_eq!(data.page_error(), Some("offline"));
        data.set_lists(None, Vec::new(), data.stamp());
        assert_eq!(data.page_error(), None);
        // One workspace's: only while it has no list to show.
        data.list_failed(WS, "no answer".into(), data.stamp());
        assert_eq!(data.page_error(), Some("no answer"));
        data.set_lists(
            Some(WS),
            vec![list(WS, "", "acme/shop", &[1])],
            data.stamp(),
        );
        data.list_failed(WS, "late".into(), data.stamp());
        assert_eq!(data.page_error(), None);
    }

    #[test]
    fn a_repository_answer_clears_its_own_error_only() {
        let mut data = connected();
        data.set_repos(WS, Err("no git".into()), data.stamp());
        data.list_failed(WS, "offline".into(), data.stamp());
        assert_eq!(data.error(WS), Some("no git"));
        data.set_repos(WS, Ok(vec![repo(WS, "", "origin")]), data.stamp());
        assert_eq!(data.error(WS), Some("offline"));
        data.set_lists(Some(WS), Vec::new(), data.stamp());
        assert_eq!(data.error(WS), None);
    }

    #[test]
    fn an_account_is_gone_only_after_the_accounts_were_read() {
        let mut data = PrData::default();
        let id = Ulid::from_parts(9, 9);
        assert!(!data.account_gone(id));
        // None at all: a pane on screen draws it.
        let (change, _) = data.set_accounts(Vec::new());
        assert!(data.account_gone(id));
        let pane = Screen {
            panes: true,
            ..Screen::default()
        };
        assert!(change.visible(&pane));
        data.reset();
        assert!(!data.account_gone(id));
    }

    #[test]
    fn an_answer_redraws_only_what_is_on_screen() {
        let mut data = connected();
        let screen = |tabs: &[Ulid], full_sidebar: bool| Screen {
            tabs: tabs.to_vec(),
            panels: tabs.to_vec(),
            full_sidebar,
            settings: false,
            panes: false,
            page: false,
        };
        let page = Screen {
            page: true,
            ..Screen::default()
        };
        let first = put(&mut data, vec![list(WS, "", "acme/shop", &[1])]);
        assert!(first.visible(&screen(&[WS], false)));
        assert!(first.visible(&screen(&[], true)), "a count of the sidebar");
        assert!(!first.visible(&screen(&[OTHER], false)));

        // The same PRs, loaded later.
        let mut again = list(WS, "", "acme/shop", &[1]);
        again.loaded_at = 5;
        let again = put(&mut data, vec![again]);
        assert!(!again.visible(&screen(&[WS], true)));
        assert!(!again.visible(&page), "the page draws rows, not load times");

        // A new title changes no count.
        let mut renamed = list(WS, "", "acme/shop", &[1]);
        renamed.prs[0].title = "Another".into();
        let renamed = put(&mut data, vec![renamed]);
        assert!(renamed.visible(&screen(&[WS], false)));
        assert!(!renamed.visible(&screen(&[OTHER], true)));
        assert!(renamed.visible(&page), "it shows every workspace's rows");
        assert_eq!(
            data.page().counts(),
            [1, 0, 1],
            "its lines follow the lists"
        );

        // An account that only synced again is nothing new; one that went offline is.
        let synced = ForgeAccount {
            synced_at: Some(9),
            ..account()
        };
        assert!(
            !data
                .set_accounts(vec![synced])
                .0
                .visible(&screen(&[WS], true))
        );
        let offline = ForgeAccount {
            state: AccountState::Offline,
            ..account()
        };
        let (offline, _) = data.set_accounts(vec![offline]);
        assert!(offline.visible(&screen(&[WS], false)));
        assert!(!offline.visible(&screen(&[], true)));
    }

    #[test]
    fn accounts_that_arrive_after_a_start_or_reconnect_are_told_once() {
        let mut data = PrData::default();
        assert!(!data.set_accounts(Vec::new()).1);
        assert!(data.set_accounts(vec![account()]).1);
        assert!(!data.set_accounts(vec![account()]).1);
        data.reset();
        assert!(data.set_accounts(vec![account()]).1);
    }

    #[test]
    fn one_removal_of_an_account_runs_at_a_time() {
        let mut data = connected();
        assert!(data.begin_remove(ACCOUNT));
        assert!(!data.begin_remove(ACCOUNT));
        data.end_remove(ACCOUNT);
        assert!(data.begin_remove(ACCOUNT));
    }

    #[test]
    fn rows_and_counts_follow_the_data_the_filter_and_the_chip() {
        let mut data = connected();
        data.set_repos(
            WS,
            Ok(vec![
                repo(WS, "admin", "origin"),
                repo(WS, "shop", "origin"),
            ]),
            data.stamp(),
        );
        // Two checkouts of one repository count its PRs once.
        put(
            &mut data,
            vec![
                list(WS, "admin", "acme/admin", &[1]),
                list(WS, "shop", "acme/shop", &[2, 3]),
                list(WS, "copy", "acme/shop", &[2, 3]),
            ],
        );
        assert_eq!(data.reviews(WS), 3);
        assert_eq!(numbers(&data, WS), [1, 2, 3]);
        data.change_view(WS, |view| view.repo = Some("admin".into()));
        assert_eq!(numbers(&data, WS), [1]);
        data.change_view(WS, |view| {
            view.filter.insert("zzz");
        });
        assert_eq!(numbers(&data, WS), Vec::<u64>::new());
    }

    #[test]
    fn a_submit_waits_for_the_drafts_and_shows_those_the_daemon_does_not_know() {
        let pr = shop(Ulid::from_parts(1, 1));
        let mut data = PrData::default();
        let mut typed = DraftBox::new(draft(1, ""));
        typed.open = true;
        typed.set("Cap the wait.");
        let id = typed.id();
        data.add_draft(&pr, typed);
        // Not saved yet: a save is due, and the footer counts it all the same.
        assert_eq!(data.drafts_state(&pr), Drafts::Pending);
        let tally = data.tally(&pr);
        assert_eq!((tally.total, tally.unfinished), (1, 1));
        assert_eq!(data.due_drafts().len(), 1);
        assert_eq!(data.drafts_state(&pr), Drafts::Pending);
        let found = data.draft_mut(&pr, id).unwrap();
        found.answered(Err("too long".into()));
        assert_eq!(data.drafts_state(&pr), Drafts::Refused("too long".into()));
        data.retry_drafts(&pr);
        assert_eq!(data.due_drafts().len(), 1);
        let found = data.draft_mut(&pr, id).unwrap();
        found.answered(Ok(draft(1, "Cap the wait.")));
        assert_eq!(data.drafts_state(&pr), Drafts::Settled);
        // While a submit runs the review is on its way, whatever the daemon last said.
        data.review_box_mut(&pr).press(false);
        assert_eq!(data.send_state(&pr, None), SendState::Sending);
        // The count follows the text.
        data.draft_mut(&pr, id).unwrap().set("");
        assert_eq!(data.tally(&pr).total, 0);
    }

    #[test]
    fn an_unsent_summary_goes_to_the_file_and_comes_back() {
        let pr = shop(Ulid::from_parts(1, 1));
        let mut data = PrData::default();
        let review = data.review_box_mut(&pr);
        review.edit(|field| field.insert("Looks good."));
        review.set_verdict(Verdict::Approve);
        assert_eq!(data.unsent_of_account(pr.account_id), (0, 1));
        // Not sent before this window saw the daemon's review.
        assert!(data.due_summaries().is_empty() && data.quit_summaries().is_empty());
        // A reconnect keeps it.
        data.reset();
        let mut back = PrData::default();
        back.restore(Texts {
            summaries: data.unsent_summaries(),
            ..Texts::default()
        });
        assert!(back.due_summaries().is_empty());
        let daemon = PrReview {
            pr: pr.clone(),
            summary: String::new(),
            verdict: Verdict::Comment,
            state: SendState::Draft,
            message: None,
            drafts: Vec::new(),
            other_drafts: Some(0),
        };
        back.review_box_mut(&pr).adopt(&daemon, 1);
        assert_eq!(
            back.due_summaries(),
            [(pr.clone(), "Looks good.".to_owned(), Verdict::Approve)]
        );
        back.forget_account_replies(pr.account_id);
        assert!(back.review_box(&pr).is_none());
    }

    #[test]
    fn a_reply_typed_before_a_lost_connection_stays() {
        let pr = PrRef {
            account_id: ACCOUNT,
            path: "acme/shop".into(),
            number: 12,
        };
        let mut data = PrData::default();
        data.reply_mut(&pr, "t1").text.insert("Done.");
        data.reset();
        assert_eq!(data.reply(&pr, "t1").map(|r| r.text.text()), Some("Done."));
        assert!(data.reply(&pr, "t2").is_none());
    }

    fn shop(account_id: Ulid) -> PrRef {
        PrRef {
            account_id,
            path: "acme/shop".into(),
            number: 12,
        }
    }

    #[test]
    fn unsent_replies_go_to_the_file_and_come_back() {
        let pr = shop(ACCOUNT);
        let mut data = PrData::default();
        data.reply_mut(&pr, "typed").text.insert("Done.");
        data.reply_mut(&pr, "opened").open = true;
        let sending = data.reply_mut(&pr, "sending");
        sending.text.insert("On its way.");
        sending.begin();
        let sent = data.reply_mut(&pr, "sent");
        sent.text.insert("Arrived.");
        sent.begin();
        sent.sent();
        let mut back = PrData::default();
        back.restore(Texts {
            replies: data.unsent(),
            ..Texts::default()
        });
        let ids: Vec<&str> = back.replies_of(&pr).iter().map(|(id, _)| *id).collect();
        assert_eq!(ids, ["sending", "typed"]);
        // One on its way at the quit may be on the host.
        let again = |id| {
            back.reply(&pr, id)
                .map(|r| (r.text.text(), r.again(), r.open))
        };
        assert_eq!(again("sending"), Some(("On its way.", true, true)));
        assert_eq!(again("typed"), Some(("Done.", false, true)));
    }

    fn draft(id: u64, body: &str) -> PrDraft {
        PrDraft {
            id: Ulid::from_parts(9, id.into()),
            author: "user".into(),
            body: body.into(),
            finished: true,
            anchor: None,
            quote: String::new(),
            head: "h1".into(),
            diff_hash: None,
            outdated: false,
        }
    }

    #[test]
    fn a_review_adds_and_takes_drafts_and_brings_no_removed_one_back() {
        let pr = shop(ACCOUNT);
        let mut data = PrData::default();
        let asked = data.tick();
        data.merge_review(
            &pr,
            &[draft(1, "one"), draft(2, "two")],
            SendState::Draft,
            asked,
        );
        let ids = |data: &PrData| -> Vec<String> {
            data.drafts(&pr).map(|d| d.text().to_owned()).collect()
        };
        assert_eq!(ids(&data), ["one", "two"]);
        // Discarded here; a review asked for before the removal still names it.
        let two = draft(2, "two").id;
        data.draft_mut(&pr, two).unwrap().discard();
        assert_eq!(data.due_drafts().len(), 1);
        data.draft_mut(&pr, two).unwrap().removed(Ok(()));
        data.drop_done_drafts();
        data.merge_review(
            &pr,
            &[draft(1, "one"), draft(2, "two")],
            SendState::Draft,
            asked,
        );
        assert_eq!(ids(&data), ["one"]);
        // Sent with the review: it goes.
        let asked = data.tick();
        data.merge_review(&pr, &[], SendState::Draft, asked);
        assert!(ids(&data).is_empty());
    }

    /// One finished draft the daemon has, then a submit that went out.
    fn submitted(change: impl FnOnce(&mut DraftBox)) -> (PrData, PrRef, Ulid) {
        let pr = shop(ACCOUNT);
        let mut data = PrData::default();
        let mut one = draft(1, "Cap the wait.");
        one.finished = true;
        let asked = data.tick();
        data.merge_review(&pr, std::slice::from_ref(&one), SendState::Draft, asked);
        change(data.draft_mut(&pr, one.id).unwrap());
        data.mark_submitted(&pr);
        (data, pr, one.id)
    }

    /// "Send now" lost its answer, then "Add to review" was confirmed and saved.
    fn lost_then_added(found: &mut DraftBox) {
        found.begin_send();
        found.send_failed(crate::pr_view::reply::CUT.into());
        let Some(Save::Put(saved)) = found.finish() else {
            panic!("no save");
        };
        found.answered(Ok(saved));
    }

    #[test]
    fn a_published_draft_goes_when_its_field_is_open_or_a_send_was_lost() {
        for (state, change) in [
            (SendState::Draft, (|d| d.open = true) as fn(&mut DraftBox)),
            (SendState::Partial, lost_then_added),
        ] {
            let (mut data, pr, id) = submitted(change);
            let mut one = draft(1, "Cap the wait.");
            one.finished = true;
            // Asked before the submit: it says nothing about it.
            data.merge_review(&pr, std::slice::from_ref(&one), SendState::Draft, 1);
            assert!(data.draft(&pr, id).is_some());
            let asked = data.tick();
            data.merge_review(&pr, &[], state, asked);
            assert!(data.draft(&pr, id).is_none(), "{state:?}");
            assert!(data.unsent_drafts().is_empty() && data.due_drafts().is_empty());
            // An answer that comes late does not bring it back.
            let late = data.tick();
            data.merge_review(&pr, &[one], state, late);
            assert!(data.draft(&pr, id).is_none());
        }
    }

    #[test]
    fn text_changed_after_the_submit_stays_as_a_new_unfinished_draft() {
        let (mut data, pr, id) = submitted(|d| d.open = true);
        data.draft_mut(&pr, id)
            .unwrap()
            .set("Cap the wait at 30 s.");
        let asked = data.tick();
        data.merge_review(&pr, &[], SendState::Draft, asked);
        let due = data.due_drafts();
        let [(_, Save::Put(new))] = due.as_slice() else {
            panic!("{due:?}")
        };
        assert_eq!(
            (new.body.as_str(), new.finished),
            ("Cap the wait at 30 s.", false)
        );
    }

    #[test]
    fn a_draft_the_review_still_lists_stays_and_is_saved_again() {
        let (mut data, pr, id) = submitted(|_| ());
        let mut one = draft(1, "Cap the wait.");
        one.finished = true;
        data.draft_mut(&pr, id).unwrap().finish();
        // Not sure what arrived: nothing is saved over it.
        let asked = data.tick();
        data.merge_review(&pr, std::slice::from_ref(&one), SendState::Unknown, asked);
        data.draft_mut(&pr, id).unwrap().set("Cap the wait.!");
        data.draft_mut(&pr, id).unwrap().set("Cap the wait.");
        assert!(data.due_drafts().is_empty());
        // Refused: the daemon has it, so it is saved again.
        let asked = data.tick();
        data.merge_review(&pr, &[one], SendState::Draft, asked);
        assert_eq!(data.due_drafts().len(), 1);
    }

    fn spot(start: u32, end: u32) -> Spot {
        let line = |n| LineRef {
            old: None,
            new: Some(n),
        };
        Spot {
            anchor: PrAnchor {
                old_path: "a.rs".into(),
                new_path: "a.rs".into(),
                start: line(start),
                end: line(end),
                start_at: None,
                end_at: None,
            },
            quote: format!("{start}-{end}"),
            head: "h1".into(),
            mark: None,
        }
    }

    /// The open drafts and what they say, after the ones with nothing in them went.
    fn fields(data: &mut PrData, pr: &PrRef) -> Vec<(u32, u32, String, bool)> {
        data.drop_done_drafts();
        (data.drafts(pr))
            .map(|d| {
                let anchor = d.draft().anchor.as_ref().unwrap();
                let lines = (anchor.start.number(), anchor.end.number());
                (lines.0, lines.1, d.text().to_owned(), d.open)
            })
            .collect()
    }

    fn typed(data: &mut PrData, pr: &PrRef, id: Ulid, text: &str) {
        data.draft_mut(pr, id).unwrap().set(text);
    }

    #[test]
    fn shift_click_moves_the_field_with_its_text_and_an_empty_one_leaves_nothing() {
        let (mut data, pr) = (PrData::default(), shop(ACCOUNT));
        let first = data.field_on(&pr, None, &[], spot(3, 3));
        let from = spot(3, 3).anchor;
        typed(&mut data, &pr, first, "why?");
        let grown = data.field_on(&pr, Some((&from, first)), &[], spot(3, 5));
        assert_eq!(grown, first);
        assert_eq!(fields(&mut data, &pr), [(3, 5, "why?".into(), true)]);

        // Another line: the text stays where it is, and a second click there adds nothing.
        let second = data.field_on(&pr, None, &[], spot(9, 9));
        assert_ne!(second, first);
        assert_eq!(data.field_on(&pr, None, &[], spot(9, 9)), second);
        assert_eq!(fields(&mut data, &pr).len(), 2);
        // Nothing was typed there: it goes when the next one opens.
        data.field_on(&pr, None, &[], spot(3, 5));
        assert_eq!(fields(&mut data, &pr), [(3, 5, "why?".into(), true)]);
    }

    #[test]
    fn a_shift_click_that_starts_anew_leaves_the_typed_field_where_it_is() {
        let (mut data, pr) = (PrData::default(), shop(ACCOUNT));
        let first = data.field_on(&pr, None, &[], spot(3, 3));
        typed(&mut data, &pr, first, "why?");
        // Another hunk or side: the pick starts anew and keeps no end of the old one.
        let from = spot(3, 3).anchor;
        let second = data.field_on(&pr, Some((&from, first)), &[], spot(40, 40));
        assert_ne!(second, first);
        assert_eq!(
            fields(&mut data, &pr),
            [(3, 3, "why?".into(), true), (40, 40, String::new(), true)]
        );
    }

    #[test]
    fn shift_click_moves_only_the_field_that_had_the_keyboard() {
        let (mut data, pr) = (PrData::default(), shop(ACCOUNT));
        let first = data.field_on(&pr, None, &[], spot(3, 3));
        typed(&mut data, &pr, first, "why?");
        let other = data.field_on(&pr, None, &[], spot(9, 9));
        typed(&mut data, &pr, other, "and this");
        // The keyboard was on line 9 and the pick on line 3: the text on line 3 stays put.
        let from = spot(3, 3).anchor;
        let grown = data.field_on(&pr, Some((&from, other)), &[], spot(3, 5));
        assert!(grown != first && grown != other);
        assert_eq!(
            fields(&mut data, &pr),
            [
                (3, 3, "why?".into(), true),
                (9, 9, "and this".into(), true),
                (3, 5, String::new(), true)
            ]
        );
    }

    #[test]
    fn an_empty_field_is_not_moved_onto_a_written_draft() {
        let (mut data, pr) = (PrData::default(), shop(ACCOUNT));
        let written = data.field_on(&pr, None, &[], spot(3, 5));
        typed(&mut data, &pr, written, "why?");
        let empty = data.field_on(&pr, None, &[], spot(3, 3));
        let from = spot(3, 3).anchor;
        let got = data.field_on(&pr, Some((&from, empty)), &[], spot(3, 5));
        assert_eq!(got, written);
        assert_eq!(fields(&mut data, &pr), [(3, 5, "why?".into(), true)]);
    }

    #[test]
    fn a_click_leaves_the_empty_field_another_window_types_in() {
        let (mut data, pr) = (PrData::default(), shop(ACCOUNT));
        let there = data.field_on(&pr, None, &[], spot(3, 3));
        data.field_on(&pr, None, &[there], spot(9, 9));
        assert_eq!(
            fields(&mut data, &pr),
            [(3, 3, String::new(), true), (9, 9, String::new(), true)]
        );
    }

    fn only_here() -> DraftBox {
        let mut new = DraftBox::new(draft(3, ""));
        new.set("Not saved yet.");
        new
    }

    #[test]
    fn a_command_acts_on_the_draft_that_had_the_keyboard_or_on_the_only_one() {
        let pr = shop(ACCOUNT);
        let mut data = PrData::default();
        assert_eq!(data.draft_for_command(&pr, None), None);
        data.add_draft(&pr, DraftBox::new(draft(1, "one")));
        let (one, two) = (draft(1, "one").id, draft(2, "two").id);
        assert_eq!(data.draft_for_command(&pr, None), Some(one));
        data.add_draft(&pr, DraftBox::new(draft(2, "two")));
        // Two of them and no cursor: none is guessed.
        assert_eq!(data.draft_for_command(&pr, None), None);
        assert_eq!(data.draft_for_command(&pr, Some(two)), Some(two));
        data.draft_mut(&pr, two).unwrap().discard();
        assert_eq!(data.draft_for_command(&pr, Some(two)), Some(one));
    }

    #[test]
    fn a_link_ends_the_old_error_of_the_list() {
        let mut data = PrData::default();
        data.set_accounts(vec![account()]);
        let stamp = data.stamp();
        data.list_failed(WS, "git.example.com cannot be reached".into(), stamp);
        assert!(data.error(WS).is_some());
        let repo = ForgeRepo {
            at: at(WS, ""),
            remotes: Vec::new(),
            remote: None,
            accounts: Vec::new(),
            account_id: None,
        };
        data.linked(repo, stamp);
        assert_eq!(data.error(WS), None);
    }

    #[test]
    fn every_failed_list_is_named_until_a_list_speaks_for_it() {
        let mut data = PrData::default();
        data.set_accounts(vec![account()]);
        let stamp = data.stamp();
        data.list_failed(WS, "late".into(), stamp);
        data.list_failed(Ulid::nil(), "all".into(), stamp);
        assert_eq!(data.list_failures(), [(None, "all"), (Some(WS), "late")]);
        data.set_lists(None, Vec::new(), data.stamp());
        assert!(data.list_failures().is_empty());
    }

    #[test]
    fn a_late_answer_does_not_show_a_removed_account() {
        let mut data = PrData::default();
        data.set_accounts(vec![account()]);
        data.removed(ACCOUNT);
        data.set_accounts(vec![account()]);
        assert!(data.account(ACCOUNT).is_none());
        assert!(data.account_gone(ACCOUNT));
    }

    #[test]
    fn a_removed_account_is_replaced_by_the_one_of_its_host_and_login() {
        let mut data = PrData::default();
        data.set_accounts(vec![account()]);
        let again = |id| ForgeAccount {
            id: Ulid::from_parts(1, id),
            ..account()
        };
        // Removed elsewhere, then connected again.
        data.set_accounts(vec![again(5)]);
        assert_eq!(data.replacement(ACCOUNT), Some(Ulid::from_parts(1, 5)));
        data.reset();
        data.set_accounts(vec![again(5)]);
        assert_eq!(data.replacement(ACCOUNT), Some(Ulid::from_parts(1, 5)));
        data.set_accounts(vec![again(5), again(6)]);
        assert_eq!(data.replacement(ACCOUNT), None);
        let other = ForgeAccount {
            login: "minh".into(),
            ..again(7)
        };
        data.set_accounts(vec![other]);
        assert_eq!(data.replacement(ACCOUNT), None);
    }

    #[test]
    fn a_reconnect_keeps_the_guard_of_a_removal() {
        let mut data = PrData::default();
        assert!(data.begin_remove(ACCOUNT));
        data.reset();
        assert!(data.removing(ACCOUNT));
    }

    #[test]
    fn a_removed_account_takes_its_replies_and_a_discard_one() {
        let (mine, other) = (shop(ACCOUNT), shop(Ulid::from_parts(1, 7)));
        let mut data = PrData::default();
        for (pr, id) in [(&mine, "a"), (&mine, "b"), (&other, "c")] {
            data.reply_mut(pr, id).text.insert("Done.");
        }
        data.reply_mut(&mine, "blank").text.insert("  ");
        data.add_draft(&mine, only_here());
        assert_eq!(data.unsent_of_account(ACCOUNT), (2, 1));
        data.discard_reply(&mine, "a");
        assert_eq!(data.unsent_of_account(ACCOUNT), (1, 1));
        data.forget_account_replies(ACCOUNT);
        assert_eq!(data.unsent_of_account(ACCOUNT), (0, 0));
        assert_eq!(data.replies_of(&other).len(), 1);
    }

    #[test]
    fn a_reply_opened_or_edited_changes_what_is_drawn() {
        let mut data = connected();
        let pr = shop(ACCOUNT);
        let none = data.replies_drawn(&pr);
        data.reply_mut(&pr, "t1").open = true;
        let open = data.replies_drawn(&pr);
        assert_ne!(open, none);
        data.reply_mut(&pr, "t1").text.insert("Done.");
        assert_ne!(data.replies_drawn(&pr), open);
    }

    #[test]
    fn replies_of_an_account_removed_elsewhere_can_still_be_read_and_discarded() {
        let mut data = connected();
        let pr = shop(ACCOUNT);
        data.reply_mut(&pr, "t1").text.insert("Done.");
        data.set_accounts(Vec::new());
        assert!(data.account_gone(ACCOUNT));
        assert_eq!(data.replies_of(&pr).len(), 1);
        data.discard_reply(&pr, "t1");
        assert!(data.replies_of(&pr).is_empty());
    }

    #[test]
    fn an_older_review_answer_restores_nothing() {
        let pr = shop(ACCOUNT);
        let mut data = PrData::default();
        let older = data.tick();
        let newer = data.tick();
        data.merge_review(&pr, &[draft(1, "new body")], SendState::Draft, newer);
        let stale = [draft(1, "old body"), draft(2, "removed")];
        data.merge_review(&pr, &stale, SendState::Draft, older);
        let texts: Vec<&str> = data.drafts(&pr).map(DraftBox::text).collect();
        assert_eq!(texts, ["new body"]);
    }
}
