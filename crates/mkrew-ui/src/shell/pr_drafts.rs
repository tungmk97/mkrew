//! Draft comments of a pull request: picking lines, the draft card and its field, the saves to
//! the daemon and Send now. What a draft holds and when it is saved is in
//! `mkrew_ui::pr_view::draft`.

use mkrew_protocol::{
    ForgeCommentParams, ForgeDraftRemoveParams, ForgeDraftSaveParams, ForgeReviewSetParams,
    LineRef, PrAnchor, PrDraft, PrRef,
};
use mkrew_ui::pr_view::data::Spot;
use mkrew_ui::pr_view::draft::{DraftBox, SENDING, Save, diff_mark, field_left, to_follow};
use mkrew_ui::pr_view::pane::{self, DiffState, OverviewItem, Section, Target};
use mkrew_ui::pr_view::rows::{self, Inline};
use serde::de::IgnoredAny;
use std::hash::{DefaultHasher, Hasher};

use super::pr_files::NOT_CONNECTED;
use super::pr_pane::PrPaneUi;
use super::pr_threads::{CardUi, ask_send_again};
use crate::*;

pub(super) const BLANK: &str = "Write something first.";
const NO_DRAFT: &str = "There is no one draft comment to act on. Use the buttons on its card.";
const SHOWN_FIRST: &str = "Going to the comment. Run the command again once you see it.";
const NOT_MOVED: &str = "Only a comment that new commits moved away is placed again.";
const MOVED_AWAY: &str = "The lines of this comment moved away.";
const NOT_PLACED: &str = "The lines of this comment are not found on the new commits yet.";
const MAY_BE_THERE: &str = "The comment may already be there.";
const DISCARD_ANSWERS: [&str; 2] = ["Discard", "Cancel"];
/// A longer draft is not discarded without asking.
const DISCARD_ASKS_ABOVE: usize = 40;

const FILE_GONE: &str = "The file of your comment is not in the changes any more. The comment \
                         is on the Overview, under Your draft comments.";

/// The field of one draft in one pane. Losing the keyboard saves the draft at once.
pub(super) struct DraftCard {
    pub(super) ui: CardUi,
    /// One for each window that drew the pane: a blur is heard in its window only.
    blurs: HashMap<gpui::WindowId, gpui::Subscription>,
}

impl Shell {
    /// Every pane of `pr` shows the drafts there are now.
    pub(super) fn sync_pr_drafts(
        &mut self,
        pr: &PrRef,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let ids: Vec<Ulid> = self.prs.drafts(pr).map(DraftBox::id).collect();
        // What places a card, without its text.
        let places: Vec<PrDraft> = (self.prs.drafts(pr))
            .map(DraftBox::draft)
            .filter(|draft| draft.anchor.is_some())
            .map(|draft| PrDraft {
                id: draft.id,
                author: String::new(),
                body: String::new(),
                finished: false,
                anchor: draft.anchor.clone(),
                quote: String::new(),
                head: draft.head.clone(),
                diff_hash: None,
                outdated: draft.outdated,
            })
            .collect();
        let mut drawn = DefaultHasher::new();
        for draft in self.prs.drafts(pr) {
            draft.drawn(&mut drawn);
        }
        let drawn = drawn.finish();
        let submitting = self.prs.submitting(pr);
        // Cards of drafts that are gone, published or removed, each with its pane's focus.
        let mut gone = Vec::new();
        for ui in self.pr_panes.values_mut().filter(|ui| ui.model.pr == *pr) {
            ui.model.submitting = submitting;
            for id in &ids {
                ui.draft_cards.entry(*id).or_insert_with(|| DraftCard {
                    ui: CardUi::new(cx.focus_handle().tab_stop(true)),
                    blurs: HashMap::new(),
                });
            }
            ui.model.set_drafts(places.clone(), drawn);
            ui.draft_cards.retain(|id, card| {
                let kept = ids.contains(id);
                if !kept {
                    gone.push((card.ui.focus.clone(), ui.focus.clone()));
                }
                kept
            });
        }
        // A field that had the keyboard of any window gives it to its pane.
        if !gone.is_empty() {
            let refocus = |window: &mut Window, cx: &mut App| {
                if let Some((_, pane)) = gone.iter().find(|(field, _)| field.is_focused(window)) {
                    window.focus(pane, cx);
                }
            };
            refocus(window, cx);
            for &host in self.hosts.keys() {
                if let Some(handle) = self.handle_of(host)
                    && handle != window.window_handle()
                    && let Err(error) = handle.update(cx, |_, window, cx| refocus(window, cx))
                {
                    tracing::warn!("cannot reach a window: {error}");
                }
            }
        }
        self.watch_pr_drafts(window, cx);
        cx.notify();
    }

    /// Each window that draws hears the blur of the draft fields.
    pub(crate) fn watch_pr_drafts(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let here = window.window_handle().window_id();
        for (&id, ui) in &mut self.pr_panes {
            for (&draft, card) in &mut ui.draft_cards {
                card.blurs.entry(here).or_insert_with(|| {
                    cx.on_blur(&card.ui.focus, window, move |shell, window, cx| {
                        if let Some(ui) = shell.pr_panes.get_mut(&id) {
                            ui.last_draft = Some(draft);
                        }
                        shell.send_pr_drafts(window, cx);
                    })
                });
            }
        }
    }

    /// The pane and draft whose field has the keyboard.
    pub(super) fn focused_pr_draft(&self, window: &Window) -> Option<(Ulid, Ulid)> {
        self.pr_panes.iter().find_map(|(id, ui)| {
            (ui.draft_cards.iter())
                .find(|(_, card)| card.ui.focus.is_focused(window))
                .map(|(draft, _)| (*id, *draft))
        })
    }

    /// A key wrote a draft or a summary: the file follows, and the daemon hears of it once the
    /// typing rests for [`theme::PR_REPLY_SAVE_DELAY`].
    pub(super) fn pr_drafts_edited(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.replies_edited(cx);
        self.pr_draft_edits += 1;
        let edit = self.pr_draft_edits;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(theme::PR_REPLY_SAVE_DELAY)
                .await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                if shell.pr_draft_edits == edit {
                    shell.pr_draft_edits_sent = edit;
                    shell.send_pr_drafts(window, cx);
                }
            });
        })
        .detach();
    }

    /// Sends what the daemon does not have, one request per draft at a time.
    pub(crate) fn send_pr_drafts(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        // Also with no daemon: a field closed with nothing in it goes.
        self.prs.drop_done_drafts();
        if self.connection.is_none() {
            return;
        }
        for (pr, save) in self.prs.due_drafts() {
            self.post_pr_draft(pr, save, window, cx);
        }
        for (pr, summary, verdict) in self.prs.due_summaries() {
            self.post_pr_summary(pr, summary, verdict, window, cx);
        }
        self.prs.drop_done_drafts();
    }

    fn post_pr_draft(
        &mut self,
        pr: PrRef,
        save: Save,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let stamp = self.prs.stamp();
        match save {
            Save::Put(draft) => {
                let id = draft.id;
                let params = ForgeDraftSaveParams {
                    pr: pr.clone(),
                    draft,
                };
                self.forge_request::<PrDraft>(
                    Request::ForgeDraftSave(params),
                    move |shell, got, window, cx| {
                        // One of a lost connection: it was sent again.
                        if !shell.prs.current(stamp) {
                            return;
                        }
                        if let Err(error) = &got {
                            tracing::warn!("forge.draft_save failed: {error}");
                        }
                        let tick = shell.prs.tick();
                        if let Some(draft) = shell.prs.draft_mut(&pr, id) {
                            draft.answered(got);
                            draft.answered_at(tick);
                        }
                        shell.after_pr_draft(&pr, id, window, cx);
                    },
                    window,
                    cx,
                );
            }
            Save::Remove(id) => {
                let params = ForgeDraftRemoveParams { pr: pr.clone(), id };
                self.forge_request::<IgnoredAny>(
                    Request::ForgeDraftRemove(params),
                    move |shell, got, window, cx| {
                        if !shell.prs.current(stamp) {
                            return;
                        }
                        if let Err(error) = &got {
                            tracing::warn!("forge.draft_remove failed: {error}");
                        }
                        if let Some(draft) = shell.prs.draft_mut(&pr, id) {
                            draft.removed(got.map(drop));
                        }
                        shell.after_pr_draft(&pr, id, window, cx);
                    },
                    window,
                    cx,
                );
            }
        }
    }

    /// A save or removal was answered: the cards and the file follow, and what changed
    /// meanwhile goes out.
    fn after_pr_draft(
        &mut self,
        pr: &PrRef,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.prs.drop_done_drafts();
        self.save_replies_now();
        self.sync_pr_drafts(pr, window, cx);
        self.leave_closed_pr_field(pr, id, window, cx);
        // A submit may wait for this answer.
        self.advance_pr_submit(pr, window, cx);
        // Saved with the lines of an older head: listing the files makes the daemon move it.
        let old = (self.prs.draft(pr, id))
            .map(DraftBox::draft)
            .filter(|draft| draft.anchor.is_some() && !draft.outdated)
            .map(|draft| draft.head.clone());
        if let Some(head) = old {
            let behind: Vec<Ulid> = (self.pr_panes.iter())
                .filter(|(_, ui)| {
                    ui.model.pr == *pr
                        && *ui.model.target() == Target::Whole
                        && ui.model.whole_head().is_some_and(|listed| listed != head)
                })
                .map(|(pane, _)| *pane)
                .collect();
            if let Some(&pane) = behind.first() {
                self.load_pr_files(pane, window, cx);
            }
        }
        if self.pr_draft_edits == self.pr_draft_edits_sent {
            self.send_pr_drafts(window, cx);
        }
    }

    /// The field with the keyboard closed: the pane takes it.
    fn leave_closed_pr_field(
        &mut self,
        pr: &PrRef,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let draft = self.prs.draft(pr, id);
        for ui in self.pr_panes.values().filter(|ui| ui.model.pr == *pr) {
            let focused =
                (ui.draft_cards.get(&id)).is_some_and(|card| card.ui.focus.is_focused(window));
            if field_left(draft, focused) {
                window.focus(&ui.focus, cx);
            }
        }
    }

    /// The last net as the app ends: what the daemon does not have goes out, and
    /// `on_app_quit` waits for it. The file keeps it too.
    pub(crate) fn flush_pr_drafts(&mut self, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let drafts = (self.prs.quit_saves().into_iter()).map(|(pr, save)| match save {
            Save::Put(draft) => Request::ForgeDraftSave(ForgeDraftSaveParams { pr, draft }),
            Save::Remove(id) => Request::ForgeDraftRemove(ForgeDraftRemoveParams { pr, id }),
        });
        let drafts: Vec<Request> = drafts.collect();
        // Also what is newer than a save on its way; a refused one is tried once more.
        let summaries = (self.prs.quit_summaries().into_iter()).map(|saved| {
            Request::ForgeReviewSet(ForgeReviewSetParams {
                pr: PrRef {
                    account_id: saved.account_id,
                    path: saved.path,
                    number: saved.number,
                },
                summary: saved.summary,
                verdict: saved.verdict,
            })
        });
        for request in drafts.into_iter().chain(summaries) {
            let call = connection.request(request);
            self.db_flushes
                .push(cx.background_executor().spawn(async move {
                    if let Err(error) = call.await {
                        tracing::warn!("cannot save a draft or summary: {error:#}");
                    }
                }));
        }
    }

    /// A click on a line of the diff: it is picked and the comment field opens under the pick
    /// with the keyboard, or the draft being placed goes there.
    pub(super) fn pr_click_line(
        &mut self,
        id: Ulid,
        line: LineRef,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.pr_panes.get_mut(&id) else {
            return;
        };
        let from = (ui.model.pick().filter(|_| extend))
            .and_then(|pick| ui.model.anchor_of(pick))
            .map(|(anchor, ..)| anchor);
        ui.model.pick_line(line, extend);
        cx.notify();
        if ui.model.placing.is_none()
            && ui.model.comment_blocked().is_none()
            && ui.model.pick().is_some()
        {
            return self.pr_field_on_pick(id, from, window, cx);
        }
        window.focus(&ui.focus, cx);
        self.place_picked_pr_draft(id, window, cx);
    }

    /// The draft being placed goes to the picked line.
    pub(super) fn place_picked_pr_draft(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.pr_panes.get_mut(&id) else {
            return;
        };
        let Some((draft, anchor, quote, head)) = ui.model.place_picked() else {
            return;
        };
        let pr = ui.model.pr.clone();
        let mark = match ui.model.diff() {
            DiffState::Shown(shown) => diff_mark(&shown.diff),
            _ => None,
        };
        if let Some(draft) = self.prs.draft_mut(&pr, draft) {
            draft.place(anchor, quote, head, mark);
        }
        self.replies_edited(cx);
        self.sync_pr_drafts(&pr, window, cx);
        self.send_pr_drafts(window, cx);
    }

    /// The "+" of a line: the field opens at once, for the pick when the line is in it.
    pub(super) fn pr_comment_at(
        &mut self,
        id: Ulid,
        line: LineRef,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.pr_panes.get_mut(&id) else {
            return;
        };
        // While a draft is placed the press only places it.
        if ui.model.placing.is_some() {
            return self.pr_click_line(id, line, false, window, cx);
        }
        if !ui.model.pick().is_some_and(|pick| pick.covers(line)) {
            ui.model.pick_line(line, false);
        }
        self.pr_comment(id, window, cx);
    }

    /// Opens the field of a comment on the picked lines; the unfinished one there, if any.
    pub(super) fn pr_comment(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(ui) = self.pr_panes.get(&id) else {
            return;
        };
        if let Some(why) = ui.model.comment_blocked() {
            return self.toast_info(why, cx);
        }
        if ui.model.pick().is_none() {
            return self.toast_info("Pick a line first: click it, or use the arrow keys.", cx);
        }
        self.pr_field_on_pick(id, None, window, cx);
    }

    /// The field of the picked lines, with the keyboard. `grown`: the lines that were picked
    /// before a Shift+click, whose field moves along.
    fn pr_field_on_pick(
        &mut self,
        id: Ulid,
        grown: Option<PrAnchor>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.pr_panes.get(&id) else {
            return;
        };
        let Some((anchor, quote, head)) = ui.model.pick().and_then(|pick| ui.model.anchor_of(pick))
        else {
            return;
        };
        let mark = match ui.model.diff() {
            DiffState::Shown(shown) => diff_mark(&shown.diff),
            _ => None,
        };
        let pr = ui.model.pr.clone();
        let spot = Spot {
            anchor,
            quote,
            head,
            mark,
        };
        let had = (self.focused_pr_draft(window))
            .filter(|(pane, _)| *pane == id)
            .map(|(_, draft)| draft)
            .or(ui.last_draft);
        let held: Vec<Ulid> = (self.pr_drafts_typed_elsewhere(window, cx).into_iter())
            .map(|(_, draft)| draft)
            .collect();
        let draft = self.prs.field_on(&pr, grown.as_ref().zip(had), &held, spot);
        // A moved field is saved at its new lines, an empty one that closed goes.
        self.replies_edited(cx);
        self.send_pr_drafts(window, cx);
        self.open_pr_draft(id, draft, window, cx);
    }

    /// Opens the field of a draft and gives it the keyboard.
    pub(super) fn open_pr_draft(
        &mut self,
        id: Ulid,
        draft: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(pr) = self.pr_panes.get(&id).map(|ui| ui.model.pr.clone()) else {
            return;
        };
        let Some(opened) = self.prs.draft_mut(&pr, draft) else {
            return;
        };
        opened.open = true;
        self.sync_pr_drafts(&pr, window, cx);
        if let Some(ui) = self.pr_panes.get(&id)
            && let Some(card) = ui.draft_cards.get(&draft)
        {
            // Its field can follow the caret only once the card is drawn.
            if ui.model.section == Section::Overview && card.ui.seen.get().is_none() {
                ui.overview.show(OverviewItem::Draft(draft));
            }
            card.ui.reveal.set(true);
            window.focus(&card.ui.focus, cx);
        }
    }

    /// Escape or Close: the field goes, what was typed stays as an unfinished draft.
    pub(super) fn close_pr_draft(
        &mut self,
        id: Ulid,
        draft: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.pr_panes.get(&id) else {
            return;
        };
        let pr = ui.model.pr.clone();
        window.focus(&ui.focus, cx);
        if let Some(draft) = self.prs.draft_mut(&pr, draft) {
            draft.open = false;
        }
        self.send_pr_drafts(window, cx);
        self.sync_pr_drafts(&pr, window, cx);
    }

    /// Why "Add to review" cannot be pressed for `draft` in this pane.
    pub(super) fn pr_add_blocked(&self, ui: &PrPaneUi, draft: &DraftBox) -> Option<&'static str> {
        if ui.model.locked() {
            Some(pane::LOCKED)
        } else if draft.sending() {
            Some(SENDING)
        } else if self.connection.is_none() {
            Some(NOT_CONNECTED)
        } else {
            draft.field().is_blank().then_some(BLANK)
        }
    }

    /// Add to review, Send now, Continue, Discard and "Place on a line" of the palette, on the
    /// draft that has the keyboard or had it last. Add, Send now and Discard act on a card on
    /// screen only; else they bring it there.
    pub(super) fn pr_draft_command(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(PaneKey::Pr(id)) = self.focused_key(window) else {
            return;
        };
        let Some(ui) = self.pr_loaded(id) else {
            return;
        };
        let pr = &ui.model.pr;
        let focused = (self.focused_pr_draft(window)).filter(|(pane, _)| *pane == id);
        let had = (focused.map(|(_, draft)| draft))
            .or_else(|| self.prs.draft_for_command(pr, ui.last_draft));
        let Some((draft, found)) = had.and_then(|draft| Some((draft, self.prs.draft(pr, draft)?)))
        else {
            return self.toast_info(NO_DRAFT, cx);
        };
        // Nothing is done to a locked or sending draft, on screen or not.
        if ui.model.locked() {
            return self.toast_info(pane::LOCKED, cx);
        }
        if found.sending() {
            return self.toast_info(SENDING, cx);
        }
        if command == Command::PrDraftContinue {
            return self.bring_pr_draft(id, draft, window, cx);
        }
        if command == Command::PrDraftPlace {
            if !found.draft().outdated {
                return self.toast_info(NOT_MOVED, cx);
            }
            return self.place_pr_draft(id, draft, window, cx);
        }
        // Nothing is sent or dropped that the user cannot see. A closed card has Discard too.
        let discard = command == Command::PrDraftDiscard;
        let seen = (ui.draft_cards.get(&draft)).is_some_and(|card| card.ui.seen.get().is_some());
        if !(seen && (found.open || discard)) {
            self.bring_pr_draft(id, draft, window, cx);
            return self.toast_info(SHOWN_FIRST, cx);
        }
        if discard {
            return self.discard_pr_draft(id, draft, window, cx);
        }
        let add = command == Command::PrDraftAdd;
        let why = if add {
            self.pr_add_blocked(ui, found).map(str::to_owned)
        } else {
            self.pr_send_blocked(ui, found)
        };
        match why {
            Some(why) => self.toast_info(why, cx),
            None if add => self.finish_pr_draft(id, draft, window, cx),
            None => self.send_pr_comment(id, draft, window, cx),
        }
    }

    /// Brings the card of `draft` on screen, where it is drawn, and gives its field the
    /// keyboard.
    fn bring_pr_draft(
        &mut self,
        id: Ulid,
        draft: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.pr_panes.get_mut(&id) else {
            return;
        };
        if !(ui.draft_cards.get(&draft)).is_some_and(|card| card.ui.seen.get().is_some()) {
            let found = self.prs.draft(&ui.model.pr, draft);
            let anchor = found.and_then(|d| d.draft().anchor.as_ref());
            ui.model.go_to_draft(anchor);
            if ui.model.section == Section::Files {
                ui.files.diff.show_card(Inline::Draft(draft));
            }
        }
        self.open_pr_draft(id, draft, window, cx);
        self.pr_show(id, window, cx);
        cx.notify();
    }

    /// Add to review. After a lost Send now the user is asked first: the review posts it again.
    pub(super) fn finish_pr_draft(
        &mut self,
        id: Ulid,
        draft: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let again = (self.pr_panes.get(&id))
            .and_then(|ui| self.prs.draft(&ui.model.pr, draft))
            .is_some_and(DraftBox::again);
        if !again {
            return self.add_pr_draft_to_review(id, draft, window, cx);
        }
        ask_send_again(MAY_BE_THERE, window, cx, move |shell, window, cx| {
            shell.add_pr_draft_to_review(id, draft, window, cx);
        });
    }

    fn add_pr_draft_to_review(
        &mut self,
        id: Ulid,
        draft: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.pr_panes.get(&id) else {
            return;
        };
        if self.connection.is_none() || ui.model.locked() {
            return;
        }
        let pr = ui.model.pr.clone();
        let Some(found) = self.prs.draft_mut(&pr, draft) else {
            return;
        };
        if found.sending() {
            return;
        }
        // The lines were shown as picked for this comment.
        if let Some(ui) = self.pr_panes.get_mut(&id) {
            ui.model.clear_pick();
            // A press on the button took the keyboard from the field. It gets it back, so
            // that the pane takes it when the card closes.
            if let Some(card) = ui.draft_cards.get(&draft) {
                window.focus(&card.ui.focus, cx);
            }
        }
        if let Some(save) = found.finish() {
            self.post_pr_draft(pr.clone(), save, window, cx);
        }
        self.replies_edited(cx);
        self.sync_pr_drafts(&pr, window, cx);
        // Saved already: the field is closed at once.
        self.leave_closed_pr_field(&pr, draft, window, cx);
    }

    /// Discard; a long text is asked about first.
    pub(super) fn discard_pr_draft(
        &mut self,
        id: Ulid,
        draft: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(pr) = self.pr_panes.get(&id).map(|ui| ui.model.pr.clone()) else {
            return;
        };
        let long = (self.prs.draft(&pr, draft))
            .is_some_and(|d| d.text().chars().count() > DISCARD_ASKS_ABOVE);
        if !long {
            return self.drop_pr_draft(id, pr, draft, window, cx);
        }
        if window.has_active_prompt() {
            return;
        }
        let answer = window.prompt(
            PromptLevel::Critical,
            "Discard this draft comment?",
            Some("Its text is lost."),
            &DISCARD_ANSWERS,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await.ok() == Some(0) {
                let _ = Shell::answer(&this, cx, |shell, window, cx| {
                    shell.drop_pr_draft(id, pr, draft, window, cx);
                });
            }
        })
        .detach();
    }

    fn drop_pr_draft(
        &mut self,
        id: Ulid,
        pr: PrRef,
        draft: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(ui) = self.pr_panes.get_mut(&id) {
            if ui.model.placing == Some(draft) {
                ui.model.placing = None;
            }
            window.focus(&ui.focus, cx);
        }
        if let Some(draft) = self.prs.draft_mut(&pr, draft) {
            draft.discard();
        }
        self.send_pr_drafts(window, cx);
        self.save_replies_now();
        self.sync_pr_drafts(&pr, window, cx);
    }

    /// "Place on a line": the next click on a line of the diff puts the draft there.
    pub(super) fn place_pr_draft(
        &mut self,
        id: Ulid,
        draft: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.pr_panes.get_mut(&id) else {
            return;
        };
        let path = (self.prs.draft(&ui.model.pr, draft))
            .and_then(|d| d.draft().anchor.as_ref())
            .map(|a| a.new_path.clone());
        ui.model.placing = Some(draft);
        ui.model.section = Section::Files;
        ui.model.show(Target::Whole);
        if let Some(path) = path {
            ui.model.select(&path);
        }
        // The lines to click or to walk with the arrows are drawn.
        ui.model.unfold();
        window.focus(&ui.focus, cx);
        self.pr_show(id, window, cx);
        cx.notify();
    }

    /// "Make a general comment": it leaves the diff for the Overview.
    pub(super) fn generalize_pr_draft(
        &mut self,
        id: Ulid,
        draft: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.pr_panes.get_mut(&id) else {
            return;
        };
        let pr = ui.model.pr.clone();
        ui.model.section = Section::Overview;
        window.focus(&ui.focus, cx);
        if let Some(draft) = self.prs.draft_mut(&pr, draft) {
            draft.make_general();
        }
        self.replies_edited(cx);
        self.send_pr_drafts(window, cx);
        self.sync_pr_drafts(&pr, window, cx);
    }

    /// Send now. After a lost answer the user is asked first.
    pub(super) fn send_pr_comment(
        &mut self,
        id: Ulid,
        draft: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(pr) = self.pr_panes.get(&id).map(|ui| ui.model.pr.clone()) else {
            return;
        };
        if !(self.prs.draft(&pr, draft)).is_some_and(DraftBox::again) {
            return self.post_pr_comment(id, pr, draft, window, cx);
        }
        ask_send_again(MAY_BE_THERE, window, cx, move |shell, window, cx| {
            shell.post_pr_comment(id, pr, draft, window, cx);
        });
    }

    /// Why Send now cannot be pressed for `draft` in this pane.
    pub(super) fn pr_send_blocked(&self, ui: &PrPaneUi, draft: &DraftBox) -> Option<String> {
        if ui.model.locked() {
            return Some(pane::LOCKED.to_owned());
        }
        if let Some(why) = self.pr_write_blocked(&ui.model.pr) {
            return Some(why);
        }
        let draft_of = draft.draft();
        if draft_of.outdated {
            Some(MOVED_AWAY.to_owned())
        } else if draft_of.anchor.is_some() && ui.model.whole_head() != Some(draft_of.head.as_str())
        {
            Some(NOT_PLACED.to_owned())
        } else if draft.field().is_blank() {
            Some(BLANK.to_owned())
        } else {
            None
        }
    }

    fn post_pr_comment(
        &mut self,
        id: Ulid,
        pr: PrRef,
        draft: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // Asked here too: much may have changed while the user was asked.
        let Some(ui) = self.pr_panes.get(&id) else {
            return;
        };
        let Some(found) = self.prs.draft(&pr, draft) else {
            return;
        };
        if self.pr_send_blocked(ui, found).is_some() {
            return;
        }
        let at = ui.model.at.clone();
        let anchor = found.draft().anchor.clone();
        // A general comment names no line: any head will do.
        let head = (ui.model.whole_head())
            .or_else(|| ui.model.detail().map(|d| d.summary.head.as_str()))
            .unwrap_or_default()
            .to_owned();
        let Some(body) = (self.prs.draft_mut(&pr, draft)).and_then(DraftBox::begin_send) else {
            return;
        };
        let params = ForgeCommentParams {
            at,
            pr: pr.clone(),
            head: head.clone(),
            body,
            anchor,
        };
        // The lines were shown as picked for this comment.
        if let Some(ui) = self.pr_panes.get_mut(&id) {
            ui.model.clear_pick();
        }
        // Saved at once: a quit from here on finds it as one that may have arrived.
        self.save_replies_now();
        self.sync_pr_drafts(&pr, window, cx);
        self.forge_request::<IgnoredAny>(
            Request::ForgeComment(params),
            move |shell, got, window, cx| {
                let moved = matches!(&got, Err(error) if error == pane::HEAD_MOVED);
                if let Some(found) = shell.prs.draft_mut(&pr, draft) {
                    match got {
                        Ok(_) => {
                            found.sent();
                            // The card goes away, maybe with the keyboard.
                            if let Some(ui) = shell.pr_panes.get(&id)
                                && (ui.draft_cards.get(&draft))
                                    .is_some_and(|card| card.ui.focus.is_focused(window))
                            {
                                window.focus(&ui.focus, cx);
                            }
                        }
                        Err(error) => {
                            tracing::warn!("forge.comment failed: {error}");
                            found.send_failed(error);
                        }
                    }
                }
                if moved && let Some(ui) = shell.pr_panes.get_mut(&id) {
                    ui.model.head_moved(&head);
                    shell.ask_pr_detail(id, false, |_, _, _| {}, window, cx);
                }
                shell.send_pr_drafts(window, cx);
                shell.save_replies_now();
                shell.sync_pr_drafts(&pr, window, cx);
            },
            window,
            cx,
        );
    }

    pub(crate) fn pr_draft_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some((id, draft)) = self.focused_pr_draft(window) {
            self.pr_draft_key(id, draft, event, window, cx);
        }
    }

    /// A key for the field of `draft`.
    pub(super) fn pr_draft_key(
        &mut self,
        id: Ulid,
        draft: Ulid,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let key = task_dialog::dialog_key(&event.keystroke);
        // Tab goes on to the pane, which moves the focus.
        if key == Some(DialogKey::SwitchField) {
            return;
        }
        cx.stop_propagation();
        let Some(key) = key else {
            return;
        };
        if key == DialogKey::Cancel {
            return self.close_pr_draft(id, draft, window, cx);
        }
        let paste = (key == DialogKey::Paste)
            .then(|| cx.read_from_clipboard().and_then(|item| item.text()))
            .flatten();
        let Some(ui) = self.pr_panes.get(&id) else {
            return;
        };
        let locked = ui.model.locked();
        let Some(found) = self.prs.draft_mut(&ui.model.pr, draft) else {
            return;
        };
        copy_selection(&key, found.field().input(), cx);
        if locked || found.sending() {
            return;
        }
        if key == DialogKey::Save {
            return self.finish_pr_draft(id, draft, window, cx);
        }
        found.edit(|field| {
            if let Some(text) = paste {
                field.insert(&text);
            }
            field.key(key);
        });
        if let Some(card) = ui.draft_cards.get(&draft) {
            card.ui.reveal.set(true);
        }
        ui.files.diff.remeasure_card(&Inline::Draft(draft));
        self.pr_drafts_edited(window, cx);
        cx.notify();
    }

    /// Moves the fields the daemon never saw onto the diff that just came.
    pub(super) fn follow_pr_drafts(
        &mut self,
        pr: &PrRef,
        shown: &git_view::Shown,
        head: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        for draft in self.prs.drafts_mut(pr) {
            draft.follow(&shown.diff, head);
        }
        self.sync_pr_drafts(pr, window, cx);
        self.send_pr_drafts(window, cx);
    }

    /// A push took the file of the field being typed in out of the changes.
    pub(super) fn note_lost_pr_draft(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((pane, draft)) = self.focused_pr_draft(window) else {
            return;
        };
        let Some(ui) = self.pr_panes.get(&id).filter(|_| pane == id) else {
            return;
        };
        let lost = ui.model.section == Section::Files
            && *ui.model.target() == Target::Whole
            && (self.prs.draft(&ui.model.pr, draft))
                .and_then(|d| d.draft().anchor.as_ref())
                .zip(ui.model.whole_files())
                .is_some_and(|(anchor, files)| rows::file_of(anchor, files).is_none());
        if lost {
            window.focus(&ui.focus, cx);
            self.toast_info(FILE_GONE, cx);
        }
    }

    /// The pane and draft whose field has the keyboard in each window but `window`.
    fn pr_drafts_typed_elsewhere(
        &self,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Vec<(Ulid, Ulid)> {
        let here = window.window_handle();
        (self.hosts.keys())
            .filter_map(|&host| self.handle_of(host).filter(|handle| *handle != here))
            .filter_map(|handle| {
                let there = handle.update(cx, |_, window, _| self.focused_pr_draft(window));
                there.ok().flatten()
            })
            .collect()
    }

    /// A push or a reconnect may have moved the card the user is typing in: the diff goes to
    /// it, in every window, unless the user had scrolled away from it. The answer that brings a
    /// diff runs for one window only.
    pub(super) fn show_focused_pr_draft(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        let elsewhere = self.pr_drafts_typed_elsewhere(window, cx);
        let was_on_screen = |&(id, draft): &(Ulid, Ulid)| {
            (self.pr_panes.get(&id))
                .and_then(|ui| ui.draft_cards.get(&draft))
                .is_some_and(|card| card.ui.kept.get())
        };
        for (id, draft) in to_follow(self.focused_pr_draft(window), elsewhere, was_on_screen) {
            if let Some(ui) = self.pr_panes.get(&id) {
                ui.files.diff.show_card(Inline::Draft(draft));
            }
        }
    }
}
