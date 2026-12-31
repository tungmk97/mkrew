//! The connection picker (the `+` row's "Database") and the connection dialog (ADR 0123).

use mkrew_protocol::{DbConnection, DbKind, DbRemoveParams, DbSaveParams, DbSsl, DbTestParams};
use mkrew_ui::db_connect::{self, ConnectDialog, Field as DbField};

use crate::*;

/// The open connection picker: the workspace it lists, where a pick puts its pane, and where
/// the pointer was.
#[derive(Debug, Clone)]
pub(crate) struct DbPicker {
    pub(crate) project_id: Ulid,
    pub(crate) at: Option<(Ulid, PaneKey, Edge)>,
    pub(crate) position: Point<Pixels>,
}

/// What a saved new connection starts: a pane at `at` (`None` = a new tab).
#[derive(Debug, Clone)]
pub(crate) struct DbThen {
    pub(crate) at: Option<(Ulid, PaneKey, Edge)>,
}

/// The element id of a text field of the dialog.
fn field_id(field: DbField) -> &'static str {
    match field {
        DbField::Name => "db-field-name",
        DbField::Path => "db-field-path",
        DbField::Host => "db-field-host",
        DbField::Port => "db-field-port",
        DbField::Database => "db-field-database",
        DbField::User => "db-field-user",
        DbField::Password => "db-field-password",
        DbField::EnvFile => "db-field-env-file",
        DbField::EnvKey => "db-field-env-key",
    }
}

impl Shell {
    /// The `+` row's "Database" (and the `▾` menu's): without a connection in the workspace the
    /// dialog opens (and starts the pane once saved); else a menu at the pointer lists the
    /// connections, then "New connection…".
    pub(crate) fn start_db_picker(
        &mut self,
        at: Option<(Ulid, PaneKey, Edge)>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(project_id) = (at.as_ref().map(|(project, ..)| *project))
            .or_else(|| self.tab_scope(window).map(|(project, _)| project))
            .or(self.workspace_in(window))
        else {
            return;
        };
        // The picker rebuilds its rows each frame, so it fills in when `db.list` answers.
        if (self.db_connections.as_ref())
            .is_some_and(|list| !list.iter().any(|c| c.project_id == project_id))
        {
            return self.open_db_dialog_then(DbThen { at }, window, cx);
        }
        let position = if window.last_input_was_keyboard() {
            self.menu_anchor(&Anchor::Switcher, window, cx)
        } else {
            window.mouse_position()
        };
        self.begin_menu(window, cx);
        self.db_picker = Some(DbPicker {
            project_id,
            at,
            position,
        });
        self.finish_menu(window.last_input_was_keyboard(), window, cx);
    }

    /// The picker's rows: one per connection of the workspace (the icon, its host or file, a pencil
    /// that edits it), a separator, "New connection…".
    pub(crate) fn db_picker_rows(&self, picker: &DbPicker) -> Rows {
        let mut rows: Rows = Vec::new();
        for connection in
            (self.db_connections.iter().flatten()).filter(|c| c.project_id == picker.project_id)
        {
            let (id, at, edit) = (connection.id, picker.at.clone(), connection.clone());
            rows.push(
                MenuItem::new(
                    connection.name.clone(),
                    act(move |shell, window, cx| shell.new_db_pane(id, at.clone(), window, cx)),
                )
                .lead(Lead::Icon(Icon::Database))
                .detail(db_connect::detail(connection))
                .trail(Trail {
                    icon: Icon::Pencil,
                    tone: Tone::Normal,
                    tip: "Edit connection".into(),
                    on_hover: false,
                    action: act(move |shell, window, cx| {
                        shell.dismiss_menus(window, cx);
                        shell.open_db_dialog(Some(edit.clone()), window, cx);
                    }),
                })
                .row(),
            );
        }
        rows.push(MenuRow::Separator);
        let (project_id, at) = (picker.project_id, picker.at.clone());
        rows.push(
            MenuItem::new(
                "New connection…",
                act(move |shell, window, cx| {
                    let then = DbThen { at: at.clone() };
                    shell.show_db_dialog(
                        ConnectDialog::new(project_id, keyring()),
                        Some(then),
                        window,
                        cx,
                    );
                }),
            )
            .lead(Lead::Icon(Icon::Plus))
            .row(),
        );
        rows
    }

    pub(crate) fn render_db_picker(
        &self,
        picker: &DbPicker,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        render_menu(
            self.menu_state(),
            "db-picker",
            self.db_picker_rows(picker),
            None,
            Place::At(picker.position),
            theme,
            cx,
        )
    }

    /// Opens the dialog: `Some(connection)` edits it, `None` starts a new one for the window's
    /// workspace. Saving starts no pane.
    pub(crate) fn open_db_dialog(
        &mut self,
        edit: Option<DbConnection>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let dialog = match edit {
            Some(connection) => ConnectDialog::edit(&connection, keyring()),
            None => {
                let Some(project_id) = (self.tab_scope(window).map(|(project, _)| project))
                    .or(self.workspace_in(window))
                else {
                    return;
                };
                ConnectDialog::new(project_id, keyring())
            }
        };
        self.show_db_dialog(dialog, None, window, cx);
    }

    /// Opens a new-connection dialog whose save starts a pane (`then`).
    pub(crate) fn open_db_dialog_then(
        &mut self,
        then: DbThen,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(project_id) = (then.at.as_ref().map(|(project, ..)| *project))
            .or_else(|| self.tab_scope(window).map(|(project, _)| project))
            .or(self.workspace_in(window))
        else {
            return;
        };
        self.show_db_dialog(
            ConnectDialog::new(project_id, keyring()),
            Some(then),
            window,
            cx,
        );
    }

    fn show_db_dialog(
        &mut self,
        dialog: ConnectDialog,
        then: Option<DbThen>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // Dialogs are drawn by the primary Space window only.
        if self.host_of(window) != self.primary_host() {
            return self.in_window(self.primary_host(), cx, move |shell, window, cx| {
                window.activate_window();
                shell.show_db_dialog(dialog, then, window, cx);
            });
        }
        self.close_menus();
        self.db_dialog = Some(dialog);
        self.db_dialog_then = then;
        self.dialog_serial += 1;
        window.focus(&self.dialog_focus, cx);
        cx.notify();
    }

    pub(crate) fn close_db_dialog(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.db_dialog = None;
        self.db_dialog_then = None;
        self.focus_pane(window, cx);
        cx.notify();
    }

    /// Keys of the dialog: Tab moves between fields and buttons, Enter and Ctrl+Enter save,
    /// Esc closes; the rest edits the focused field. A password never reaches the clipboard.
    pub(crate) fn db_dialog_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let edge = (self.db_dialog.as_ref())
            .is_some_and(|dialog| dialog.at_edge(!event.keystroke.modifiers.shift));
        if self.dialog_nav(event, edge, window, cx, |shell, forward| {
            if let Some(dialog) = shell.db_dialog.as_mut() {
                dialog.enter(forward);
            }
        }) {
            return;
        }
        cx.stop_propagation();
        let Some(key) = task_dialog::dialog_key(&event.keystroke) else {
            return;
        };
        // A control has the keyboard: the fields take nothing but Esc / Ctrl+Enter.
        if self.dialog_control_focused(window)
            && !matches!(key, DialogKey::Cancel | DialogKey::Save)
        {
            return;
        }
        let paste = (key == DialogKey::Paste)
            .then(|| cx.read_from_clipboard().and_then(|item| item.text()))
            .flatten();
        let Some(dialog) = self.db_dialog.as_mut() else {
            return;
        };
        let focus = dialog.focus;
        match key {
            DialogKey::Cancel => return self.close_db_dialog(window, cx),
            DialogKey::Save | DialogKey::Enter => return self.save_db_dialog(window, cx),
            DialogKey::SwitchField => dialog.step(!event.keystroke.modifiers.shift),
            DialogKey::Paste => {
                if let Some(text) = paste {
                    dialog.insert(&text);
                }
            }
            DialogKey::Insert(text) => {
                dialog.insert(&text);
            }
            // The password stays in its field.
            DialogKey::Copy | DialogKey::Cut if focus == DbField::Password => {}
            other => {
                copy_selection(&other, dialog.input(focus), cx);
                dialog.input_mut(focus).edit(&other);
            }
        }
        cx.notify();
    }

    /// "Browse…": the OS file picker for the SQLite file; the path is shortened to the
    /// workspace folder when the file lies in it.
    pub(crate) fn pick_db_file(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose database".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let path = match picked.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let Some(path) = path else { return };
            let _ = Shell::answer(&this, cx, |shell, _, cx| {
                let folder = shell
                    .db_dialog
                    .as_ref()
                    .and_then(|dialog| {
                        (shell.sidebar.projects().iter()).find(|p| p.id == dialog.project_id)
                    })
                    .map(|project| PathBuf::from(&project.path));
                if let Some(dialog) = shell.db_dialog.as_mut() {
                    dialog.set_path(&db_connect::shorten_path(folder.as_deref(), &path));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// "Test connection": `db.test` with what the form holds; the result shows under the fields.
    pub(crate) fn test_db_dialog(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        let Some(dialog) = self.db_dialog.as_mut() else {
            return;
        };
        let (built, password) = match dialog.build() {
            Ok(built) => built,
            Err(error) => {
                dialog.error = Some(error);
                cx.notify();
                return;
            }
        };
        if !dialog.begin() {
            return;
        }
        let serial = self.dialog_serial;
        let call = connection.call::<()>(Request::DbTest(DbTestParams {
            connection: built,
            password,
        }));
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = call.await.map_err(|error| format!("{error:#}"));
            let _ = Shell::answer(&this, cx, |shell, _, cx| {
                if shell.dialog_serial == serial
                    && let Some(dialog) = shell.db_dialog.as_mut()
                {
                    dialog.finish_test(result);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// "Save": `db.save`, then the cache is read again, then (a new connection from the `+`
    /// row) the pane opens; panes already on an edited connection load their tables again.
    pub(crate) fn save_db_dialog(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        let Some(dialog) = self.db_dialog.as_mut() else {
            return;
        };
        let (built, password) = match dialog.build() {
            Ok(built) => built,
            Err(error) => {
                dialog.error = Some(error);
                cx.notify();
                return;
            }
        };
        if !dialog.begin() {
            return;
        }
        let serial = self.dialog_serial;
        let call = connection.call::<DbConnection>(Request::DbSave(DbSaveParams {
            connection: built,
            password,
        }));
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let saved = call.await.map_err(|error| format!("{error:#}"));
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                let open = shell.dialog_serial == serial && shell.db_dialog.is_some();
                match saved {
                    Err(error) => {
                        if open {
                            if let Some(dialog) = shell.db_dialog.as_mut() {
                                dialog.failed(error);
                            }
                            cx.notify();
                        } else {
                            tracing::warn!("db.save failed: {error}");
                        }
                    }
                    Ok(saved) => {
                        let then = if open {
                            let then = shell.db_dialog_then.take();
                            shell.close_db_dialog(window, cx);
                            // A dialog kept over a reconnect may split a pane that is gone
                            // (other session ids): the new pane gets its own tab then.
                            then.map(|mut then| {
                                then.at = then.at.filter(|(project, key, _)| {
                                    (shell.tabs.get(project))
                                        .is_none_or(|tabs| tabs.tab_with(key).is_some())
                                });
                                then
                            })
                        } else {
                            None
                        };
                        let id = saved.id;
                        shell.refresh_db_connections_then(
                            Some(Box::new(move |shell, window, cx| {
                                let panes: Vec<Ulid> = (shell.dbs.iter())
                                    .filter(|(_, ui)| ui.connection == id)
                                    .map(|(pane, _)| *pane)
                                    .collect();
                                for pane in panes {
                                    shell.load_db_tables(pane, window, cx);
                                }
                                if let Some(then) = then {
                                    shell.new_db_pane(id, then.at, window, cx);
                                }
                            })),
                            window,
                            cx,
                        );
                    }
                }
            });
        })
        .detach();
    }

    /// "Delete connection" (edit mode): asks, then `db.remove`; panes on it say
    /// "Connection removed." once the cache is read again.
    pub(crate) fn remove_db_dialog(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(id) = self.db_dialog.as_ref().and_then(|dialog| dialog.editing) else {
            return;
        };
        let name = (self.db_connections.iter().flatten())
            .find(|c| c.id == id)
            .map_or("this connection", |c| c.name.as_str())
            .to_owned();
        let answer = window.prompt(
            PromptLevel::Critical,
            &format!("Delete the connection {name}?"),
            Some("Its saved password goes with it. Panes showing it say Connection removed."),
            &task_dialog::DELETE_ANSWERS,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if !task_dialog::confirms_delete(answer.await.ok()) {
                return;
            }
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                let Some(connection) = shell.connected_or_toast(cx) else {
                    return;
                };
                // By what it edits: the dialog may have been kept over a reconnect meanwhile.
                let Some(dialog) = shell
                    .db_dialog
                    .as_mut()
                    .filter(|dialog| dialog.editing == Some(id))
                else {
                    return;
                };
                if !dialog.begin() {
                    return;
                }
                let serial = shell.dialog_serial;
                let call = connection.call::<()>(Request::DbRemove(DbRemoveParams { id }));
                cx.notify();
                cx.spawn_in(window, async move |this, cx| {
                    let removed = call.await.map_err(|error| format!("{error:#}"));
                    let _ = Shell::answer(&this, cx, |shell, window, cx| match removed {
                        Ok(()) => {
                            if shell.dialog_serial == serial && shell.db_dialog.is_some() {
                                shell.close_db_dialog(window, cx);
                            }
                            shell.refresh_db_connections(window, cx);
                        }
                        Err(error) => {
                            if shell.dialog_serial == serial
                                && let Some(dialog) = shell.db_dialog.as_mut()
                            {
                                dialog.failed(error);
                            }
                            cx.notify();
                        }
                    });
                })
                .detach();
            });
        })
        .detach();
    }

    pub(crate) fn render_db_dialog(
        &self,
        dialog: &ConnectDialog,
        window: &Window,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let text_focused = self.dialog_focus.is_focused(window);
        let caption = |text: &'static str| {
            div()
                .text_size(font_size::META)
                .font_weight(FontWeight(weight::MEDIUM))
                .text_color(rgb(theme.text_dim))
                .child(text)
        };
        // One text field with its caption (a password is drawn as dots).
        let field = |which: DbField, cx: &mut Context<'_, Self>| {
            let shown = if which == DbField::Password {
                db_connect::mask(dialog.input(which))
            } else {
                dialog.input(which).clone()
            };
            let input = caret_field(
                field_id(which),
                &shown,
                which.placeholder(dialog.secret),
                dialog.focus == which && text_focused,
                theme,
                cx,
                move |shell, caret| {
                    if let Some(dialog) = shell.db_dialog.as_mut() {
                        dialog.click(which, caret.at, caret.extend, caret.clicks);
                    }
                },
            );
            let input = if which == DbField::Path && !self.target.is_machine() {
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::XS))
                    .child(div().flex_1().min_w_0().child(input))
                    .child(
                        quiet_button("db-browse", "Browse…", theme)
                            .focus_stop(theme)
                            .tooltip(tooltip(theme, "Choose the database file", ""))
                            .on_click(cx.listener(|shell, _, window, cx| {
                                shell.pick_db_file(window, cx);
                            })),
                    )
                    .into_any_element()
            } else {
                input.into_any_element()
            };
            div()
                .flex()
                .flex_col()
                .gap(px(space::XS))
                .child(caption(which.label(dialog.secret)))
                .child(input)
        };
        // A Postgres connection picks where its password comes from; the keyring one is the
        // `Password` field, the env ones the two env fields (all in `rows` above).
        let secrets = (dialog.kind == DbKind::Postgres).then(|| {
            let mut bar = segmented(theme);
            let secrets = dialog.secrets();
            for (index, secret) in secrets.iter().copied().enumerate() {
                bar = bar.child(
                    segment(
                        ("db-secret", secret as usize),
                        dialog.secret == secret,
                        theme,
                    )
                    .child(ConnectDialog::secret_label(secret))
                    .focusable_bordered(theme)
                    .chip_arrows(index, secrets.len())
                    .on_click(cx.listener(move |shell, _, _, cx| {
                        if let Some(dialog) = shell.db_dialog.as_mut() {
                            dialog.set_secret(secret);
                        }
                        cx.notify();
                    })),
                );
            }
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(space::XS))
                .child(caption("Password source"))
                .child(bar)
        });
        // The Name first, the type, then the kind's own fields; the host and the port share a line.
        let mut name_row = None;
        let mut rows: Vec<gpui::AnyElement> = Vec::new();
        // The password source comes right before the fields it decides.
        let mut secrets = secrets;
        for which in dialog.visible() {
            if matches!(
                which,
                DbField::Password | DbField::EnvFile | DbField::EnvKey
            ) {
                rows.extend(secrets.take().map(|bar| bar.into_any_element()));
            }
            match which {
                DbField::Name => name_row = Some(field(DbField::Name, cx).into_any_element()),
                DbField::Port => {}
                DbField::Host => rows.push(
                    div()
                        .flex()
                        .gap(px(space::M))
                        .child(div().flex_1().min_w_0().child(field(DbField::Host, cx)))
                        .child(
                            div()
                                .w(px(theme::DB_PORT_WIDTH))
                                .child(field(DbField::Port, cx)),
                        )
                        .into_any_element(),
                ),
                other => rows.push(field(other, cx).into_any_element()),
            }
        }
        let kind = |id: &'static str,
                    index: usize,
                    target: DbKind,
                    label: &'static str,
                    cx: &mut Context<'_, Self>| {
            segment(id, dialog.kind == target, theme)
                .child(label)
                .focusable_bordered(theme)
                .chip_arrows(index, 2)
                .on_click(cx.listener(move |shell, _, _, cx| {
                    if let Some(dialog) = shell.db_dialog.as_mut() {
                        dialog.set_kind(target);
                    }
                    cx.notify();
                }))
        };
        let kinds = div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(space::XS))
            .child(caption("Type"))
            .child(
                segmented(theme)
                    .child(kind("db-kind-sqlite", 0, DbKind::Sqlite, "SQLite", cx))
                    .child(kind(
                        "db-kind-postgres",
                        1,
                        DbKind::Postgres,
                        "PostgreSQL",
                        cx,
                    )),
            );
        let ssl = dialog.shows_ssl().then(|| {
            let mut bar = segmented(theme);
            for (index, (mode, label)) in [
                (DbSsl::Disable, "Disable"),
                (DbSsl::Prefer, "Prefer"),
                (DbSsl::Require, "Require"),
            ]
            .into_iter()
            .enumerate()
            {
                bar = bar.child(
                    segment(("db-ssl", mode as usize), dialog.ssl == mode, theme)
                        .child(label)
                        .focusable_bordered(theme)
                        .chip_arrows(index, 3)
                        .on_click(cx.listener(move |shell, _, _, cx| {
                            if let Some(dialog) = shell.db_dialog.as_mut() {
                                dialog.ssl = mode;
                            }
                            cx.notify();
                        })),
                );
            }
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(space::XS))
                .child(caption("SSL"))
                .child(bar)
        });
        let read_only = self.db_read_only_check(dialog.read_only, theme, cx);
        let tested = dialog.tested.as_ref().map(|result| match result {
            Ok(()) => notice(theme.success_text, "Connection works.".to_owned()).into_any_element(),
            Err(error) => error_note(error.clone(), theme).into_any_element(),
        });
        // Taller than the window: the body scrolls, the head and the foot stay.
        let max_height = (window.viewport_size().height - px(space::XXL * 2.0)).max(px(0.0));
        let fields = div()
            .id("db-dialog-body")
            .flex()
            .flex_col()
            .gap(px(space::L))
            .min_h_0()
            // Room for the scroll bar over the right edge.
            .pr(px(theme::SCROLLBAR_WIDTH))
            .overflow_y_scroll()
            .track_scroll(&self.db_dialog_scroll)
            .children(name_row)
            .child(kinds)
            .children(rows)
            .children(secrets)
            .children(ssl)
            .child(read_only)
            .children(tested)
            .children(dialog.error.clone().map(|error| error_note(error, theme)));
        let body = dialog_body().child(
            div()
                .relative()
                .flex()
                .flex_col()
                .min_h_0()
                .child(fields)
                .child(scrollbar::bar(
                    scrollbar::Source::Handle(self.db_dialog_scroll.clone()),
                    Rc::clone(&self.db_dialog_drag),
                    theme,
                )),
        );
        let editing = dialog.editing.is_some();
        let foot = dialog_foot(theme)
            .children(editing.then(|| {
                danger_button("db-delete", "Delete connection", theme)
                    .focus_stop(theme)
                    .tooltip(tooltip(
                        theme,
                        "Remove the connection and its saved password",
                        "",
                    ))
                    .on_click(cx.listener(|shell, _, window, cx| {
                        shell.remove_db_dialog(window, cx);
                    }))
            }))
            .child(div().flex_1())
            .child(if dialog.busy {
                disabled_button("db-test", "Test connection", theme, false)
            } else {
                secondary_button("db-test", "Test connection", theme)
                    .focus_stop(theme)
                    .tooltip(tooltip(theme, "Connect once to see if it works", ""))
                    .on_click(cx.listener(|shell, _, window, cx| {
                        shell.test_db_dialog(window, cx);
                    }))
            })
            .child(if dialog.busy {
                disabled_button("db-save", "Save", theme, true)
            } else {
                primary_button("db-save", "Save", Some("↵".to_owned()), theme)
                    .focus_stop_filled(theme)
                    .tooltip(tooltip(theme, "Save the connection", "Enter"))
                    .on_click(cx.listener(|shell, _, window, cx| {
                        shell.save_db_dialog(window, cx);
                    }))
            });
        let project = (self.sidebar.projects().iter())
            .find(|p| p.id == dialog.project_id)
            .map(|p| p.name.clone());
        let panel = dialog_frame(
            floating_panel("db-dialog", theme)
                .w(px(theme::DIALOG_WIDTH))
                .max_h(max_height)
                .dialog_root(
                    &self.dialog_focus,
                    true,
                    cx.listener(Self::dialog_guard),
                    cx.listener(Self::db_dialog_key_down),
                )
                .relative()
                .child(self.typing(&self.dialog_focus, Self::db_dialog_key_down, cx)),
            DialogHead {
                wrap: false,
                icon: Icon::Database,
                tone: DialogTone::Normal,
                title: if editing {
                    "Edit connection".into()
                } else {
                    "New connection".into()
                },
                sub: project.map(Into::into),
            },
            Some(dialog_close("db-dialog-close", theme).on_click(cx.listener(
                |shell, _, window, cx| {
                    shell.close_db_dialog(window, cx);
                },
            ))),
            Some(body),
            Some(foot),
            theme,
        );
        Self::modal_shade("db-dialog-shade", panel, cx)
    }

    /// The "Read-only" check box row (the Run setup's check, with its own tooltip).
    fn db_read_only_check(
        &self,
        checked: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id("db-read-only")
            .flex()
            .items_center()
            .gap(px(space::S))
            // The box lines up with the fields' left edge (the row's own border is outside it).
            .ml(px(-theme::BORDER_WIDTH))
            .py(px(space::XS))
            .rounded(px(radius::CHIP))
            .border(px(theme::BORDER_WIDTH))
            .border_color(gpui::transparent_black())
            .text_size(font_size::BODY)
            .text_color(rgb(theme.text))
            .pressable(Look::Row, true, theme)
            .focus_stop(theme)
            .tooltip(tooltip(
                theme,
                "Refuse every write on this connection",
                "Space",
            ))
            .child(check_box("db-read-only-box", checked, theme))
            .child("Read-only")
            .on_press(
                true,
                cx.listener(|shell, _, _, cx| {
                    if let Some(dialog) = shell.db_dialog.as_mut() {
                        dialog.read_only = !dialog.read_only;
                    }
                    cx.notify();
                }),
            )
    }
}

/// The OS keyring holds passwords on Windows and macOS (`ConnectDialog::keyring`).
fn keyring() -> bool {
    cfg!(any(windows, target_os = "macos"))
}
