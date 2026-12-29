//! The Submit dialog of a pull request review: what it shows, the requests of a submit in their
//! order, and Unlock. What blocks a submit, the summary and what runs are in
//! `mkrew_ui::pr_view::submit`.

use mkrew_protocol::{
    ForgeReviewSetParams, ForgeSubmitParams, PrDraft, PrRef, PrReview, SendState, Verdict,
};
use mkrew_ui::pr_view::draft::{DraftBox, SENDING};
use mkrew_ui::pr_view::pane::HEAD_MOVED;
use mkrew_ui::pr_view::submit::{self, Next, ReviewBox, SubmitDialog};
use serde::de::IgnoredAny;

use super::pr_list::note_line;
use super::pr_threads::{Around, follow_caret};
use super::widgets::{DialogControl, field_frame};
use crate::*;

const PLACEHOLDER: &str = "Summary (Markdown)";
const SENDING_COMMENT: &str = "A comment is being sent.";
const ASKING: &str = "Asking the host…";
const UNLOCK_QUESTION: &str = "Unlock this review?";
const UNLOCK_DETAIL: &str = "Look at the page first. Comments that arrived will be posted a \
                             second time when you submit again.";
const UNLOCK_ANSWERS: [&str; 2] = ["Unlock", "Cancel"];
const VERDICTS: [(Verdict, &str); 3] = [
    (Verdict::Comment, "pr-verdict-comment"),
    (Verdict::Approve, "pr-verdict-approve"),
    (Verdict::RequestChanges, "pr-verdict-request"),
];

impl Shell {
    /// "Submit review" in the pane with the keyboard.
    pub(crate) fn pr_submit_command(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(PaneKey::Pr(id)) = self.focused_key(window) {
            self.open_pr_submit(id, window, cx);
        }
    }

    /// Whether the pane with the keyboard can open the dialog.
    pub(crate) fn pr_submit_offered(&self, window: &Window) -> bool {
        matches!(self.focused_key(window), Some(PaneKey::Pr(id))
            if (self.pr_panes.get(&id)).is_some_and(|ui| ui.model.detail().is_some()))
    }

    /// Opens the dialog, and asks `forge.review` for the comments on the host.
    pub(super) fn open_pr_submit(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // Dialogs are drawn by the primary Space window only.
        if self.host_of(window) != self.primary_host() {
            return self.in_window(self.primary_host(), cx, move |shell, window, cx| {
                window.activate_window();
                shell.open_pr_submit(id, window, cx);
            });
        }
        let Some(ui) = (self.pr_panes.get(&id)).filter(|ui| ui.model.detail().is_some()) else {
            return;
        };
        if self.modal_open() {
            return;
        }
        let dialog = SubmitDialog::new(id, ui.model.pr.clone());
        // What an earlier visit said is old; a refused summary gets one more try.
        if !self.prs.submitting(&dialog.pr) {
            self.prs.review_box_mut(&dialog.pr).retry();
        }
        self.close_menus();
        self.pr_submit = Some(dialog);
        self.dialog_serial += 1;
        window.focus(&self.dialog_focus, cx);
        self.ask_pr_submit_review(window, cx);
        cx.notify();
    }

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

    pub(super) fn close_pr_submit(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.pr_submit.take().is_some() {
            self.send_pr_drafts(window, cx);
            self.save_replies_now();
            self.focus_pane(window, cx);
            cx.notify();
        }
    }

    /// Why nothing of the review of `pr` can be sent now.
    fn pr_submit_down(&self, pr: &PrRef) -> Option<String> {
        self.pr_write_blocked(pr).or_else(|| {
            (self.prs.drafts(pr).any(DraftBox::sending)).then(|| SENDING_COMMENT.to_owned())
        })
    }

    /// Why Submit cannot be pressed in the open dialog.
    fn pr_submit_blocked(&self, dialog: &SubmitDialog) -> Option<String> {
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
    fn press_pr_submit(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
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
    fn unlock_pr_review(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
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

    /// Whether the summary takes keys: not while the review is on its way or locked.
    fn pr_summary_off(&self, dialog: &SubmitDialog) -> bool {
        (self.pr_panes.get(&dialog.pane)).is_none_or(|ui| ui.model.locked())
    }

    /// Keys of the dialog: typing edits the summary, Tab moves to the verdicts and buttons,
    /// Ctrl+Enter submits, Esc closes.
    fn pr_submit_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.dialog_nav(event, true, window, cx, |_, _| {}) {
            return;
        }
        cx.stop_propagation();
        let Some(key) = task_dialog::dialog_key(&event.keystroke) else {
            return;
        };
        match key {
            DialogKey::Cancel => return self.close_pr_submit(window, cx),
            DialogKey::Save => return self.press_pr_submit(window, cx),
            _ => {}
        }
        // A control has the keyboard: the summary takes nothing.
        if self.dialog_control_focused(window) {
            return;
        }
        let paste = (key == DialogKey::Paste)
            .then(|| cx.read_from_clipboard().and_then(|item| item.text()))
            .flatten();
        let Some(dialog) = self.pr_submit.as_ref() else {
            return;
        };
        let off = self.pr_summary_off(dialog);
        let (pr, reveal) = (dialog.pr.clone(), Rc::clone(&dialog.reveal));
        let review = self.prs.review_box_mut(&pr);
        copy_selection(&key, review.field().input(), cx);
        if off {
            return;
        }
        review.edit(|field| {
            if let Some(text) = paste {
                field.insert(&text);
            }
            field.key(key);
        });
        reveal.set(true);
        self.pr_drafts_edited(window, cx);
        cx.notify();
    }

    pub(crate) fn render_pr_submit(
        &self,
        dialog: &SubmitDialog,
        window: &Window,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Option<gpui::AnyElement> {
        let ui = self.pr_panes.get(&dialog.pane)?;
        let limits = &ui.model.detail()?.limits;
        let daemon = ui.model.review();
        let shown = self.prs.shown_review(&dialog.pr, daemon);
        let empty = ReviewBox::default();
        let review = self.prs.review_box(&dialog.pr).unwrap_or(&empty);
        let sending = review.sending();
        let off = self.pr_summary_off(dialog);
        let unknown = daemon.is_some_and(|r| r.state == SendState::Unknown) && !sending;
        let partial = shown.state == SendState::Partial;

        let mut content: Vec<gpui::AnyElement> = Vec::new();
        // What the daemon last said of the review, then what happened in this dialog.
        let note = daemon.and_then(|r| match r.state {
            SendState::Partial => Some(submit::partial_note(r)),
            _ => r.message.clone(),
        });
        if unknown {
            content.push(dialog_text(submit::NOT_SURE, theme).into_any_element());
        }
        let note = note.filter(|_| !sending);
        // What the daemon's message already says is not said twice.
        let said =
            (review.error()).filter(|said| !note.as_ref().is_some_and(|note| note.contains(said)));
        let said = said.map(|said| error_note(said.to_owned(), theme).into_any_element());
        content.extend(note.map(|note| error_note(note, theme).into_any_element()));
        content.extend(said);

        content.push(
            self.pr_submit_comments(&shown.drafts, theme)
                .into_any_element(),
        );

        if !unknown {
            content.push(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::XS))
                    .child(overline("Summary", theme))
                    .child(self.pr_summary_field(dialog, review, off, window, theme, cx))
                    .into_any_element(),
            );
            let verdicts = VERDICTS.map(|(verdict, id)| {
                let refused = submit::refused(limits, verdict);
                let picked = review.verdict() == verdict;
                let pr = dialog.pr.clone();
                pr_verdict_row(id, verdict, picked, refused, off, theme, cx, move |shell| {
                    shell.prs.review_box_mut(&pr).set_verdict(verdict);
                })
            });
            content.push(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::XS))
                    .child(overline("Verdict", theme))
                    .children(verdicts)
                    .into_any_element(),
            );
            let web = daemon
                .filter(|_| dialog.waits.is_none())
                .and_then(|r| submit::web_drafts(r.other_drafts));
            content
                .extend(web.map(|web| note_line(web, None, theme).px(px(0.0)).into_any_element()));
        }

        let why = self.pr_submit_blocked(dialog);
        let hint = why.clone().filter(|_| !sending).unwrap_or_default();
        let label = if unknown {
            "Check and finish"
        } else if partial {
            "Retry"
        } else {
            "Submit"
        };
        let mut foot = dialog_foot(theme).child(dialog_hint(hint, theme));
        if unknown {
            foot = foot.child(if dialog.unlocking {
                disabled_button("pr-unlock", "Unlocking…", theme, false)
            } else {
                secondary_button("pr-unlock", "Unlock", theme)
                    .focusable_bordered(theme)
                    .on_click(cx.listener(|shell, _, window, cx| {
                        shell.unlock_pr_review(window, cx);
                    }))
            });
        }
        let foot = foot.child(if sending {
            disabled_button("pr-submit-send", SENDING, theme, true)
        } else if why.is_some() {
            disabled_button("pr-submit-send", label, theme, true)
        } else {
            let keys = keymap::keys_label("secondary-enter");
            primary_button("pr-submit-send", label, Some(keys), theme)
                .focus_stop_filled(theme)
                .on_click(cx.listener(|shell, _, window, cx| shell.press_pr_submit(window, cx)))
        });

        let body = dialog_body().child(
            div()
                .id("pr-submit-body")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(space::L))
                .text_size(font_size::BODY)
                .text_color(rgb(theme.text))
                .children(content),
        );
        let panel =
            dialog_frame(
                floating_panel("pr-submit-dialog", theme)
                    .w(px(theme::DIALOG_WIDTH))
                    .max_h_full()
                    .dialog_root(
                        &self.dialog_focus,
                        !off,
                        cx.listener(Self::dialog_guard),
                        cx.listener(Self::pr_submit_key_down),
                    )
                    .relative()
                    .child(self.typing(&self.dialog_focus, Self::pr_submit_key_down, cx)),
                DialogHead {
                    wrap: false,
                    icon: Icon::GitPullRequest,
                    tone: DialogTone::Normal,
                    title: "Submit review".into(),
                    sub: Some(self.pr_title(dialog.pane).to_owned().into()),
                },
                Some(dialog_close("pr-submit-close", theme).on_click(
                    cx.listener(|shell, _, window, cx| shell.close_pr_submit(window, cx)),
                )),
                Some(body),
                Some(foot),
                theme,
            );
        Some(Self::modal_shade("pr-submit-shade", panel, cx))
    }

    /// The number of comments, and the files they are on.
    fn pr_submit_comments(&self, drafts: &[PrDraft], theme: &Theme) -> gpui::Div {
        let count = match drafts.len() {
            0 => "No comments".to_owned(),
            1 => "1 comment".to_owned(),
            n => format!("{n} comments"),
        };
        let rows = submit::files(drafts.iter()).into_iter().map(|(path, n)| {
            div()
                .flex()
                .items_center()
                .gap(px(space::S))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(path.unwrap_or("General comments").to_owned()),
                )
                .child(
                    div()
                        .flex_none()
                        .text_color(rgb(theme.text_muted))
                        .child(n.to_string()),
                )
        });
        div()
            .flex()
            .flex_col()
            .gap(px(space::XS))
            .child(overline(&count, theme))
            .children((!drafts.is_empty()).then(|| {
                div()
                    .id("pr-submit-files")
                    .max_h(px(theme::PR_SUBMIT_FILES_HEIGHT))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(space::XS))
                    .children(rows)
            }))
    }

    /// The summary: many lines, it grows to a height and then scrolls.
    fn pr_summary_field(
        &self,
        dialog: &SubmitDialog,
        review: &ReviewBox,
        off: bool,
        window: &Window,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let focused = self.dialog_focus.is_focused(window) && !off;
        let input = review.field().input();
        let (shown, layout) = caret_text(
            input.as_str(),
            input.cursor(),
            input.selection(),
            PLACEHOLDER,
            focused,
            theme,
        );
        let follow = follow_caret(
            Rc::clone(&dialog.reveal),
            Around::Column(dialog.scroll.clone()),
            layout.clone(),
            input.cursor(),
        );
        let focus = self.dialog_focus.clone();
        let pr = dialog.pr.clone();
        let reveal = Rc::clone(&dialog.reveal);
        let text = div()
            .id("pr-summary-text")
            .min_h(px(theme::PR_SUMMARY_HEIGHT))
            .max_h(px(theme::PR_SUMMARY_MAX_HEIGHT))
            .overflow_y_scroll()
            .track_scroll(&dialog.scroll)
            .child(shown)
            .child(follow);
        caret_mouse(
            field_frame("pr-summary", focused, theme).child(text),
            &cx.entity(),
            layout,
            move |shell: &mut Shell, caret| {
                let review = shell.prs.review_box_mut(&pr);
                review.edit(|field| field.click(caret.at, caret.extend, caret.clicks));
                reveal.set(true);
            },
        )
        .when(off, |el| el.opacity(opacity::DISABLED))
        .on_click(cx.listener(move |_, _, window, cx| {
            window.focus(&focus, cx);
            cx.notify();
        }))
    }
}

/// One verdict: its mark and name, and under it why the host does not allow it.
#[allow(clippy::too_many_arguments)]
fn pr_verdict_row(
    id: &'static str,
    verdict: Verdict,
    picked: bool,
    refused: Option<&str>,
    off: bool,
    theme: &Theme,
    cx: &mut Context<'_, Shell>,
    pick: impl Fn(&mut Shell) + 'static,
) -> gpui::AnyElement {
    let dead = refused.is_some() || off;
    let mark = if picked {
        (Icon::CircleCheck, theme.accent_text)
    } else {
        (Icon::Circle, theme.text_muted)
    };
    let text = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(
            div()
                .when(dead, |el| el.text_color(rgb(theme.text_disabled)))
                .child(submit::verb(verdict)),
        )
        .children(refused.map(|why| meta_line(theme, why.to_owned().into())));
    let glyph = icon_svg(
        mark.0,
        theme::ICON_SIZE_SMALL,
        if dead { theme.text_disabled } else { mark.1 },
    );
    let mark = div().flex_none().pt(px(space::XS / 2.0)).child(glyph);
    // A dead row has no hover and takes no press; its reason stays readable.
    if dead {
        return div()
            .flex()
            .items_start()
            .gap(px(space::S))
            .px(px(space::M))
            .py(px(space::XS))
            .child(mark)
            .child(text)
            .into_any_element();
    }
    list_row(id, picked, theme)
        .items_start()
        .child(mark)
        .child(text)
        .focus_stop(theme)
        .on_click(cx.listener(move |shell, _, window, cx| {
            pick(shell);
            shell.pr_drafts_edited(window, cx);
            cx.notify();
        }))
        .into_any_element()
}
