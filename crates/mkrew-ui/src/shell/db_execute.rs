//! The Execute area of the Database pane: SQL tabs, the editor, the results grid and the log.

use super::db_grid::{GridBody, GridColumn, GridKind, GridSpec};
use super::plain_editor::EditorSlot;
use crate::*;
use mkrew_protocol::{DbCancelParams, DbPaneSaveParams, DbQueryParams, DbQueryReply, DbTarget};
use mkrew_ui::db_execute::{self, Log};
use mkrew_ui::db_view::{Area, ConnState, Focus as DbFocus, Load};

impl Shell {
    /// Tabs, toolbar, editor, results and log of the Execute area.
    pub(crate) fn render_db_execute(
        &self,
        id: Ulid,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.db_tabs_row(id, theme, cx))
            .child(self.db_execute_toolbar(id, theme, cx))
            .child(self.render_plain_editor(
                EditorSlot::Sql(id),
                Self::db_key_down,
                theme,
                window,
                cx,
            ))
            .child(self.db_results(id, theme, window, cx))
            .child(self.db_log(id, theme))
            .into_any_element()
    }

    /// `SQL 1 ×`, `SQL 2 ×`, `+`.
    fn db_tabs_row(&self, id: Ulid, theme: &Theme, cx: &mut Context<'_, Self>) -> gpui::AnyElement {
        let Some(ui) = self.dbs.get(&id) else {
            return div().into_any_element();
        };
        let chips = ui.model.tabs.iter().enumerate().map(|(index, tab)| {
            let active = index == ui.model.current;
            let close = div()
                .id(("db-tab-close", index))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .size(theme::rems_px(theme::ICON_SIZE))
                .rounded(px(radius::SMALL))
                .pressable(Look::Icon, true, theme)
                .tooltip(tooltip(theme, "Close tab", ""))
                .child(icon_svg(Icon::X, theme::ICON_SIZE_SMALL, theme.text_subtle))
                .on_press(
                    true,
                    cx.listener(move |shell, _, window, cx| {
                        // The chip under the × would select the tab that is going.
                        cx.stop_propagation();
                        shell.close_sql_tab(id, index, window, cx);
                    }),
                );
            div()
                .id(("db-tab", index))
                .flex_none()
                .flex()
                .items_center()
                .gap(px(space::XS))
                .h(theme::rems_px(theme::TAB_CHIP_HEIGHT))
                .pl(px(space::S))
                .pr(px(space::XS))
                .rounded(px(radius::CHIP))
                .border(px(theme::BORDER_WIDTH))
                .border_color(if active {
                    gpui::Hsla::from(gpui::rgba(theme.layer[1]))
                } else {
                    gpui::transparent_black()
                })
                .when(active, |el| el.bg(rgb(theme.surface_raised)))
                .text_size(font_size::BODY)
                .text_color(rgb(if active { theme.text } else { theme.text_muted }))
                .whitespace_nowrap()
                .pressable_unless(active, Look::Chip, theme)
                .child(tab.title.clone())
                .child(close)
                .on_press(
                    true,
                    cx.listener(move |shell, _, window, cx| {
                        shell.select_sql_tab(id, index, window, cx);
                    }),
                )
        });
        let add = icon_button("db-tab-add", Icon::Plus, theme)
            .tooltip(tooltip(theme, "New SQL tab", ""))
            .on_click(cx.listener(move |shell, _, window, cx| shell.add_sql_tab(id, window, cx)));
        div()
            .id("db-tabs")
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::XS))
            .px(px(space::L))
            .pb(px(space::S))
            .overflow_x_scroll()
            .children(chips)
            .child(add)
            .into_any_element()
    }

    /// Execute (primary, with its shortcut), Execute line, and Stop while a query runs.
    fn db_execute_toolbar(&self, id: Ulid, theme: &Theme, cx: &mut Context<'_, Self>) -> gpui::Div {
        let Some(ui) = self.dbs.get(&id) else {
            return div();
        };
        let running = ui.model.running;
        let keys = self.keymap.label(Command::DbExecute);
        let line_keys = self.keymap.label(Command::DbExecuteLine);
        let execute = if running {
            disabled_button("db-execute", "Execute", theme, true).into_any_element()
        } else {
            primary_button("db-execute", "Execute", Some(keys.clone()), theme)
                .tooltip(tooltip(theme, "Run the editor, or the selection", keys))
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.run_db_query(id, false, window, cx)
                }))
                .into_any_element()
        };
        let line =
            if running {
                disabled_icon_button("db-execute-line", Icon::Play, theme.text_disabled, theme)
                    .into_any_element()
            } else {
                icon_button("db-execute-line", Icon::Play, theme)
                    .tooltip(tooltip(theme, "Execute current statement", line_keys))
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.run_db_query(id, true, window, cx)
                    }))
                    .into_any_element()
            };
        let stop = running.then(|| {
            icon_button_in("db-stop", Icon::Square, theme.danger_text, theme)
                .tooltip(tooltip(theme, "Stop", self.keymap.label(Command::DbStop)))
                .on_click(
                    cx.listener(move |shell, _, window, cx| shell.stop_db_query(id, window, cx)),
                )
        });
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::S))
            .px(px(space::L))
            .pb(px(space::S))
            .child(execute)
            .child(line)
            .children(stop)
    }

    /// Keys of the SQL editor. Keys the editor does not take (Ctrl+Enter, window shortcuts) go on
    /// to the keymap.
    pub(crate) fn sql_key_down(
        &mut self,
        id: Ulid,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.plain_editor_key(EditorSlot::Sql(id), event, cx) == Some(true) {
            // The highlight follows once typing pauses; the state is saved a second later.
            self.highlight_sql(id, true, window, cx);
            self.save_db_pane_state(id, cx);
        }
    }

    /// Highlights the shown tab's SQL off the UI thread; `delayed` waits for typing to pause.
    /// The text is read after the wait, so the last text wins.
    pub(crate) fn highlight_sql(
        &mut self,
        id: Ulid,
        delayed: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let background = cx.background_executor().clone();
        cx.spawn_in(window, async move |this, cx| {
            if delayed {
                background.timer(theme::REHIGHLIGHT_DELAY).await;
            }
            let Ok(Some((tab, version, text))) = this.update(cx, |shell, _| {
                let ui = shell.dbs.get(&id)?;
                let tab = ui.model.tabs.get(ui.model.current)?;
                Some((ui.model.current, tab.editor.version(), tab.editor.text()))
            }) else {
                return;
            };
            let code = background
                .spawn(async move { highlight::fenced(Some("sql"), &text) })
                .await;
            let _ = this.update(cx, |shell, cx| {
                let Some(ui) = shell.dbs.get_mut(&id) else {
                    return;
                };
                // Typed on, or another tab shown, meanwhile: the next highlight is the one.
                let same = ui.model.current == tab
                    && ui
                        .model
                        .tabs
                        .get(tab)
                        .is_some_and(|t| t.editor.version() == version);
                if same {
                    ui.sql.code = Some(code);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// `Results · N rows` (and `showing first N rows` when cut), then the grid of the last
    /// statement that returned rows.
    fn db_results(
        &self,
        id: Ulid,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let Some(ui) = self.dbs.get(&id) else {
            return div();
        };
        let shown = match &ui.model.result {
            Load::Ready(reply) => db_execute::shown_rows(reply),
            _ => None,
        };
        let header = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::S))
            .px(px(space::L))
            .py(px(space::XS))
            .child(
                div()
                    .text_size(font_size::BODY)
                    .font_weight(FontWeight(weight::MEDIUM))
                    .text_color(rgb(theme.text))
                    .child(db_execute::results_title(
                        shown.map(|shown| shown.rows.len()),
                    )),
            )
            .children(shown.filter(|shown| shown.truncated).map(|shown| {
                div()
                    .text_size(font_size::META)
                    .text_color(rgb(theme.text_muted))
                    .child(db_execute::truncated_note(shown.rows.len()))
            }));
        let note = |text: &'static str| {
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .text_size(font_size::BODY)
                .text_color(rgb(theme.text_muted))
                .child(text)
                .into_any_element()
        };
        let body = match (&ui.model.result, shown) {
            (Load::Loading, _) => note("Running…"),
            (Load::Failed(_), _) => note("No results."),
            (Load::Idle, _) => note("Run a query to see its rows here."),
            (Load::Ready(_), None) => note("This script returned no rows."),
            (Load::Ready(_), Some(shown)) => {
                let numbers = db_execute::number_columns(shown.columns.len(), shown.rows);
                let columns = (shown.columns.iter().zip(numbers))
                    .map(|(name, number)| GridColumn {
                        name: name.clone(),
                        tip: name.clone(),
                        foreign: false,
                        number,
                    })
                    .collect();
                let body = if shown.rows.is_empty() {
                    GridBody::Note {
                        text: "No rows.".into(),
                        error: false,
                    }
                } else {
                    GridBody::Rows(shown.rows.len())
                };
                let spec = GridSpec {
                    id,
                    kind: GridKind::Result,
                    columns,
                    widths: db_execute::result_widths(
                        shown.columns,
                        shown.rows,
                        theme::DB_COLUMN_MAX_CHARS,
                    ),
                    body,
                    first_row: 0,
                };
                self.render_db_grid(spec, window, theme, cx)
            }
        };
        div()
            .flex_1()
            .min_h(px(theme::DB_EDITOR_MIN_HEIGHT))
            .flex()
            .flex_col()
            .border_t(px(theme::BORDER_WIDTH))
            .border_color(rgb(theme.divider))
            .child(header)
            .child(body)
    }

    /// The mono log under the results: a left bar in success, danger or (a note) muted color,
    /// the lines of the log built when the run ended (`DbPaneUi::run_log`).
    fn db_log(&self, id: Ulid, theme: &Theme) -> gpui::Div {
        let Some(ui) = self.dbs.get(&id) else {
            return div();
        };
        let running = Log {
            ok: true,
            neutral: true,
            lines: vec!["Running…".to_owned()],
        };
        let log = match (&ui.model.result, &ui.run_log) {
            (Load::Idle, _) => return div(),
            (Load::Loading, _) => &running,
            (_, Some(log)) => log,
            (_, None) => return div(),
        };
        let bar = if log.neutral {
            theme.text_muted
        } else if log.ok {
            theme.success_text
        } else {
            theme.danger_text
        };
        div()
            .flex_none()
            .flex()
            .mx(px(space::L))
            .mt(px(space::S))
            .mb(px(space::S))
            .rounded(px(radius::MEDIUM))
            .overflow_hidden()
            .bg(rgb(theme.code_bg))
            .child(
                div()
                    .flex_none()
                    .w(px(theme::PANE_ACCENT_WIDTH))
                    .bg(rgb(bar)),
            )
            .child(
                div()
                    .id("db-log")
                    .flex_1()
                    .min_w_0()
                    .max_h(px(theme::DB_LOG_MAX_HEIGHT))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .px(px(space::M))
                    .py(px(space::S))
                    .font_family(theme.terminal_font_family.clone())
                    .text_size(font_size::META)
                    .children(log.lines.iter().enumerate().map(|(index, line)| {
                        let color = if index == 0 { bar } else { theme.text_muted };
                        div().text_color(rgb(color)).child(line.clone())
                    })),
            )
    }

    /// Execute (`line_only` false) or Execute line: the selection, else the statement at the
    /// caret or the whole editor. One run at a time; Stop cancels it. A reply of an older run
    /// (`run_serial`) or of a replaced daemon connection (`epoch`) is dropped.
    pub(crate) fn run_db_query(
        &mut self,
        id: Ulid,
        line_only: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.dbs.get(&id) else {
            return;
        };
        if ui.model.running || !matches!(ui.model.conn, ConnState::Ready) {
            return;
        }
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        let Some(ui) = self.dbs.get_mut(&id) else {
            return;
        };
        let Some(tab) = ui.model.tabs.get(ui.model.current) else {
            return;
        };
        let lines = tab.editor.lines();
        let text = lines.join("\n");
        let caret = db_execute::offset_of(lines, tab.editor.cursor());
        let selection = (tab.editor.selection()).map(|range| {
            db_execute::offset_of(lines, range.start)..db_execute::offset_of(lines, range.end)
        });
        let Some(run) = db_execute::sql_to_run(&text, selection, caret, line_only) else {
            return self.toast_info("Nothing to execute.", cx);
        };
        let was_browse = ui.model.area != Area::Execute;
        ui.model.running = true;
        ui.stopped = false;
        ui.run_log = None;
        ui.model.result = Load::Loading;
        ui.result_selected = None;
        ui.run_serial += 1;
        ui.run_first_line = run.first_line;
        let (serial, epoch) = (ui.run_serial, ui.epoch);
        let params = DbQueryParams {
            target: DbTarget {
                pane: id,
                connection: ui.connection,
            },
            sql: run.sql,
        };
        let call = connection.call::<DbQueryReply>(Request::DbQuery(params));
        // A run from the Browse area (the palette, a key) shows the editor it ran.
        if was_browse {
            self.db_set_area(id, Area::Execute, window, cx);
        }
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let got = call.await.map_err(|error| format!("{error:#}"));
            let _ = Shell::answer(&this, cx, |shell, _, cx| {
                let Some(ui) = shell.dbs.get_mut(&id) else {
                    return;
                };
                if ui.run_serial != serial || ui.epoch != epoch {
                    return;
                }
                ui.model.running = false;
                let stopped = std::mem::take(&mut ui.stopped);
                match got {
                    Ok(reply) => {
                        ui.run_log = Some(db_execute::log(&reply, ui.run_first_line));
                        ui.model.result = Load::Ready(reply);
                    }
                    // Stop answers `cancelled`.
                    Err(message) if stopped && message == "cancelled" => {
                        ui.run_log = Some(Log::stopped());
                        ui.model.result = Load::Failed("Stopped.".to_owned());
                    }
                    Err(message) => {
                        ui.run_log = Some(Log::failed(&message));
                        ui.model.result = Load::Failed(message);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Stop: `db.cancel`. The running request answers with `cancelled`, which ends the run.
    pub(crate) fn stop_db_query(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.dbs.get(&id).is_some_and(|ui| ui.model.running) {
            return;
        }
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        if let Some(ui) = self.dbs.get_mut(&id) {
            // The `cancelled` answer is the user's own doing, not a failure.
            ui.stopped = true;
        }
        let call = connection.call::<()>(Request::DbCancel(DbCancelParams { pane: id }));
        cx.spawn_in(window, async move |this, cx| {
            if let Err(error) = call.await {
                let message = format!("{error:#}");
                let _ = Shell::answer(&this, cx, |shell, _, cx| shell.toast_error(message, cx));
            }
        })
        .detach();
    }

    /// A new tab, shown, with the keyboard in its editor.
    pub(crate) fn add_sql_tab(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(ui) = self.dbs.get_mut(&id) {
            db_execute::add_tab(&mut ui.model);
            ui.model.focus = DbFocus::Sql;
            window.focus(&ui.focus, cx);
        }
        self.db_tab_changed(id, window, cx);
    }

    pub(crate) fn close_sql_tab(
        &mut self,
        id: Ulid,
        index: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(ui) = self.dbs.get_mut(&id) {
            db_execute::close_tab(&mut ui.model, index);
        }
        self.db_tab_changed(id, window, cx);
    }

    pub(crate) fn select_sql_tab(
        &mut self,
        id: Ulid,
        index: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let changed = (self.dbs.get_mut(&id)).is_some_and(|ui| {
            let changed = db_execute::select_tab(&mut ui.model, index);
            if changed {
                ui.model.focus = DbFocus::Sql;
                window.focus(&ui.focus, cx);
            }
            changed
        });
        if changed {
            self.db_tab_changed(id, window, cx);
        }
    }

    /// The shown tab changed or a tab came or went: its highlight and the saved state follow.
    fn db_tab_changed(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.highlight_sql(id, false, window, cx);
        self.save_db_pane_state(id, cx);
        cx.notify();
    }

    /// `db.pane_save` of the pane's SQL tabs and Browse state, one second after the last change.
    /// A newer change bumps `save_serial`, so only the last timer sends. Nothing is sent before
    /// `db.pane` answered (`started`: the model would still hold the default state and overwrite
    /// the stored one), for a pane that is gone, or while there is no connection.
    pub(crate) fn save_db_pane_state(&mut self, id: Ulid, cx: &mut Context<'_, Self>) {
        let Some(ui) = self.dbs.get_mut(&id).filter(|ui| ui.started) else {
            return;
        };
        ui.save_serial += 1;
        let serial = ui.save_serial;
        ui.save_due = true;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(theme::DB_SAVE_DELAY).await;
            let Ok(Some((connection, params))) = this.update(cx, |shell, _| {
                let ui =
                    (shell.dbs.get_mut(&id)).filter(|ui| ui.save_serial == serial && ui.started)?;
                let connection = shell.connection.clone()?;
                ui.save_due = false;
                let target = DbTarget {
                    pane: id,
                    connection: ui.connection,
                };
                Some((
                    connection,
                    DbPaneSaveParams {
                        target,
                        state: ui.model.state(),
                    },
                ))
            }) else {
                return;
            };
            if let Err(error) = connection.call::<()>(Request::DbPaneSave(params)).await {
                tracing::warn!("db.pane_save failed: {error:#}");
            }
        })
        .detach();
    }
}
