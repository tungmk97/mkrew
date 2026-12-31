//! The dialogs of a pull request: Submit (opening it, its keys and what it shows) and what
//! Merge shows. The requests are in `shell::pr_submit` and `shell::pr_merge`, what decides them
//! in `mkrew_ui::pr_view::submit`.

use mkrew_protocol::{MergeMethod, SendState, Verdict};
use mkrew_ui::pr_view::draft::SENDING;
use mkrew_ui::pr_view::number;
use mkrew_ui::pr_view::submit::{self, MergeDialog, ReviewBox, SubmitDialog, Tally};

use super::pr_list::note_line;
use super::pr_merge::MERGING;
use super::pr_threads::{Around, follow_caret};
use super::widgets::{DialogControl, field_frame};
use crate::*;

const PLACEHOLDER: &str = "Summary (Markdown)";
const PLACEHOLDER_NEEDED: &str = "Summary (Markdown, required)";
const VERDICTS: [(Verdict, &str); 3] = [
    (Verdict::Comment, "pr-verdict-comment"),
    (Verdict::Approve, "pr-verdict-approve"),
    (Verdict::RequestChanges, "pr-verdict-request"),
];

impl Shell {
    /// "Submit review" in the pane with the keyboard.
    pub(crate) fn pr_submit_command(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(PaneKey::Pr(id)) = self.focused_key(window) {
            match self.pr_submit_off(id) {
                Some(why) => self.toast_info(why, cx),
                None => self.open_pr_submit(id, window, cx),
            }
        }
    }

    /// Unlock of the palette: the dialog opens and asks, as its Unlock button does.
    pub(super) fn unlock_pr_of_pane(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.pr_loaded(id) else {
            return;
        };
        if self.prs.send_state(&ui.model.pr, ui.model.review()) != SendState::Unknown {
            return self.toast_info("There is no review to unlock.", cx);
        }
        // Dialogs are drawn by the primary Space window only.
        if self.host_of(window) != self.primary_host() {
            return self.in_window(self.primary_host(), cx, move |shell, window, cx| {
                window.activate_window();
                shell.unlock_pr_of_pane(id, window, cx);
            });
        }
        self.open_pr_submit(id, window, cx);
        if self.pr_submit.as_ref().is_some_and(|d| d.pane == id) {
            self.unlock_pr_review(window, cx);
        }
    }

    /// Why there is nothing to open the dialog for: a merged or closed pull request takes no
    /// review. A summary that was typed, or a review the daemon is not sure of, stays readable.
    pub(super) fn pr_submit_off(&self, id: Ulid) -> Option<String> {
        let ui = self.pr_panes.get(&id)?;
        let pr = &ui.model.pr;
        let typed = (self.prs.review_box(pr)).is_some_and(|r| !r.text().trim().is_empty());
        let unknown = self.prs.send_state(pr, ui.model.review()) != SendState::Draft;
        self.pr_over(pr).filter(|_| !typed && !unknown)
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
        let Some(ui) = self.pr_loaded(id) else {
            return;
        };
        if self.modal_open() || self.pr_submit_off(id).is_some() {
            return;
        }
        let mut dialog = SubmitDialog::new(id, ui.model.pr.clone());
        // An Unlock of an earlier visit may still run.
        dialog.unlocking = (self.prs.review_box(&dialog.pr)).is_some_and(ReviewBox::unlocking);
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
        let locked = (self.pr_panes.get(&dialog.pane)).is_none_or(|ui| ui.model.locked());
        dialog.summary_off(locked)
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
                let label = submit::verb(verdict);
                pr_choice_row(
                    id,
                    label,
                    picked,
                    refused,
                    off,
                    theme,
                    cx,
                    move |shell, window, cx| {
                        shell.prs.review_box_mut(&pr).set_verdict(verdict);
                        shell.pr_drafts_edited(window, cx);
                    },
                )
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
            .filter(|_| !sending && (!retry || self.connection.is_none()))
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
        // Nobody can be asked about the review of a removed account.
        if unknown && !self.prs.account_gone(dialog.pr.account_id) {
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
        } else if why.is_some() && (!retry || self.connection.is_none()) {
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

    pub(crate) fn render_pr_merge(
        &self,
        id: Ulid,
        dialog: &MergeDialog,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Option<gpui::AnyElement> {
        let ui = self.pr_panes.get(&id)?;
        let summary = &ui.model.detail()?.summary;
        // Drawn also when the account was removed: an open dialog has the keyboard.
        let kind = self.pr_kind(id);
        let sending = dialog.sending();

        let mut content: Vec<gpui::AnyElement> = Vec::new();
        let branches = format!("{} → {}", summary.source_branch, summary.target_branch);
        content.push(
            div()
                .flex()
                .flex_col()
                .gap(px(space::XS))
                .child(div().line_clamp(3).child(summary.title.clone()))
                .child(meta_line(theme, branches.into()))
                .into_any_element(),
        );
        let method = div()
            .flex()
            .flex_col()
            .gap(px(space::XS))
            .child(overline("Method", theme));
        // One way only: said, so that a squash is no surprise.
        let method = if dialog.methods.len() > 1 {
            method.children(dialog.methods.iter().map(|&method| {
                let name = match method {
                    MergeMethod::Merge => "pr-merge-commit",
                    MergeMethod::Squash => "pr-merge-squash",
                    MergeMethod::Rebase => "pr-merge-rebase",
                };
                let picked = dialog.method == method;
                pr_choice_row(
                    name,
                    submit::method_name(method, kind),
                    picked,
                    None,
                    sending,
                    theme,
                    cx,
                    move |shell, _, _| {
                        if let Some((_, dialog)) = shell.pr_merge.as_mut() {
                            dialog.method = method;
                        }
                    },
                )
            }))
        } else {
            method.child(submit::method_name(dialog.method, kind))
        };
        content.push(method.into_any_element());
        let branch = list_row("pr-merge-delete", false, theme)
            .child(check_box(
                "pr-merge-delete-box",
                dialog.delete_branch,
                theme,
            ))
            .child(div().flex_1().child("Delete the source branch"));
        content.push(if sending {
            branch.opacity(opacity::DISABLED).into_any_element()
        } else {
            branch
                .focus_stop(theme)
                .on_click(cx.listener(|shell, _, _, cx| {
                    if let Some((_, dialog)) = shell.pr_merge.as_mut() {
                        dialog.delete_branch = !dialog.delete_branch;
                        cx.notify();
                    }
                }))
                .into_any_element()
        });
        let warning = dialog.warning(&self.prs, &ui.model.pr, ui.model.review());
        content.extend(warning.map(|text| note_line(text, None, theme).px_0().into_any_element()));
        let error = dialog.error.clone();
        content.extend(error.map(|error| error_note(error, theme).into_any_element()));

        let why = self.pr_merge_dialog_blocked(id, dialog);
        let hint = why.clone().filter(|_| !sending).unwrap_or_default();
        let foot = dialog_foot(theme)
            .child(dialog_hint(hint, theme))
            .child(
                secondary_button("pr-merge-cancel", "Cancel", theme)
                    .focusable_bordered(theme)
                    .on_click(cx.listener(|shell, _, window, cx| shell.close_pr_merge(window, cx))),
            )
            .child(if sending {
                disabled_button("pr-merge-send", MERGING, theme, true)
            } else if why.is_some() {
                disabled_button("pr-merge-send", "Merge", theme, true)
            } else {
                let press = cx.listener(|shell: &mut Shell, _: &gpui::ClickEvent, window, cx| {
                    shell.press_pr_merge(window, cx);
                });
                // It throws a branch away only then.
                if dialog.delete_branch {
                    danger_button("pr-merge-send", "Merge", theme)
                        .min_w(px(theme::DIALOG_BUTTON_MIN_WIDTH))
                        .justify_center()
                        .focusable_bordered(theme)
                        .on_click(press)
                } else {
                    primary_button("pr-merge-send", "Merge", None, theme)
                        .focus_stop_filled(theme)
                        .on_click(press)
                }
            });

        let body = dialog_body().child(
            div()
                .id("pr-merge-body")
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
        let title = format!("Merge {}", number(kind, summary.pr.number));
        let panel = dialog_frame(
            floating_panel("pr-merge-dialog", theme)
                .w(px(theme::DIALOG_WIDTH))
                .max_h_full()
                .dialog_root(
                    &self.dialog_focus,
                    false,
                    cx.listener(Self::dialog_guard),
                    cx.listener(Self::pr_merge_key_down),
                ),
            DialogHead {
                wrap: false,
                icon: Icon::GitMerge,
                tone: DialogTone::Normal,
                title: title.into(),
                sub: None,
            },
            Some(
                dialog_close("pr-merge-close", theme)
                    .on_click(cx.listener(|shell, _, window, cx| shell.close_pr_merge(window, cx))),
            ),
            Some(body),
            Some(foot),
            theme,
        );
        Some(Self::modal_shade("pr-merge-shade", panel, cx))
    }

    /// Tab moves between the choices and buttons, Esc closes. No key of the dialog itself
    /// merges: that is a press on the button.
    fn pr_merge_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.dialog_nav(event, true, window, cx, |_, _| {}) {
            return;
        }
        cx.stop_propagation();
        if task_dialog::dialog_key(&event.keystroke) == Some(DialogKey::Cancel) {
            self.close_pr_merge(window, cx);
        }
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
            match self.pr_submit_blocked(dialog) {
                Some(why) if why == submit::SUMMARY_NEEDED => PLACEHOLDER_NEEDED,
                _ => PLACEHOLDER,
            },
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

/// One choice of a group: its mark and name, and under it why it cannot be picked.
#[allow(clippy::too_many_arguments)]
fn pr_choice_row(
    id: &'static str,
    label: &'static str,
    picked: bool,
    refused: Option<&str>,
    off: bool,
    theme: &Theme,
    cx: &mut Context<'_, Shell>,
    pick: impl Fn(&mut Shell, &mut Window, &mut Context<'_, Shell>) + 'static,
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
                .child(label),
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
            pick(shell, window, cx);
            cx.notify();
        }))
        .into_any_element()
}
