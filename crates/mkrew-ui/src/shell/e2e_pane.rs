//! The E2E pane (spec 2026-12-26 §9): header, case list, the shown case and its keys.

use super::e2e::{E2eEnv, E2eMenu, E2eUi, e2e_run_label};
use super::widgets::DialogControl;
use crate::*;
use gpui::{ClipboardItem, ImageSource, ObjectFit, ScrollStrategy, img, uniform_list};
use mkrew_core::e2e::{Kind, one_line, scope_label, trace_command};
use mkrew_protocol::{E2eCase, E2eMark, E2eShot};
use mkrew_ui::e2e_view::{code_labels, marks_note, shot_key};
use mkrew_ui::media::State;

/// The icon and color of a status word; the word itself is always drawn beside it.
fn look(kind: Kind, theme: &Theme) -> (Icon, u32) {
    match kind {
        Kind::Pass => (Icon::Check, theme.success_text),
        Kind::Fail | Kind::Unknown => (Icon::X, theme.danger_text),
        Kind::Incomplete | Kind::NotRun => (Icon::TriangleAlert, theme.status_needs_input),
        Kind::KnownDefect => (Icon::CircleAlert, theme.text_subtle),
        Kind::NoSpec | Kind::Manual => (Icon::Circle, theme.text_subtle),
    }
}

fn muted(text: impl Into<SharedString>, theme: &Theme) -> gpui::Div {
    div()
        .text_size(font_size::META)
        .text_color(rgb(theme.text_subtle))
        .child(text.into())
}

/// `1m 12s`.
fn duration(ms: u64) -> String {
    let s = ms.div_ceil(1000);
    if s < 60 {
        format!("{s}s")
    } else {
        format!("{}m {}s", s / 60, s % 60)
    }
}

impl Shell {
    pub(crate) fn render_e2e_pane(
        &self,
        id: Ulid,
        width: f32,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let Some(ui) = self.e2es.get(&id) else {
            return message(theme, None, "Opening E2E…".into(), None)
                .size_full()
                .into_any_element();
        };
        div()
            .id(SharedString::from(format!("e2e-{id}")))
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .font_family(theme.ui_font_family.clone())
            .text_size(font_size::BODY)
            .text_color(rgb(theme.text))
            .bg(rgb(theme.surface))
            .track_focus(&ui.focus)
            .on_key_down(cx.listener(move |shell, event: &KeyDownEvent, window, cx| {
                shell.e2e_key_down(id, event, window, cx);
            }))
            // Without a harness there is nothing to choose or run.
            .when(
                ui.model.runs.as_ref().is_none_or(|runs| runs.harness),
                |el| el.child(self.e2e_header(id, ui, theme, cx)),
            )
            .children(self.e2e_environment(id, ui, theme, cx))
            .children(self.e2e_banner(id, ui, theme, cx))
            .child(self.e2e_body(id, ui, width < theme::E2E_NARROW_WIDTH, theme, window, cx))
            .into_any_element()
    }

    /// A quiet button with a menu under it.
    pub(crate) fn e2e_dropdown(
        &self,
        name: &'static str,
        label: String,
        menu: E2eMenu,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let opener = quiet_button(name, chevron_label(label, theme), theme).focus_stop(theme);
        self.e2e_menu_under(opener, menu, theme, cx)
    }

    /// `opener` opens `menu` under itself.
    fn e2e_menu_under(
        &self,
        opener: gpui::Stateful<gpui::Div>,
        menu: E2eMenu,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        div()
            .flex_none()
            .child(opener.on_click(
                cx.listener(move |shell, _, window, cx| shell.open_e2e_menu(menu, window, cx)),
            ))
            .when(self.e2e_menu == Some(menu), |el| {
                el.child(render_menu(
                    self.menu_state(),
                    "e2e-menu",
                    self.e2e_menu_rows(menu),
                    None,
                    Place::Dropdown,
                    theme,
                    cx,
                ))
            })
    }

    /// A button that starts `scope`, or the disabled one with the reason.
    fn e2e_run_button(
        &self,
        (name, label): (&'static str, String),
        scope: Result<Vec<String>, &'static str>,
        primary: bool,
        (id, target): (Ulid, mkrew_protocol::E2eTarget),
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        match scope {
            Ok(scope) => {
                let base = button(name, label, theme, primary);
                let base = if primary {
                    base.focus_stop_filled(theme)
                } else {
                    base.focus_stop(theme)
                };
                base.on_click(cx.listener(move |shell, _, window, cx| {
                    shell.start_e2e(Some(id), target, scope.clone(), window, cx);
                }))
            }
            Err(why) => {
                disabled_button(name, label, theme, primary).tooltip(tooltip(theme, why, ""))
            }
        }
    }

    fn e2e_header(
        &self,
        id: Ulid,
        ui: &E2eUi,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let (model, target) = (&ui.model, ui.target());
        let worktrees = (self.board.tasks().iter())
            .any(|task| task.project_id == ui.project && task.worktree_path.is_some());
        let place = match ui.task {
            None => "Project".to_owned(),
            Some(task) => (self.board.task(task)).map_or("Worktree".into(), |t| t.title.clone()),
        };
        let row = model
            .rows()
            .into_iter()
            .find(|row| Some(&row.run) == model.run.as_ref());
        let rerun = model.rerun_now();
        let label = match &rerun {
            Ok(_) => format!("Rerun failed ({})", model.failed()),
            Err(_) => "Rerun failed".into(),
        };
        let smoke = match model.cannot_run() {
            Some(why) => Err(why),
            None => Ok(vec!["smoke".to_owned()]),
        };
        let controls = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(space::S))
            .when(worktrees, |el| {
                el.child(self.e2e_dropdown("e2e-target", place, E2eMenu::Target(id), theme, cx))
            })
            .when_some(row, |el, row| {
                el.child(self.e2e_dropdown(
                    "e2e-runs",
                    e2e_run_label(row),
                    E2eMenu::Runs(id),
                    theme,
                    cx,
                ))
            })
            .when(model.fresh, |el| {
                el.child(
                    button("e2e-fresh", "New results", theme, false)
                        .focus_stop(theme)
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            let next =
                                (shell.e2es.get_mut(&id)).and_then(|ui| ui.model.show_newest());
                            if let Some(run) = next {
                                shell.load_e2e_run(id, run, window, cx);
                            }
                            cx.notify();
                        })),
                )
            })
            // One group: it moves to the next line as a whole and stays at the right.
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_end()
                    .items_center()
                    .gap(px(space::S))
                    .ml_auto()
                    .child(self.e2e_run_button(
                        ("e2e-rerun", label),
                        rerun,
                        false,
                        (id, target),
                        theme,
                        cx,
                    ))
                    .child(self.e2e_run_button(
                        ("e2e-smoke", "Run smoke".into()),
                        smoke,
                        true,
                        (id, target),
                        theme,
                        cx,
                    ))
                    // Always usable: its run rows are disabled while nothing can run.
                    .child(self.e2e_dropdown(
                        "e2e-scope",
                        "More".into(),
                        E2eMenu::Scope(id),
                        theme,
                        cx,
                    )),
            );
        // What differs from a plain run is never hidden in the menu.
        let options: Vec<&str> = [
            (ui.keep_data, "keep the test data"),
            (ui.all_viewports, "use all viewports"),
        ]
        .into_iter()
        .filter_map(|(on, text)| on.then_some(text))
        .collect();
        let facts = row.filter(|row| row.problem.is_none()).map(|row| {
            let counts = (row.counts.iter())
                .filter(|(_, n)| *n > 0)
                .map(|(word, n)| {
                    let (icon, color) = look(Kind::of(word), theme);
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::XS))
                        .child(icon_svg(icon, theme::ICON_SIZE_SMALL, color))
                        .child(muted(format!("{n} {word}"), theme).text_color(rgb(color)))
                });
            let code = code_labels(row).into_iter().map(|text| muted(text, theme));
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(space::M))
                .children(counts)
                .child(muted(duration(row.duration_ms), theme))
                .children(code)
                .when(model.code_changed(), |el| {
                    el.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(space::XS))
                            .child(icon_svg(
                                Icon::History,
                                theme::ICON_SIZE_SMALL,
                                theme.status_needs_input,
                            ))
                            .child(
                                muted("Code changed since this run", theme)
                                    .text_color(rgb(theme.status_needs_input)),
                            ),
                    )
                })
        });
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(space::S))
            .px(px(space::L))
            .py(px(space::S))
            .border_b(px(theme::BORDER_WIDTH))
            .border_color(rgb(theme.divider))
            .child(controls)
            .children(facts)
            .when(!options.is_empty(), |el| {
                el.child(muted(
                    format!("The next runs {}", options.join(" and ")),
                    theme,
                ))
            })
    }

    /// What a run from this pane would use, on request.
    fn e2e_environment(
        &self,
        id: Ulid,
        ui: &E2eUi,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Option<gpui::Div> {
        let shown = ui.env.as_ref()?;
        let fact = |label: &str, text: String| {
            div()
                .flex()
                .gap(px(space::S))
                .text_size(font_size::META)
                .child(
                    muted(one_line(label).into_owned(), theme)
                        .flex_none()
                        .w(px(theme::E2E_FACT_WIDTH)),
                )
                .child(div().flex_1().min_w_0().child(one_line(&text).into_owned()))
        };
        let body = match shown {
            E2eEnv::Loading => muted("Reading e2e.config.ts…", theme).into_any_element(),
            E2eEnv::Got(Err(error)) => self
                .e2e_mono("e2e-env-error", error.clone(), theme)
                .into_any_element(),
            E2eEnv::Got(Ok(env)) => div()
                .id("e2e-env")
                .flex()
                .flex_col()
                .gap(px(space::XS))
                .max_h(px(theme::E2E_MONO_MAX_HEIGHT))
                .overflow_y_scroll()
                .child(fact("App", env.base_url.clone()))
                .children(env.repos.iter().map(|repo| {
                    let code: Vec<&str> = [&repo.branch, &repo.sha]
                        .into_iter()
                        .flatten()
                        .map(|s| &**s)
                        .collect();
                    let code = match code.is_empty() {
                        true => "not in git".into(),
                        false => code.join(" "),
                    };
                    fact("Code", format!("{}: {code} · {}", repo.name, repo.path))
                }))
                .children(env.services.iter().map(|service| {
                    let text = format!("{}: {} · {}", service.name, service.ready, service.path);
                    fact("Service", text)
                }))
                .child(fact("Browser", {
                    // The kit takes the first viewport unless it is told otherwise.
                    let used = match ui.all_viewports {
                        true => env.viewports.len(),
                        false => env.viewports.len().min(1),
                    };
                    let mut text = format!("{} {}", env.browser, env.viewports[..used].join(", "));
                    if used < env.viewports.len() {
                        text.push_str(&format!(
                            " ({} more with \"All viewports\")",
                            env.viewports.len() - used
                        ));
                    }
                    text
                }))
                .child(fact(
                    "Test data",
                    match (env.reset, ui.keep_data) {
                        (false, _) => "This harness has no reset",
                        (true, true) => "Kept (\"Keep data\" is on)",
                        (true, false) => "Reset before each run",
                    }
                    .into(),
                ))
                .into_any_element(),
        };
        Some(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(space::S))
                .px(px(space::L))
                .py(px(space::S))
                .border_b(px(theme::BORDER_WIDTH))
                .border_color(rgb(theme.divider))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::S))
                        .child("Environment")
                        .child(div().flex_1())
                        .child(
                            quiet_button("e2e-env-again", "Refresh", theme)
                                .focus_stop(theme)
                                .on_click(cx.listener(move |shell, _, window, cx| {
                                    shell.load_e2e_env(id, window, cx);
                                })),
                        )
                        .child(
                            quiet_button("e2e-env-close", "Close", theme)
                                .focus_stop(theme)
                                .on_click(cx.listener(move |shell, _, _, cx| {
                                    if let Some(ui) = shell.e2es.get_mut(&id) {
                                        ui.env = None;
                                        cx.notify();
                                    }
                                })),
                        ),
                )
                .child(body),
        )
    }

    /// The running run, one that ended without a report, a failed request, the run's errors or
    /// a harness that is not installed.
    fn e2e_banner(
        &self,
        id: Ulid,
        ui: &E2eUi,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Option<gpui::Div> {
        let target = ui.target();
        let frame = || {
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(space::S))
                .px(px(space::L))
                .py(px(space::S))
                .border_b(px(theme::BORDER_WIDTH))
                .border_color(rgb(theme.divider))
        };
        let line = || div().flex().flex_wrap().items_center().gap(px(space::S));
        if let Some(active) = (ui.model.runs.as_ref()).and_then(|runs| runs.active.as_ref()) {
            let (project, session) = (ui.project, active.session_id);
            let terminal = quiet_button("e2e-terminal", "Show terminal", theme)
                .focus_stop(theme)
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.open_session_of(project, session, window, cx);
                }));
            return Some(match &active.ended {
                None => {
                    let now = status::now_ms();
                    let since = u64::try_from(now - active.started_at).unwrap_or(0);
                    frame().child(
                        line()
                            .child(orbit_mark(now, theme.status_working))
                            .child(format!("Running {}", scope_label(&active.scope)))
                            .child(muted(duration(since), theme))
                            .child(div().flex_1())
                            .child(terminal)
                            .child(
                                quiet_button("e2e-stop", "Stop", theme)
                                    .focus_stop(theme)
                                    .on_click(cx.listener(move |shell, _, _, cx| {
                                        shell.stop_e2e(target, cx)
                                    })),
                            ),
                    )
                }
                Some(lines) => {
                    let again = active.scope.clone();
                    frame()
                        .bg(rgb(theme.danger_bg))
                        .child(
                            line()
                                .child(icon_svg(
                                    Icon::TriangleAlert,
                                    theme::ICON_SIZE,
                                    theme.danger_text,
                                ))
                                .child("The run ended without a report")
                                .child(div().flex_1())
                                .child(
                                    // It starts in this pane's folder, which need not be the one the ended
                                    // run had: panes of one reports folder can start other code.
                                    quiet_button("e2e-again", "Run again here", theme)
                                        .focus_stop(theme)
                                        .on_click(cx.listener(move |shell, _, window, cx| {
                                            shell.start_e2e(
                                                Some(id),
                                                target,
                                                again.clone(),
                                                window,
                                                cx,
                                            );
                                        })),
                                )
                                // Stop on an ended run clears it.
                                .child(
                                    quiet_button("e2e-dismiss", "Dismiss", theme)
                                        .focus_stop(theme)
                                        .on_click(cx.listener(move |shell, _, window, cx| {
                                            shell.stop_e2e(target, cx);
                                            shell.load_e2e_runs(id, window, cx);
                                        })),
                                ),
                        )
                        .child(self.e2e_mono("e2e-lines", lines.join("\n"), theme))
                }
            });
        }
        let text = (ui.model.error.clone())
            .or_else(|| Some(ui.model.report()?.errors.join("\n")).filter(|text| !text.is_empty()));
        if let Some(text) = text {
            return Some(frame().bg(rgb(theme.danger_bg)).child(self.e2e_mono(
                "e2e-errors",
                text,
                theme,
            )));
        }
        // With no runs the body says it.
        let installed = ui.model.runs.as_ref().is_none_or(|runs| runs.installed);
        (!installed && !ui.model.rows().is_empty()).then(|| {
            frame().child(
                line()
                    .child(icon_svg(
                        Icon::TriangleAlert,
                        theme::ICON_SIZE,
                        theme.status_needs_input,
                    ))
                    .child("Run `npm ci` in e2e/ to run tests")
                    .child(div().flex_1())
                    .child(copy_ci_button(theme)),
            )
        })
    }

    /// Program output: monospace, scrolling inside a height.
    fn e2e_mono(&self, id: &'static str, text: String, theme: &Theme) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .flex_none()
            .max_h(px(theme::E2E_MONO_MAX_HEIGHT))
            .overflow_y_scroll()
            .p(px(space::S))
            .rounded(px(radius::MEDIUM))
            .bg(rgb(theme.code_bg))
            .font_family(theme.terminal_font_family.clone())
            .text_size(font_size::META)
            .text_color(rgb(theme.text))
            .child(text)
    }

    fn e2e_body(
        &self,
        id: Ulid,
        ui: &E2eUi,
        narrow: bool,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let model = &ui.model;
        ui.list_drawn.set(false);
        let empty = |title, sentence: &str| {
            empty_state(
                theme,
                Some(Icon::ListChecks),
                title,
                sentence.to_owned().into(),
                None,
            )
            .flex_1()
        };
        let Some(runs) = &model.runs else {
            return match model.error {
                Some(_) => empty(Some("Cannot read E2E results"), "The reason is above.")
                    .into_any_element(),
                None => message(theme, None, "Loading…".into(), None)
                    .flex_1()
                    .into_any_element(),
            };
        };
        if !runs.harness {
            return empty(
                Some("No E2E tests"),
                "There is no e2e/ folder here yet. An agent can add one with the e2e-kit skill: \
                 it reads the code, then asks you for the rest.",
            )
            .child(
                self.e2e_menu_under(
                    button(
                        "e2e-setup",
                        icon_text(Icon::Bot, "Set up with agent", button_fg(theme, true)),
                        theme,
                        true,
                    )
                    .focus_stop_filled(theme),
                    E2eMenu::Setup(id),
                    theme,
                    cx,
                ),
            )
            .into_any_element();
        }
        if model.rows().is_empty() {
            if !runs.installed {
                return empty(
                    Some("Not installed"),
                    "Run `npm ci` in e2e/, then run the tests.",
                )
                .child(copy_ci_button(theme))
                .into_any_element();
            }
            if runs.runs.is_empty() {
                // The header's "Run smoke" is the action.
                return empty(Some("No runs yet"), "Run smoke to get the first report.")
                    .into_any_element();
            }
            return empty(Some("No runs on this branch"), "Other branches have runs.")
                .child(
                    button("e2e-all", "All branches", theme, false)
                        .focus_stop(theme)
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            let next = (shell.e2es.get_mut(&id))
                                .and_then(|ui| ui.model.set_all_branches(true));
                            if let Some(run) = next {
                                shell.load_e2e_run(id, run, window, cx);
                            }
                            cx.notify();
                        })),
                )
                .into_any_element();
        }
        match &model.report {
            None => message(theme, None, "Loading…".into(), None)
                .flex_1()
                .into_any_element(),
            Some(Err(problem)) => empty(Some("Cannot show this run"), problem).into_any_element(),
            Some(Ok(_)) => {
                let list = !narrow || !model.in_case;
                ui.list_drawn.set(list);
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .when(list, |el| {
                        el.child(self.e2e_list(id, ui, narrow, theme, window, cx))
                    })
                    .when(!narrow || model.in_case, |el| {
                        el.child(self.e2e_case(id, ui, narrow, theme, cx))
                    })
                    .into_any_element()
            }
        }
    }

    fn e2e_list(
        &self,
        id: Ulid,
        ui: &E2eUi,
        narrow: bool,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let typing = ui.typing && ui.focus.is_focused(window);
        let field = caret_field_bare(
            "e2e-filter",
            &ui.model.filter,
            "Filter",
            typing,
            theme,
            cx,
            move |shell, caret| {
                if let Some(ui) = shell.e2es.get_mut(&id) {
                    ui.typing = true;
                    ui.model.filter.click(caret.at, caret.extend, caret.clicks);
                }
            },
        )
        .when(typing, |el| {
            el.child(self.typing(&ui.focus, Self::e2e_field_key, cx))
        });
        let order = ui.model.case_order();
        let list = if order.is_empty() {
            muted("No matching cases", theme)
                .p(px(space::S))
                .into_any_element()
        } else {
            uniform_list(
                "e2e-list",
                order.len(),
                cx.processor(move |shell, range: std::ops::Range<usize>, _, cx| {
                    let theme = cx.theme();
                    let Some(model) = shell.e2es.get(&id).map(|ui| &ui.model) else {
                        return Vec::new();
                    };
                    let selected = model.case().map(|case| case.id.as_str());
                    let cases = model.report().map_or(&[][..], |run| &run.cases);
                    range
                        .filter_map(|row| Some((row, cases.get(*order.get(row)?)?)))
                        .map(|(row, case)| {
                            let picked = selected == Some(case.id.as_str());
                            e2e_case_row(id, row, case, picked, theme, cx)
                        })
                        .collect()
                }),
            )
            .track_scroll(&ui.list_scroll)
            .flex_1()
            .min_h_0()
            .into_any_element()
        };
        let failed_only = ui.model.failed_only;
        div()
            .flex_none()
            .h_full()
            .when(narrow, |el| el.w_full())
            .when(!narrow, |el| {
                el.w(px(theme::E2E_LIST_WIDTH))
                    .border_r(px(theme::BORDER_WIDTH))
                    .border_color(rgb(theme.divider))
            })
            .flex()
            .flex_col()
            .gap(px(space::S))
            .p(px(space::S))
            .child(search_box(field, None, typing, theme).flex_none())
            .child(
                div().flex().child(
                    segmented(theme).child(
                        segment("e2e-failed-only", failed_only, theme)
                            .child("Failed only")
                            .focusable_bordered(theme)
                            .on_click(cx.listener(move |shell, _, _, cx| {
                                if let Some(ui) = shell.e2es.get_mut(&id) {
                                    ui.model.failed_only = !failed_only;
                                }
                                cx.notify();
                            })),
                    ),
                ),
            )
            .child(list)
    }

    fn e2e_case(
        &self,
        id: Ulid,
        ui: &E2eUi,
        narrow: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let Some(case) = ui.model.case() else {
            return message(theme, None, "Pick a case".into(), None)
                .flex_1()
                .into_any_element();
        };
        let kind = Kind::of(&case.result);
        let (icon, color) = look(kind, theme);
        let viewport = ui.model.viewport().unwrap_or_default();
        let note = marks_note(case, viewport);
        let shots = ui.model.shots();
        let title = div()
            .flex()
            .items_start()
            .gap(px(space::S))
            .when(narrow, |el| {
                el.child(
                    icon_button("e2e-back", Icon::ArrowLeft, theme)
                        .focus_stop(theme)
                        .tooltip(tooltip(theme, "Back", "Esc"))
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            if let Some(ui) = shell.e2es.get_mut(&id) {
                                ui.model.in_case = false;
                                // The button goes: the pane keeps the keys.
                                window.focus(&ui.focus, cx);
                            }
                            cx.notify();
                        })),
                )
            })
            .child(icon_svg(icon, theme::ICON_SIZE, color))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(div().font_weight(FontWeight(weight::MEDIUM)).child(format!(
                        "{} {}",
                        case.id,
                        one_line(&case.title)
                    )))
                    .child(muted(case.result.clone(), theme).text_color(rgb(color)))
                    .when(kind == Kind::Unknown, |el| {
                        el.child(muted(
                            "Mkrew does not know this status of a newer e2e-kit, \
                             so it counts it as failed.",
                            theme,
                        ))
                    }),
            );
        let run = match ui.model.cannot_run() {
            Some(why) => Err(why),
            None => match kind {
                Kind::Manual => Err("A manual case has no test to run"),
                Kind::NoSpec => Err("This case has no spec yet"),
                _ => Ok(vec![case.id.clone()]),
            },
        };
        let trace = case.trace.clone().zip(self.e2e_workspace(ui));
        let actions = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(space::S))
            .when(kind.fails(), |el| {
                el.child(self.e2e_fix_button(id, ui, theme, cx))
            })
            .child(self.e2e_run_button(
                ("e2e-run-case", "Run this case".into()),
                run,
                false,
                (id, ui.target()),
                theme,
                cx,
            ))
            .when_some(trace, |el, (trace, workspace)| {
                let label = "Copy trace command";
                el.child(match trace_command(&workspace, &trace) {
                    Some(command) => quiet_button("e2e-trace", label, theme)
                        .focus_stop(theme)
                        .tooltip(tooltip(theme, "Traces can contain typed passwords", ""))
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(command.clone()));
                        }),
                    None => disabled_button("e2e-trace", label, theme, false).tooltip(tooltip(
                        theme,
                        "The workspace path has characters a shell would not take literally",
                        "",
                    )),
                })
            });
        let viewports =
            (case.viewports.len() > 1).then(|| {
                div().flex().child(segmented(theme).children(
                    case.viewports.iter().enumerate().map(|(ix, (name, word))| {
                        let pick = name.clone();
                        let (icon, color) = look(Kind::of(word), theme);
                        segment(("e2e-viewport", ix), name == viewport, theme)
                            .child(name.clone())
                            .child(icon_svg(icon, theme::ICON_SIZE_SMALL, color))
                            .child(div().text_color(rgb(color)).child(word.clone()))
                            .focusable_bordered(theme)
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                if let Some(ui) = shell.e2es.get_mut(&id) {
                                    ui.model.picked_viewport = Some(pick.clone());
                                }
                                shell.want_e2e_shots(id, window, cx);
                                cx.notify();
                            }))
                    }),
                ))
            });
        let lines = case
            .lines
            .iter()
            .enumerate()
            .map(|(ix, line)| {
                let (icon, color, word) = match line.mark {
                    _ if note.is_some() => (Icon::Minus, theme.text_subtle, ""),
                    E2eMark::Passed => (Icon::Check, theme.success_text, "checked"),
                    E2eMark::Failed => (Icon::X, theme.danger_text, "failed"),
                    E2eMark::NotChecked => (Icon::Circle, theme.text_subtle, "not checked"),
                };
                let n = u32::try_from(ix + 1).ok();
                // A narrow case puts the screenshot under its line.
                div()
                    .flex()
                    .flex_wrap()
                    .items_start()
                    .gap(px(space::S))
                    .child(
                        div()
                            .flex_1()
                            .flex_basis(px(theme::E2E_LABEL_WIDTH))
                            .min_w_0()
                            .flex()
                            .items_start()
                            .gap(px(space::S))
                            .child(icon_svg(icon, theme::ICON_SIZE_SMALL, color))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(format!("{}. {}", ix + 1, line.text))
                                    .child(muted(word, theme).text_color(rgb(color))),
                            ),
                    )
                    .children(
                        (shots.iter())
                            .filter(|shot| shot.line == n)
                            .map(|shot| self.e2e_shot(ui, shot, theme, cx)),
                    )
            })
            .collect::<Vec<_>>();
        let other: Vec<_> = (shots.iter())
            .filter(|shot| shot.line.is_none())
            .map(|shot| self.e2e_shot(ui, shot, theme, cx))
            .collect();
        div()
            .id("e2e-detail")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .track_scroll(&ui.case_scroll)
            .flex()
            .flex_col()
            .gap(px(space::M))
            .p(px(space::L))
            .child(title)
            .child(actions)
            .children(viewports)
            .children(
                (!case.lines.is_empty())
                    .then_some(note.clone())
                    .flatten()
                    .map(|note| muted(note, theme)),
            )
            .children(lines)
            .when(!other.is_empty(), |el| {
                el.child(overline("Other screenshots", theme))
                    .child(div().flex().flex_wrap().gap(px(space::S)).children(other))
            })
            .when(!case.note.is_empty(), |el| {
                el.child(muted(case.note.clone(), theme))
            })
            .children(self.e2e_error(case, theme))
            .children(self.e2e_diagnostics(id, ui, case, theme, cx))
            .into_any_element()
    }

    /// The workspace folder the pane's target runs in, as the daemon knows it.
    fn e2e_workspace(&self, ui: &E2eUi) -> Option<String> {
        match ui.task {
            Some(task) => self.board.task(task)?.worktree_path.clone(),
            None => (self.sidebar.projects().iter())
                .find(|project| project.id == ui.project)
                .map(|project| project.path.clone()),
        }
    }

    fn e2e_error(&self, case: &E2eCase, theme: &Theme) -> Option<gpui::Div> {
        let error = case.error.clone()?;
        let copy = error.clone();
        Some(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(space::S))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::S))
                        .child(overline("Error", theme))
                        .child(
                            muted(case.failed_step.clone().unwrap_or_default(), theme)
                                .flex_1()
                                .min_w_0(),
                        )
                        .child(
                            icon_button("e2e-copy-error", Icon::Copy, theme)
                                .focus_stop(theme)
                                .tooltip(tooltip(theme, "Copy", ""))
                                .on_click(move |_, _, cx| {
                                    cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                                }),
                        ),
                )
                .child(self.e2e_mono("e2e-error", error, theme)),
        )
    }

    /// Folded until asked for.
    fn e2e_diagnostics(
        &self,
        id: Ulid,
        ui: &E2eUi,
        case: &E2eCase,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Option<gpui::Div> {
        if case.diagnostics.is_empty() {
            return None;
        }
        let open = ui.diagnostics_open;
        let chevron = if open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        let head = icon_text(
            chevron,
            format!("Diagnostics ({})", case.diagnostics.len()),
            theme.text_subtle,
        );
        Some(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(space::S))
                .child(
                    div().flex().child(
                        quiet_button("e2e-diagnostics-fold", head, theme)
                            .focus_stop(theme)
                            .on_click(cx.listener(move |shell, _, _, cx| {
                                if let Some(ui) = shell.e2es.get_mut(&id) {
                                    ui.diagnostics_open = !open;
                                }
                                cx.notify();
                            })),
                    ),
                )
                .when(open, |el| {
                    el.child(self.e2e_mono("e2e-diagnostics", case.diagnostics.join("\n"), theme))
                }),
        )
    }

    /// A thumbnail; a press shows it large.
    fn e2e_shot(
        &self,
        ui: &E2eUi,
        shot: &E2eShot,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let run = ui.model.run.as_deref().unwrap_or_default();
        let (project, file) = (ui.project, shot_key(run, &shot.path, ui.task));
        let content = match self.media.state(&(project, file.clone())) {
            Some(State::Ready(ready)) => img(ImageSource::Render(Arc::clone(&ready.image)))
                .size_full()
                .object_fit(ObjectFit::Contain)
                .into_any_element(),
            Some(State::Failed(_)) => muted("Screenshot not found", theme).into_any_element(),
            _ => muted("Loading…", theme).into_any_element(),
        };
        div()
            .id(SharedString::from(shot.path.clone()))
            .flex_none()
            .w(px(theme::E2E_SHOT_WIDTH))
            .max_w_full()
            .h(px(theme::E2E_SHOT_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .overflow_hidden()
            .rounded(px(radius::MEDIUM))
            .bg(rgb(theme.code_bg))
            .pressable(Look::Row, true, theme)
            .border(px(theme::BORDER_WIDTH))
            .border_color(rgb(theme.border))
            .focusable_bordered(theme)
            .on_press(
                true,
                cx.listener(move |shell, _, window, cx| {
                    shell.open_floating(project, file.clone(), window, cx);
                }),
            )
            .child(content)
            .into_any_element()
    }

    pub(crate) fn pick_e2e_case(
        &mut self,
        id: Ulid,
        case: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(ui) = self.e2es.get_mut(&id) {
            ui.model.pick_case(case);
            ui.model.in_case = true;
            ui.typing = false;
            ui.diagnostics_open = false;
            ui.case_scroll.set_offset(Default::default());
        }
        self.reread_e2e_shots(id, window, cx);
        cx.notify();
    }

    /// Text input (IME) for the filter: the focused pane's.
    fn e2e_field_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(PaneKey::E2e(id)) = self.focused_key(window) {
            self.e2e_key_down(id, event, window, cx);
        }
    }

    pub(crate) fn e2e_key_down(
        &mut self,
        id: Ulid,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.e2es.get_mut(&id) else {
            return;
        };
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        let plain = !modifiers.modified();
        // Keys also bubble up from the pane's buttons: those keep Enter and Space.
        let on_root = ui.focus.is_focused(window);
        // No field is drawn while the list is not: nothing types into it.
        let field = ui.model.has_list();
        let typing = field && ui.typing && on_root;
        match key {
            "tab" if !(modifiers.control || modifiers.alt || modifiers.platform) => {
                self.e2e_tab(id, !modifiers.shift, window, cx);
            }
            "up" | "down" if plain => {
                if let Some(row) = ui.model.step(if key == "up" { -1 } else { 1 }) {
                    ui.list_scroll.scroll_to_item(row, ScrollStrategy::Nearest);
                }
                ui.diagnostics_open = false;
                ui.case_scroll.set_offset(Default::default());
                self.want_e2e_shots_at_rest(id, window, cx);
            }
            "enter" if plain && on_root => {
                ui.typing = false;
                ui.model.in_case = true;
            }
            "escape" if plain && typing => ui.typing = false,
            // Back, when the case shows alone.
            "escape" if plain && ui.model.in_case && !ui.list_drawn.get() => {
                ui.model.in_case = false;
                window.focus(&ui.focus, cx);
            }
            "/" if plain && field && !typing => {
                ui.typing = true;
                ui.model.in_case = false;
                window.focus(&ui.focus, cx);
            }
            _ if typing => match field_edit(&event.keystroke, cx) {
                Some(edit) => edit.apply(&mut ui.model.filter, cx),
                None => return,
            },
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Tab and Shift+Tab inside the pane: the filter (it has no focus handle of its own), then
    /// the buttons. Past either end the pane has the keyboard.
    fn e2e_tab(
        &mut self,
        id: Ulid,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.e2es.get_mut(&id) else {
            return;
        };
        let on_root = ui.focus.is_focused(window);
        let was_typing = std::mem::take(&mut ui.typing) && on_root;
        if on_root && forward && !was_typing && ui.list_drawn.get() {
            ui.typing = true;
            return;
        }
        if was_typing && !forward {
            return;
        }
        if forward {
            window.focus_next(cx);
        } else {
            window.focus_prev(cx);
        }
        if !ui.focus.contains_focused(window, cx) {
            window.focus(&ui.focus, cx);
            ui.typing = !forward && !on_root && ui.list_drawn.get();
        }
    }
}

/// A dropdown button's content.
pub(crate) fn chevron_label(label: String, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(space::XS))
        .child(
            div()
                .max_w(px(theme::E2E_LABEL_WIDTH))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .child(label),
        )
        .child(icon_svg(
            Icon::ChevronDown,
            theme::ICON_SIZE_SMALL,
            theme.text_subtle,
        ))
}

/// A row of the case list; all rows are as tall (`uniform_list`).
fn e2e_case_row(
    id: Ulid,
    row: usize,
    case: &E2eCase,
    picked: bool,
    theme: &Theme,
    cx: &Context<'_, Shell>,
) -> gpui::Stateful<gpui::Div> {
    let (icon, color) = look(Kind::of(&case.result), theme);
    let case_id = case.id.clone();
    with_pick(
        div()
            .id(("e2e-case", row))
            .w_full()
            .flex()
            .items_center()
            .gap(px(space::S))
            .px(px(space::S))
            .py(px(space::XS))
            .rounded(px(radius::CHIP)),
        picked,
        theme,
    )
    .pressable_unless(picked, Look::Row, theme)
    .on_press(
        true,
        cx.listener(move |shell, _, window, cx| {
            shell.pick_e2e_case(id, &case_id, window, cx);
        }),
    )
    .child(icon_svg(icon, theme::ICON_SIZE_SMALL, color))
    .child(
        div()
            .flex_1()
            .min_w_0()
            .child(
                div()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .child(one_line(&case.title).into_owned()),
            )
            .child(
                div()
                    .flex()
                    .gap(px(space::S))
                    .child(muted(case.id.clone(), theme))
                    .child(muted(case.result.clone(), theme).text_color(rgb(color))),
            ),
    )
}

fn copy_ci_button(theme: &Theme) -> gpui::Stateful<gpui::Div> {
    button("e2e-copy-ci", "Copy command", theme, false)
        .focus_stop(theme)
        .on_click(|_, _, cx| {
            cx.write_to_clipboard(ClipboardItem::new_string("npm --prefix e2e ci".into()));
        })
}
