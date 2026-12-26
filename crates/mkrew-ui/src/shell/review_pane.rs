//! Drawing the Agent Review pane (spec 2026-12-26 section 11): header, list, and the right side
//! with the finding, the Assess page or the Projects page.

use mkrew_protocol::agent_review::{
    Action, Answer, Comparison, Finding, Item, State, Trend, Verdict,
};
use mkrew_ui::review_view::{
    self as view, Assess, EvidenceRow, PERIODS, Page, ProjectDraft, Row, Shows,
};

use crate::*;

/// Transcripts and turns listed; the counts above them are always whole.
const EVIDENCE_MAX: usize = 20;
const TURNS_MAX: usize = 12;

type Do = fn(&mut Shell, &mut Window, &mut Context<'_, Shell>);

fn text(content: impl Into<SharedString>, theme: &Theme) -> gpui::Div {
    div()
        .text_size(font_size::BODY)
        .line_height(relative(theme::doc::CHAT_LINE_HEIGHT))
        .text_color(rgb(theme.text))
        .child(content.into())
}

fn meta(content: impl Into<SharedString>, theme: &Theme) -> gpui::Div {
    div()
        .text_size(font_size::META)
        .text_color(rgb(theme.text_muted))
        .child(content.into())
}

/// A titled part of the right side.
fn section(title: &'static str, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(space::S))
        .child(section_title(title, theme))
}

/// A box of fixed-width text: a prompt, an excerpt, a change.
fn mono_box(theme: &Theme) -> gpui::Div {
    div()
        .w_full()
        .p(px(space::S))
        .rounded(px(radius::MEDIUM))
        .bg(gpui::rgba(theme.layer[0]))
        .font_family(theme.terminal_font_family.clone())
        .text_size(font_size::META)
        .text_color(rgb(theme.text))
}

fn state_color(item: &Item, theme: &Theme) -> u32 {
    match item.state {
        _ if item.assessing => theme.status_working,
        State::Open => theme.text_subtle,
        State::Suggested => theme.accent_text,
        State::InProgress => theme.status_working,
        State::Applied => theme.status_done,
        State::Dismissed => theme.text_disabled,
    }
}

fn ago(at: i64) -> String {
    let now = chrono::Utc::now().timestamp_millis();
    match git_history::age(at, now) {
        now if now == "now" => "just now".into(),
        age => format!("{age} ago"),
    }
}

impl Shell {
    /// A button of the pane. `primary` is the next step, at most one per view.
    fn review_button(
        id: &'static str,
        label: impl IntoElement,
        primary: bool,
        act: Do,
        theme: &Theme,
        cx: &Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let button = if primary {
            button(id, label, theme, true).focus_stop_filled(theme)
        } else {
            secondary_button(id, label, theme).focusable_bordered(theme)
        };
        button.on_press(
            true,
            cx.listener(move |shell, _, window, cx| {
                // The button can go away with its action, and the keyboard with it.
                window.focus(&shell.review.focus, cx);
                act(shell, window, cx);
            }),
        )
    }

    fn review_quiet(
        id: &'static str,
        label: impl IntoElement,
        act: Do,
        theme: &Theme,
        cx: &Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        quiet_button(id, label, theme).focus_stop(theme).on_press(
            true,
            cx.listener(move |shell, _, window, cx| {
                // The button can go away with its action, and the keyboard with it.
                window.focus(&shell.review.focus, cx);
                act(shell, window, cx);
            }),
        )
    }

    /// The Agent Review pane, drawn inside `pane_frame`.
    pub(crate) fn render_review_pane(
        &self,
        width: f32,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let state = &self.review.state;
        let wide = width >= theme::REVIEW_WIDE_MIN;
        let shows = state.shows();
        let listed = shows == Shows::List;
        // The Projects page also works without findings: it has the settings of the next scan.
        let side = state.page == Page::Projects || (listed && (wide || state.detail));
        let body = if !listed && !side {
            self.review_empty(shows, theme, cx)
        } else {
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .when(listed && (wide || !side), |el| {
                    el.child(self.review_list(wide, theme, cx))
                })
                .when(side, |el| el.child(self.review_side(theme, window, cx)))
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .font_family(theme.ui_font_family.clone())
            .bg(rgb(theme.surface))
            .track_focus(&self.review.focus)
            .on_key_down(cx.listener(Self::review_key_down))
            .child(self.review_header(width, !wide && side, theme, cx))
            .children(self.review_notes(listed, theme))
            .child(body)
            .into_any_element()
    }

    // ---- header ----

    fn review_header(
        &self,
        width: f32,
        back: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let state = &self.review.state;
        let compact = width < theme::MEETING_COMPACT_WIDTH;
        let days = state.days();
        let periods = PERIODS.into_iter().map(|period| {
            let label = if compact {
                format!("{period}d")
            } else {
                format!("{period} days")
            };
            segment(
                SharedString::from(format!("review-days-{period}")),
                period == days,
                theme,
            )
            .focus_stop(theme)
            .tooltip(tooltip(
                theme,
                &format!("Scan the sessions of the last {period} days"),
                "",
            ))
            .child(label)
            .on_press(
                true,
                cx.listener(move |shell, _, _, cx| {
                    shell.review.state.picked_days = Some(period);
                    cx.notify();
                }),
            )
        });
        let filter = state
            .filter()
            .map_or("All projects", |folder| state.folder_name(folder))
            .to_owned();
        let filter = div()
            .flex()
            .items_center()
            .gap(px(space::XS))
            .min_w_0()
            .child(
                div()
                    .max_w(px(theme::REVIEW_FILTER_MAX_WIDTH))
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(filter),
            )
            .child(icon_svg(
                Icon::ChevronDown,
                theme::ICON_SIZE_SMALL,
                theme.text_muted,
            ));
        let status = || {
            meta(self.review_status(), theme)
                .min_w_0()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
        };
        let running = state.can().cancel;
        let scan = if running {
            Self::review_button(
                "review-cancel",
                "Cancel",
                false,
                Self::review_scan,
                theme,
                cx,
            )
            .tooltip(tooltip(
                theme,
                "Stop the scan and keep the last results",
                "",
            ))
        } else {
            Self::review_button("review-scan", "Scan", false, Self::review_scan, theme, cx).tooltip(
                tooltip(theme, "Read the agents' session files. Uses no tokens", ""),
            )
        };
        div()
            .flex_none()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(space::S))
            .px(px(space::L))
            .py(px(space::S))
            .border_b(px(theme::BORDER_WIDTH))
            .border_color(rgb(theme.divider))
            .when(back, |el| {
                el.child(
                    icon_button("review-back", Icon::ArrowLeft, theme)
                        .focus_stop(theme)
                        .tooltip(tooltip(theme, "Back", "Esc"))
                        .on_press(
                            true,
                            cx.listener(|shell, _, window, cx| shell.review_back(window, cx)),
                        ),
                )
            })
            .child(segmented(theme).children(periods))
            .child(
                Self::review_quiet("review-filter", filter, Self::review_projects, theme, cx)
                    .tooltip(tooltip(theme, "Projects and their settings", "")),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .justify_end()
                    .when(!compact, |el| el.child(status())),
            )
            .child(scan)
            // Too narrow for one row: it wraps under the buttons.
            .when(compact && !self.review_status().is_empty(), |el| {
                el.child(status().w_full())
            })
    }

    /// What the results cover, or how far the scan is.
    fn review_status(&self) -> String {
        let state = &self.review.state;
        if let Some(progress) = state.running {
            return view::progress_text(progress);
        }
        let Some(scan) = state.scan() else {
            return String::new();
        };
        let mut status = format!("{} days, scanned {}", scan.days, ago(scan.at));
        if state.days() != scan.days {
            status.push_str(&format!(". Scan to see {} days", state.days()));
        }
        status
    }

    /// Progress and what went wrong, under the header.
    fn review_notes(&self, listed: bool, theme: &Theme) -> Option<gpui::Div> {
        let state = &self.review.state;
        let bar = state.running.map(|progress| {
            let fraction = progress.done as f32 / progress.total.max(1) as f32;
            progress_bar(fraction, theme::REVIEW_PROGRESS_HEIGHT, theme)
        });
        let failed = (state.scan_error.as_ref()).map(|error| format!("The scan failed: {error}"));
        let stale = (state.read_error.as_ref())
            .filter(|_| listed)
            .map(|error| format!("Cannot read the findings again: {error}"));
        let partial = (state.scan().map(|scan| scan.unreadable))
            .filter(|&count| count > 0)
            .map(|count| {
                let files = view::many(count as usize, "file");
                format!("{files} could not be read. The numbers can be too low.")
            });
        let errors: Vec<_> = [failed, stale, partial]
            .into_iter()
            .flatten()
            .map(|error| error_note(error, theme))
            .collect();
        (bar.is_some() || !errors.is_empty()).then(|| {
            div()
                .flex_none()
                .flex()
                .flex_col()
                .children(bar)
                .when(!errors.is_empty(), |el| {
                    el.child(
                        div()
                            .px(px(space::L))
                            .py(px(space::S))
                            .flex()
                            .flex_col()
                            .gap(px(space::S))
                            .children(errors),
                    )
                })
        })
    }

    /// The pane without a list.
    fn review_empty(&self, shows: Shows, theme: &Theme, cx: &mut Context<'_, Self>) -> gpui::Div {
        let page = |title, sentence: String, detail: Option<String>| {
            empty_state(
                theme,
                Some(Icon::Lightbulb),
                Some(title),
                sentence.into(),
                detail.map(Into::into),
            )
            .flex_1()
        };
        match shows {
            Shows::Loading | Shows::List => message(theme, None, "Loading…".into(), None).flex_1(),
            Shows::Failed(error) => {
                page("Cannot read the findings", error, None).child(Self::review_button(
                    "review-retry",
                    "Try again",
                    false,
                    Self::read_review,
                    theme,
                    cx,
                ))
            }
            Shows::NeverScanned => page(
                "Find what goes wrong again and again",
                format!(
                    "Reads the last {} days of omp, Claude Code and Codex sessions on this \
                     computer and counts recurring problems.",
                    self.review.state.days()
                ),
                Some("Reading sessions uses no tokens.".into()),
            )
            .child(Self::review_button(
                "review-first-scan",
                "Scan",
                true,
                Self::review_scan,
                theme,
                cx,
            )),
            Shows::FirstScan => page(
                "Reading sessions",
                "The first scan can take a minute or more. Later ones read only what changed."
                    .into(),
                None,
            ),
            Shows::NoTranscripts(folders) => page(
                "No sessions found",
                "No agent wrote a session file in this period.".into(),
                Some(format!("Searched: {}", folders.join(", "))),
            ),
            Shows::Nothing(sentence) => {
                page("Nothing stands out", sentence, self.review_unjudged_text()).when(
                    self.review.state.unjudged() > 0,
                    |el| {
                        el.child(Self::review_button(
                            "review-setup",
                            "Project settings",
                            false,
                            Self::review_projects,
                            theme,
                            cx,
                        ))
                    },
                )
            }
        }
    }

    fn review_unjudged_text(&self) -> Option<String> {
        let count = self.review.state.unjudged();
        (count > 0).then(|| {
            let projects = view::many(count, "project");
            format!("Commits are not checked in {projects} without a verify command.")
        })
    }

    // ---- list ----

    fn review_list(&self, wide: bool, theme: &Theme, cx: &mut Context<'_, Self>) -> gpui::Div {
        let state = &self.review.state;
        let rows: Vec<_> = state
            .rows()
            .into_iter()
            .enumerate()
            .filter_map(|(at, row)| {
                Some(match row {
                    Row::Heading(group) => div()
                        .px(px(space::M))
                        .pt(px(if at == 0 { space::S } else { space::L }))
                        .pb(px(space::XS))
                        .child(section_title(view::group_title(group), theme))
                        .into_any_element(),
                    Row::Item(key) => {
                        let item = state.find(&key)?;
                        self.review_row(at, item, theme, cx).into_any_element()
                    }
                })
            })
            .collect();
        let missing = state
            .overview
            .iter()
            .flat_map(|overview| &overview.not_measured)
            .map(|missing| {
                let title = view::group_title(missing.group);
                format!("{title}: {}", missing.reason)
            });
        let notes: Vec<_> = missing
            .chain(self.review_unjudged_text())
            .map(|note| meta(note, theme).px(px(space::M)))
            .collect();
        div()
            .h_full()
            .flex()
            .flex_col()
            .when(wide, |el| {
                el.flex_none()
                    .w(px(theme::REVIEW_LIST_WIDTH))
                    .border_r(px(theme::BORDER_WIDTH))
                    .border_color(rgb(theme.divider))
            })
            .when(!wide, |el| el.flex_1().min_w_0())
            .child(
                // The rows are its direct children: `scroll_to_item` counts them.
                div()
                    .id("review-list")
                    .flex_1()
                    .min_h_0()
                    .p(px(space::S))
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .track_scroll(&self.review.list_scroll)
                    .children(rows)
                    .when(!notes.is_empty(), |el| {
                        el.child(
                            div()
                                .pt(px(space::XL))
                                .flex()
                                .flex_col()
                                .gap(px(space::S))
                                .children(notes),
                        )
                    }),
            )
    }

    fn review_row(
        &self,
        at: usize,
        item: &Item,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let state = &self.review.state;
        let key = (item.group, item.scope.clone());
        let closed = matches!(item.state, State::Applied | State::Dismissed);
        list_row(
            SharedString::from(format!("review-row-{at}")),
            state.is_selected(&key),
            theme,
        )
        .flex_none()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .when(closed, |el| el.text_color(rgb(theme.text_muted)))
                        .child(state.scope_name(&item.scope).to_owned()),
                )
                .child(meta(view::number(item), theme)),
        )
        .child(
            div()
                .flex_none()
                .text_size(font_size::META)
                .text_color(rgb(state_color(item, theme)))
                .child(view::state_label(item)),
        )
        .on_press(
            true,
            cx.listener(move |shell, _, window, cx| {
                shell.review.state.select(key.clone());
                shell.review.state.close_page();
                shell.review.state.detail = true;
                shell.review.page_scroll = ScrollHandle::new();
                window.focus(&shell.review.focus, cx);
                cx.notify();
            }),
        )
    }

    // ---- right side ----

    fn review_side(&self, theme: &Theme, window: &Window, cx: &mut Context<'_, Self>) -> gpui::Div {
        let state = &self.review.state;
        let content = match (state.page, &state.assess, state.item()) {
            (Page::Projects, _, _) => self.review_projects_page(theme, window, cx),
            (Page::Assess, Some(assess), Some(item)) => {
                self.review_assess_page(assess, item, theme, window, cx)
            }
            (_, _, Some(item)) => self.review_finding(item, theme, window, cx),
            _ => div(),
        };
        div().flex_1().min_w_0().h_full().child(
            div()
                .id("review-side")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&self.review.page_scroll)
                .child(
                    content
                        .max_w(px(theme::CHAT_COLUMN_WIDTH))
                        .px(px(space::XL))
                        .py(px(space::L))
                        .flex()
                        .flex_col()
                        .gap(px(space::XL)),
                ),
        )
    }

    fn review_title(
        &self,
        title: impl Into<SharedString>,
        sub: impl Into<SharedString>,
        end: Option<gpui::Div>,
        theme: &Theme,
    ) -> gpui::Div {
        div()
            .flex()
            .items_center()
            .gap(px(space::M))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .text_size(font_size::EMPTY_TITLE)
                            .font_weight(FontWeight(weight::SEMIBOLD))
                            .text_color(rgb(theme.text))
                            .child(title.into()),
                    )
                    .child(meta(sub, theme)),
            )
            .children(end)
    }

    fn review_finding(
        &self,
        item: &Item,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let state = &self.review.state;
        let color = state_color(item, theme);
        let pill = status_pill(
            view::state_label(item),
            color,
            item.state == State::Open && !item.assessing,
            color,
            theme.tint(color),
        );
        let counted = match &item.finding {
            Some(finding) => self.review_counted(finding, theme),
            None => section("What was counted", theme).child(text(
                "The last scan did not find this problem any more.",
                theme,
            )),
        };
        div()
            .child(self.review_title(
                view::group_title(item.group),
                state.scope_name(&item.scope).to_owned(),
                Some(pill),
                theme,
            ))
            .child(counted)
            .children(self.review_suggestion(item, theme, window))
            .children(
                (item.comparison.as_ref())
                    .map(|comparison| self.review_comparison(item, comparison, theme)),
            )
            .child(self.review_actions(item, theme, window, cx))
            .children(self.review_evidence(theme, cx))
    }

    fn review_counted(&self, finding: &Finding, theme: &Theme) -> gpui::Div {
        let files = finding.files.iter().map(|file| {
            let mut line = format!(
                "{} KB, read in {}",
                file.bytes / 1024,
                view::many(file.sessions, "session")
            );
            if finding.scope == mkrew_protocol::agent_review::Scope::All {
                line = format!("{}: {line}", self.review.state.folder_name(&file.project));
            }
            div()
                .flex()
                .items_center()
                .gap(px(space::S))
                .child(icon_svg(
                    Icon::FileText,
                    theme::ICON_SIZE_SMALL,
                    theme.text_subtle,
                ))
                .child(text(file.path.clone(), theme).min_w_0())
                .child(meta(line, theme))
        });
        section("What was counted", theme)
            .child(text(view::counted(finding), theme))
            .children(files)
    }

    fn review_suggestion(&self, item: &Item, theme: &Theme, window: &Window) -> Option<gpui::Div> {
        let part = || section("Suggestion", theme);
        if item.assessing {
            let agent = self.review_agent(window);
            let name = (self.agent_profiles.iter())
                .find(|p| Some(&p.id) == agent.as_ref())
                .map_or("The agent", |p| p.name.as_str());
            return Some(part().child(meta(
                format!("{name} is reading the finding. This takes up to 5 minutes."),
                theme,
            )));
        }
        // The Assess button below is the way to try again.
        let error = (item.error.as_ref())
            .map(|error| error_note(format!("The last assessment failed: {error}"), theme));
        let answer = item.answer.as_ref();
        if error.is_none() && answer.is_none() {
            return None;
        }
        Some(
            part()
                .children(error)
                .children(answer.map(|answer| Self::review_answer(answer, theme))),
        )
    }

    fn review_answer(answer: &Answer, theme: &Theme) -> gpui::Div {
        let color = match answer.verdict {
            Verdict::Real => theme.status_needs_input,
            Verdict::FalseAlarm => theme.text_muted,
            Verdict::Unsure => theme.accent_text,
        };
        let change = answer.change.trim_end();
        let change = (!change.is_empty()).then(|| {
            let lines = mono_box(theme).id("review-change").overflow_x_scroll();
            if answer.target.is_some() {
                let (rows, _) = undo_dialog::diff_lines(change, usize::MAX);
                lines.children(rows.iter().map(|line| diff_row(line, theme)))
            } else {
                lines.child(change.to_owned())
            }
        });
        div()
            .flex()
            .flex_col()
            .gap(px(space::S))
            .child(div().flex().child(tinted_chip(
                view::verdict_text(answer.verdict),
                color,
                theme,
            )))
            .child(text(answer.reason.clone(), theme))
            .children((answer.target.as_ref()).map(|target| {
                icon_text(
                    Icon::FileText,
                    div()
                        .text_size(font_size::META)
                        .text_color(rgb(theme.text_muted))
                        .child(target.clone()),
                    theme.text_subtle,
                )
            }))
            .children(change)
    }

    fn review_comparison(&self, item: &Item, comparison: &Comparison, theme: &Theme) -> gpui::Div {
        let (word, numbers) = view::comparison_text(comparison);
        let glyph = match comparison.trend {
            Trend::Lower => Some(Icon::ArrowDown),
            Trend::Higher => Some(Icon::ArrowUp),
            Trend::NotEnough | Trend::NoClearChange => None,
        };
        let applied = (item.applied_at).map(|at| format!(" Applied {}.", ago(at)));
        section("Before and after", theme)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::XS))
                    .children(
                        glyph.map(|glyph| icon_svg(glyph, theme::ICON_SIZE_SMALL, theme.text)),
                    )
                    .child(text(word, theme).font_weight(FontWeight(weight::MEDIUM))),
            )
            .child(meta(
                format!(
                    "{}. {numbers}{}",
                    view::unit(item.group),
                    applied.unwrap_or_default()
                ),
                theme,
            ))
    }

    fn review_actions(
        &self,
        item: &Item,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let state = &self.review.state;
        let can = state.can();
        let habit = item.group.is_habit();
        let started = item.state == State::InProgress;
        let agent = (state.target()).and_then(|project| self.review_applier(project, window));
        let agent = agent.map_or("an agent", |(_, name)| name);
        let apply_tip = format!("Open a session where {agent} makes this change while you watch");
        let applied: Do = |shell, window, cx| shell.review_set_state(Action::Applied, window, cx);
        let delete: Do =
            |shell, window, cx| shell.review_set_state(Action::DeleteAnswer, window, cx);
        let mut buttons = Vec::new();
        let mut add = |shown: bool, id, label: &'static str, primary, act: Do, tip: &str| {
            if shown {
                let button = Self::review_button(id, label, primary, act, theme, cx);
                buttons.push(button.tooltip(tooltip(theme, tip, "")));
            }
        };
        add(
            can.applied && started,
            "review-applied",
            "Mark as applied",
            true,
            applied,
            "The change is made: compare the sessions before and after now",
        );
        add(
            can.apply,
            "review-apply",
            "Apply with agent",
            !started,
            Self::review_apply,
            &apply_tip,
        );
        add(
            can.copy,
            "review-copy",
            if habit {
                "Copy checklist"
            } else {
                "Copy suggestion"
            },
            habit && item.state == State::Suggested,
            Self::review_copy,
            if habit {
                "Copy it and compare the sessions before and after now"
            } else {
                "Copy the file name and the change"
            },
        );
        add(
            can.applied && !started,
            "review-applied",
            "Mark as applied",
            can.copy && !can.apply && !habit,
            applied,
            "The change is made: compare the sessions before and after now",
        );
        add(
            can.assess,
            "review-assess",
            if item.answer.is_some() {
                "Assess again"
            } else {
                "Assess"
            },
            item.answer.is_none(),
            Self::review_assess,
            "Let an agent judge it. You see the prompt first",
        );
        let mut quiet = |shown: bool, id, label: &'static str, act: Do| {
            if shown {
                buttons.push(Self::review_quiet(id, label, act, theme, cx));
            }
        };
        quiet(
            can.dismiss,
            "review-dismiss",
            "Dismiss",
            Self::review_dismiss,
        );
        quiet(can.reopen, "review-reopen", "Reopen", Self::review_dismiss);
        quiet(can.delete, "review-delete", "Delete suggestion", delete);
        // A change for all projects is made from one workspace.
        let places: Vec<_> = (item.scope == mkrew_protocol::agent_review::Scope::All && can.apply)
            .then(|| {
                let target = state.target();
                state.projects().iter().filter_map(move |project| {
                    let id = project.project_id?;
                    Some(Chip {
                        id: SharedString::from(format!("review-in-{id}")),
                        label: project.name.clone().into(),
                        tip: format!("Open the session in {}", project.name),
                        active: target == Some(id),
                        pick: id,
                    })
                })
            })
            .into_iter()
            .flatten()
            .collect();
        div()
            .flex()
            .flex_col()
            .gap(px(space::S))
            .when(!places.is_empty(), |el| {
                el.child(Self::chip_row(
                    "Open the session in",
                    places,
                    true,
                    theme,
                    |shell, id, _, cx| {
                        shell.review.state.workspace = Some(id);
                        cx.notify();
                    },
                    cx,
                ))
            })
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(space::S))
                    .children(buttons),
            )
    }

    fn review_evidence(&self, theme: &Theme, cx: &mut Context<'_, Self>) -> Option<gpui::Div> {
        let rows = self.review.state.evidence();
        if rows.is_empty() {
            return None;
        }
        let more = rows.len().saturating_sub(EVIDENCE_MAX);
        let shown: Vec<_> = rows
            .into_iter()
            .take(EVIDENCE_MAX)
            .enumerate()
            .map(|(at, row)| self.review_evidence_row(at, row, theme, cx))
            .collect();
        Some(
            section("Sessions and turns", theme)
                .children(shown)
                .when(more > 0, |el| {
                    el.child(meta(
                        format!("And {} more.", view::many(more, "session")),
                        theme,
                    ))
                }),
        )
    }

    fn review_evidence_row(
        &self,
        at: usize,
        row: EvidenceRow,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let session = row
            .known
            .and_then(|id| self.sidebar.sessions().iter().find(|s| s.id == id));
        let title = session
            .and_then(history::title)
            .map_or_else(|| row.short_name(), str::to_owned);
        let mut about = vec![row.project.clone()];
        about.extend((row.agent.as_ref()).map(|agent| format!("subagent {agent}")));
        about.extend(row.at.map(ago));
        about.retain(|part| !part.is_empty());
        let known = session.map(|s| s.id);
        let more = row.turns.len().saturating_sub(TURNS_MAX);
        let turns: Vec<_> = (row.turns.iter().take(TURNS_MAX))
            .map(|&turn| {
                let mut label = view::turn_label(turn.n);
                if turn.suspect {
                    label.push_str(", looked failed");
                }
                let reference = row.reference(turn.n);
                let tip = match known {
                    Some(_) => "Open the session here".to_owned(),
                    None => format!("Copy \"{reference}\""),
                };
                quiet_button(
                    SharedString::from(format!("review-turn-{at}-{}", turn.n)),
                    icon_text(
                        if known.is_some() {
                            Icon::ArrowRight
                        } else {
                            Icon::Copy
                        },
                        label,
                        if turn.suspect {
                            theme.status_needs_input
                        } else {
                            theme.text_subtle
                        },
                    ),
                    theme,
                )
                .h(theme::rems_px(theme::REVIEW_TURN_HEIGHT))
                .px(px(space::XS))
                .text_size(font_size::META)
                .focus_stop(theme)
                .tooltip(tooltip(theme, &tip, ""))
                .on_press(
                    true,
                    cx.listener(move |shell, _, window, cx| {
                        shell.review_open_turn(known, turn, reference.clone(), window, cx);
                    }),
                )
            })
            .collect();
        div()
            .py(px(space::S))
            .border_t(px(theme::BORDER_WIDTH))
            .border_color(rgb(theme.divider))
            .flex()
            .flex_col()
            .gap(px(space::XS))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S))
                    .child(
                        text(title, theme)
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis(),
                    )
                    .child(meta(about.join(" · "), theme).flex_none()),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    // The icons, not the buttons' edges, line up with the title.
                    .ml(px(-space::XS - theme::BORDER_WIDTH))
                    .gap(px(space::S))
                    .children(turns)
                    .when(more > 0, |el| el.child(meta(format!("+{more}"), theme))),
            )
    }

    // ---- the Assess page ----

    fn review_assess_page(
        &self,
        assess: &Assess,
        item: &Item,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let state = &self.review.state;
        let agent = self.review_agent(window);
        let chips: Vec<_> = (self.review_agents().into_iter())
            .map(|profile| Chip {
                id: SharedString::from(format!("review-agent-{}", profile.id)),
                label: profile.name.clone().into(),
                tip: format!("Ask {}", profile.name),
                active: Some(&profile.id) == agent.as_ref(),
                pick: profile.id.clone(),
            })
            .collect();
        let agents = if chips.is_empty() {
            meta(
                "No installed agent can answer. Give an agent profile an \"ask\" command.",
                theme,
            )
        } else {
            Self::chip_row(
                "Agent",
                chips,
                true,
                theme,
                |shell, id, _, cx| {
                    shell.review.state.agent = Some(id);
                    cx.notify();
                },
                cx,
            )
        };
        let ready = agent.as_ref().and_then(|agent| state.assess_params(agent));
        let content = match &assess.preview {
            None => meta("Building the prompt…", theme),
            Some(Err(error)) => div()
                .flex()
                .flex_col()
                .gap(px(space::S))
                .child(error_note(
                    format!("Cannot build the prompt: {error}"),
                    theme,
                ))
                .child(div().flex().child(Self::review_button(
                    "review-ask-again",
                    "Try again",
                    false,
                    Self::review_ask_again,
                    theme,
                    cx,
                ))),
            Some(Ok(preview)) => self.review_preview_page(assess, preview, theme, cx),
        };
        let send = if ready.is_some() {
            Self::review_button(
                "review-send",
                "Send to agent",
                true,
                Self::review_send_prompt,
                theme,
                cx,
            )
            .tooltip(tooltip(theme, "Sends exactly this prompt. Uses tokens", ""))
        } else {
            disabled_button("review-send", "Send to agent", theme, true)
        };
        div()
            .child(self.review_title(
                "Assess",
                format!(
                    "{}, {}",
                    view::group_title(item.group),
                    state.scope_name(&item.scope)
                ),
                None,
                theme,
            ))
            .child(agents)
            .child(content)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S))
                    .child(send)
                    .child(Self::review_quiet(
                        "review-assess-cancel",
                        "Cancel",
                        Self::review_back,
                        theme,
                        cx,
                    )),
            )
    }

    fn review_preview_page(
        &self,
        assess: &Assess,
        preview: &mkrew_protocol::agent_review::Preview,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let withheld = preview.withheld.then(|| {
            meta(
                "Some sessions belong to a project that does not allow excerpts, so the answer \
                 will be weaker. You can allow them in the project settings.",
                theme,
            )
        });
        let excerpts: Vec<_> = (preview.excerpts.iter().enumerate())
            .map(|(at, excerpt)| {
                let sent = !assess.skip.contains(&excerpt.id);
                let id = excerpt.id.clone();
                div()
                    .id(SharedString::from(format!("review-excerpt-{at}")))
                    .flex()
                    .items_start()
                    .gap(px(space::S))
                    .p(px(space::XS))
                    .mx(px(-space::XS))
                    .rounded(px(radius::MEDIUM))
                    .pressable(Look::Row, true, theme)
                    .focus_stop(theme)
                    .child(div().pt(px(space::S)).child(check_box(
                        "review-excerpt-check",
                        sent,
                        theme,
                    )))
                    .child(
                        mono_box(theme)
                            .flex_1()
                            .min_w_0()
                            .when(!sent, |el| el.text_color(rgb(theme.text_disabled)))
                            .child(excerpt.text.clone()),
                    )
                    .on_press(
                        true,
                        cx.listener(move |shell, _, window, cx| {
                            shell.review_toggle_excerpt(&id, window, cx);
                        }),
                    )
            })
            .collect();
        let excerpts = (!excerpts.is_empty()).then(|| {
            section("Excerpts from the sessions", theme)
                .child(meta(
                    "Emails, URLs and long tokens are masked. Names can remain: read them, and \
                     take out what must not leave this computer.",
                    theme,
                ))
                .children(excerpts)
        });
        let open = assess.prompt_open;
        let size = view::many(preview.prompt.lines().count(), "line");
        let toggle: Do = |shell, _, cx| {
            if let Some(assess) = shell.review.state.assess.as_mut() {
                assess.prompt_open = !assess.prompt_open;
                cx.notify();
            }
        };
        let label = if open {
            "Hide the prompt".to_owned()
        } else {
            format!("Show the whole prompt ({size})")
        };
        div()
            .flex()
            .flex_col()
            .gap(px(space::XL))
            .children(withheld)
            .children(excerpts)
            .child(
                section("Prompt", theme)
                    .items_start()
                    .child(meta(
                        "This text goes to the agent and nothing else. It holds the numbers, the \
                         excerpts you leave in and the file to change.",
                        theme,
                    ))
                    .child(Self::review_button(
                        "review-prompt",
                        label,
                        false,
                        toggle,
                        theme,
                        cx,
                    ))
                    // ponytail: one text element, laid out whole; a line list if 100 KB lags.
                    .when(open, |el| {
                        el.child(mono_box(theme).child(preview.prompt.clone()))
                    }),
            )
    }

    // ---- the Projects page ----

    fn review_projects_page(
        &self,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let state = &self.review.state;
        let row = |id: SharedString, name: &str, note: String, folder: Option<String>| {
            let picked = state.filter() == folder.as_deref();
            list_row(id, picked, theme)
                .child(
                    div().flex_1().min_w_0().child(name.to_owned()).child(
                        meta(note, theme)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis(),
                    ),
                )
                .focus_stop(theme)
        };
        let all = row(
            "review-project-all".into(),
            "All projects",
            view::many(state.projects().len(), "project"),
            None,
        )
        .on_press(
            true,
            cx.listener(|shell, _, _, cx| {
                shell.review.state.set_filter(None);
                shell.review.state.draft = None;
                cx.notify();
            }),
        );
        let mut rows = vec![all.into_any_element()];
        for (at, project) in state.projects().iter().enumerate() {
            let folder = project.folder.clone();
            rows.push(
                row(
                    SharedString::from(format!("review-project-{at}")),
                    &project.name,
                    project.folder.clone(),
                    Some(folder.clone()),
                )
                .on_press(
                    true,
                    cx.listener(move |shell, _, _, cx| {
                        let state = &mut shell.review.state;
                        state.set_filter(Some(folder.clone()));
                        state.edit_project(&folder);
                        cx.notify();
                    }),
                )
                .into_any_element(),
            );
            // The settings open under the project they belong to.
            if let Some(draft) = &state.draft
                && draft.folder == project.folder
            {
                rows.push(
                    self.review_project_settings(draft, project.narrow, theme, window, cx)
                        .into_any_element(),
                );
            }
        }
        div()
            .child(self.review_title(
                "Projects",
                "Pick one to see only its findings and to change its settings",
                None,
                theme,
            ))
            .child(div().flex().flex_col().gap(px(space::XS)).children(rows))
            .child(
                section("Stored data", theme)
                    .items_start()
                    .child(meta(
                        "Mkrew stores counts, times and file names, and the agents' suggestions. \
                         It stores no text of a session.",
                        theme,
                    ))
                    .child(
                        danger_button("review-clear", "Clear all data", theme)
                            .focusable_bordered(theme)
                            .on_press(
                                true,
                                cx.listener(|shell, _, window, cx| {
                                    shell.review_clear(window, cx);
                                }),
                            ),
                    ),
            )
    }

    fn review_project_settings(
        &self,
        draft: &ProjectDraft,
        narrow: usize,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let focused = self.review.verify_focus.is_focused(window);
        let field = caret_field(
            "review-verify",
            draft.verify.input(),
            "sh scripts/verify.sh",
            focused,
            theme,
            cx,
            |shell, caret| {
                if let Some(draft) = shell.review.state.draft.as_mut() {
                    draft.verify.click(caret.at, caret.extend, caret.clicks);
                }
            },
        )
        .min_h(theme::rems_px(theme::REVIEW_VERIFY_HEIGHT))
        .track_focus(&self.review.verify_focus)
        .when(focused, |el| {
            el.child(self.typing(&self.review.verify_focus, Self::review_key_down, cx))
        })
        .on_click(cx.listener(|shell, _, window, cx| {
            window.focus(&shell.review.verify_focus, cx);
            cx.notify();
        }));
        let excerpts = draft.excerpts;
        let running = self.review.state.can().cancel;
        let save = self.review.state.project_params().is_some() && !running;
        let save = if save {
            Self::review_button(
                "review-save",
                "Save",
                true,
                Self::review_save_project,
                theme,
                cx,
            )
        } else {
            disabled_button("review-save", "Save", theme, true)
        };
        div()
            .p(px(space::M))
            .mb(px(space::S))
            .rounded(px(radius::MEDIUM))
            .border(px(theme::BORDER_WIDTH))
            .border_color(gpui::rgba(theme.layer[1]))
            .flex()
            .flex_col()
            .gap(px(space::L))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::M))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(text("Allow excerpts", theme))
                            .child(meta(
                                "Pieces of this project's sessions can go into a prompt. You see \
                                 and pick them before each send.",
                                theme,
                            )),
                    )
                    .child(
                        toggle("review-excerpts", excerpts, true, theme)
                            .focus_stop(theme)
                            .on_press(
                                true,
                                cx.listener(move |shell, _, _, cx| {
                                    if let Some(draft) = shell.review.state.draft.as_mut() {
                                        draft.excerpts = !excerpts;
                                        cx.notify();
                                    }
                                }),
                            ),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::XS))
                    .child(text("Verify commands, one per line", theme))
                    .child(field)
                    .child(meta(
                        "The commands that check everything. Without one, commits are not judged. \
                         Saving a change scans again.",
                        theme,
                    ))
                    .when(narrow > 0, |el| {
                        el.child(meta(
                            format!(
                                "{} in this period had a check, but not the full verify.",
                                view::many(narrow, "commit")
                            ),
                            theme,
                        ))
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S))
                    .child(save)
                    .when(running, |el| {
                        el.child(meta("Stop the scan to save.", theme))
                    }),
            )
    }
}
