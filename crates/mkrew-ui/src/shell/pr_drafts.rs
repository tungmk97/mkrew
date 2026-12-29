//! Draft comments of a pull request: picking lines, the draft card and its field, the saves to
//! the daemon and Send now. What a draft holds and when it is saved is in
//! `mkrew_ui::pr_view::draft`.

use mkrew_protocol::{
    DiffSide, ForgeCommentParams, ForgeDraftRemoveParams, ForgeDraftSaveParams, LineRef, PrDraft,
    PrRef,
};
use mkrew_ui::pr_view::draft::{DraftBox, Save};
use mkrew_ui::pr_view::pane::{self, Section, Target};
use mkrew_ui::pr_view::rows::Inline;
use serde::de::IgnoredAny;

use super::pr_files::NOT_CONNECTED;
use super::pr_pane::PrPaneUi;
use super::pr_threads::{CardUi, Field, was_at};
use super::widgets::DialogControl;
use crate::*;

const PLACEHOLDER: &str = "Comment…";
const BLANK: &str = "Write something first.";
const MOVED_AWAY: &str = "The lines of this comment moved away.";
const NOT_PLACED: &str = "The lines of this comment are not found on the new commits yet.";
const MAY_BE_THERE: &str = "The comment may already be there.";
const SEND_AGAIN: &str = "Send it again?";
const SEND_AGAIN_ANSWERS: [&str; 2] = ["Send again", "Cancel"];
const DISCARD_ANSWERS: [&str; 2] = ["Discard", "Cancel"];
/// A longer draft is not discarded without asking.
const DISCARD_ASKS_ABOVE: usize = 40;
/// The lines of a quote a card shows.
const QUOTE_LINES: usize = 5;

/// The field of one draft in one pane. Losing the keyboard saves the draft at once.
pub(super) struct DraftCard {
    pub(super) ui: CardUi,
    _blur: gpui::Subscription,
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
        for ui in self.pr_panes.values_mut().filter(|ui| ui.model.pr == *pr) {
            for id in &ids {
                ui.draft_cards.entry(*id).or_insert_with(|| {
                    let handle = cx.focus_handle().tab_stop(true);
                    let blur = cx.on_blur(&handle, window, |shell, window, cx| {
                        shell.send_pr_drafts(window, cx);
                    });
                    DraftCard {
                        ui: CardUi::new(handle),
                        _blur: blur,
                    }
                });
            }
            ui.model.set_drafts(places.clone());
            ui.model.touch();
        }
        cx.notify();
    }

    /// The pane and draft whose field has the keyboard.
    pub(super) fn focused_pr_draft(&self, window: &Window) -> Option<(Ulid, Ulid)> {
        self.pr_panes.iter().find_map(|(id, ui)| {
            (ui.draft_cards.iter())
                .find(|(_, card)| card.ui.focus.is_focused(window))
                .map(|(draft, _)| (*id, *draft))
        })
    }

    /// A key wrote a draft: the file follows, and the daemon hears of it once the typing rests
    /// for [`theme::PR_REPLY_SAVE_DELAY`].
    fn pr_drafts_edited(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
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
        if self.connection.is_none() {
            return;
        }
        for (pr, save) in self.prs.due_drafts() {
            self.post_pr_draft(pr, save, window, cx);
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

    /// The last net as the app ends: what the daemon does not have goes out, and
    /// `on_app_quit` waits for it. The file keeps it too.
    pub(crate) fn flush_pr_drafts(&mut self, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        for (pr, save) in self.prs.due_drafts() {
            let request = match save {
                Save::Put(draft) => Request::ForgeDraftSave(ForgeDraftSaveParams { pr, draft }),
                Save::Remove(id) => Request::ForgeDraftRemove(ForgeDraftRemoveParams { pr, id }),
            };
            let call = connection.request(request);
            self.db_flushes
                .push(cx.background_executor().spawn(async move {
                    if let Err(error) = call.await {
                        tracing::warn!("cannot save a draft: {error:#}");
                    }
                }));
        }
    }

    /// A click on a line of the diff: it is picked, or the draft being placed goes there.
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
        window.focus(&ui.focus, cx);
        ui.model.pick_line(line, extend);
        cx.notify();
        let Some(draft) = ui.model.placing else {
            return;
        };
        let Some((anchor, quote, head)) = ui.model.pick().and_then(|pick| ui.model.anchor_of(pick))
        else {
            return;
        };
        ui.model.placing = None;
        ui.model.clear_pick();
        let pr = ui.model.pr.clone();
        if let Some(draft) = self.prs.draft_mut(&pr, draft) {
            draft.place(anchor, quote, head);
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
        side: DiffSide,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let picked = (self.pr_panes.get(&id))
            .filter(|ui| ui.model.placing.is_none())
            .and_then(|ui| ui.model.pick())
            .is_some_and(|pick| pick.holds(side, line.old, line.new));
        if !picked {
            self.pr_click_line(id, line, false, window, cx);
        }
        self.pr_comment(id, window, cx);
    }

    /// Whether `c` has lines to comment on.
    pub(crate) fn pr_comment_offered(&self, window: &Window) -> bool {
        (self.focused_pr_files(window))
            .and_then(|id| self.pr_panes.get(&id))
            .is_some_and(|ui| ui.model.pick().is_some() && ui.model.comment_blocked().is_none())
    }

    /// Opens the field of a comment on the picked lines; the unfinished one there, if any.
    pub(super) fn pr_comment(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(ui) = self.pr_panes.get(&id) else {
            return;
        };
        if ui.model.comment_blocked().is_some() {
            return;
        }
        let Some((anchor, quote, head)) = ui.model.pick().and_then(|pick| ui.model.anchor_of(pick))
        else {
            return;
        };
        let pr = ui.model.pr.clone();
        let there = (self.prs.drafts(&pr))
            .find(|draft| {
                let draft = draft.draft();
                !draft.finished
                    && !draft.outdated
                    && draft.head == head
                    && (draft.anchor.as_ref()).is_some_and(|a| {
                        a.new_path == anchor.new_path
                            && (a.start, a.end) == (anchor.start, anchor.end)
                    })
            })
            .map(DraftBox::id);
        let draft = there.unwrap_or_else(|| {
            let draft = PrDraft {
                id: Ulid::new(),
                author: "user".into(),
                body: String::new(),
                finished: false,
                anchor: Some(anchor),
                quote,
                head,
                diff_hash: None,
                outdated: false,
            };
            let id = draft.id;
            self.prs.add_draft(&pr, DraftBox::new(draft));
            id
        });
        self.open_pr_draft(id, draft, window, cx);
    }

    /// Opens the field of a draft and gives it the keyboard.
    fn open_pr_draft(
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
        if let Some(card) = (self.pr_panes.get(&id)).and_then(|ui| ui.draft_cards.get(&draft)) {
            card.ui.reveal.set(true);
            window.focus(&card.ui.focus, cx);
        }
    }

    /// Escape or Close: the field goes, what was typed stays as an unfinished draft.
    fn close_pr_draft(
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

    /// Add to review.
    fn finish_pr_draft(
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
        }
        if let Some(save) = found.finish() {
            self.post_pr_draft(pr.clone(), save, window, cx);
        }
        self.replies_edited(cx);
        // Saved already: the field is closed at once, maybe with the keyboard on it.
        if (self.prs.draft(&pr, draft)).is_some_and(|d| !d.open)
            && let Some(ui) = self.pr_panes.get(&id)
        {
            window.focus(&ui.focus, cx);
        }
        self.sync_pr_drafts(&pr, window, cx);
    }

    /// Discard; a long text is asked about first.
    fn discard_pr_draft(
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
    fn place_pr_draft(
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
        window.focus(&ui.focus, cx);
        self.pr_show(id, window, cx);
        cx.notify();
    }

    /// "Make a general comment": it leaves the diff for the Overview.
    fn generalize_pr_draft(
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
    fn send_pr_comment(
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
        if window.has_active_prompt() {
            return;
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            MAY_BE_THERE,
            Some(SEND_AGAIN),
            &SEND_AGAIN_ANSWERS,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await.ok() == Some(0) {
                let _ = Shell::answer(&this, cx, |shell, window, cx| {
                    shell.post_pr_comment(id, pr, draft, window, cx);
                });
            }
        })
        .detach();
    }

    /// Why Send now cannot be pressed for `draft` in this pane.
    fn pr_send_blocked(&self, ui: &PrPaneUi, draft: &DraftBox) -> Option<String> {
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
        let Some((id, draft)) = self.focused_pr_draft(window) else {
            return;
        };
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

    /// The card of a draft on a line, as a row of the diff list `width` wide; `lost` when the
    /// diff does not show its line.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pr_draft_row(
        &self,
        id: Ulid,
        draft: Ulid,
        lost: bool,
        width: f32,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let row = div()
            .w(px(width.min(theme::PR_TEXT_WIDTH + 2.0 * space::L)))
            .px(px(space::L))
            .py(px(space::S))
            .whitespace_normal();
        let found = self.pr_panes.get(&id).and_then(|ui| {
            let found = self.prs.draft(&ui.model.pr, draft)?;
            Some((ui, found))
        });
        row.children(
            found.map(|(ui, found)| self.pr_draft_card(id, ui, found, lost, theme, window, cx)),
        )
    }

    /// A draft as a card with a dashed accent border: where it was when its line is not shown,
    /// its text or field, and what can be done with it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pr_draft_card(
        &self,
        id: Ulid,
        ui: &PrPaneUi,
        found: &DraftBox,
        lost: bool,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let draft = found.draft();
        let draft_id = draft.id;
        let card = ui.draft_cards.get(&draft_id).filter(|_| found.open);
        let locked = ui.model.locked();
        let label = |text: &'static str, color: u32| {
            div()
                .flex_none()
                .text_size(font_size::META)
                .font_weight(FontWeight(weight::SEMIBOLD))
                .text_color(rgb(color))
                .child(text)
        };
        let at = (draft.anchor.as_ref())
            .filter(|_| lost || draft.outdated)
            .map(|anchor| was_at(anchor, draft.outdated));
        let head = div()
            .flex()
            .items_center()
            .gap(px(space::S))
            .child(label("Draft", theme.accent_text))
            .children(
                (!draft.finished && card.is_none())
                    .then(|| label("Not finished", theme.text_muted)),
            )
            .children(at.map(|at| meta_line(theme, at.into()).min_w_0().truncate()));
        // The quote stands in for the lines that are not above the card.
        let quote = (lost || draft.outdated) && !draft.quote.is_empty();
        let quote = quote.then(|| {
            let mut lines = draft.quote.split('\n');
            let shown: Vec<String> = (lines.by_ref().take(QUOTE_LINES))
                .map(|line| line.replace('\t', mkrew_ui::highlight::TAB))
                .collect();
            div()
                .px(px(space::S))
                .py(px(space::XS))
                .rounded(px(radius::SMALL))
                .bg(rgb(theme.well))
                .font_family(theme.terminal_font_family.clone())
                .text_size(px(theme::DIFF_FONT_SIZE))
                .text_color(rgb(theme.text_dim))
                .children(shown.into_iter().map(|line| div().truncate().child(line)))
                .children(lines.next().map(|_| div().child("…")))
        });
        let text = match card {
            Some(card) => {
                let (pr, reveal) = (ui.model.pr.clone(), Rc::clone(&card.ui.reveal));
                let field = Field {
                    name: "pr-draft-field",
                    placeholder: PLACEHOLDER,
                    text: found.field(),
                    card: &card.ui,
                    theme,
                    off: found.sending() || locked,
                    on_key: Shell::pr_draft_key_down,
                };
                self.pr_field(
                    ui,
                    field,
                    move |shell: &mut Shell, caret| {
                        if let Some(draft) = shell.prs.draft_mut(&pr, draft_id) {
                            draft.edit(|field| field.click(caret.at, caret.extend, caret.clicks));
                            reveal.set(true);
                        }
                    },
                    window,
                    cx,
                )
                .into_any_element()
            }
            None => div()
                .min_w_0()
                .child(found.text().to_owned())
                .into_any_element(),
        };
        let errors = [found.error(), found.send_error()];
        let errors = (errors.into_iter().flatten())
            .map(|error| error_note(error.to_owned(), theme))
            .collect::<Vec<_>>();
        div()
            .id(SharedString::from(format!("pr-draft-{id}-{draft_id}")))
            .w_full()
            .flex()
            .flex_col()
            .gap(px(space::S))
            .p(px(space::M))
            .rounded(px(radius::MEDIUM))
            .border(px(theme::BORDER_WIDTH))
            .border_dashed()
            .border_color(rgb(theme.accent))
            .bg(rgb(theme.surface))
            .child(head)
            .children(quote)
            .children(
                found
                    .moved_by_push()
                    .then(|| meta_line(theme, "New commits moved this comment.".into())),
            )
            .child(text)
            .children(errors)
            .children(locked.then(|| meta_line(theme, pane::LOCKED.into())))
            .child(self.pr_draft_actions(id, ui, found, card.is_some(), theme, cx))
    }

    /// Open: Add to review, Send now, Close. Closed: Continue or Edit. Outdated: also the ways
    /// out. Discard is always last.
    #[allow(clippy::too_many_arguments)]
    fn pr_draft_actions(
        &self,
        id: Ulid,
        ui: &PrPaneUi,
        found: &DraftBox,
        open: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let draft = found.draft();
        let draft_id = draft.id;
        let locked = ui.model.locked().then_some(pane::LOCKED);
        let off = |name: &'static str, label: &'static str, why: &str, primary: bool| {
            disabled_button(name, label, theme, primary).tooltip(tooltip(theme, why, ""))
        };
        // A button that is off says why.
        let button =
            |name: &'static str,
             label: &'static str,
             why: Option<&str>,
             cx: &mut Context<'_, Self>,
             act: fn(&mut Shell, Ulid, Ulid, &mut Window, &mut Context<'_, Shell>)| {
                match why {
                    Some(why) => off(name, label, why, false),
                    None => secondary_button(name, label, theme)
                        .focusable_bordered(theme)
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            act(shell, id, draft_id, window, cx);
                        })),
                }
            };
        let mut buttons = div().flex().flex_wrap().items_center().gap(px(space::S));
        if open {
            let why = locked
                .or_else(|| self.connection.is_none().then_some(NOT_CONNECTED))
                .or_else(|| found.field().is_blank().then_some(BLANK));
            buttons = buttons.child(match why {
                Some(why) => off("pr-draft-add", "Add to review", why, true),
                None => {
                    let keys = keymap::keys_label("secondary-enter");
                    primary_button("pr-draft-add", "Add to review", None, theme)
                        .tooltip(tooltip(theme, "Add to review", &keys))
                        .focus_stop_filled(theme)
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            shell.finish_pr_draft(id, draft_id, window, cx);
                        }))
                }
            });
            let label = if found.again() {
                "Send again"
            } else {
                "Send now"
            };
            buttons = buttons.child(if found.sending() {
                disabled_button("pr-draft-send", "Sending…", theme, false)
            } else {
                let why = self.pr_send_blocked(ui, found);
                button(
                    "pr-draft-send",
                    label,
                    why.as_deref(),
                    cx,
                    Shell::send_pr_comment,
                )
            });
            buttons = buttons.child(
                quiet_button("pr-draft-close", "Close", theme)
                    .tooltip(tooltip(theme, "Close, keeping the text", "Esc"))
                    .focus_stop(theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.close_pr_draft(id, draft_id, window, cx);
                    })),
            );
        } else {
            let label = if draft.finished { "Edit" } else { "Continue" };
            buttons = buttons.child(button(
                "pr-draft-edit",
                label,
                locked,
                cx,
                Shell::open_pr_draft,
            ));
        }
        if draft.outdated {
            buttons = buttons
                .child(button(
                    "pr-draft-place",
                    "Place on a line",
                    locked,
                    cx,
                    Shell::place_pr_draft,
                ))
                .child(button(
                    "pr-draft-general",
                    "Make a general comment",
                    locked,
                    cx,
                    Shell::generalize_pr_draft,
                ));
        }
        buttons.child(match locked.filter(|_| !found.sending()) {
            Some(why) => off("pr-draft-discard", "Discard", why, false).ml_auto(),
            None => quiet_button("pr-draft-discard", "Discard", theme)
                .ml_auto()
                .text_color(rgb(theme.danger_text))
                .focus_stop(theme)
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.discard_pr_draft(id, draft_id, window, cx);
                })),
        })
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

    /// A push may have moved the card the user is typing in: the diff goes to it.
    pub(super) fn show_focused_pr_draft(&mut self, window: &Window) {
        if let Some((id, draft)) = self.focused_pr_draft(window)
            && let Some(ui) = self.pr_panes.get(&id)
        {
            ui.files.diff.show_card(Inline::Draft(draft));
        }
    }
}
