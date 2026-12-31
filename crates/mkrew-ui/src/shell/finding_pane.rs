//! The Finding pane: one security finding with its code, its fix and what the fix may break
//! (SPEC §20Q, ADR 0138). One per workspace, like the diff.

use chrono::TimeZone as _;
use mkrew_protocol::security::{
    Advisory, Category, Detail, Finding, FindingIgnoreParams, FindingRef, Fix, FixState, Handling,
    Impact, Place,
};
use mkrew_ui::security_view::{self, CodeLine};
use mkrew_ui::text_box::Input;

use super::security::severity_look;
use super::security_fix::agent_label;
use super::widgets::DialogControl;
use crate::*;

/// The code of the finding, as the file is now.
enum FindingCode {
    Loading,
    /// `None`: the file ends before the place.
    Lines(Option<Vec<CodeLine>>),
    Failed(String),
}

pub(crate) struct FindingUi {
    finding: Ulid,
    pub(crate) focus: FocusHandle,
    scroll: ScrollHandle,
    code: FindingCode,
    /// The reason typed for Ignore, while it is asked.
    reason: Option<Input>,
}

fn date(at: i64) -> String {
    (chrono::Local.timestamp_millis_opt(at).single())
        .map_or_else(String::new, |at| at.format("%d %b %Y, %H:%M").to_string())
}

impl Shell {
    /// Shows finding `id` in the workspace's Finding pane, which opens in a new tab if there is
    /// none.
    pub(crate) fn open_finding(
        &mut self,
        project_id: Ulid,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.acts_here(project_id, window) {
            return self.in_workspace(project_id, window, cx, move |shell, window, cx| {
                shell.open_finding(project_id, id, window, cx);
            });
        }
        if let Some(ui) = self.security.get_mut(&project_id) {
            ui.view.selected = Some(id);
        }
        let write = (self.tabs.get_mut(&project_id)).and_then(|tabs| {
            tabs.update_leaf(&PaneKey::Finding, |leaf| {
                *leaf = Leaf::Finding { finding: id };
            })
        });
        if let Some(write) = write {
            self.save_layout(project_id, write, window, cx);
        }
        let leaf = Leaf::Finding { finding: id };
        self.place_leaf(project_id, leaf, documents::Place::NewTab, window, cx);
    }

    /// Every Finding leaf has its state and only those.
    pub(crate) fn sync_findings(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let shown: Vec<(Ulid, Option<Ulid>)> = (self.tabs.iter())
            .filter(|(project, _)| !self.loading_tabs.contains(project))
            .map(|(project, tabs)| {
                let leaf = tabs
                    .tab_with(&PaneKey::Finding)
                    .and_then(|tab| tab.layout()?.leaf_of(&PaneKey::Finding));
                let finding = match leaf {
                    Some(Leaf::Finding { finding }) => Some(*finding),
                    _ => None,
                };
                (*project, finding)
            })
            .collect();
        for (project_id, finding) in shown {
            let Some(finding) = finding else {
                self.findings.remove(&project_id);
                continue;
            };
            let old = self.findings.remove(&project_id);
            match old {
                Some(ui) if ui.finding == finding => {
                    self.findings.insert(project_id, ui);
                }
                old => {
                    let ui = FindingUi {
                        finding,
                        focus: old.map_or_else(|| cx.focus_handle(), |old| old.focus),
                        scroll: ScrollHandle::new(),
                        code: FindingCode::Loading,
                        reason: None,
                    };
                    self.findings.insert(project_id, ui);
                    self.read_finding_code(project_id, window, cx);
                }
            }
        }
    }

    /// Reads the file of the shown finding again. Not for a package: its place is the lockfile.
    pub(crate) fn read_finding_code(
        &mut self,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let Some(id) = self.findings.get(&project_id).map(|ui| ui.finding) else {
            return;
        };
        let finding = (self.security.get(&project_id)).and_then(|ui| ui.view.finding(id));
        let Some(path) = finding
            .filter(|f| !matches!(f.detail, Detail::Dependency { .. }))
            .map(|f| f.place.path.clone())
        else {
            return;
        };
        let file = FileKey::project(&path);
        let call = connection
            .call::<FsContent>(Request::FsRead(documents::read_params(project_id, &file)));
        cx.spawn_in(window, async move |this, cx| {
            let read = call.await;
            let _ = Shell::answer(&this, cx, |shell, _, cx| {
                let Some(ui) = shell.findings.get_mut(&project_id) else {
                    return;
                };
                let view = shell.security.get(&project_id).map(|ui| &ui.view);
                // Another finding was opened meanwhile, or a new scan moved this one.
                let Some((finding, list)) = view
                    .filter(|_| ui.finding == id)
                    .and_then(|view| Some((view.finding(id)?, view.found()?)))
                    .filter(|(f, _)| f.place.path == path)
                else {
                    return;
                };
                ui.code = match read {
                    Ok(FsContent {
                        content: Some(text),
                        ..
                    }) => FindingCode::Lines(security_view::code(&text, finding, &list.findings)),
                    Ok(_) => FindingCode::Failed("This file is not text, or is too large.".into()),
                    Err(error) => FindingCode::Failed(format!("Cannot read the file: {error:#}")),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn ignore_finding(
        &mut self,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.findings.get(&project_id) else {
            return;
        };
        let reason = (ui.reason.as_ref()).map_or("", |reason| reason.as_str().trim());
        if reason.is_empty() {
            return;
        }
        let id = ui.finding;
        let request = Request::SecurityIgnore(FindingIgnoreParams {
            id,
            task_id: None,
            reason: reason.to_owned(),
        });
        self.security_request::<Finding>(
            request,
            "Cannot ignore the finding",
            move |shell, _, cx| {
                // The reason stays when the request fails.
                if let Some(ui) = shell.findings.get_mut(&project_id)
                    && ui.finding == id
                {
                    ui.reason = None;
                }
                cx.notify();
            },
            window,
            cx,
        );
    }

    fn reopen_finding(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.security_request::<Finding>(
            Request::SecurityReopen(FindingRef { id, task_id: None }),
            "Cannot reopen the finding",
            |_, _, _| {},
            window,
            cx,
        );
    }

    fn open_place(
        &mut self,
        project_id: Ulid,
        place: &Place,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let line = Some(place.start_line);
        self.open_file_at(project_id, None, place.path.clone(), line, window, cx);
    }

    /// Text input (IME) for the reason.
    fn finding_field_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some((project_id, _)) = self.tab_scope(window) {
            self.finding_key_down(project_id, event, window, cx);
        }
    }

    fn finding_key_down(
        &mut self,
        project_id: Ulid,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.findings.get_mut(&project_id) else {
            return;
        };
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        let plain = !modifiers.modified();
        // Keys also bubble up from the pane's buttons: those keep Enter and Space.
        let on_root = ui.focus.is_focused(window);
        match (key, &mut ui.reason) {
            ("tab", _) if !(modifiers.control || modifiers.alt || modifiers.platform) => {
                if modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
                if !ui.focus.contains_focused(window, cx) {
                    window.focus(&ui.focus, cx);
                }
            }
            ("escape", Some(_)) if plain => {
                ui.reason = None;
                window.focus(&ui.focus, cx);
            }
            ("enter", Some(_)) if plain && on_root => self.ignore_finding(project_id, window, cx),
            (_, Some(reason)) if on_root => match field_edit(&event.keystroke, cx) {
                Some(edit) => edit.apply(reason, cx),
                None => return,
            },
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(crate) fn render_finding_pane(
        &self,
        project_id: Ulid,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let Some(ui) = self.findings.get(&project_id) else {
            return message(theme, None, "Opening the finding…".into(), None)
                .size_full()
                .into_any_element();
        };
        let pane = div()
            .id("finding-pane")
            .size_full()
            .font_family(theme.ui_font_family.clone())
            .text_size(font_size::BODY)
            .text_color(rgb(theme.text))
            .bg(rgb(theme.surface))
            .track_focus(&ui.focus)
            .on_key_down(cx.listener(move |shell, event: &KeyDownEvent, window, cx| {
                shell.finding_key_down(project_id, event, window, cx);
            }));
        let view = self.security.get(&project_id).map(|ui| &ui.view);
        let Some(finding) = view.and_then(|view| view.finding(ui.finding)) else {
            if view.is_none_or(|view| view.list.is_none()) {
                return pane
                    .child(message(theme, None, "Loading…".into(), None).size_full())
                    .into_any_element();
            }
            return pane
                .child(
                    empty_state(
                        theme,
                        Some(Icon::ShieldCheck),
                        Some("This finding is gone"),
                        "The last scan does not list it any more.".into(),
                        None,
                    )
                    .size_full()
                    .child(
                        primary_button("finding-close", "Close", None, theme)
                            .mt(px(space::XS))
                            .focus_stop_filled(theme)
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                shell.remove_leaf(project_id, PaneKey::Finding, window, cx);
                            })),
                    ),
                )
                .into_any_element();
        };
        let scanning = (view.and_then(|view| view.found())).is_some_and(|l| l.active.is_some());
        let changed = view.is_some_and(|view| view.code_changed);
        pane.child(
            div()
                .id("finding-body")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&ui.scroll)
                .child(
                    div()
                        .w_full()
                        .max_w(px(theme::FINDING_MAX_WIDTH))
                        .p(px(space::XL))
                        .flex()
                        .flex_col()
                        .gap(px(space::L))
                        .child(finding_head(finding, theme))
                        .child(self.finding_actions(project_id, finding, ui, scanning, theme, cx))
                        .children(
                            (ui.reason.as_ref())
                                .map(|r| self.reason_form(project_id, ui, r, theme, window, cx)),
                        )
                        .children(
                            self.finding_sections(project_id, finding, ui, changed, theme, cx),
                        ),
                ),
        )
        .into_any_element()
    }

    fn finding_actions(
        &self,
        project_id: Ulid,
        f: &Finding,
        ui: &FindingUi,
        scanning: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let (id, place) = (f.id, f.place.clone());
        let category = Category::of(&f.detail);
        let row = div()
            .flex()
            .flex_wrap()
            .gap(px(space::S))
            .children((f.handling == Handling::Open).then(|| {
                let finding = f.clone();
                if f.fix.as_ref().is_some_and(|fix| self.fix_runs(fix)) {
                    return disabled_button("finding-fix", "Fixing…", theme, true);
                }
                button("finding-fix", agent_label(theme), theme, true)
                    .focus_stop_filled(theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.open_fix(project_id, vec![finding.clone()], window, cx);
                    }))
            }))
            .child(
                secondary_button("finding-open-file", "Open file", theme)
                    .focusable_bordered(theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.open_place(project_id, &place, window, cx);
                    })),
            )
            .child(if scanning {
                disabled_button("finding-rescan", "Scanning…", theme, false)
            } else {
                secondary_button("finding-rescan", "Rescan", theme)
                    .tooltip(tooltip(
                        theme,
                        "Scan the workspace again",
                        self.keymap.label(Command::SecurityScan),
                    ))
                    .focusable_bordered(theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.scan_security_for(project_id, Some(category), window, cx);
                    }))
            });
        match f.handling {
            Handling::Open if ui.reason.is_none() => row.child(
                secondary_button("finding-ignore", "Ignore…", theme)
                    .focusable_bordered(theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        if let Some(ui) = shell.findings.get_mut(&project_id) {
                            ui.reason = Some(Input::default());
                            window.focus(&ui.focus, cx);
                        }
                        cx.notify();
                    })),
            ),
            Handling::Ignored => row.child(
                secondary_button("finding-reopen", "Reopen", theme)
                    .focusable_bordered(theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.reopen_finding(id, window, cx);
                    })),
            ),
            Handling::Open | Handling::Fixed => row,
        }
    }

    /// Why the finding is ignored: Mkrew needs a reason, so the next reader knows it.
    fn reason_form(
        &self,
        project_id: Ulid,
        ui: &FindingUi,
        reason: &Input,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let typing = ui.focus.is_focused(window);
        let field = caret_field(
            "finding-reason",
            reason,
            "For example: only an admin can reach this",
            typing,
            theme,
            cx,
            move |shell, caret| {
                if let Some(reason) =
                    (shell.findings.get_mut(&project_id)).and_then(|ui| ui.reason.as_mut())
                {
                    reason.click(caret.at, caret.extend, caret.clicks);
                }
            },
        )
        .when(typing, |el| {
            el.child(self.typing(&ui.focus, Self::finding_field_key, cx))
        });
        let ignore = if reason.as_str().trim().is_empty() {
            disabled_button("finding-ignore-now", "Ignore", theme, true).tooltip(tooltip(
                theme,
                "Write a reason first",
                "",
            ))
        } else {
            button("finding-ignore-now", "Ignore", theme, true)
                .focus_stop_filled(theme)
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.ignore_finding(project_id, window, cx);
                }))
        };
        section("Why is this not a problem?", theme)
            .child(field)
            .child(
                div().flex().gap(px(space::S)).child(ignore).child(
                    button("finding-ignore-cancel", "Cancel", theme, false)
                        .focus_stop(theme)
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            if let Some(ui) = shell.findings.get_mut(&project_id) {
                                ui.reason = None;
                                window.focus(&ui.focus, cx);
                            }
                            cx.notify();
                        })),
                ),
            )
    }

    fn finding_sections(
        &self,
        project_id: Ulid,
        f: &Finding,
        ui: &FindingUi,
        changed: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Vec<gpui::Div> {
        let text = security_view::explain(f);
        let mut problem = section("Problem", theme).child(text.problem);
        let mut code = None;
        match &f.detail {
            Detail::Source {
                flow, rules, cwe, ..
            } => {
                if !flow.is_empty() {
                    let mut steps: Vec<&Place> = flow.iter().collect();
                    // Two steps in one line are one link.
                    steps.dedup_by(|a, b| (&a.path, a.start_line) == (&b.path, b.start_line));
                    let links = (steps.into_iter().enumerate())
                        .map(|(at, place)| self.place_link(project_id, at, place, theme, cx));
                    problem = problem.child(meta_line(theme, "Data path".into())).child(
                        div()
                            .ml(px(-space::XS))
                            .flex()
                            .flex_col()
                            .items_start()
                            .children(links),
                    );
                }
                let cwe = cwe.map(|cwe| format!("CWE-{cwe}"));
                let source: Vec<String> = cwe.into_iter().chain(rules.iter().cloned()).collect();
                problem = problem.child(meta_line(theme, source.join(" · ").into()));
                code = Some(code_section(f, &ui.code, changed, theme));
            }
            Detail::Secret { .. } => code = Some(code_section(f, &ui.code, changed, theme)),
            Detail::Dependency { advisories, .. } => {
                problem = problem.children(advisories.iter().map(|a| advisory(a, theme)));
            }
        }
        let report = &f.impact;
        let mut impact = section("Impact on functionality", theme)
            .child(impact_line(report.impact, theme))
            .child(meta_line(
                theme,
                security_view::impact_basis(report.basis).into(),
            ));
        if !report.reason.is_empty() {
            impact = impact.child(report.reason.clone());
        }
        for (name, items) in [("Affected", &report.affected), ("Tests", &report.tests)] {
            if !items.is_empty() {
                impact = impact
                    .child(meta_line(theme, name.into()))
                    .children(items.iter().cloned());
            }
        }
        let mut history = section("History", theme)
            .child(meta_line(
                theme,
                format!("First seen {}", date(f.first_seen)).into(),
            ))
            .child(meta_line(
                theme,
                format!("Last seen {}", date(f.last_seen)).into(),
            ));
        if let Some(reason) = &f.ignore_reason {
            history = history.child(format!("Ignored: {reason}"));
        }
        let mut sections: Vec<gpui::Div> = (f.fix.iter())
            .map(|fix| self.fix_section(project_id, fix, f.handling, theme, cx))
            .collect();
        sections.push(problem);
        sections.extend(code);
        sections.extend(text.fix.map(|fix| section("Fix", theme).child(fix)));
        sections.extend([impact, history]);
        sections
    }

    /// The newest agent that was asked to fix this, and what a scan says about its work.
    fn fix_section(
        &self,
        project_id: Ulid,
        fix: &Fix,
        handling: Handling,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let task_id = fix.task_id;
        let running = self.fix_runs(fix);
        let task = self.board.task(task_id);
        let target = task.and_then(|t| t.worktree_path.is_some().then_some(task_id));
        let session = (self.sidebar.sessions().iter())
            .filter(|s| s.task_id == Some(task_id))
            .max_by_key(|s| s.started_at)
            .map(|s| s.id);
        // The workspace itself no longer has it: nothing is left to merge.
        let gone = handling == Handling::Fixed;
        let word = match security_view::fix_word(fix, running) {
            _ if gone && !running => "Fixed",
            word => word,
        };
        let state = match fix.state {
            _ if running => icon_text(Icon::Bot, word, theme.text_muted),
            _ if gone => icon_text(Icon::CircleCheck, word, theme.status_done),
            FixState::Fixed => icon_text(Icon::CircleCheck, word, theme.status_done),
            FixState::StillThere => icon_text(Icon::TriangleAlert, word, theme.status_needs_input),
            FixState::Unchecked => icon_text(Icon::CircleHelp, word, theme.text_muted),
        };
        let next = match fix.state {
            _ if running => "Mkrew scans again when the agent ends its turn.",
            _ if gone => "A scan of the workspace no longer finds it.",
            FixState::Fixed => "Merge the task, then scan the workspace.",
            FixState::StillThere => "Read what the agent says, or start another fix.",
            FixState::Unchecked => "No scan has confirmed the result yet.",
        };
        let added: Vec<_> = (fix.added.iter().enumerate())
            .map(|(at, place)| {
                let path = place.path.clone();
                let line = Some(place.start_line);
                row_action(
                    SharedString::from(format!("fix-added-{at}")),
                    format!("{path}:{}", place.start_line),
                    theme,
                )
                .focus_stop(theme)
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.open_file_at(project_id, target, path.clone(), line, window, cx);
                }))
            })
            .collect();
        section("Agent fix", theme)
            .child(state)
            .child(meta_line(theme, next.into()))
            .children(task.map(|task| meta_line(theme, format!("Task: {}", task.title).into())))
            .when(!added.is_empty(), |el| {
                el.child(icon_text(
                    Icon::TriangleAlert,
                    "New problems in the task",
                    theme.status_needs_input,
                ))
                .child(
                    div()
                        .ml(px(-space::XS))
                        .flex()
                        .flex_col()
                        .items_start()
                        .children(added),
                )
            })
            .children(session.map(|session| {
                div().flex().child(
                    secondary_button("finding-fix-session", "Open session", theme)
                        .focusable_bordered(theme)
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            shell.open_session_of(project_id, session, window, cx);
                        })),
                )
            }))
    }

    /// One step of a data path: opens the file there.
    fn place_link(
        &self,
        project_id: Ulid,
        at: usize,
        place: &Place,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let label = format!("{}. {}:{}", at + 1, place.path, place.start_line);
        let place = place.clone();
        row_action(
            SharedString::from(format!("finding-flow-{at}")),
            label,
            theme,
        )
        .focus_stop(theme)
        .on_click(cx.listener(move |shell, _, window, cx| {
            shell.open_place(project_id, &place, window, cx);
        }))
    }
}

fn section(title: &'static str, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(space::S))
        .child(section_title(title, theme))
}

/// Title, then severity, impact, confidence and place, each with its name.
fn finding_head(f: &Finding, theme: &Theme) -> gpui::Div {
    let (icon, color) = severity_look(f, theme);
    let fact = |name: &'static str, value: gpui::AnyElement| {
        div()
            .flex()
            .gap(px(space::S))
            .child(
                div()
                    .flex_none()
                    .w(px(theme::FINDING_FACT_WIDTH))
                    .text_color(rgb(theme.text_muted))
                    .child(name),
            )
            .child(div().flex_1().min_w_0().child(value))
    };
    let state = match f.handling {
        Handling::Open => None,
        Handling::Fixed => Some("Fixed"),
        Handling::Ignored => Some("Ignored"),
    };
    div()
        .flex()
        .flex_col()
        .gap(px(space::S))
        .child(
            div()
                .text_size(font_size::EMPTY_TITLE)
                .font_weight(FontWeight(weight::SEMIBOLD))
                .child(security_view::explain(f).title),
        )
        .children(state.map(|state| fact("State", state.into_any_element())))
        .child(fact(
            "Severity",
            icon_text(
                icon,
                div()
                    .text_color(rgb(color))
                    .child(security_view::severity_word(f)),
                color,
            )
            .into_any_element(),
        ))
        .child(fact(
            "Impact of the fix",
            impact_line(f.impact.impact, theme).into_any_element(),
        ))
        .child(fact(
            "Confidence",
            security_view::confidence_word(f.confidence).into_any_element(),
        ))
        .child(fact(
            "Place",
            security_view::place_path(f).into_any_element(),
        ))
}

fn impact_line(impact: Impact, theme: &Theme) -> gpui::Div {
    let word = security_view::impact_word(impact);
    if impact == Impact::High {
        return icon_text(Icon::TriangleAlert, word, theme.status_needs_input);
    }
    div().child(word)
}

fn advisory(a: &Advisory, theme: &Theme) -> gpui::Div {
    let fixed = match &a.fixed {
        Some(version) => format!("fixed in {version}"),
        None => "no fixed version".to_owned(),
    };
    div()
        .flex()
        .flex_col()
        .child(meta_line(theme, format!("{} · {fixed}", a.id).into()))
        .when(!a.summary.is_empty(), |el| el.child(a.summary.clone()))
}

/// The marked lines and those around them, read from the file now.
fn code_section(f: &Finding, code: &FindingCode, changed: bool, theme: &Theme) -> gpui::Div {
    let block = section("Code", theme);
    let lines = match code {
        FindingCode::Loading => return block.child(meta_line(theme, "Loading…".into())),
        FindingCode::Failed(error) => return block.child(meta_line(theme, error.clone().into())),
        FindingCode::Lines(None) => {
            let text = format!("Line {} is not in the file any more.", f.place.start_line);
            return block.child(meta_line(theme, text.into()));
        }
        FindingCode::Lines(Some(lines)) => lines,
    };
    let color = severity_look(f, theme).1;
    let hidden = lines.iter().any(|line| line.text == security_view::MASK);
    block
        .when(hidden, |el| {
            let text = "This file holds a secret, so its text is not shown here.";
            el.child(meta_line(theme, text.into()))
        })
        .when(changed, |el| {
            el.child(notice(
                theme.status_needs_input,
                "The code changed after the scan: the marked line may be another one.".into(),
            ))
        })
        .child(
            div()
                .id("finding-code")
                .overflow_x_scroll()
                .rounded(px(radius::MEDIUM))
                .bg(rgb(theme.code_bg))
                .py(px(space::S))
                .font_family(theme.terminal_font_family.clone())
                .text_size(font_size::META)
                .children(lines.iter().map(|line| {
                    div()
                        .flex()
                        .gap(px(space::M))
                        .px(px(space::S))
                        .whitespace_nowrap()
                        .border_l(px(theme::PANE_ACCENT_WIDTH))
                        .border_color(match line.marked {
                            true => rgb(color).into(),
                            false => gpui::transparent_black(),
                        })
                        .when(line.marked, |el| el.bg(theme.tint(color)))
                        .child(
                            div()
                                .flex_none()
                                .w(px(theme::FINDING_LINE_WIDTH))
                                .text_right()
                                .text_color(rgb(theme.text_subtle))
                                .child(line.number.to_string()),
                        )
                        .child(div().flex_none().child(line.text.replace('\t', "    ")))
                })),
        )
}
