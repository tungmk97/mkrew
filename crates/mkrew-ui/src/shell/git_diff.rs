//! Git diff rendering: the toolbar, unified and split rows (wrapped or not), hunk headers and
//! the bar under picked lines.

use std::ops::Range;

use mkrew_protocol::DiffSide;

use super::widgets::DialogControl;
use crate::*;

impl Shell {
    /// The selected file's diff: the toolbar (file nav, status, path, counts, layout, actions),
    /// then the diff (or why it is not shown), with the comment margin on its right.
    pub(crate) fn render_git_diff(
        &self,
        project_id: Ulid,
        view: &GitView,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        // The pane's frame rounds and spaces it: the card is the pane's whole content.
        let panel = div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(rgb(theme.surface));
        let Some(selected) = view.selected.clone() else {
            let history = view.history.as_ref();
            let (sentence, detail) = match history.map(|history| &history.detail) {
                Some(git_history::Detail::Loading) => ("Loading this commit's files…", None),
                Some(git_history::Detail::Loaded(_)) => ("This commit changed no files.", None),
                Some(git_history::Detail::Failed(error)) => {
                    ("Cannot list this commit's files.", Some(error.clone()))
                }
                Some(git_history::Detail::None) => (
                    "Select a commit to see its files.",
                    Some("Use ↑ ↓ (or j k) to move between commits.".to_owned()),
                ),
                None => {
                    // Nothing changed shows "Nothing to commit.", not a closed pane.
                    let (sentence, detail) = view.no_file().message(view.section());
                    let failed = match &view.status {
                        git_view::Status::Failed(error) => Some(error.clone()),
                        _ => None,
                    };
                    (sentence, failed.or_else(|| detail.map(str::to_owned)))
                }
            };
            let retry = history
                .filter(|history| matches!(history.detail, git_history::Detail::Failed(_)))
                .and_then(|history| history.selected.clone());
            return panel
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .px(px(space::M))
                        .py(px(space::XS))
                        .child(self.git_diff_close(project_id, theme, cx)),
                )
                .child(
                    message(theme, None, sentence.into(), detail.map(Into::into))
                        .flex_1()
                        .children(retry.map(|hash| {
                            button("git-show-retry", "Retry", theme, true).on_click(cx.listener(
                                move |shell, _, window, cx| {
                                    shell.select_git_commit(project_id, hash.clone(), window, cx);
                                },
                            ))
                        })),
                );
        };
        let toolbar = self.git_diff_toolbar(project_id, view, &selected, theme, cx);
        let body = match &view.diff {
            git_view::Diff::None | git_view::Diff::Loading => {
                message(theme, None, "Loading…".into(), None)
                    .flex_1()
                    .into_any_element()
            }
            git_view::Diff::Failed(error) => message(
                theme,
                None,
                "Cannot show this diff.".into(),
                Some(error.clone().into()),
            )
            .flex_1()
            .child(
                button("git-diff-retry", "Retry", theme, true).on_click(cx.listener(
                    move |shell, _, window, cx| {
                        let diff = shell.git_view(project_id).select(selected.clone());
                        let requests = git_view::Requests {
                            diff,
                            ..git_view::Requests::default()
                        };
                        shell.git_requests(project_id, requests, window, cx);
                    },
                )),
            )
            .into_any_element(),
            git_view::Diff::Shown(_) if view.diff_collapsed() => message(
                theme,
                None,
                "Marked as viewed.".into(),
                Some("Its diff has not changed since you marked it.".into()),
            )
            .flex_1()
            .child(
                button("git-viewed-show", "Show diff", theme, true).on_click(cx.listener(
                    move |shell, _, _, cx| {
                        shell.git_view(project_id).unfold();
                        cx.notify();
                    },
                )),
            )
            .into_any_element(),
            git_view::Diff::Shown(shown) if shown.diff.binary || shown.diff.too_large => {
                let sentence = if shown.diff.binary {
                    "This is a binary file."
                } else {
                    "This diff is too large to show here."
                };
                message(
                    theme,
                    None,
                    sentence.into(),
                    Some("Open it in Zed instead.".into()),
                )
                .flex_1()
                .child(self.zed_button("git-zed-notice", true, project_id, theme, cx))
                .into_any_element()
            }
            git_view::Diff::Shown(shown) if shown.rows.is_empty() => message(
                theme,
                None,
                "No line changes to show.".into(),
                Some("Only the file's mode or name changed.".into()),
            )
            .flex_1()
            .into_any_element(),
            git_view::Diff::Shown(shown) => {
                self.git_diff_lines(project_id, view, shown, theme, window, cx)
            }
        };
        panel
            .child(toolbar)
            .children(view.zed_error.clone().map(|error| {
                div()
                    .px(px(space::L))
                    .py(px(space::S))
                    .child(error_note(error, theme))
            }))
            .children(view.stage_error.clone().map(|error| {
                div()
                    .px(px(space::L))
                    .py(px(space::S))
                    .child(error_note(format!("Staging failed: {error}"), theme))
            }))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    // Thread cards never touch the tinted diff rows.
                    .gap(px(space::M))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .flex()
                            .flex_col()
                            .child(body),
                    )
                    .children(view.comments_shown().then(|| {
                        self.render_comments(project_id, &view.comments, theme, window, cx)
                    })),
            )
    }

    /// [Unified | Split] and the Wrap toggle of a diff toolbar, with the keys of `commands` in
    /// their tooltips. A click on a mode gives `refocus` the keyboard; without one the controls
    /// are Tab stops themselves.
    pub(crate) fn diff_layout_toggles(
        &self,
        [mode_id, wrap_id]: [&'static str; 2],
        [mode_command, wrap_command]: [Command; 2],
        refocus: Option<FocusHandle>,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let wrap = self.diff_wrap;
        let mode_keys = SharedString::from(self.keymap.label(mode_command));
        let tab_stops = refocus.is_none();
        let mode = |index: usize, target: DiffMode, label: &'static str| {
            let refocus = refocus.clone();
            segment((mode_id, index), self.diff_mode == target, theme)
                .tooltip(tooltip(
                    theme,
                    "Unified (one column) or Split (old | new) diff",
                    mode_keys.clone(),
                ))
                .when(tab_stops, |el| el.focusable_bordered(theme))
                .when(self.diff_mode != target, |el| {
                    el.on_click(cx.listener(move |shell, _, window, cx| {
                        if let Some(focus) = &refocus {
                            window.focus(focus, cx);
                        }
                        shell.set_diff_mode(target, cx);
                    }))
                })
                .child(label)
        };
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::S))
            .child(
                segmented(theme)
                    .child(mode(0, DiffMode::Unified, "Unified"))
                    .child(mode(1, DiffMode::Split, "Split")),
            )
            // A toggle: lit (the segmented control's selected fill) while lines wrap.
            .child(
                {
                    let button = button_frame(wrap_id, "Wrap").text_color(rgb(theme.text_muted));
                    if wrap {
                        // Lit: the hover keeps the fill, one step lighter.
                        button
                            .bg(rgb(theme.selected))
                            .text_color(rgb(theme.text))
                            .pressable_on(Look::Icon, theme.selected, theme)
                    } else {
                        button.pressable(Look::Icon, true, theme)
                    }
                }
                .tooltip(tooltip(
                    theme,
                    if wrap {
                        "Long lines wrap (click to cut them at the edge)"
                    } else {
                        "Long lines are cut at the edge (click to wrap them)"
                    },
                    self.keymap.label(wrap_command),
                ))
                .when(tab_stops, |el| el.focus_stop(theme))
                .on_click(cx.listener(move |shell, _, _, cx| {
                    shell.set_diff_wrap(!wrap, cx);
                })),
            )
    }

    /// "Open in Zed" for the selected file (a failure shows under the toolbar).
    fn zed_button(
        &self,
        id: &'static str,
        primary: bool,
        project_id: Ulid,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        button(
            id,
            icon_text(Icon::ExternalLink, "Open in Zed", button_fg(theme, primary)),
            theme,
            primary,
        )
        .flex_none()
        .tooltip(tooltip(
            theme,
            "Open this file in Zed",
            self.keymap.label(Command::OpenInZed),
        ))
        .on_click(cx.listener(move |shell, _, _, cx| {
            shell.open_git_file_in_zed(project_id, cx);
        }))
    }

    /// The diff toolbar (wraps when narrow): previous / next file with "1 / 6", `folder / name`,
    /// +/− counts and the current hunk; then [Unified | Split], Wrap, Viewed, Open in Zed,
    /// Discard, Stage file, "⋯" (comment, send to agent) and × (close the diff).
    fn git_diff_toolbar(
        &self,
        project_id: Ulid,
        view: &GitView,
        selected: &git_view::Target,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let shown = match &view.diff {
            git_view::Diff::Shown(shown) => Some(&**shown),
            _ => None,
        };
        let position = view.file_position();
        let nav = |id: &'static str, glyph: Icon, tip: &'static str, keys, key| {
            icon_button(id, glyph, theme)
                .tooltip(tooltip(theme, tip, keys))
                .on_click(cx.listener(move |shell, _, window, cx| {
                    window.focus(&shell.git_focus, cx);
                    shell.git_key(key, window, cx);
                }))
        };
        let file_nav = div()
            .flex_none()
            .flex()
            .items_center()
            .child(nav(
                "git-file-previous",
                Icon::ChevronLeft,
                "Previous file",
                "↑ / k",
                git_view::Key::Up,
            ))
            .child(nav(
                "git-file-next",
                Icon::ChevronRight,
                "Next file",
                "↓ / j",
                git_view::Key::Down,
            ))
            .children(position.map(|(at, count, _)| {
                div()
                    .pl(px(space::XS))
                    .text_size(font_size::META)
                    .text_color(rgb(theme.text_subtle))
                    .child(format!("{at} / {count}"))
            }));
        let (folder, name) = match selected.path.rsplit_once('/') {
            Some((folder, name)) => (Some(folder), name),
            None => (None, selected.path.as_str()),
        };
        // The file's status chip, like its row in the list.
        let badge = position.map(|(_, _, kind)| {
            status_chip("git-diff-status", git_view::change_chip(kind, theme), theme)
        });
        let path = div()
            .id("git-diff-path")
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(space::XS))
            .text_size(font_size::BODY)
            .tooltip(tooltip(theme, &selected.path, ""))
            .children(folder.map(|folder| {
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(rgb(theme.text_subtle))
                    .child(format!("{} /", folder.replace('/', " / ")))
            }))
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight(weight::SEMIBOLD))
                    .text_color(rgb(theme.text))
                    .child(name.to_owned()),
            );
        let renamed = shown
            .and_then(|shown| shown.diff.old_path.clone())
            .map(|old| meta_line(theme, format!("from {old}").into()).flex_none());
        let counts = shown
            .filter(|shown| !shown.diff.binary)
            .map(|shown| change_counts(shown.diff.added, shown.diff.removed, theme));
        // A collapsed diff has no hunks, layout or comment actions to offer.
        let collapsed = view.diff_collapsed();
        let hunk_label = shown.filter(|_| !collapsed).and_then(|shown| {
            let count = shown.diff.hunks.len();
            let label = match view.hunk {
                Some(hunk) => format!("Hunk {} of {count}", hunk + 1),
                None if count > 1 => format!("{count} hunks"),
                None => return None,
            };
            let keys = format!(
                "{} / {}",
                self.keymap.label(Command::GitNextHunk),
                self.keymap.label(Command::GitPreviousHunk)
            );
            Some(
                div()
                    .id("git-hunks")
                    .flex_none()
                    .text_size(font_size::META)
                    .text_color(rgb(theme.text_subtle))
                    .tooltip(tooltip(theme, "Next / previous hunk", keys))
                    .child(label),
            )
        });
        // Unified | Split and Wrap (global, remembered): only for a diff with lines to lay out.
        let has_lines = !collapsed
            && shown.is_some_and(|shown| {
                !shown.diff.binary && !shown.diff.too_large && !shown.rows.is_empty()
            });
        let layout = has_lines.then(|| {
            let keys = [Command::GitToggleDiffMode, Command::GitToggleWrap];
            self.diff_layout_toggles(
                ["git-diff-mode", "git-diff-wrap"],
                keys,
                Some(self.git_focus.clone()),
                theme,
                cx,
            )
        });
        let discard = view.discard(selected).map(|_| {
            let target = selected.clone();
            danger_button(
                "git-discard",
                icon_text(Icon::Undo2, "Discard", theme.danger_text),
                theme,
            )
            .flex_none()
            .tooltip(tooltip(
                theme,
                "Discard this file's changes (asks first)",
                self.keymap.label(Command::GitDiscard),
            ))
            .on_click(cx.listener(move |shell, _, window, cx| {
                shell.open_git_discard(project_id, target.clone(), window, cx);
            }))
        });
        let stage = view.file_change(selected).map(|change| {
            let (label, tip, command) = match change.stage {
                git_view::Stage::Stage => ("Stage file", "Stage the whole file", Command::GitStage),
                git_view::Stage::Unstage => (
                    "Unstage file",
                    "Unstage the whole file",
                    Command::GitUnstage,
                ),
            };
            button("git-stage-file", label, theme, true)
                .flex_none()
                .tooltip(tooltip(theme, tip, self.keymap.label(command)))
                .on_click(cx.listener(move |shell, _, window, cx| {
                    window.focus(&shell.git_focus, cx);
                    shell.stage_git(project_id, change.clone(), window, cx);
                }))
        });
        let viewed = (selected.group != git_view::Group::Commit).then(|| {
            let on = view.viewed.contains(selected.group, &selected.path);
            let target = selected.clone();
            quiet_button(
                "git-viewed",
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::XS))
                    .child(check_box(
                        SharedString::from(format!("git-viewed-box-{}", target.path)),
                        on,
                        theme,
                    ))
                    .child("Viewed"),
                theme,
            )
            .flex_none()
            .tooltip(tooltip(
                theme,
                if on {
                    "Mark as not viewed"
                } else {
                    "Mark as viewed: its diff collapses until it changes, and the next file opens"
                },
                self.keymap.label(Command::GitToggleViewed),
            ))
            .on_click(cx.listener(move |shell, _, window, cx| {
                window.focus(&shell.git_focus, cx);
                shell.toggle_git_viewed(project_id, target.clone(), window, cx);
            }))
        });
        div()
            .flex_none()
            .min_h(theme::rems_px(theme::GIT_DIFF_TOOLBAR_HEIGHT))
            .flex()
            .flex_wrap()
            .items_center()
            .gap_x(px(space::S))
            .gap_y(px(space::XS))
            .px(px(space::M))
            .py(px(space::XS))
            .border_b(px(theme::BORDER_WIDTH))
            .border_color(rgb(theme.divider))
            .child(file_nav)
            .children(badge)
            .child(path)
            .children(renamed)
            .children(counts)
            .children(hunk_label)
            .child(div().flex_1())
            .children(layout)
            .children(viewed)
            .child(self.zed_button("git-zed", false, project_id, theme, cx))
            .children(discard)
            .children(stage)
            // No comments on a past commit's lines: no "⋯" (all comment actions) in the History.
            .when(view.can_comment() && !collapsed, |el| {
                el.child(self.git_diff_more(project_id, view, theme, cx))
            })
            .child(self.git_diff_close(project_id, theme, cx))
    }

    /// "×": the diff closes (also `Esc`).
    fn git_diff_close(
        &self,
        project_id: Ulid,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> impl IntoElement {
        icon_button("git-diff-close", Icon::X, theme)
            .tooltip(tooltip(theme, "Close diff", "Esc"))
            .on_click(cx.listener(move |shell, _, window, cx| {
                shell.close_git_diff(project_id, window, cx);
            }))
    }

    /// "⋯": Comment on the selected lines and Send to agent (both also on the bar under picked
    /// lines and on their shortcuts).
    fn git_diff_more(
        &self,
        project_id: Ulid,
        view: &GitView,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let open = self.git_menu == Some(GitMenu::More);
        div()
            .flex_none()
            .child(
                icon_button("git-diff-more", Icon::Ellipsis, theme)
                    .tooltip(tooltip(theme, "More actions", ""))
                    // An open menu already closed on this mouse down (outside it): the click
                    // reopens it.
                    .on_click(cx.listener(|shell, _, window, cx| {
                        shell.open_git_menu(GitMenu::More, window, cx);
                    })),
            )
            .when(open, |el| {
                el.child(render_menu(
                    self.menu_state(),
                    "git-diff-more-panel",
                    self.git_more_rows(project_id, view),
                    None,
                    Place::Dropdown,
                    theme,
                    cx,
                ))
            })
    }

    /// The diff toolbar's "⋯": comment on the picked lines, send the open comments. A row that
    /// cannot act now is greyed with its reason in the label.
    pub(crate) fn git_more_rows(&self, project_id: Ulid, view: &GitView) -> Rows {
        let can_comment =
            matches!(view.diff, git_view::Diff::Shown(_)) && view.comments.selection.is_some();
        let sendable = match &view.comments.list {
            comments::List::Loaded(list) => {
                doc_dialog::sendable(list, view.comments.selection).len()
            }
            _ => 0,
        };
        let send_label = match sendable {
            0 => "Send to agent (no open comments)".to_owned(),
            1 => "Send 1 open comment to agent…".to_owned(),
            n => format!("Send {n} open comments to agent…"),
        };
        vec![
            MenuItem::new(
                if can_comment {
                    "Comment on selected lines"
                } else {
                    "Comment (select lines first)"
                },
                act(move |shell, window, cx| {
                    shell.start_comment(project_id, CommentContext::Diff, window, cx);
                }),
            )
            .keys(self.keymap.label(Command::AddComment))
            .enabled(can_comment)
            .row(),
            MenuItem::new(
                send_label,
                act(move |shell, window, cx| {
                    shell.open_send_dialog(project_id, CommentContext::Diff, window, cx);
                }),
            )
            .keys(self.keymap.label(Command::SendComments))
            .enabled(sendable > 0)
            .row(),
        ]
    }

    /// The diff rows of `shown` in a variable-height list (wrapped lines are taller): reset for
    /// another diff or mode, remeasured when Wrap or the picked lines change, scrolled to the
    /// row asked for by [`Self::scroll_diff_to`]. With Wrap off the rows keep their longest
    /// line's width and the list scrolls sideways.
    fn git_diff_lines(
        &self,
        project_id: Ulid,
        view: &GitView,
        shown: &Rc<git_view::Shown>,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let Some(state) = self.diff_views.get(&project_id) else {
            return message(theme, None, "Loading…".into(), None)
                .flex_1()
                .into_any_element();
        };
        let mode = self.diff_mode;
        let wrap = self.diff_wrap;
        let picked = view.comments.selection;
        let can_comment = view.can_comment();
        state.sync(shown, mode, wrap, picked);
        let shown = Rc::clone(shown);
        let current = view.hunk;
        // Hunk headers get a stage / unstage action when the file can go by hunk.
        let hunk_stage = view.hunk_change(0).map(|change| change.stage);
        let row_theme = theme.clone();
        let stage_keys = hunk_stage
            .map(|stage| match stage {
                git_view::Stage::Stage => self.keymap.label(Command::GitStage),
                git_view::Stage::Unstage => self.keymap.label(Command::GitUnstage),
            })
            .unwrap_or_default();
        let discard_keys = view
            .hunks_discardable()
            .then(|| self.keymap.label(Command::GitDiscard));
        let width = (!wrap).then(|| unwrapped_width(&shown, mode, theme, window));
        let list = list(
            state.list.clone(),
            cx.processor(move |shell, index: usize, _, cx| {
                let theme = &row_theme;
                let pickable =
                    |el: gpui::Div, number: Option<u32>, cx: &mut Context<'_, Shell>| match number
                        .filter(|_| can_comment)
                    {
                        Some(number) => {
                            pick_on_click(el, project_id, number, picked, theme.border, cx)
                        }
                        None => el,
                    };
                let span = |at: usize, cx: &mut Context<'_, Shell>| {
                    span_row(
                        &shown,
                        at,
                        current,
                        hunk_stage,
                        &stage_keys,
                        discard_keys.as_deref(),
                        project_id,
                        theme,
                        cx,
                    )
                };
                let (row, new_number) = match mode {
                    DiffMode::Unified => match shown.rows.get(index) {
                        Some(git_view::DiffRow::Line(line)) => {
                            let on = is_picked(line.new_line, picked);
                            let row = unified_line(&shown, index, line, on, wrap, theme);
                            (pickable(row, line.new_line, cx), line.new_line)
                        }
                        Some(_) => (span(index, cx), None),
                        None => return div().into_any_element(),
                    },
                    DiffMode::Split => match shown.split.get(index) {
                        Some(git_view::SplitRow::Span(at)) => (span(*at, cx), None),
                        // Only the new (right) half is pickable: comments anchor on new-side
                        // lines.
                        Some(row) => {
                            let mut new_number = None;
                            let on = |side, line: &mkrew_protocol::DiffLine| {
                                side == DiffSide::New && is_picked(line.new_line, picked)
                            };
                            let half = |half, side, line: Option<&mkrew_protocol::DiffLine>| {
                                if side == DiffSide::Old {
                                    return half;
                                }
                                new_number = line.and_then(|line| line.new_line);
                                pickable(half, new_number, cx)
                            };
                            let row = git_split_row(&shown, row, on, wrap, theme, half);
                            (row, new_number)
                        }
                        None => return div().into_any_element(),
                    },
                };
                // The bar sits under the last picked line.
                match picked.filter(|picked| can_comment && new_number == Some(picked.end)) {
                    Some(picked) => div()
                        .flex()
                        .flex_col()
                        .child(row)
                        .child(shell.git_pick_bar(project_id, picked, theme, cx))
                        .into_any_element(),
                    None => row.into_any_element(),
                }
            }),
        )
        .pb(px(space::L));
        match width {
            None => list.flex_1().min_h_0().into_any_element(),
            Some(width) => div()
                .id("git-diff-sideways")
                .flex_1()
                .min_h_0()
                .overflow_x_scroll()
                .child(list.h_full().min_w_full().w(width))
                .into_any_element(),
        }
    }

    /// The bar under picked lines: "Line 117 selected", Comment (with its shortcut), Send to
    /// agent, Clear (Esc).
    fn git_pick_bar(
        &self,
        project_id: Ulid,
        picked: Selection,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let keys = self.keymap.label(Command::AddComment);
        let comments = self.git.get(&project_id).map(|view| &view.comments);
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(space::S))
            .mx(px(space::L))
            .my(px(space::XS))
            .px(px(space::M))
            .py(px(space::XS))
            .rounded(px(radius::MEDIUM))
            .bg(rgb(theme.accent_bg))
            .border(px(theme::BORDER_WIDTH))
            .border_color(rgb(theme.pane_focus_stripe))
            .font_family(theme.ui_font_family.clone())
            .text_size(font_size::BODY)
            .whitespace_nowrap()
            .child(div().text_color(rgb(theme.text)).child(format!(
                "{} selected",
                comments::lines_label(picked.start, picked.end)
            )))
            .child(
                button(
                    "git-pick-comment",
                    icon_text(Icon::MessageSquarePlus, "Comment", button_fg(theme, true)),
                    theme,
                    true,
                )
                .flex_none()
                .child(kbd(keys.clone(), theme, true))
                .tooltip(tooltip(theme, "Comment on the selected lines", keys))
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.start_comment(project_id, CommentContext::Diff, window, cx);
                })),
            )
            .child(self.send_comments_button(project_id, CommentContext::Diff, comments, theme, cx))
            .child(div().flex_1())
            .child(
                quiet_button("git-pick-clear", "Clear (Esc)", theme)
                    .flex_none()
                    .tooltip(tooltip(theme, "Unselect the lines", "Esc"))
                    .on_click(cx.listener(move |shell, _, _, cx| {
                        shell.clear_diff_pick(project_id, cx);
                    })),
            )
    }

    /// Drops the picked diff lines (the bar under them closes).
    pub(crate) fn clear_diff_pick(&mut self, project_id: Ulid, cx: &mut Context<'_, Self>) {
        if let Some(view) = self.git.get_mut(&project_id) {
            view.comments.selection = None;
        }
        cx.notify();
    }
}

/// The width the diff rows take with Wrap off: the longest line (tabs expanded) in the diff
/// font, plus the gutters, sign and padding of a half (two halves in Split).
pub(crate) fn unwrapped_width(
    shown: &git_view::Shown,
    mode: DiffMode,
    theme: &Theme,
    window: &Window,
) -> Pixels {
    let text_system = window.text_system();
    let font_id = text_system.resolve_font(&gpui::font(theme.terminal_font_family.clone()));
    let font_size = px(theme::DIFF_FONT_SIZE);
    let char_width = text_system
        .advance(font_id, font_size, 'm')
        .map_or(font_size, |size| size.width);
    // ponytail: rescans every line each frame while Wrap is off; cache it per diff if a
    // large diff lags.
    let longest = shown
        .rows
        .iter()
        .filter_map(|row| match row {
            git_view::DiffRow::Line(line) => Some(
                line.text.chars().count()
                    + line.text.matches('\t').count() * (highlight::TAB.len() - 1),
            ),
            _ => None,
        })
        .max()
        .unwrap_or(0);
    let gutters = gutter_width(shown.number_width);
    let chrome = px(theme::DIFF_SIGN_WIDTH + theme::DIFF_PICK_BAR_WIDTH + space::S * 2.0);
    let half = |numbers: f32| gutters * numbers + chrome + char_width * longest as f32;
    let width = match mode {
        DiffMode::Unified => half(2.0),
        DiffMode::Split => half(1.0) * 2.0 + px(theme::BORDER_WIDTH),
    };
    width + px(space::XL)
}

/// "Stage hunk" / "Unstage hunk" at the right end of a hunk header.
pub(crate) fn hunk_stage_button(
    project_id: Ulid,
    hunk: usize,
    stage: git_view::Stage,
    keys: SharedString,
    theme: &Theme,
    cx: &mut Context<'_, Shell>,
) -> gpui::Stateful<gpui::Div> {
    let (label, tip) = match stage {
        git_view::Stage::Stage => ("Stage hunk", "Stage this hunk"),
        git_view::Stage::Unstage => ("Unstage hunk", "Unstage this hunk"),
    };
    hunk_chip(
        SharedString::from(format!("git-hunk-stage-{hunk}")),
        label,
        true,
        theme.accent_bg,
        theme,
    )
    .ml_auto()
    // The key acts on the current hunk only (n / p), so other hunks show none.
    .tooltip(tooltip(theme, tip, keys))
    .on_click(cx.listener(move |shell, _, window, cx| {
        window.focus(&shell.git_focus, cx);
        if let Some(change) = shell.git_view(project_id).hunk_change(hunk) {
            shell.stage_git(project_id, change, window, cx);
        }
    }))
}

/// "Discard hunk" after "Stage hunk" on a hunk header of an unstaged modified file: danger
/// text, asks first. `keys` is the shortcut, shown on the current hunk only (`x` acts there).
pub(crate) fn hunk_discard_button(
    project_id: Ulid,
    hunk: usize,
    keys: SharedString,
    is_current: bool,
    theme: &Theme,
    cx: &mut Context<'_, Shell>,
) -> gpui::Stateful<gpui::Div> {
    let row = if is_current {
        theme.hunk_current_bg
    } else {
        theme.hunk_bg
    };
    hunk_chip(
        SharedString::from(format!("git-hunk-discard-{hunk}")),
        "Discard hunk",
        false,
        mkrew_ui::pressable::flatten(theme.layer[0], row),
        theme,
    )
    .tooltip(tooltip(theme, "Discard this hunk (asks first)", keys))
    .on_click(cx.listener(move |shell, _, window, cx| {
        window.focus(&shell.git_focus, cx);
        shell.open_git_hunk_discard(project_id, hunk, window, cx);
    }))
}

/// A hunk header's action chip: `GIT_HUNK_BUTTON_HEIGHT` tall (rems), `radius::TAG`, a 1 px
/// ring. `rest` is its resting fill, which `pressable_on` steps on hover. Stage is the accent
/// tint with an 18 % accent ring; Discard is neutral: `layer[0]` flattened on the row, `layer[1]` ring.
fn hunk_chip(
    id: SharedString,
    label: &'static str,
    accent: bool,
    rest: u32,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .h(theme::rems_px(theme::GIT_HUNK_BUTTON_HEIGHT))
        .flex()
        .items_center()
        .px(px(space::S))
        .rounded(px(radius::TAG))
        .border(px(theme::BORDER_WIDTH))
        .font_family(theme.ui_font_family.clone())
        .text_size(font_size::META)
        .bg(rgb(rest))
        .border_color(if accent {
            gpui::rgba(theme::with_alpha(theme.accent, theme::HUNK_RING_ALPHA))
        } else {
            gpui::rgba(theme.layer[1])
        })
        .text_color(rgb(if accent {
            theme.accent_text
        } else {
            theme.danger_text
        }))
        .pressable_on(Look::Raised, rest, theme)
        .child(label)
}

/// A row of the Discard dialog's preview: Unified, unwrapped, nothing to pick or stage.
pub(crate) fn git_diff_preview_row(
    shown: &git_view::Shown,
    index: usize,
    project_id: Ulid,
    theme: &Theme,
    cx: &mut Context<'_, Shell>,
) -> gpui::Div {
    match shown.rows.get(index) {
        Some(git_view::DiffRow::Line(line)) => {
            unified_line(shown, index, line, false, false, theme)
        }
        _ => span_row(shown, index, None, None, "", None, project_id, theme, cx),
    }
}

/// The diff font, line height and wrapping every diff row shares.
fn diff_frame(wrap: bool, theme: &Theme) -> gpui::Div {
    div()
        .w_full()
        .min_h(px(theme::DIFF_LINE_HEIGHT))
        .flex()
        .font_family(theme.terminal_font_family.clone())
        .text_size(px(theme::DIFF_FONT_SIZE))
        .line_height(px(theme::DIFF_LINE_HEIGHT))
        .when(!wrap, |el| el.whitespace_nowrap())
}

/// A row spanning the whole width (both Split halves): a collapsed gap of unchanged lines the
/// diff does not include, or a hunk header (a 24 px bar on `hunk_bg`, `hunk_current_bg` and a
/// 3 px accent bar on the current hunk, with `divider` lines above and below: `@@ … @@` in
/// `accent_text`, its section in `text_dim`, a Stage hunk chip on the right and a Discard hunk
/// chip after it on unstaged modified files).
#[allow(clippy::too_many_arguments)]
pub(crate) fn span_row(
    shown: &git_view::Shown,
    index: usize,
    current: Option<usize>,
    hunk_stage: Option<git_view::Stage>,
    stage_keys: &str,
    discard_keys: Option<&str>,
    project_id: Ulid,
    theme: &Theme,
    cx: &mut Context<'_, Shell>,
) -> gpui::Div {
    let frame = diff_frame(false, theme)
        .items_center()
        .gap(px(space::S))
        .px(px(space::L));
    match shown.rows.get(index) {
        Some(git_view::DiffRow::Gap(count)) => {
            let lines = if *count == 1 { "line" } else { "lines" };
            frame
                .justify_center()
                .py(px(space::XS))
                .bg(rgb(theme.well))
                .text_size(font_size::META)
                .text_color(rgb(theme.text_subtle))
                .child(format!("⋯ {count} unchanged {lines}"))
        }
        Some(git_view::DiffRow::Hunk(at)) => {
            let Some(hunk) = shown.diff.hunks.get(*at) else {
                return frame;
            };
            let is_current = current == Some(*at);
            frame
                .relative()
                .min_h(theme::rems_px(theme::GIT_HUNK_HEADER_HEIGHT))
                .border_t(px(theme::BORDER_WIDTH))
                .border_b(px(theme::BORDER_WIDTH))
                .border_color(rgb(theme.divider))
                .bg(rgb(if is_current {
                    theme.hunk_current_bg
                } else {
                    theme.hunk_bg
                }))
                // The current hunk: a bar down its left edge (an overlay, so nothing shifts).
                .when(is_current, |el| {
                    el.child(
                        div()
                            .absolute()
                            .top_0()
                            .bottom_0()
                            .left_0()
                            .w(px(theme::HUNK_BAR_WIDTH))
                            .bg(rgb(theme.accent)),
                    )
                })
                .child(
                    div()
                        .flex_none()
                        .text_color(rgb(theme.accent_text))
                        .child(format!(
                            "@@ -{},{} +{},{} @@",
                            hunk.old_start, hunk.old_lines, hunk.new_start, hunk.new_lines,
                        )),
                )
                // Shrinks, so the hunk action after it stays on screen.
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(rgb(theme.text_dim))
                        .child(hunk.header.clone()),
                )
                .children(hunk_stage.map(|stage| {
                    let keys = if is_current {
                        stage_keys.to_owned().into()
                    } else {
                        SharedString::default()
                    };
                    hunk_stage_button(project_id, *at, stage, keys, theme, cx)
                }))
                .children(discard_keys.map(|keys| {
                    let keys = if is_current {
                        keys.to_owned().into()
                    } else {
                        SharedString::default()
                    };
                    hunk_discard_button(project_id, *at, keys, is_current, theme, cx)
                }))
        }
        _ => frame,
    }
}

/// A line's colors: the row fill and the gutter band (none on context), the line-number color,
/// the sign and its color. Removed lines are red and added lines green (a paired change too: its
/// changed token has its own fill); the numbers are the dimmer `diff_*_num`, the sign the full
/// hue; context numbers are `subtle`.
struct LineColors {
    row: Option<u32>,
    gutter: Option<u32>,
    number: u32,
    sign_color: u32,
    sign: &'static str,
}

fn line_colors(kind: DiffLineKind, theme: &Theme) -> LineColors {
    match kind {
        DiffLineKind::Add => LineColors {
            row: Some(theme.diff_add_bg),
            gutter: Some(theme.diff_add_gutter),
            number: theme.diff_add_num,
            sign_color: theme.success_text,
            sign: "+",
        },
        DiffLineKind::Del => LineColors {
            row: Some(theme.diff_del_bg),
            gutter: Some(theme.diff_del_gutter),
            number: theme.diff_del_num,
            sign_color: theme.danger_text,
            sign: "−",
        },
        DiffLineKind::Context => LineColors {
            row: None,
            gutter: None,
            number: theme.subtle,
            sign_color: theme.text_subtle,
            sign: " ",
        },
    }
}

/// Whether new-side line `number` is among the `picked` ones.
fn is_picked(number: Option<u32>, picked: Option<Selection>) -> bool {
    number
        .zip(picked)
        .is_some_and(|(n, picked)| picked.contains(n, n))
}

/// The width of a diff half's line-number gutter for numbers of `digits` digits: 40 px, wider
/// for 5+ digits.
pub(crate) fn gutter_width(digits: usize) -> Pixels {
    px(theme::DIFF_GUTTER_WIDTH.max(digits as f32 * theme::DIFF_DIGIT_WIDTH + space::S))
}

/// One line-number column: `number` right-aligned in `width` (blank when the side has none).
fn line_number(number: Option<u32>, color: u32, width: Pixels) -> gpui::Div {
    div()
        .flex_none()
        .w(width)
        .pr(px(space::S))
        .text_right()
        .text_color(rgb(color))
        .children(number.map(|n| n.to_string()))
}

/// The column of a line's `+` / `−` sign.
fn sign_cell(sign: &'static str, color: u32) -> gpui::Div {
    div()
        .flex_none()
        .w(px(theme::DIFF_SIGN_WIDTH))
        .flex()
        .justify_center()
        .text_color(rgb(color))
        .child(sign)
}

/// The gutter of a line (numbers and sign): its own band in `fill` (the line's gutter token,
/// none on context), the accent fill while picked.
fn gutter(fill: Option<u32>, picked: bool, theme: &Theme) -> gpui::Div {
    div()
        .flex_none()
        .flex()
        .when_some(fill, |el, fill| el.bg(rgb(fill)))
        .when(picked, |el| el.bg(rgb(theme.accent_bg)))
}

/// One Unified line: old and new numbers and the sign in the gutter, then the text. A picked
/// line gets the accent bar and gutter.
pub(crate) fn unified_line(
    shown: &git_view::Shown,
    index: usize,
    line: &mkrew_protocol::DiffLine,
    is_picked: bool,
    wrap: bool,
    theme: &Theme,
) -> gpui::Div {
    let look = line_colors(line.kind, theme);
    let number = if is_picked {
        theme.accent_text
    } else {
        look.number
    };
    let width = gutter_width(shown.number_width);
    diff_frame(wrap, theme)
        .border_l(px(theme::DIFF_PICK_BAR_WIDTH))
        .border_color(if is_picked {
            rgb(theme.accent).into()
        } else {
            gpui::transparent_black()
        })
        .when_some(look.row, |el, bg| el.bg(rgb(bg)))
        .child(
            gutter(look.gutter, is_picked, theme)
                .child(line_number(line.old_line, number, width))
                .child(line_number(line.new_line, number, width))
                .child(sign_cell(look.sign, look.sign_color)),
        )
        .child(diff_text(shown, index, line, theme))
}

/// The highlights of a diff line of `len` bytes: its syntax colors, and the changed token
/// `word` (bytes and fill) lit behind them.
fn diff_highlights(
    len: usize,
    spans: &[(Range<usize>, highlight::Token)],
    word: Option<(Range<usize>, u32)>,
    theme: &Theme,
) -> Vec<(Range<usize>, HighlightStyle)> {
    // The line as consecutive pieces: syntax tokens and, around the changed token, plain text.
    let mut pieces: Vec<(Range<usize>, Option<u32>)> = Vec::with_capacity(spans.len() + 2);
    let mut next = 0;
    for (range, token) in spans {
        if word.is_some() && next < range.start {
            pieces.push((next..range.start, None));
        }
        pieces.push((range.clone(), Some(preview::token_color(*token, theme))));
        next = range.end;
    }
    if word.is_some() && next < len {
        pieces.push((next..len, None));
    }
    let fill = word.as_ref().map(|(_, bg)| Hsla::from(rgb(*bg)));
    let mut out = Vec::with_capacity(pieces.len() + 2);
    for (range, color) in pieces {
        // Cut at the changed token's edges: only the part inside gets the fill.
        let parts = match &word {
            Some((word, _)) => [
                (range.start..range.end.min(word.start), false),
                (range.start.max(word.start)..range.end.min(word.end), true),
                (range.start.max(word.end)..range.end, false),
            ],
            None => [(range, false), (0..0, false), (0..0, false)],
        };
        for (part, lit) in parts {
            if part.is_empty() || (color.is_none() && !lit) {
                continue;
            }
            out.push((
                part,
                HighlightStyle {
                    color: color.map(|color| Hsla::from(rgb(color))),
                    background_color: fill.filter(|_| lit),
                    ..HighlightStyle::default()
                },
            ));
        }
    }
    out
}

/// A diff line's text (tabs expanded) in `text_dim`, the syntax colors of `shown.spans[index]`
/// and, on a paired change, the changed token on its removed / added fill; then the "no
/// newline at end of file" pill when it has none. The sign and numbers tell added from removed.
fn diff_text(
    shown: &git_view::Shown,
    index: usize,
    line: &mkrew_protocol::DiffLine,
    theme: &Theme,
) -> gpui::Div {
    let spans = shown.spans.get(index).map(Vec::as_slice).unwrap_or(&[]);
    let fill = match line.kind {
        DiffLineKind::Del => Some(theme.diff_del_word_bg),
        DiffLineKind::Add => Some(theme.diff_add_word_bg),
        DiffLineKind::Context => None,
    };
    let word = shown.words.get(index).cloned().flatten().zip(fill);
    let text = line.text.replace('\t', highlight::TAB);
    let highlights = diff_highlights(text.len(), spans, word, theme);
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(space::S))
        .px(px(space::S))
        .child(
            div()
                .min_w_0()
                .text_color(rgb(theme.text_dim))
                .child(StyledText::new(text).with_highlights(highlights)),
        )
        .when(line.no_newline, |el| {
            el.child(
                div()
                    .flex_none()
                    .px(px(space::XS))
                    .rounded(px(radius::TAG))
                    .bg(rgb(theme.selected))
                    .font_family(theme.ui_font_family.clone())
                    .text_size(font_size::META)
                    .text_color(rgb(theme.text_muted))
                    .child("no newline at end of file"),
            )
        })
}

/// One half of a Split row: the old (left) or new (right) line `index` of `shown.rows`, or a
/// hatched cell where that side has no line. Removed lines are red on the old side, added
/// ones green on the new side. `picked` gives the line the picked bar.
pub(crate) fn split_half(
    shown: &git_view::Shown,
    index: Option<usize>,
    side: DiffSide,
    picked: impl Fn(&mkrew_protocol::DiffLine) -> bool,
    theme: &Theme,
) -> gpui::Div {
    let half = div()
        .flex_1()
        .min_w_0()
        .flex()
        .border_l(px(theme::DIFF_PICK_BAR_WIDTH))
        .border_color(gpui::transparent_black());
    let Some((at, git_view::DiffRow::Line(line))) =
        index.and_then(|at| Some((at, shown.rows.get(at)?)))
    else {
        return half.bg(pattern_slash(
            rgb(theme.divider),
            theme::DIFF_HATCH_WIDTH,
            theme::DIFF_HATCH_INTERVAL,
        ));
    };
    let look = line_colors(line.kind, theme);
    let number = match side {
        DiffSide::Old => line.old_line,
        DiffSide::New => line.new_line,
    };
    let is_picked = picked(line);
    let number_color = if is_picked {
        theme.accent_text
    } else {
        look.number
    };
    half.when_some(look.row, |el, bg| el.bg(rgb(bg)))
        .when(is_picked, |el| el.border_color(rgb(theme.accent)))
        .child(
            gutter(look.gutter, is_picked, theme)
                .child(line_number(
                    number,
                    number_color,
                    gutter_width(shown.number_width),
                ))
                .child(sign_cell(look.sign, look.sign_color)),
        )
        .child(diff_text(shown, at, line, theme))
}

/// A Split row that pairs lines (`Same` / `Change`; spans are [`span_row`]s): old half, a
/// 1 px divider, new half, in one row so wrapped halves stay the same height. `picked` says
/// which lines show the picked bar; `on_half` gets each half and its line (`None` for a
/// hatched cell) so the caller can make it pickable for a comment.
pub(crate) fn git_split_row(
    shown: &git_view::Shown,
    row: &git_view::SplitRow,
    picked: impl Fn(DiffSide, &mkrew_protocol::DiffLine) -> bool,
    wrap: bool,
    theme: &Theme,
    mut on_half: impl FnMut(gpui::Div, DiffSide, Option<&mkrew_protocol::DiffLine>) -> gpui::Div,
) -> gpui::Div {
    let (old, new) = match row {
        git_view::SplitRow::Same(at) => (Some(*at), Some(*at)),
        git_view::SplitRow::Change { old, new } => (*old, *new),
        git_view::SplitRow::Span(_) => (None, None),
    };
    let line = |at: Option<usize>| match shown.rows.get(at?) {
        Some(git_view::DiffRow::Line(line)) => Some(line),
        _ => None,
    };
    let mut half = |at, side| {
        let el = split_half(shown, at, side, |line| picked(side, line), theme);
        on_half(el, side, line(at))
    };
    diff_frame(wrap, theme)
        .child(half(old, DiffSide::Old))
        .child(
            div()
                .flex_none()
                .w(px(theme::BORDER_WIDTH))
                .bg(rgb(theme.border)),
        )
        .child(half(new, DiffSide::New))
}

/// Makes `el` (a diff row, or the new half of a Split row) pick new-side line `number` for a
/// comment on click; hover previews the pick bar unless the line is already picked.
pub(crate) fn pick_on_click(
    el: gpui::Div,
    project_id: Ulid,
    number: u32,
    picked: Option<Selection>,
    border: u32,
    cx: &Context<'_, Shell>,
) -> gpui::Div {
    pick_surface(
        el,
        picked.is_some_and(|p| p.contains(number, number)),
        border,
    )
    .on_mouse_down(
        MouseButton::Left,
        cx.listener(move |shell, event: &gpui::MouseDownEvent, window, cx| {
            shell.pick_diff_line(project_id, number, event.modifiers.shift, window, cx);
        }),
    )
}
