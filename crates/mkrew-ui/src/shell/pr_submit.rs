//! The order of a submit: the drafts, then `forge.review_set`, then `forge.submit`, and what is
//! asked again afterwards. Also Unlock. What each step decides is in
//! `mkrew_ui::pr_view::submit`; the dialog is drawn in `shell::pr_dialogs`.

use mkrew_protocol::{
    ForgeReviewSetParams, ForgeSubmitParams, PrRef, PrReview, SendState, Verdict,
};
use mkrew_ui::pr_view::draft::DraftBox;
use mkrew_ui::pr_view::pane::HEAD_MOVED;
use mkrew_ui::pr_view::submit::{self, Next, ReviewBox, SubmitDialog};
use serde::de::IgnoredAny;

use crate::*;

const SENDING_COMMENT: &str = "A comment is being sent.";
const ASKING: &str = "Asking the host…";
const UNLOCK_QUESTION: &str = "Unlock this review?";
const UNLOCK_DETAIL: &str = "Look at the page first. Comments that arrived will be posted a \
                             second time when you submit again.";
const UNLOCK_ANSWERS: [&str; 2] = ["Unlock", "Cancel"];

impl Shell {
    /// Submit stays off until the review asked for here is answered.
    pub(crate) fn ask_pr_submit_review(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(id) = self.pr_submit.as_ref().map(|d| d.pane) else {
            return;
        };
        // Set first: with no daemon the answer comes within the call.
        if let Some(dialog) = self.pr_submit.as_mut() {
            dialog.waits = Some(0);
        }
        self.load_pr_review(id, window, cx);
    }

    /// The answer of the review request `serial` of the pane `id`.
    pub(super) fn pr_submit_heard(
        &mut self,
        id: Ulid,
        serial: u64,
        error: Option<String>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(dialog) = self.pr_submit.as_mut().filter(|d| d.pane == id) else {
            return;
        };
        // Only the answer the dialog waits for says why in it.
        let waited = dialog.waits.is_some();
        dialog.answered(serial);
        if let Some(error) = error.filter(|_| waited) {
            self.prs.review_box_mut(&dialog.pr).show_error(error);
        }
        cx.notify();
    }

    /// Why nothing of the review of `pr` can be sent now.
    fn pr_submit_down(&self, pr: &PrRef) -> Option<String> {
        self.pr_write_blocked(pr).or_else(|| {
            (self.prs.drafts(pr).any(DraftBox::sending)).then(|| SENDING_COMMENT.to_owned())
        })
    }

    /// Why Submit cannot be pressed in the open dialog.
    pub(super) fn pr_submit_blocked(&self, dialog: &SubmitDialog) -> Option<String> {
        let ui = self.pr_panes.get(&dialog.pane)?;
        let limits = &ui.model.detail()?.limits;
        if dialog.waits.is_some() {
            return Some(ASKING.to_owned());
        }
        let shown = self.prs.shown_review(&dialog.pr, ui.model.review());
        let review = self.prs.review_box(&dialog.pr);
        submit::blocked(
            &shown,
            limits,
            review.map_or(Verdict::Comment, ReviewBox::verdict),
            review.map_or("", ReviewBox::text),
            self.pr_submit_down(&dialog.pr).as_deref(),
        )
    }

    /// One press, one submit: first the drafts, then the summary and verdict, then the review.
    pub(super) fn press_pr_submit(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(dialog) = self.pr_submit.as_ref() else {
            return;
        };
        if self.pr_submit_blocked(dialog).is_some() {
            return;
        }
        let Some(ui) = self.pr_panes.get(&dialog.pane) else {
            return;
        };
        let Some(detail) = ui.model.detail() else {
            return;
        };
        let pr = dialog.pr.clone();
        let review = ui.model.review();
        // What is on screen now is what is sent.
        let params = ForgeSubmitParams {
            at: ui.model.at.clone(),
            pr: pr.clone(),
            head: (ui.model.whole_head())
                .unwrap_or(&detail.summary.head)
                .to_owned(),
            other_drafts: review.and_then(|r| r.other_drafts).unwrap_or(0),
        };
        // The daemon takes no changes of a review it is not sure of: it checks and finishes.
        let resume = review.is_some_and(|r| r.state == SendState::Unknown);
        if !resume {
            self.prs.retry_drafts(&pr);
        }
        let sending = self.prs.review_box_mut(&pr);
        if !sending.press(resume) {
            return;
        }
        sending.params = Some(params);
        self.sync_pr_drafts(&pr, window, cx);
        if !resume {
            self.send_pr_drafts(window, cx);
        }
        self.advance_pr_submit(&pr, window, cx);
    }

    /// Sends the next request of a running submit, when what it waits for is answered.
    pub(super) fn advance_pr_submit(
        &mut self,
        pr: &PrRef,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.prs.submitting(pr) {
            return;
        }
        let drafts = self.prs.drafts_state(pr);
        match self.prs.review_box_mut(pr).advance(drafts) {
            Some(Next::Set(summary, verdict)) => {
                self.post_pr_summary(pr.clone(), summary, verdict, window, cx);
            }
            Some(Next::Submit) => self.post_pr_submit(pr.clone(), window, cx),
            None => self.pr_submit_stopped(pr, window, cx),
        }
    }

    /// A save before the submit was refused: the dialog says why, or a toast when it is closed.
    fn pr_submit_stopped(&mut self, pr: &PrRef, window: &mut Window, cx: &mut Context<'_, Self>) {
        let stopped = self.prs.review_box(pr).filter(|r| !r.sending());
        let Some(error) = stopped.and_then(ReviewBox::error) else {
            return;
        };
        if (self.pr_submit.as_ref()).is_none_or(|d| d.pr != *pr) {
            self.toast_error(format!("Cannot send the review: {error}"), cx);
        }
        self.sync_pr_drafts(pr, window, cx);
    }

    /// `forge.review_set`.
    pub(super) fn post_pr_summary(
        &mut self,
        pr: PrRef,
        summary: String,
        verdict: Verdict,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let stamp = self.prs.stamp();
        let params = ForgeReviewSetParams {
            pr: pr.clone(),
            summary,
            verdict,
        };
        self.forge_request::<IgnoredAny>(
            Request::ForgeReviewSet(params),
            move |shell, got, window, cx| {
                // One of a lost connection: it was sent again.
                if !shell.prs.current(stamp) {
                    return;
                }
                if let Err(error) = &got {
                    tracing::warn!("forge.review_set failed: {error}");
                }
                let tick = shell.prs.tick();
                let waiting = shell.prs.submitting(&pr);
                let review = shell.prs.review_box_mut(&pr);
                review.answered_at(tick);
                match review.answered(got.map(drop)) {
                    Some(Next::Submit) => shell.post_pr_submit(pr.clone(), window, cx),
                    // The save of the typing was answered: a submit may go on now.
                    _ if shell.prs.submitting(&pr) => shell.advance_pr_submit(&pr, window, cx),
                    _ if waiting => shell.pr_submit_stopped(&pr, window, cx),
                    _ => {}
                }
                shell.save_replies_now();
                if shell.pr_draft_edits == shell.pr_draft_edits_sent {
                    shell.send_pr_drafts(window, cx);
                }
                cx.notify();
            },
            window,
            cx,
        );
    }

    /// `forge.submit`, sent once; the answer is for the pull request, with or without a dialog.
    fn post_pr_submit(&mut self, pr: PrRef, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(params) = self.prs.review_box_mut(&pr).params.take() else {
            return;
        };
        let head = params.head.clone();
        let stamp = self.prs.stamp();
        let asked = self.prs.tick();
        self.forge_request::<PrReview>(
            Request::ForgeSubmit(params),
            move |shell, got, window, cx| {
                if !shell.prs.current(stamp) {
                    return;
                }
                let open = (shell.pr_submit.as_ref()).is_some_and(|d| d.pr == pr);
                let moved = matches!(&got, Err(e) if e == HEAD_MOVED || e == submit::FILES_CHANGED);
                let failed = match got {
                    // What is left over was not sent.
                    Ok(left) => {
                        shell.prs.merge_review(&pr, &left.drafts, asked);
                        match left.message {
                            None if left.state == SendState::Draft => None,
                            message => Some(message.unwrap_or_default()),
                        }
                    }
                    Err(error) => {
                        tracing::warn!("forge.submit failed: {error}");
                        Some(error)
                    }
                };
                let review = shell.prs.review_box_mut(&pr);
                match failed {
                    None => {
                        review.sent();
                        if open {
                            shell.close_pr_submit(window, cx);
                        }
                        shell.toast_info(submit::SENT, cx);
                    }
                    Some(error) => {
                        review.failed(error);
                        if !open && let Some(error) = review.error() {
                            let text = format!("Cannot send the review: {error}");
                            shell.toast_error(text, cx);
                        }
                    }
                }
                shell.save_replies_now();
                shell.sync_pr_drafts(&pr, window, cx);
                shell.send_pr_drafts(window, cx);
                shell.reload_pr_after_submit(&pr, moved.then_some(head.as_str()), window, cx);
                cx.notify();
            },
            window,
            cx,
        );
    }

    /// The panes of `pr` ask for the state of the review; after new commits (`moved` = the head
    /// that was refused) also for the pull request and its files, which places the comments.
    fn reload_pr_after_submit(
        &mut self,
        pr: &PrRef,
        moved: Option<&str>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.connection.is_none() {
            return;
        }
        let panes: Vec<Ulid> = (self.pr_panes.iter())
            .filter(|(_, ui)| ui.model.pr == *pr)
            .map(|(pane, _)| *pane)
            .collect();
        let dialog = self.pr_submit.as_ref().map(|d| d.pane);
        for pane in panes {
            let Some(head) = moved else {
                self.load_pr_review(pane, window, cx);
                continue;
            };
            if let Some(ui) = self.pr_panes.get_mut(&pane) {
                ui.model.head_moved(head);
            }
            let in_dialog = dialog == Some(pane);
            if in_dialog && let Some(dialog) = self.pr_submit.as_mut() {
                dialog.waits = Some(0);
            }
            self.ask_pr_detail(
                pane,
                false,
                move |shell, window, cx| {
                    shell.load_pr_review(pane, window, cx);
                },
                window,
                cx,
            );
        }
    }

    /// Unlock, asked about first: what arrived will be posted again.
    pub(super) fn unlock_pr_review(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(pr) = self.pr_submit.as_ref().map(|d| d.pr.clone()) else {
            return;
        };
        if window.has_active_prompt() {
            return;
        }
        let answer = window.prompt(
            PromptLevel::Warning,
            UNLOCK_QUESTION,
            Some(UNLOCK_DETAIL),
            &UNLOCK_ANSWERS,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let unlock = answer.await.ok() == Some(0);
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                window.focus(&shell.dialog_focus, cx);
                if unlock {
                    shell.send_pr_unlock(pr, window, cx);
                }
            });
        })
        .detach();
    }

    fn send_pr_unlock(&mut self, pr: PrRef, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(dialog) = self
            .pr_submit
            .as_mut()
            .filter(|d| d.pr == pr && !d.unlocking)
        else {
            return;
        };
        dialog.unlocking = true;
        cx.notify();
        let asked = self.prs.tick();
        self.forge_request::<PrReview>(
            Request::ForgeUnlock(pr.clone()),
            move |shell, got, window, cx| {
                if let Some(dialog) = shell.pr_submit.as_mut().filter(|d| d.pr == pr) {
                    dialog.unlocking = false;
                }
                match got {
                    Ok(review) => {
                        shell.prs.merge_review(&pr, &review.drafts, asked);
                        shell.prs.review_box_mut(&pr).retry();
                        shell.reload_pr_after_submit(&pr, None, window, cx);
                        shell.send_pr_drafts(window, cx);
                    }
                    Err(error) => {
                        tracing::warn!("forge.unlock failed: {error}");
                        if (shell.pr_submit.as_ref()).is_none_or(|d| d.pr != pr) {
                            shell.toast_error(format!("Cannot unlock the review: {error}"), cx);
                        }
                        shell.prs.review_box_mut(&pr).show_error(error);
                    }
                }
                cx.notify();
            },
            window,
            cx,
        );
    }
}
