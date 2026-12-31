//! The order of a submit: the drafts, then `forge.review_set`, then `forge.submit`, and what is
//! asked again afterwards. Also Unlock. What each step decides is in
//! `mkrew_ui::pr_view::submit`; the dialog is drawn in `shell::pr_dialogs`.

use mkrew_protocol::{
    ForgeReviewSetParams, ForgeSubmitParams, PrFiles, PrRef, PrReview, SendState, Verdict,
};
use mkrew_ui::pr_view::draft::DraftBox;
use mkrew_ui::pr_view::pane::{HEAD_MOVED, Target};
use mkrew_ui::pr_view::submit::{self, Next, ReviewBox, SubmitDialog};
use serde::de::IgnoredAny;

use super::pr_files::diff_target;
use crate::*;

const SENDING_COMMENT: &str = "A comment is being sent.";
const ASKING: &str = "Asking the host…";
const UNLOCK_QUESTION: &str = "Unlock this review?";
const UNLOCK_DETAIL: &str = "Look at the page first. Comments that arrived will be posted a \
                             second time when you submit again.";
const UNLOCK_ANSWERS: [&str; 2] = ["Unlock", "Cancel"];

impl Shell {
    /// The open dialog asks for the pull request and then its review, and is locked until the
    /// review is here. `refresh`: the host is asked, so that an account that went offline is
    /// known.
    pub(crate) fn ask_pr_submit_review(
        &mut self,
        refresh: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // Set first: with no daemon the answers come within the calls.
        let Some(dialog) = self.pr_submit.as_mut() else {
            return;
        };
        dialog.ask();
        let (pane, relist) = (dialog.pane, dialog.relist);
        // One asked for before does not unlock.
        if let Some(ui) = self.pr_panes.get_mut(&pane) {
            ui.model.ask_review();
        }
        if relist {
            return self.relist_pr(pane, window, cx);
        }
        self.ask_pr_detail(
            pane,
            refresh,
            move |shell, window, cx| shell.load_pr_review(pane, window, cx),
            window,
            cx,
        );
    }

    /// The answer of a request the Submit or Merge dialog of the pane `id` waits for. A good
    /// one is the answer of `forge.review`.
    pub(super) fn pr_submit_heard(
        &mut self,
        id: Ulid,
        got: Result<(), String>,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some((_, dialog)) = self.pr_merge.as_mut().filter(|(pane, _)| *pane == id) {
            dialog.review_heard(got.is_ok());
            cx.notify();
        }
        if let Some(dialog) = self.pr_submit.as_mut().filter(|d| d.pane == id) {
            dialog.answered(got);
            cx.notify();
        }
    }

    /// After new commits: the pull request, the files of the whole of it, whatever the pane
    /// shows, which places the comments, then the review.
    fn relist_pr(&mut self, pane: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        // An answer asked for before the files are listed is old.
        if let Some(ui) = self.pr_panes.get_mut(&pane) {
            ui.model.ask_review();
        }
        self.ask_pr_detail(
            pane,
            false,
            move |shell, window, cx| {
                let Some(ui) = shell.pr_panes.get(&pane) else {
                    return;
                };
                // A pane that shows the whole of it needs the list itself: one request.
                if *ui.model.target() == Target::Whole {
                    let then = move |shell: &mut Shell,
                                     got: Option<Result<(), String>>,
                                     window: &mut Window,
                                     cx: &mut Context<'_, Shell>| {
                        match got {
                            Some(got) => shell.pr_relisted(pane, got, window, cx),
                            // Another list was asked for meanwhile: this one is asked again.
                            None => shell.relist_pr(pane, window, cx),
                        }
                    };
                    return shell.load_pr_files_then(pane, then, window, cx);
                }
                let (target, epoch) = (diff_target(&ui.model, &Target::Whole), ui.model.epoch());
                shell.forge_request::<PrFiles>(
                    Request::ForgeFiles(target),
                    move |shell, got, window, cx| {
                        let Some(ui) =
                            (shell.pr_panes.get_mut(&pane)).filter(|ui| ui.model.epoch() == epoch)
                        else {
                            return;
                        };
                        let got = got.map(|files| ui.model.whole_loaded(files));
                        shell.pr_relisted(pane, got, window, cx);
                        cx.notify();
                    },
                    window,
                    cx,
                );
            },
            window,
            cx,
        );
    }

    /// The files of the whole pull request are listed, or could not be: then the review.
    fn pr_relisted(
        &mut self,
        pane: Ulid,
        got: Result<(), String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match got {
            Ok(()) => {
                if let Some(dialog) = self.pr_submit.as_mut().filter(|d| d.pane == pane) {
                    dialog.relist = false;
                }
                self.load_pr_review(pane, window, cx);
            }
            Err(error) => {
                tracing::warn!("forge.files failed: {error}");
                self.pr_submit_heard(pane, Err(error), cx);
            }
        }
    }

    /// The review a submit or Unlock returned: everything shows it at once.
    fn apply_pr_review(
        &mut self,
        pr: &PrRef,
        review: &PrReview,
        asked: u64,
        cx: &mut Context<'_, Self>,
    ) {
        (self.prs).merge_review(pr, &review.drafts, review.state, asked);
        self.prs.review_box_mut(pr).adopt(review, asked);
        for ui in self.pr_panes.values_mut().filter(|ui| ui.model.pr == *pr) {
            if ui.model.apply_review(review.clone()) {
                cx.notify();
            }
        }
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
        if dialog.waits {
            return Some(ASKING.to_owned());
        }
        let review = self.prs.review_box(&dialog.pr);
        submit::blocked_by(
            self.prs.send_state(&dialog.pr, ui.model.review()),
            &self.prs.tally(&dialog.pr),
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
        // The one button is Retry then.
        if dialog.failed.is_some() {
            return self.ask_pr_submit_review(true, window, cx);
        }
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
        let Some(taken) = self.replies_file.take_submit(&mut self.prs, &pr) else {
            return;
        };
        let params = match taken {
            Ok(params) => {
                self.replies_written(Ok(()));
                params
            }
            Err(error) => {
                let why = format!("{}: {error}", submit::UNSAVED);
                self.replies_written(Err(error));
                if (self.pr_submit.as_ref()).is_none_or(|d| d.pr != pr) {
                    self.toast_error(why.clone(), cx);
                }
                self.prs.review_box_mut(&pr).not_sent(why);
                self.sync_pr_drafts(&pr, window, cx);
                return;
            }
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
                let mut left_over = None;
                let failed = match got {
                    // What is left over was not sent.
                    Ok(left) => {
                        let failed = match &left.message {
                            None if left.state == SendState::Draft => None,
                            message => Some(message.clone().unwrap_or_default()),
                        };
                        left_over = Some(left);
                        failed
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
                if let Some(left) = left_over {
                    shell.apply_pr_review(&pr, &left, asked, cx);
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

    /// The panes of `pr` ask for the state of the review, and the open dialog is locked until
    /// it is here; after new commits (`moved` = the head that was refused) the pull request and
    /// its files come first.
    fn reload_pr_after_submit(
        &mut self,
        pr: &PrRef,
        moved: Option<&str>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(open) = self.pr_submit.as_mut().filter(|d| d.pr == *pr) {
            open.ask();
            open.relist |= moved.is_some();
        }
        // With no daemon the reconnect asks.
        if self.connection.is_none() {
            return;
        }
        let panes: Vec<Ulid> = (self.pr_panes.iter())
            .filter(|(_, ui)| ui.model.pr == *pr)
            .map(|(pane, _)| *pane)
            .collect();
        for pane in panes {
            let Some(head) = moved else {
                self.load_pr_review(pane, window, cx);
                continue;
            };
            if let Some(ui) = self.pr_panes.get_mut(&pane) {
                ui.model.head_moved(head);
            }
            self.relist_pr(pane, window, cx);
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
        // One per pull request, also when the dialog was closed and opened again.
        if !self.prs.review_box_mut(&pr).begin_unlock() {
            return;
        }
        dialog.unlocking = true;
        dialog.ask();
        cx.notify();
        let asked = self.prs.tick();
        self.forge_request::<PrReview>(
            Request::ForgeUnlock(pr.clone()),
            move |shell, got, window, cx| {
                if let Some(dialog) = shell.pr_submit.as_mut().filter(|d| d.pr == pr) {
                    dialog.unlocking = false;
                }
                shell.prs.review_box_mut(&pr).unlocked();
                match got {
                    Ok(review) => {
                        shell.prs.review_box_mut(&pr).retry();
                        shell.apply_pr_review(&pr, &review, asked, cx);
                        shell.save_replies_now();
                        shell.sync_pr_drafts(&pr, window, cx);
                        shell.reload_pr_after_submit(&pr, None, window, cx);
                        shell.send_pr_drafts(window, cx);
                    }
                    Err(error) => {
                        tracing::warn!("forge.unlock failed: {error}");
                        if (shell.pr_submit.as_ref()).is_none_or(|d| d.pr != pr) {
                            shell.toast_error(format!("Cannot unlock the review: {error}"), cx);
                        }
                        shell.prs.review_box_mut(&pr).show_error(error);
                        // The review stays as it was; it is asked so that the lock opens.
                        shell.reload_pr_after_submit(&pr, None, window, cx);
                    }
                }
                cx.notify();
            },
            window,
            cx,
        );
    }
}
