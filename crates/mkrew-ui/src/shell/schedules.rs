//! The right panel's Schedules tab: loading, row actions and rendering (SPEC §10, ADR 0127).

use chrono::TimeZone as _;
use mkrew_protocol::{
    RunStatus, Schedule, ScheduleListParams, ScheduleRef, ScheduleRun, ScheduleRunsParams,
    ScheduleUpdateParams,
};
use mkrew_ui::schedules::{self, ListKey, SchedulesView};
use serde::de::{DeserializeOwned, IgnoredAny};

use crate::*;

/// Runs listed under an expanded schedule.
const RUNS_SHOWN: u32 = 10;

fn status_color(status: RunStatus, theme: &Theme) -> u32 {
    match schedules::status_tone(status) {
        schedules::Tone::Good => theme.status_done,
        schedules::Tone::Warn => theme.status_needs_input,
        schedules::Tone::Bad => theme.status_exited,
    }
}

/// A status dot and its word (`started 5m`, `failed`).
fn status_line(status: RunStatus, text: String, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(space::XS))
        .child(status_dot(status_color(status, theme), false))
        .child(meta_line(theme, text.into()))
}

impl Shell {
    /// Ctrl+Shift+6: the right panel on the Schedules tab; from a view without the panel,
    /// Terminals first.
    pub(crate) fn show_schedules_panel(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.workspace_in(window).is_none() {
            return;
        }
        if !self.panel_view(self.space_host(window)) {
            self.show_view(View::Terminals, window, cx);
        }
        self.show_panel_tab(PanelTab::Schedules, window, cx);
        // Without loaded tabs the Terminals view draws no panel: nothing to focus.
        if (self.workspace_in(window)).is_some_and(|id| self.tabs.contains_key(&id)) {
            window.focus(&self.schedules_focus, cx);
        }
    }

    /// `schedule.list` of `project_id`, and the expanded row's runs again.
    pub(crate) fn refresh_schedules(
        &mut self,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        (self.schedules.entry(project_id))
            .or_insert_with(|| SchedulesView::new(project_id))
            .stale = false;
        let listed = connection.call::<Vec<Schedule>>(Request::ScheduleList(ScheduleListParams {
            project_id: Some(project_id),
        }));
        cx.spawn_in(window, async move |this, cx| {
            let listed = listed.await.map_err(|error| format!("{error:#}"));
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                let Some(view) = shell.schedules.get_mut(&project_id) else {
                    return;
                };
                view.loaded(listed);
                let expanded = view.expanded;
                shell.reapply_edits();
                if let Some(id) = expanded {
                    shell.load_schedule_runs(project_id, id, window, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// `schedule.changed`: a tab on screen is refreshed, a hidden one is forgotten so it loads
    /// when it is shown.
    pub(crate) fn schedules_event(
        &mut self,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let shown = self.spaces_shown().any(|(key, shown)| {
            shown == Some(project_id) && self.schedules_shown(HostId::Space(key))
        });
        if shown {
            self.refresh_schedules(project_id, window, cx);
        } else {
            if let Some(view) = self.schedules.get_mut(&project_id) {
                view.forget();
            }
            self.arrivals.forget(("schedules", project_id));
        }
    }

    fn load_schedule_runs(
        &mut self,
        project_id: Ulid,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        let call = connection.call::<Vec<ScheduleRun>>(Request::ScheduleRuns(ScheduleRunsParams {
            id,
            limit: RUNS_SHOWN,
        }));
        cx.spawn_in(window, async move |this, cx| {
            let runs = call.await.map_err(|error| format!("{error:#}"));
            let _ = Shell::answer(&this, cx, |shell, _, cx| {
                // Another row may have been expanded meanwhile.
                if let Some(view) = shell.schedules.get_mut(&project_id)
                    && view.expanded == Some(id)
                {
                    view.runs = Some(runs);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Sends a `schedule.*` request; an error is a toast, `done` gets the reply. Changes come
    /// back as `schedule.changed`, which refreshes the list.
    fn schedule_request<T: DeserializeOwned + 'static>(
        &mut self,
        request: Request,
        failed: &'static str,
        done: impl FnOnce(&mut Shell, T, &mut Context<'_, Shell>) + 'static,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        let call = connection.call::<T>(request);
        cx.spawn_in(window, async move |this, cx| {
            let reply = call.await;
            let _ = Shell::answer(&this, cx, |shell, _, cx| match reply {
                Ok(reply) => done(shell, reply, cx),
                Err(error) => shell.toast_error(format!("{failed}: {error:#}"), cx),
            });
        })
        .detach();
    }

    fn set_schedule_enabled(
        &mut self,
        id: Ulid,
        enabled: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let request = Request::ScheduleUpdate(ScheduleUpdateParams {
            id,
            enabled: Some(enabled),
            ..Default::default()
        });
        let edits = vec![Edit::ScheduleEnabled(id, enabled)];
        self.send_edit(edits, request, "Cannot change the schedule", window, cx);
    }

    /// `schedule.run_now`; the row says "Starting…" until the answer, and asks only once.
    fn run_schedule_now(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        if !self.run_now_pending.insert(id) {
            return;
        }
        let call = connection.call::<ScheduleRun>(Request::ScheduleRunNow(ScheduleRef { id }));
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let reply = call.await;
            let _ = Shell::answer(&this, cx, |shell, _, cx| {
                shell.run_now_pending.remove(&id);
                match reply {
                    Ok(run) if run.status == RunStatus::Failed => {
                        let why = run.error.as_deref().unwrap_or("unknown error");
                        shell.toast_error(format!("Run failed: {why}"), cx);
                    }
                    Ok(_) => {}
                    Err(error) => {
                        shell.toast_error(format!("Cannot run the schedule: {error:#}"), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_schedule_runs(
        &mut self,
        project_id: Ulid,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(view) = self.schedules.get_mut(&project_id) else {
            return;
        };
        view.select(id);
        if view.toggle_expanded(id) {
            self.load_schedule_runs(project_id, id, window, cx);
        }
        cx.notify();
    }

    pub(crate) fn open_schedule_menu(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.begin_menu(window, cx);
        self.schedule_menu = Some(id);
        self.finish_menu(window.last_input_was_keyboard(), window, cx);
    }

    /// Runs `change`, which the daemon caused (a list read again, the tab of a Run now), without
    /// taking the keyboard off the Schedules list: keys typed for the list must not reach a
    /// terminal.
    pub(crate) fn keep_schedules_focus(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        change: impl FnOnce(&mut Shell, &mut Window, &mut Context<'_, Shell>),
    ) {
        let held = self.schedules_focus.is_focused(window);
        change(self, window, cx);
        if held && self.schedules_shown(self.space_host(window)) {
            window.focus(&self.schedules_focus, cx);
        }
    }

    /// ↑ ↓ move, Enter edits, Space switches on or off, R runs now (Shift+F10 is the menu).
    fn schedules_key_down(
        &mut self,
        project_id: Ulid,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // A menu or a dialog has a focus of its own; the rows' buttons take none.
        if !self.schedules_focus.is_focused(window) || event.keystroke.modifiers.modified() {
            return;
        }
        let Some(key) = schedules::list_key(&event.keystroke.key, event.is_held) else {
            return;
        };
        let scroll = self
            .host_view(self.space_host(window))
            .schedules_scroll
            .clone();
        let Some(view) = self.schedules.get_mut(&project_id) else {
            return;
        };
        match key {
            ListKey::Up | ListKey::Down => {
                if let Some(row) = view.step(key == ListKey::Down) {
                    scroll.scroll_to_item(row);
                }
            }
            ListKey::Held => {}
            ListKey::Edit | ListKey::Toggle | ListKey::RunNow => {
                let Some(schedule) = view.cursor() else {
                    return;
                };
                let (id, enabled) = (schedule.id, schedule.enabled);
                match key {
                    ListKey::Edit => {
                        let schedule = schedule.clone();
                        self.open_schedule_dialog(project_id, Some(schedule), window, cx);
                    }
                    ListKey::Toggle => self.set_schedule_enabled(id, !enabled, window, cx),
                    _ => self.run_schedule_now(id, window, cx),
                }
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// The listed schedule `id`.
    fn listed_schedule(&self, id: Ulid) -> Option<&Schedule> {
        (self.schedules.values())
            .filter_map(|view| view.list.as_ref()?.as_ref().ok())
            .flatten()
            .find(|s| s.id == id)
    }

    /// The `⋯` menu of a schedule row.
    pub(crate) fn schedule_menu_rows(&self, id: Ulid) -> Rows {
        vec![
            MenuItem::new(
                "Edit",
                act(move |shell, window, cx| {
                    if let Some(s) = shell.listed_schedule(id).cloned() {
                        shell.open_schedule_dialog(s.project_id, Some(s), window, cx);
                    }
                }),
            )
            .lead(Lead::Icon(Icon::Pencil))
            .keys("Enter")
            .row(),
            MenuItem::new(
                "Delete",
                act(move |shell, window, cx| shell.delete_schedule(id, window, cx)),
            )
            .lead(Lead::Icon(Icon::Trash2))
            .tone(Tone::Danger)
            .row(),
        ]
    }

    /// Asks, then `schedule.delete`.
    fn delete_schedule(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        let name = (self.listed_schedule(id)).map_or("this schedule", |s| s.name.as_str());
        let answer = window.prompt(
            PromptLevel::Critical,
            &format!("Delete the schedule {name}?"),
            Some("Its run history goes with it. Sessions it started stay."),
            &task_dialog::DELETE_ANSWERS,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if !task_dialog::confirms_delete(answer.await.ok()) {
                return;
            }
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                shell.schedule_request(
                    Request::ScheduleDelete(ScheduleRef { id }),
                    "Cannot delete the schedule",
                    |_, _: IgnoredAny, _| {},
                    window,
                    cx,
                );
            });
        })
        .detach();
    }

    /// The Schedules tab: the shown workspace's schedules, the expanded one with its runs.
    pub(crate) fn render_schedules_panel(
        &self,
        project_id: Ulid,
        now: i64,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let view = self.schedules.get(&project_id);
        // Some paths bring the tab on screen without a refresh (and `schedule.changed` drops a
        // hidden tab's data), so a shown tab with no or a stale entry asks here.
        // `refresh_schedules` makes a fresh one before it sends, so this cannot loop.
        if view.is_none_or(|view| view.stale) && self.connection.is_some() {
            let this = cx.weak_entity();
            window.defer(cx, move |window, cx| {
                let _ = this.update(cx, |shell, cx| {
                    if shell
                        .schedules
                        .get(&project_id)
                        .is_none_or(|view| view.stale)
                    {
                        shell.refresh_schedules(project_id, window, cx);
                    }
                });
            });
        }
        let body = match view.and_then(|view| view.list.as_ref()) {
            None => message(theme, None, "Loading schedules…".into(), None).into_any_element(),
            Some(Err(error)) => message(
                theme,
                None,
                "Cannot read the schedules.".into(),
                Some(error.clone().into()),
            )
            .into_any_element(),
            Some(Ok(list)) if list.is_empty() => empty_state(
                theme,
                None,
                Some("No schedules yet"),
                "Run an agent prompt or a command at a set time.".into(),
                None,
            )
            .child(
                primary_button("schedule-empty-new", "New schedule", None, theme)
                    .mt(px(space::XS))
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.open_schedule_dialog(project_id, None, window, cx);
                    })),
            )
            .into_any_element(),
            Some(Ok(list)) => {
                let menu_here = self.menu_host == self.space_host(window);
                let cursor = (self.schedules_focus.is_focused(window))
                    .then(|| view.and_then(SchedulesView::cursor).map(|s| s.id))
                    .flatten();
                div()
                    .id("schedules-list")
                    .track_scroll(&self.host_view(self.space_host(window)).schedules_scroll)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .px(px(space::XS))
                    .children(list.iter().map(|s| {
                        let menu_open = menu_here && self.schedule_menu == Some(s.id);
                        let picked = menu_open || cursor == Some(s.id);
                        let row = self.schedule_row(s, (picked, menu_open), now, theme, cx);
                        let runs = view
                            .filter(|view| view.expanded == Some(s.id))
                            .map(|view| self.schedule_runs_block(project_id, view, theme, cx));
                        arrive(
                            SharedString::from(format!("schedule-arrive-{}", s.id)),
                            self.arrivals.fresh(("schedule", s.id), Instant::now()),
                            div().flex_none().child(row).children(runs),
                        )
                    }))
                    .into_any_element()
            }
        };
        div()
            .id("schedules-panel")
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.schedules_focus)
            .on_key_down(cx.listener(move |shell, event: &KeyDownEvent, window, cx| {
                shell.schedules_key_down(project_id, event, window, cx);
            }))
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(space::M))
                    .py(px(space::XS))
                    .child(section_title("Schedules", theme))
                    .child(
                        icon_button_in("schedule-new", Icon::Plus, theme.text_muted, theme)
                            .tooltip(tooltip(theme, "New schedule", ""))
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                shell.open_schedule_dialog(project_id, None, window, cx);
                            })),
                    ),
            )
            .child(body)
            .into_any_element()
    }

    fn schedule_row(
        &self,
        s: &Schedule,
        (picked, menu_open): (bool, bool),
        now: i64,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let (project_id, id, enabled) = (s.project_id, s.id, s.enabled);
        let group = SharedString::from(format!("schedule-{id}"));
        let last = if self.run_now_pending.contains(&id) {
            Some(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::XS))
                    .child(meta_line(theme, "Starting…".into()))
                    .child(loading_dots(status::now_ms(), rgb(theme.text_muted))),
            )
        } else {
            s.last_run.as_ref().map(|run| {
                let text = format!(
                    "{} {}",
                    schedules::status_word(run.status),
                    git_history::age(run.at, now)
                );
                status_line(run.status, text, theme)
            })
        };
        let run_now = row_action(
            SharedString::from(format!("schedule-run-{id}")),
            icon_svg(Icon::Play, theme::ICON_SIZE_SMALL, theme.text_muted),
            theme,
        )
        .tooltip(tooltip(theme, "Run now", "R"))
        .on_click(cx.listener(move |shell, _, window, cx| {
            // Not the row's expand.
            cx.stop_propagation();
            shell.run_schedule_now(id, window, cx);
        }));
        let more = row_action(
            SharedString::from(format!("schedule-more-{id}")),
            icon_svg(Icon::Ellipsis, theme::ICON_SIZE_SMALL, theme.text_muted),
            theme,
        )
        .tooltip(tooltip(theme, "More", ""))
        .on_click(cx.listener(move |shell, _, window, cx| {
            cx.stop_propagation();
            shell.open_schedule_menu(id, window, cx);
        }));
        list_row(group.clone(), picked, theme)
            .group(group.clone())
            .child(
                toggle(
                    SharedString::from(format!("schedule-enabled-{id}")),
                    enabled,
                    true,
                    theme,
                )
                .tooltip(tooltip(
                    theme,
                    if enabled { "Turn off" } else { "Turn on" },
                    "Space",
                ))
                .on_click(cx.listener(move |shell, _, window, cx| {
                    cx.stop_propagation();
                    shell.set_schedule_enabled(id, !enabled, window, cx);
                })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(div().truncate().child(s.name.clone()))
                    .child(meta_line(theme, schedules::subtitle(s, now).into()).truncate())
                    .children(last),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .when(!menu_open, |el| {
                        el.opacity(opacity::HIDDEN)
                            .group_hover(group, |style| style.opacity(opacity::FULL))
                    })
                    .child(run_now)
                    .child(div().child(more).when(menu_open, |el| {
                        el.child(render_menu(
                            self.menu_state(),
                            "schedule-menu",
                            self.schedule_menu_rows(id),
                            None,
                            Place::Dropdown,
                            theme,
                            cx,
                        ))
                    })),
            )
            .on_click(cx.listener(move |shell, _, window, cx| {
                shell.toggle_schedule_runs(project_id, id, window, cx);
            }))
    }

    /// The newest runs of the expanded schedule.
    fn schedule_runs_block(
        &self,
        project_id: Ulid,
        view: &SchedulesView,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let block = div()
            .flex()
            .flex_col()
            .gap(px(space::XS))
            .pl(px(space::XL))
            .pr(px(space::M))
            .pb(px(space::S));
        let runs = match &view.runs {
            None => return block.child(meta_line(theme, "Loading runs…".into())),
            Some(Err(error)) => {
                let text = format!("Cannot read the runs: {error}");
                return block.child(meta_line(theme, text.into()));
            }
            Some(Ok(runs)) if runs.is_empty() => {
                return block.child(meta_line(theme, "No runs yet.".into()));
            }
            Some(Ok(runs)) => runs,
        };
        block.children(runs.iter().map(|run| {
            let at = chrono::Local
                .timestamp_millis_opt(run.at)
                .single()
                .map_or_else(String::new, |at| at.format("%d/%m %H:%M").to_string());
            // A session that is gone has nothing to open.
            let session = run
                .session_id
                .filter(|id| self.sidebar.sessions().iter().any(|s| s.id == *id));
            let open = session.map(|session| {
                row_action(
                    SharedString::from(format!("schedule-open-{}", run.id)),
                    schedules::open_label(run.status),
                    theme,
                )
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.show_session_here(project_id, session, window, cx);
                }))
            });
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(space::S))
                        .child(meta_line(theme, at.into()))
                        .child(status_line(
                            run.status,
                            schedules::status_word(run.status).to_owned(),
                            theme,
                        ))
                        .when(run.manual, |el| el.child(meta_line(theme, "manual".into())))
                        .children(open),
                )
                .children(run.error.clone().map(|error| {
                    div()
                        .text_size(font_size::META)
                        .text_color(rgb(theme.text_dim))
                        .child(error)
                }))
        }))
    }
}
