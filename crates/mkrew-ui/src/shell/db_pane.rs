//! The Database pane (SPEC §20N): header, connection states, the Browse toolbar and footer, and the key router.

use super::db::DbMenu;
use super::db_grid::{GridBody, GridColumn, GridKind, GridSpec};
use crate::*;
use mkrew_protocol::DbConnection;
use mkrew_ui::db_grid::{self, Jump};
use mkrew_ui::db_view::{Area, ConnState, Focus as DbFocus, Load};

impl Shell {
    /// The pane of a database connection, drawn inside `pane_frame`.
    pub(crate) fn render_db_pane(
        &self,
        _project_id: Ulid,
        id: Ulid,
        _is_focused: bool,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let Some(ui) = self.dbs.get(&id) else {
            return message(theme, None, "Opening the database…".into(), None)
                .size_full()
                .into_any_element();
        };
        let connection = (self.db_connections.iter().flatten()).find(|c| c.id == ui.connection);
        let name = connection.map_or("database", |c| c.name.as_str());
        let body =
            match &ui.model.conn {
                ConnState::Connecting => div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(space::M))
                    .child(orbit_mark(status::now_ms(), theme.status_working))
                    .child(
                        div()
                            .text_size(font_size::BODY)
                            .text_color(rgb(theme.text_muted))
                            .child(format!("Connecting to {name}…")),
                    )
                    .into_any_element(),
                ConnState::Failed(error) => {
                    message(theme, Some("Cannot connect"), error.clone().into(), None)
                        .flex_1()
                        .child(
                            div()
                                .flex()
                                .gap(px(space::S))
                                .mt(px(space::XS))
                                .child(button("db-retry", "Retry", theme, true).on_click(
                                    cx.listener(move |shell, _, window, cx| {
                                        shell.load_db_tables(id, window, cx);
                                    }),
                                ))
                                .child(
                                    button("db-edit-connection", "Edit connection", theme, false)
                                        .on_click(cx.listener(move |shell, _, window, cx| {
                                            shell.edit_db_connection(id, window, cx);
                                        })),
                                ),
                        )
                        .into_any_element()
                }
                ConnState::NeedsPassword => self.db_password_form(id, name, window, theme, cx),
                ConnState::Removed => message(theme, None, "Connection removed.".into(), None)
                    .flex_1()
                    .child(div().mt(px(space::XS)).child(
                        button("db-removed-close", "Close", theme, true).on_click(cx.listener(
                            move |shell, _, window, cx| shell.close_db_pane(id, window, cx),
                        )),
                    ))
                    .into_any_element(),
                ConnState::Ready => match ui.model.area {
                    Area::Browse => self.db_browse(id, theme, window, cx),
                    Area::Execute => self.render_db_execute(id, theme, window, cx),
                },
            };
        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .font_family(theme.ui_font_family.clone())
            .bg(rgb(theme.surface))
            .track_focus(&ui.focus)
            .on_key_down(cx.listener(Self::db_key_down))
            .child(self.db_header(id, connection, theme, cx))
            .child(body)
            .children(
                self.db_cell_menu
                    .filter(|menu| menu.pane == id)
                    .map(|menu| {
                        render_menu(
                            self.menu_state(),
                            "db-cell-menu",
                            self.db_cell_menu_rows(&menu),
                            None,
                            Place::At(menu.position),
                            theme,
                            cx,
                        )
                    }),
            )
            .into_any_element()
    }

    /// Icon, muted prefix and name; Browse / Execute; Revert, Write Changes and `⋯`.
    fn db_header(
        &self,
        id: Ulid,
        connection: Option<&DbConnection>,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let Some(ui) = self.dbs.get(&id) else {
            return div();
        };
        let (prefix, name) = connection.map(db_grid::prefix_label).unwrap_or_default();
        let ready = matches!(ui.model.conn, ConnState::Ready);
        let pending = ui.model.pending_count();
        let left = div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(space::S))
            .overflow_hidden()
            .whitespace_nowrap()
            .child(icon_svg(Icon::Database, theme::ICON_SIZE, theme.text_muted))
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .items_center()
                    .text_size(font_size::BODY)
                    .child(div().text_color(rgb(theme.text_subtle)).child(prefix))
                    .child(
                        div()
                            .font_weight(FontWeight(weight::MEDIUM))
                            .text_color(rgb(theme.text))
                            .child(name),
                    ),
            );
        let area = |label: &'static str, which: Area, name: &'static str, command: Command| {
            segment(name, ui.model.area == which, theme)
                .tooltip(tooltip(theme, label, self.keymap.label(command)))
                .child(label)
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.db_set_area(id, which, window, cx);
                }))
        };
        let segments = segmented(theme)
            .child(area(
                "Browse",
                Area::Browse,
                "db-area-browse",
                Command::DbShowBrowse,
            ))
            .child(area(
                "Execute",
                Area::Execute,
                "db-area-execute",
                Command::DbShowExecute,
            ));
        let revert = if pending > 0 {
            icon_button("db-revert", Icon::Undo2, theme)
                .tooltip(tooltip(
                    theme,
                    "Revert",
                    self.keymap.label(Command::DbRevert),
                ))
                .on_click(cx.listener(|shell, _, window, cx| {
                    shell.db_command(Command::DbRevert, window, cx);
                }))
        } else {
            disabled_icon_button("db-revert", Icon::Undo2, theme.text_disabled, theme)
                .tooltip(tooltip(theme, "Revert", ""))
        };
        let keys = self.keymap.label(Command::DbWrite);
        let write = if pending > 0 {
            primary_button(
                "db-write",
                format!("Write Changes · {pending}"),
                Some(keys.clone()),
                theme,
            )
            .tooltip(tooltip(theme, "Write the changes to the database", keys))
            .on_click(cx.listener(|shell, _, window, cx| {
                shell.db_command(Command::DbWrite, window, cx);
            }))
        } else {
            disabled_button("db-write", "Write Changes", theme, true)
        };
        let more_open = self.db_menu == Some(DbMenu::More(id));
        let more = div()
            .flex_none()
            .child(
                icon_button("db-more", Icon::Ellipsis, theme)
                    .tooltip(tooltip(theme, "More", ""))
                    // An open menu already closed on this mouse down (outside it): the click reopens it.
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.open_db_menu(DbMenu::More(id), window, cx);
                    })),
            )
            .when(more_open, |el| {
                el.child(render_menu(
                    self.menu_state(),
                    "db-more-panel",
                    self.db_menu_rows(DbMenu::More(id)),
                    None,
                    Place::Dropdown,
                    theme,
                    cx,
                ))
            });
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::S))
            .px(px(space::L))
            // One height whatever the state: the controls are hidden until the pane is up.
            .h(theme::rems_px(theme::CONTROL_HEIGHT + 2.0 * space::S))
            .child(left)
            .when(ready, |el| el.child(segments))
            .when(ready, |el| {
                el.child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(space::XS))
                        .child(revert)
                        .child(write)
                        .child(more),
                )
            })
    }

    /// The keyring entry is gone: a masked password field and Connect.
    fn db_password_form(
        &self,
        id: Ulid,
        name: &str,
        window: &Window,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let Some(ui) = self.dbs.get(&id) else {
            return div().into_any_element();
        };
        let focused = ui.focus.is_focused(window) && ui.model.focus == DbFocus::Password;
        let view = mkrew_ui::db_connect::mask(&ui.model.password);
        let field = caret_field(
            "db-password",
            &view,
            "Password",
            focused,
            theme,
            cx,
            move |shell, caret| {
                if let Some(ui) = shell.dbs.get_mut(&id) {
                    let at = mkrew_ui::db_connect::unmask_at(ui.model.password.as_str(), caret.at);
                    ui.model.password.click(at, caret.extend, caret.clicks);
                }
            },
        )
        .w(px(theme::DB_PASSWORD_WIDTH))
        .relative()
        .when(focused, |el| {
            el.child(self.typing(&ui.focus, Self::db_key_down, cx))
        })
        .on_click(cx.listener(move |shell, _, window, cx| {
            shell.db_focus_field(id, DbFocus::Password, window, cx);
        }));
        message(
            theme,
            None,
            format!("Enter the password for {name}.").into(),
            None,
        )
        .flex_1()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S))
                .mt(px(space::XS))
                .child(field)
                .child(
                    button("db-connect", "Connect", theme, true).on_click(cx.listener(
                        move |shell, _, window, cx| shell.submit_db_password(id, window, cx),
                    )),
                ),
        )
        .into_any_element()
    }

    /// Toolbar, grid and footer of the Browse area.
    fn db_browse(
        &self,
        id: Ulid,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let Some(ui) = self.dbs.get(&id) else {
            return div().into_any_element();
        };
        if matches!(&ui.model.tables, Load::Ready(tables) if tables.is_empty()) {
            return message(theme, None, "No tables in this database.".into(), None)
                .flex_1()
                .into_any_element();
        }
        let columns: Vec<GridColumn> = (ui.model.table_def().map(|table| &table.columns))
            .into_iter()
            .flatten()
            .map(|column| GridColumn {
                name: column.name.clone(),
                tip: if column.type_name.is_empty() {
                    column.name.clone()
                } else {
                    format!("{}: {}", column.name, column.type_name)
                },
                foreign: column.foreign,
                number: column.number,
            })
            .collect();
        // Counted once per page (`db_page_loaded`); a table list that changed meanwhile pads it.
        let mut widths = ui.col_widths.clone();
        widths.resize(columns.len(), theme::DB_COLUMN_MIN_CHARS);
        let body = match &ui.model.page {
            Load::Ready(page) if page.rows.is_empty() => GridBody::Note {
                text: if db_grid::has_filters(&ui.model) {
                    "No rows match the filters.".into()
                } else {
                    "No rows.".into()
                },
                error: false,
            },
            Load::Ready(page) => GridBody::Rows(page.rows.len()),
            Load::Failed(error) => GridBody::Note {
                text: error.clone(),
                error: true,
            },
            Load::Idle | Load::Loading => GridBody::Note {
                text: "Loading…".into(),
                error: false,
            },
        };
        let spec = GridSpec {
            id,
            kind: GridKind::Browse,
            columns,
            widths,
            body,
            first_row: ui.page_offset,
        };
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(self.db_browse_toolbar(id, theme, window, cx))
            .child(self.render_db_grid(spec, window, theme, cx))
            .child(self.db_footer(id, theme, window, cx))
            .into_any_element()
    }

    /// The table picker, Refresh, Clear filters (while there are any) and "Filter in any column".
    fn db_browse_toolbar(
        &self,
        id: Ulid,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let Some(ui) = self.dbs.get(&id) else {
            return div();
        };
        let tables_open = self.db_menu == Some(DbMenu::Tables(id));
        let label = (ui.model.table.as_ref())
            .map_or_else(|| "Select a table".to_owned(), db_grid::table_label);
        let picker = div()
            .flex_none()
            .w(px(theme::DB_PICKER_WIDTH))
            .child(
                dropdown_trigger("db-table", label, tables_open, true, theme).on_click(
                    cx.listener(move |shell, _, window, cx| {
                        shell.open_db_menu(DbMenu::Tables(id), window, cx);
                    }),
                ),
            )
            .when(tables_open, |el| {
                el.child(render_menu(
                    self.menu_state(),
                    "db-table-panel",
                    self.db_menu_rows(DbMenu::Tables(id)),
                    None,
                    Place::Dropdown,
                    theme,
                    cx,
                ))
            });
        let refresh = icon_button("db-refresh", Icon::RotateCw, theme)
            .tooltip(tooltip(
                theme,
                "Refresh",
                self.keymap.label(Command::DbRefresh),
            ))
            .on_click(cx.listener(move |shell, _, window, cx| shell.load_db_page(id, window, cx)));
        let clear = db_grid::has_filters(&ui.model).then(|| {
            quiet_button("db-clear-filters", "Clear filters", theme).on_click(cx.listener(
                move |shell, _, window, cx| {
                    shell.db_clear_filters(id, window, cx);
                },
            ))
        });
        let focused = ui.focus.is_focused(window) && ui.model.focus == DbFocus::Global;
        let global = caret_field_bare(
            "db-global",
            &ui.model.global,
            "Filter in any column",
            focused,
            theme,
            cx,
            move |shell, caret| {
                if let Some(ui) = shell.dbs.get_mut(&id) {
                    ui.model.global.click(caret.at, caret.extend, caret.clicks);
                }
            },
        )
        .relative()
        .when(focused, |el| {
            el.child(self.typing(&ui.focus, Self::db_key_down, cx))
        })
        .on_click(cx.listener(move |shell, _, window, cx| {
            shell.db_focus_field(id, DbFocus::Global, window, cx);
        }));
        let search = search_box(
            global,
            Some(kbd(self.keymap.label(Command::DbFilter), theme, false).into_any_element()),
            focused,
            theme,
        );
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::S))
            .px(px(space::L))
            .pb(px(space::S))
            .child(picker)
            .child(refresh)
            .children(clear)
            .child(div().flex_1())
            .child(
                div()
                    .flex_none()
                    .w(px(theme::DB_SEARCH_WIDTH))
                    .child(search),
            )
    }

    /// First / Previous / Next / Last, `1 - 500 of N`, "Loading…" while a page is on its way
    /// (the old rows stay until then), and "Go to row".
    fn db_footer(
        &self,
        id: Ulid,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let Some(ui) = self.dbs.get(&id) else {
            return div();
        };
        let (shown, total, truncated) = match &ui.model.page {
            Load::Ready(page) => (page.rows.len(), page.total, page.truncated),
            _ => (0, None, false),
        };
        let nav = db_grid::paging(ui.page_offset, shown, total, truncated);
        let jump_button = |name: &'static str, label: &'static str, jump: Jump, enabled: bool| {
            if enabled {
                quiet_button(name, label, theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.db_jump(id, jump, window, cx);
                    }))
                    .into_any_element()
            } else {
                disabled_button(name, label, theme, false).into_any_element()
            }
        };
        let buttons = [
            jump_button("db-first", "First", Jump::First, nav.first),
            jump_button("db-prev", "Previous", Jump::Prev, nav.prev),
            jump_button("db-next", "Next", Jump::Next, nav.next),
            jump_button("db-last", "Last", Jump::Last, nav.last),
        ];
        let goto_focused = ui.focus.is_focused(window) && ui.model.focus == DbFocus::Goto;
        let goto = caret_field(
            "db-goto",
            &ui.goto,
            "Row",
            goto_focused,
            theme,
            cx,
            move |shell, caret| {
                if let Some(ui) = shell.dbs.get_mut(&id) {
                    ui.goto.click(caret.at, caret.extend, caret.clicks);
                }
            },
        )
        .w(px(theme::DB_GOTO_WIDTH))
        .relative()
        .when(goto_focused, |el| {
            el.child(self.typing(&ui.focus, Self::db_key_down, cx))
        })
        .on_click(cx.listener(move |shell, _, window, cx| {
            shell.db_focus_field(id, DbFocus::Goto, window, cx);
        }));
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::S))
            .px(px(space::L))
            .py(px(space::S))
            .border_t(px(theme::BORDER_WIDTH))
            .border_color(rgb(theme.divider))
            .children(buttons)
            .child(
                div()
                    .text_size(font_size::META)
                    .text_color(rgb(theme.text_muted))
                    .child(db_grid::footer_label(
                        ui.page_offset,
                        shown,
                        total,
                        truncated,
                    )),
            )
            .when(ui.page_pending, |el| {
                el.child(orbit_mark(status::now_ms(), theme.status_working))
                    .child(
                        div()
                            .text_size(font_size::META)
                            .text_color(rgb(theme.text_muted))
                            .child("Loading…"),
                    )
            })
            .child(div().flex_1())
            .child(
                div()
                    .text_size(font_size::META)
                    .text_color(rgb(theme.text_subtle))
                    .child("Go to row"),
            )
            .child(goto)
    }

    /// Keys of a Database pane, routed by what the model says has the keyboard. Keys no
    /// field takes (Ctrl+S, Ctrl+F, Ctrl+Enter) are keymap commands that already ran, or bubble on.
    pub(crate) fn db_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(id) = self.focused_db(window) else {
            return;
        };
        let Some(focus) = self.dbs.get(&id).map(|ui| ui.model.focus) else {
            return;
        };
        match focus {
            DbFocus::Password => self.db_password_key(id, event, window, cx),
            DbFocus::Filter(index) => self.db_filter_key(id, Some(index), event, window, cx),
            DbFocus::Global => self.db_filter_key(id, None, event, window, cx),
            DbFocus::Goto => self.db_goto_key(id, event, window, cx),
            DbFocus::Grid => self.db_grid_key(id, event, window, cx),
            DbFocus::Cell => self.db_cell_key(id, event, cx),
            DbFocus::Sql => self.sql_key_down(id, event, window, cx),
        }
    }

    fn db_password_key(
        &mut self,
        id: Ulid,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        cx.stop_propagation();
        let keystroke = &event.keystroke;
        if let Some(edit) = field_edit(keystroke, cx) {
            // The secret never goes to the clipboard.
            if matches!(
                edit,
                FieldEdit::Key(
                    mkrew_ui::task_dialog::DialogKey::Copy | mkrew_ui::task_dialog::DialogKey::Cut
                )
            ) {
                return;
            }
            if let Some(ui) = self.dbs.get_mut(&id) {
                edit.apply(&mut ui.model.password, cx);
            }
            cx.notify();
            return;
        }
        if !keystroke.modifiers.modified() && keystroke.key == "enter" {
            self.submit_db_password(id, window, cx);
        }
    }

    /// A column filter (`field` = its index) or the global filter (`None`).
    fn db_filter_key(
        &mut self,
        id: Ulid,
        field: Option<usize>,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        cx.stop_propagation();
        let keystroke = &event.keystroke;
        if let Some(edit) = field_edit(keystroke, cx) {
            let Some(ui) = self.dbs.get_mut(&id) else {
                return;
            };
            let input = match field {
                Some(index) => ui.model.filters.get_mut(index),
                None => Some(&mut ui.model.global),
            };
            let Some(input) = input else {
                return;
            };
            let before = input.as_str().to_owned();
            edit.apply(input, cx);
            let changed = input.as_str() != before;
            if changed {
                self.db_filter_edited(id, window, cx);
            }
            cx.notify();
            return;
        }
        let m = keystroke.modifiers;
        if m.control || m.alt || m.platform {
            return;
        }
        let current = field.map_or(DbFocus::Global, DbFocus::Filter);
        let filters = self.dbs.get(&id).map_or(0, |ui| ui.model.filters.len());
        match (keystroke.key.as_str(), m.shift) {
            // Apply now: the pending timer is dropped by the load's `seq`.
            ("enter", _) => self.db_browse_changed(id, window, cx),
            ("escape", _) | ("down", false) => self.db_focus_field(id, DbFocus::Grid, window, cx),
            ("tab", shift) => {
                self.db_focus_field(id, db_grid::tab_field(current, !shift, filters), window, cx);
            }
            _ => {}
        }
    }

    fn db_goto_key(
        &mut self,
        id: Ulid,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        cx.stop_propagation();
        let keystroke = &event.keystroke;
        if let Some(edit) = field_edit(keystroke, cx) {
            if let Some(ui) = self.dbs.get_mut(&id) {
                edit.apply(&mut ui.goto, cx);
            }
            cx.notify();
            return;
        }
        if keystroke.modifiers.modified() {
            return;
        }
        match keystroke.key.as_str() {
            "enter" => self.db_goto_row(id, window, cx),
            "escape" => self.db_focus_field(id, DbFocus::Grid, window, cx),
            _ => {}
        }
    }
}
