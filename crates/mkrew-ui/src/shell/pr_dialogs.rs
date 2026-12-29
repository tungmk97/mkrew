//! The Submit dialog of a pull request review: opening it, its keys and what it shows. The
//! requests it sends are in `shell::pr_submit`, what decides them in `mkrew_ui::pr_view::submit`.

use mkrew_protocol::{SendState, Verdict};
use mkrew_ui::pr_view::draft::SENDING;
use mkrew_ui::pr_view::submit::{self, ReviewBox, SubmitDialog, Tally};

use super::pr_list::note_line;
use super::pr_pane::PrPaneUi;
use super::pr_threads::{Around, follow_caret};
use super::widgets::{DialogControl, field_frame};
use crate::*;

const PLACEHOLDER: &str = "Summary (Markdown)";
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
            if self.pr_submittable(id).is_some())
    }

    /// The pane, when its pull request is loaded and its account is still connected.
    fn pr_submittable(&self, id: Ulid) -> Option<&PrPaneUi> {
        (self.pr_panes.get(&id)).filter(|ui| {
            ui.model.detail().is_some() && !self.prs.account_gone(ui.model.pr.account_id)
        })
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
        let Some(ui) = self.pr_submittable(id) else {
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
        self.ask_pr_submit_review(true, window, cx);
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

    /// Whether the summary and the verdicts are off: while the review is asked, on its way or
    /// locked.
    fn pr_summary_off(&self, dialog: &SubmitDialog) -> bool {
        dialog.waits || (self.pr_panes.get(&dialog.pane)).is_none_or(|ui| ui.model.locked())
    }

    /// Keys of the dialog: typing edits the summary, Tab moves to the verdicts and buttons,
    /// Ctrl+Enter submits, Esc closes.
    fn pr_submit_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // A held Ctrl+Enter that opened the dialog must not go on to submit.
        if event.is_held && task_dialog::dialog_key(&event.keystroke) == Some(DialogKey::Save) {
            cx.stop_propagation();
            return;
        }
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
        let state = self.prs.send_state(&dialog.pr, daemon);
        let tally = self.prs.tally(&dialog.pr);
        let empty = ReviewBox::default();
        let review = self.prs.review_box(&dialog.pr).unwrap_or(&empty);
        let sending = review.sending();
        let off = self.pr_summary_off(dialog);
        let unknown = daemon.is_some_and(|r| r.state == SendState::Unknown) && !sending;
        let partial = state == SendState::Partial;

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
        let failed = (dialog.failed.clone()).map(|why| error_note(why, theme).into_any_element());
        content.extend(failed);

        content.push(self.pr_submit_comments(&tally, theme).into_any_element());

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
                .filter(|_| !dialog.waits)
                .and_then(|r| submit::web_drafts(r.other_drafts));
            content.extend(web.map(|web| note_line(web, None, theme).px_0().into_any_element()));
        }

        let why = self.pr_submit_blocked(dialog);
        let retry = dialog.failed.is_some();
        let hint = why
            .clone()
            .filter(|_| !sending && !retry)
            .unwrap_or_default();
        let label = if retry {
            "Retry"
        } else if unknown {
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
        } else if why.is_some() && !retry {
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
    fn pr_submit_comments(&self, tally: &Tally, theme: &Theme) -> gpui::Div {
        let count = match tally.total {
            0 => "No comments".to_owned(),
            1 => "1 comment".to_owned(),
            n => format!("{n} comments"),
        };
        let rows = tally.files.iter().map(|(path, n)| {
            div()
                .flex()
                .items_center()
                .gap(px(space::S))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(path.as_deref().unwrap_or("General comments").to_owned()),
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
            .children((tally.total > 0).then(|| {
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
    let mark = div()
        .flex_none()
        .pt(px(theme::PR_VERDICT_MARK_TOP))
        .child(glyph);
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
