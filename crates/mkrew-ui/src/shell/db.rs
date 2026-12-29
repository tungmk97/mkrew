//! Database panes (ADR 0123): the Shell's state per database leaf, the daemon calls that fill
//! it (`db.pane`, `db.tables`), and what closing a pane asks and tells the daemon.

use gpui::ClipboardItem;
use mkrew_protocol::{
    Cell as DbCell, DbCloseParams, DbConnection, DbListParams, DbPage, DbPaneParams,
    DbPaneSaveParams, DbPaneState, DbSaveParams, DbTable, DbTableRef, DbTablesParams, DbTarget,
    DbWriteParams, DbWriteReply, Secret,
};
use mkrew_ui::db_execute;
use mkrew_ui::db_grid::{self, GridKey, Jump, Step};
use mkrew_ui::db_view::{self, Area, CellAt, ConnState, Failure, Focus as DbFocus, Load};

use super::db_execute::SqlCode;
use super::db_grid::GridKind;

use crate::*;

/// What runs once "Discard" was answered.
type DiscardThen = Box<dyn FnOnce(&mut Shell, &mut Window, &mut Context<'_, Shell>)>;

/// What runs once `db.list` answered (it also runs when the list could not be read).
pub(crate) type DbListThen = Box<dyn FnOnce(&mut Shell, &mut Window, &mut Context<'_, Shell>)>;

/// One database pane's live state, keyed by its leaf id in `Shell.dbs`.
pub(crate) struct DbPaneUi {
    /// The workspace whose tabs hold the pane.
    pub(crate) project: Ulid,
    /// `db.pane` answered Ok and `model` holds the saved state. Task 11's
    /// `save_db_pane_state` must return until it is set: a save of the default state would
    /// overwrite the stored one. A failed `db.pane` leaves it false.
    pub(crate) started: bool,
    /// The daemon connection was replaced: `sync_dbs` reloads the pane once.
    pub(crate) restart: bool,
    /// Bumped with every replaced daemon connection; a reply of an older one is dropped.
    pub(crate) epoch: u64,
    /// The connection the pane's leaf names.
    pub(crate) connection: Ulid,
    pub(crate) model: db_view::DbPane,
    /// The pane's keyboard: every key of the pane arrives here, and `model.focus` says which
    /// field gets it.
    pub(crate) focus: FocusHandle,
    pub(crate) grid_scroll: UniformListScrollHandle,
    pub(crate) grid_drag: scrollbar::Drag,
    /// The Browse grid's sideways scroll and its bar.
    pub(crate) grid_side: ScrollHandle,
    pub(crate) grid_side_drag: scrollbar::Drag,
    pub(crate) sql_scroll: UniformListScrollHandle,
    pub(crate) sql_drag: scrollbar::Drag,
    pub(crate) result_scroll: UniformListScrollHandle,
    pub(crate) result_drag: scrollbar::Drag,
    pub(crate) result_side: ScrollHandle,
    pub(crate) result_side_drag: scrollbar::Drag,
    /// Left edge of the text of the field being typed in, for the IME and the caret.
    pub(crate) text_left: Rc<Cell<Pixels>>,
    /// Bumped by every change of the saved state; a save sent 1 s later runs only if it is
    /// still the newest (`save_db_pane_state`).
    pub(crate) save_serial: u64,
    /// The footer's "Go to row" field.
    pub(crate) goto: Input,
    /// After the next page arrives, select this row (index in the page) of column 0.
    pub(crate) goto_row: Option<usize>,
    /// The offset the page on screen was loaded at (the gutter, footer and paging read it;
    /// `model.offset` is where the next request goes).
    pub(crate) page_offset: u64,
    /// A `db.page` request, or a filter timer that will send one, is out: jumps wait.
    pub(crate) page_pending: bool,
    /// The `epoch` of the `db.page` the daemon is still answering. One at a time: the engine
    /// runs them in order, so a slow page would hold up every newer filter or sort behind it.
    pub(crate) page_flight: Option<u64>,
    /// The view changed while a page was in flight: load it once that one answers.
    pub(crate) page_again: bool,
    /// Characters per column of the page on screen, counted once per page.
    pub(crate) col_widths: Vec<usize>,
    /// A `db.write` is out: no new edit may start, so `written()` cannot clear a later one.
    pub(crate) writing: bool,
    /// The highlighted text of the shown SQL tab.
    pub(crate) sql_code: Option<SqlCode>,
    /// Counts runs: the reply of an older run (Stop, then run again) is not wanted.
    pub(crate) run_serial: u64,
    /// The editor line the running text starts on, for the log's `At line`.
    pub(crate) run_first_line: u32,
    /// The selected cell of the results grid.
    pub(crate) result_selected: Option<CellAt>,
    /// A `db.pane_save` is waiting for its 1 s timer (`save_db_pane_state`).
    pub(crate) save_due: bool,
    /// Stop was pressed for the running query: its `cancelled` reply is not an error.
    pub(crate) stopped: bool,
    /// The log under the results, built once when the run ends.
    pub(crate) run_log: Option<db_execute::Log>,
}

/// The right-click menu of a Browse cell (`Shell::db_cell_menu`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct DbCellMenu {
    pub(crate) pane: Ulid,
    pub(crate) at: CellAt,
    pub(crate) position: gpui::Point<Pixels>,
}

/// A popover of a Database pane's header (`Shell::db_menu`); the payload is the pane id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DbMenu {
    /// The Browse table / view picker.
    Tables(Ulid),
    /// The header's `⋯`: Refresh schema, Edit connection, Disconnect.
    More(Ulid),
}

/// The run of pane `ui` ends without a reply (its connection or engine is gone): the run stops
/// and a result still loading becomes a failure that says `why`.
pub(crate) fn end_db_run(ui: &mut DbPaneUi, why: &str) {
    ui.model.running = false;
    ui.stopped = false;
    if matches!(ui.model.result, Load::Loading) {
        ui.model.result = Load::Failed(why.to_owned());
        ui.run_log = Some(db_execute::Log::failed(why));
    }
}

/// Sends `request` and logs (`label`, pane `id`) a failure only. The task ends with the answer;
/// dropping it cancels the wait, not the request.
fn fire_db(
    connection: &Connection,
    request: Request,
    label: &'static str,
    id: Ulid,
    cx: &App,
) -> gpui::Task<()> {
    let reply = connection.request(request);
    cx.background_executor().spawn(async move {
        match reply.await {
            Ok(Outcome::Result(_)) => {}
            Ok(Outcome::Error(body)) => tracing::warn!(%id, "{label} failed: {}", body.message),
            Err(error) => tracing::warn!(%id, "{label} failed: {error:#}"),
        }
    })
}

/// Sends `db.pane_save` of `ui` now.
fn send_db_save(connection: &Connection, id: Ulid, ui: &DbPaneUi, cx: &App) -> gpui::Task<()> {
    let params = DbPaneSaveParams {
        target: DbTarget {
            pane: id,
            connection: ui.connection,
        },
        state: ui.model.state(),
    };
    fire_db(
        connection,
        Request::DbPaneSave(params),
        "db.pane_save",
        id,
        cx,
    )
}

impl Shell {
    /// The workspace whose tabs hold database pane `id`.
    pub(crate) fn db_project(&self, id: Ulid) -> Option<Ulid> {
        let key = PaneKey::Db(id);
        (self.tabs.iter())
            .find(|(_, tabs)| tabs.tab_with(&key).is_some())
            .map(|(project, _)| *project)
    }

    /// The database pane that has the focus of `window`.
    pub(crate) fn focused_db(&self, window: &Window) -> Option<Ulid> {
        match self.focused_key(window)? {
            PaneKey::Db(id) => Some(id),
            _ => None,
        }
    }

    /// What the tab and the drag chip of pane `id` say: its connection's name.
    pub(crate) fn db_title(&self, id: Ulid) -> &str {
        (self.dbs.get(&id))
            .and_then(|ui| {
                (self.db_connections.as_deref())?
                    .iter()
                    .find(|c| c.id == ui.connection)
            })
            .map_or("Database", |connection| connection.name.as_str())
    }

    /// Stores the connections `db.list` answered and marks the pane of every connection it no
    /// longer lists `Removed`. A failed load says the same through `db_tables_loaded`, so the
    /// order of the two replies does not matter (`db_grid::conn_failure` says it for a load that failed).
    pub(crate) fn set_db_connections(
        &mut self,
        connections: Vec<mkrew_protocol::DbConnection>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let mut back = Vec::new();
        for (id, ui) in &mut self.dbs {
            let listed = connections.iter().any(|c| c.id == ui.connection);
            if !listed {
                ui.model.conn = ConnState::Removed;
            } else if ui.model.conn == ConnState::Removed {
                // Listed again (the pane was opened for a connection newer than the last list).
                ui.model.conn = ConnState::Connecting;
                back.push(*id);
            }
        }
        self.db_connections = Some(connections);
        for id in back {
            self.load_db_tables(id, window, cx);
        }
        cx.notify();
    }

    /// A new daemon connection: every pane keeps its state (unwritten edits, typed SQL), drops
    /// what waited on the dead connection and reloads on the new one (`sync_dbs`).
    pub(crate) fn restart_db_panes(&mut self) {
        self.db_cell_menu = None;
        for ui in self.dbs.values_mut() {
            ui.epoch += 1;
            // A page reply of the dead connection fails `accepts` too.
            let _ = ui.model.next_seq();
            ui.page_pending = false;
            ui.restart = true;
            end_db_run(ui, "The connection to the daemon was lost.");
            if ui.model.conn != ConnState::Removed {
                ui.model.conn = ConnState::Connecting;
            }
            // The table list stays: the reload (`restart`) swaps it through `set_tables`, which
            // keeps the typed filters by column name.
            ui.model.page = db_view::Load::Idle;
        }
    }

    /// Every database leaf of every layout has its state, and only those: a pane whose leaf
    /// is gone (its tab closed, or the layout changed) is dropped and the daemon told to close
    /// its connection but keep its saved state (`forget: false`).
    /// A new pane asks the daemon for its saved state, then loads its tables.
    pub(crate) fn sync_dbs(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let mut leaves: HashMap<Ulid, (Ulid, Ulid)> = HashMap::new();
        for (project, tabs) in &self.tabs {
            // Tabs still loading list no leaves yet: their panes keep their state.
            if self.loading_tabs.contains(project) {
                continue;
            }
            for tab in tabs.tabs() {
                let Some(layout) = tab.layout() else { continue };
                for key in tab.keys() {
                    if let (PaneKey::Db(id), Some(Leaf::Db { db, .. })) =
                        (&key, layout.leaf_of(&key))
                    {
                        leaves.insert(*id, (*project, *db));
                    }
                }
            }
        }
        let (tabs, loading) = (&self.tabs, &self.loading_tabs);
        let gone: Vec<Ulid> = (self.dbs.iter())
            .filter(|(id, ui)| {
                db_view::pane_is_gone(
                    leaves.contains_key(id),
                    tabs.contains_key(&ui.project),
                    loading.contains(&ui.project),
                )
            })
            .map(|(id, _)| *id)
            .collect();
        for id in gone {
            if let Some(ui) = self.dbs.remove(&id) {
                // The 1 s save timer finds no pane any more: the last typed SQL goes now, ahead
                // of the close (one connection answers in order).
                if ui.started
                    && ui.save_due
                    && let Some(connection) = &self.connection
                {
                    send_db_save(connection, id, &ui, cx).detach();
                }
            }
            self.send_db_close(id, false, cx);
        }
        for (id, (project, connection)) in leaves {
            // A pane dragged to another workspace keeps its state.
            if let Some(ui) = self.dbs.get_mut(&id) {
                ui.project = project;
                // A new daemon connection (`restart_db_panes`): the pane reloads on it once.
                if std::mem::take(&mut ui.restart) {
                    if ui.started {
                        self.load_db_tables(id, window, cx);
                    } else {
                        self.start_db_pane(id, window, cx);
                    }
                }
                continue;
            }
            self.dbs.insert(
                id,
                DbPaneUi {
                    project,
                    connection,
                    model: db_view::DbPane::new(connection, DbPaneState::default()),
                    started: false,
                    restart: false,
                    epoch: 0,
                    focus: cx.focus_handle(),
                    grid_scroll: UniformListScrollHandle::new(),
                    grid_drag: scrollbar::Drag::default(),
                    grid_side: ScrollHandle::new(),
                    grid_side_drag: scrollbar::Drag::default(),
                    sql_scroll: UniformListScrollHandle::new(),
                    sql_drag: scrollbar::Drag::default(),
                    result_scroll: UniformListScrollHandle::new(),
                    result_drag: scrollbar::Drag::default(),
                    result_side: ScrollHandle::new(),
                    result_side_drag: scrollbar::Drag::default(),
                    text_left: Rc::new(Cell::new(px(0.0))),
                    save_serial: 0,
                    goto: Input::default(),
                    goto_row: None,
                    page_offset: 0,
                    page_pending: false,
                    page_flight: None,
                    page_again: false,
                    col_widths: Vec::new(),
                    writing: false,
                    sql_code: None,
                    run_serial: 0,
                    run_first_line: 1,
                    result_selected: None,
                    save_due: false,
                    stopped: false,
                    run_log: None,
                },
            );
            self.start_db_pane(id, window, cx);
        }
    }

    /// Asks for the saved state of new pane `id`, replaces the model's with it, then loads the
    /// tables. A failed `db.pane` keeps the default state (one empty SQL tab, no table).
    fn start_db_pane(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let Some(ui) = self.dbs.get(&id) else { return };
        let (connection_id, epoch) = (ui.connection, ui.epoch);
        let call = connection.call::<DbPaneState>(Request::DbPane(DbPaneParams { pane: id }));
        cx.spawn_in(window, async move |this, cx| {
            let state = call.await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                let Some(ui) = shell.dbs.get_mut(&id) else {
                    return;
                };
                // A reply of a connection that was replaced meanwhile: its pane starts over.
                if ui.epoch != epoch {
                    return;
                }
                match state {
                    // A pane that started already keeps its live state.
                    Ok(state) if !ui.started => {
                        ui.model = db_view::DbPane::new(connection_id, state);
                        ui.started = true;
                    }
                    Ok(_) => {}
                    Err(error) => tracing::warn!(%id, "db.pane failed: {error:#}"),
                }
                shell.load_db_tables(id, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Reads the table list of pane `id` (`db.tables`), which also connects it. A pane whose
    /// connection is removed loads nothing.
    pub(crate) fn load_db_tables(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let Some(ui) = self.dbs.get_mut(&id) else {
            return;
        };
        if ui.model.conn == ConnState::Removed {
            return;
        }
        // A refresh keeps the grid, the table definition and the typed filters: only a pane
        // that is not up shows the orbit.
        if !matches!(ui.model.tables, Load::Ready(_)) {
            ui.model.tables = Load::Loading;
        }
        if ui.model.conn != ConnState::Ready {
            ui.model.conn = ConnState::Connecting;
        }
        let (epoch, target) = (
            ui.epoch,
            DbTarget {
                pane: id,
                connection: ui.connection,
            },
        );
        let call = connection.request(Request::DbTables(DbTablesParams { target }));
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let reply = db_view::reply_of::<Vec<DbTable>>(call.await);
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                if shell.dbs.get(&id).is_some_and(|ui| ui.epoch == epoch) {
                    shell.db_tables_loaded(id, reply, window, cx);
                }
            });
        })
        .detach();
    }

    /// `db.tables` answered. A missing keyring password asks for it, a connection the list
    /// lacks is removed; any other failure is shown in the pane.
    fn db_tables_loaded(
        &mut self,
        id: Ulid,
        reply: Result<Vec<DbTable>, Failure>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection_id) = self.dbs.get(&id).map(|ui| ui.connection) else {
            return;
        };
        let known = (self.db_connections.iter().flatten())
            .find(|c| c.id == connection_id)
            .cloned();
        let cache_loaded = self.db_connections.is_some();
        let Some(ui) = self.dbs.get_mut(&id) else {
            return;
        };
        // Removed is sticky: a late failure must not turn it back into a retryable one.
        if ui.model.conn == ConnState::Removed {
            return;
        }
        match reply {
            Ok(tables) => {
                ui.model.conn = ConnState::Ready;
                ui.model.set_tables(tables);
                self.load_db_page(id, window, cx);
            }
            Err(failure) => {
                ui.model.conn = db_grid::conn_failure(
                    failure.code,
                    failure.message.clone(),
                    known.as_ref(),
                    cache_loaded,
                );
                if ui.model.conn == ConnState::NeedsPassword {
                    ui.model.focus = DbFocus::Password;
                }
                ui.model.tables = Load::Failed(failure.message);
            }
        }
        cx.notify();
    }

    /// Tells the daemon to close pane `id`'s connection; `forget` also deletes its saved state.
    /// Fire and forget: a failure is only logged.
    pub(crate) fn send_db_close(&self, id: Ulid, forget: bool, cx: &App) {
        let Some(connection) = &self.connection else {
            return;
        };
        fire_db(
            connection,
            Request::DbClose(DbCloseParams { pane: id, forget }),
            "db.close",
            id,
            cx,
        )
        .detach();
    }

    /// Unwritten edits of `pending` cells are about to be dropped: asks "Discard {n} unsaved
    /// changes?" (Discard / Cancel) and runs `then` on Discard only.
    /// `still_valid` is checked again after the answer: a pane or tab that went meanwhile asks nothing.
    pub(crate) fn confirm_discard_db(
        &mut self,
        pending: usize,
        detail: Option<&str>,
        still_valid: impl FnOnce(&Shell) -> bool + 'static,
        then: DiscardThen,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let answer = window.prompt(
            PromptLevel::Critical,
            &db_grid::discard_message(pending),
            detail,
            &db_grid::DISCARD_ANSWERS,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if answer.await.ok() != Some(0) {
                return;
            }
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                if still_valid(shell) {
                    then(shell, window, cx);
                }
            });
        })
        .detach();
    }

    /// Closes database pane `id` (its tab goes with its last pane). Unwritten edits ask first:
    /// "Discard {n} unsaved changes?", Discard or Cancel.
    pub(crate) fn close_db_pane(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(project_id) = self.db_project(id) else {
            return;
        };
        // An open editor counts: its text would be lost with the pane.
        self.commit_db_edit(id, cx);
        let pending = self.dbs.get(&id).map_or(0, |ui| ui.model.pending_count());
        if pending == 0 {
            return self.forget_db_pane(id, project_id, window, cx);
        }
        self.confirm_discard_db(
            pending,
            None,
            move |shell| shell.db_project(id) == Some(project_id),
            Box::new(move |shell, window, cx| shell.forget_db_pane(id, project_id, window, cx)),
            window,
            cx,
        );
    }

    /// The pane is closed for good: the daemon deletes its saved state, the Shell drops its
    /// entry first (so `sync_dbs` sends no second close), then the leaf goes.
    fn forget_db_pane(
        &mut self,
        id: Ulid,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.send_db_close(id, true, cx);
        self.dbs.remove(&id);
        self.remove_leaf(project_id, PaneKey::Db(id), window, cx);
    }

    /// Reads every saved connection of every workspace (`db.list`) into `Shell.db_connections`.
    /// Called right after connecting (before any pane loads: `db.list` is sent before the
    /// layouts are asked for, and the daemon answers inline requests in the order they came,
    /// so the cache is there when `sync_dbs` first runs) and after each save or remove.
    pub(crate) fn refresh_db_connections(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.refresh_db_connections_then(None, window, cx);
    }

    /// [`Self::refresh_db_connections`], then `then` (also when the list could not be read).
    pub(crate) fn refresh_db_connections_then(
        &mut self,
        then: Option<DbListThen>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let call = connection
            .call::<Vec<DbConnection>>(Request::DbList(DbListParams { project_id: None }));
        cx.spawn_in(window, async move |this, cx| {
            let listed = call.await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                match listed {
                    Ok(list) => shell.set_db_connections(list, window, cx),
                    Err(error) => tracing::warn!("db.list failed: {error:#}"),
                }
                cx.notify();
                if let Some(then) = then {
                    then(shell, window, cx);
                }
            });
        })
        .detach();
    }

    /// A new database pane on `connection`: in a new tab right after the active one, or on
    /// that edge of that pane (`at`), like [`Self::new_browser`].
    pub(crate) fn new_db_pane(
        &mut self,
        connection: Ulid,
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
        let place = match at {
            Some((_, key, edge)) => documents::Place::Split(key, edge),
            None => {
                if !self.acts_here(project_id, window) {
                    return self.in_workspace(project_id, window, cx, move |shell, window, cx| {
                        shell.new_db_pane(connection, None, window, cx);
                    });
                }
                self.views.insert(project_id, View::Terminals);
                if self.workspace_in(window) != Some(project_id) {
                    self.activate_workspace(self.space_host(window), project_id, window, cx);
                }
                documents::Place::NewTab
            }
        };
        self.place_leaf(project_id, Leaf::db(connection), place, window, cx);
        cx.notify();
    }

    /// The database commands (the keymap's and the palette's). Task 10 routes only
    /// `DbNewConnection`; the arms below are filled by the task named on each.
    pub(crate) fn db_command(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if command == Command::DbNewConnection {
            return self.open_db_dialog(None, window, cx);
        }
        let Some(id) = self.focused_db(window) else {
            return;
        };
        match command {
            Command::DbFilter => self.db_filter_command(id, window, cx),
            Command::DbRefresh => self.load_db_page(id, window, cx),
            Command::DbShowBrowse => self.db_set_area(id, Area::Browse, window, cx),
            Command::DbShowExecute => self.db_set_area(id, Area::Execute, window, cx),
            Command::DbWrite => self.write_db(id, window, cx),
            Command::DbRevert => self.revert_db(id, window, cx),
            Command::DbExecute => self.run_db_query(id, false, window, cx),
            Command::DbExecuteLine => self.run_db_query(id, true, window, cx),
            Command::DbStop => self.stop_db_query(id, window, cx),
            // Not a database command.
            _ => {}
        }
    }
}

impl Shell {
    /// Sends the saved state of every pane whose 1 s save timer is still waiting (the app or a
    /// window is closing).
    pub(crate) fn flush_db_saves(&mut self, cx: &App) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        for (id, ui) in &mut self.dbs {
            if ui.started && std::mem::take(&mut ui.save_due) {
                // Kept, so `on_app_quit` can wait for the daemon's answer.
                self.db_flushes.push(send_db_save(&connection, *id, ui, cx));
            }
        }
    }

    /// Closes every pane's daemon connection as the app quits (`forget: false`: the saved state
    /// stays). Kept in `db_flushes` after the saves, which the daemon handles in order.
    pub(crate) fn close_dbs(&mut self, cx: &App) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        for id in self.dbs.keys() {
            let request = Request::DbClose(DbCloseParams {
                pane: *id,
                forget: false,
            });
            self.db_flushes
                .push(fire_db(&connection, request, "db.close", *id, cx));
        }
    }
}

impl Shell {
    /// Loads the tables of every pane of the shown workspace that has not asked yet (called from
    /// `sync_panes`). Other workspaces' panes connect when their workspace shows.
    pub(crate) fn start_db_loads(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let shown = self.workspace_in(window);
        let idle: Vec<Ulid> = (self.dbs.iter())
            .filter(|(_, ui)| {
                Some(ui.project) == shown && ui.started && matches!(ui.model.tables, Load::Idle)
            })
            .map(|(id, _)| *id)
            .collect();
        for id in idle {
            self.load_db_tables(id, window, cx);
        }
    }

    /// `db.page` for the pane's table, filters, sort and offset. Every call bumps the model's
    /// `seq`, so an older reply (or a pending filter timer) is dropped; a reply of a replaced
    /// daemon connection is dropped by the epoch. While a page is in flight nothing is sent: its
    /// reply loads the newest view (`page_again`).
    pub(crate) fn load_db_page(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // Leaving the cell editor commits it (blur), also when the page is read again.
        self.commit_db_edit(id, cx);
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let Some(ui) = self.dbs.get_mut(&id) else {
            return;
        };
        let target = DbTarget {
            pane: id,
            connection: ui.connection,
        };
        let Some(params) = ui.model.page_params(target) else {
            ui.page_pending = false;
            return;
        };
        let (seq, epoch, offset) = (ui.model.next_seq(), ui.epoch, ui.model.offset);
        ui.page_pending = true;
        // The rows on screen stay while the next page loads; only an empty grid says Loading.
        if !matches!(ui.model.page, Load::Ready(_)) {
            ui.model.page = Load::Loading;
        }
        cx.notify();
        ui.page_again = ui.page_flight == Some(epoch);
        if ui.page_again {
            return;
        }
        ui.page_flight = Some(epoch);
        let call = connection.call::<DbPage>(Request::DbPage(params));
        cx.spawn_in(window, async move |this, cx| {
            let got = call.await.map_err(|error| format!("{error:#}"));
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                shell.db_page_loaded(id, (seq, epoch, offset), got, window, cx);
            });
        })
        .detach();
    }

    fn db_page_loaded(
        &mut self,
        id: Ulid,
        (seq, epoch, offset): (u64, u64, u64),
        got: Result<DbPage, String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.dbs.get_mut(&id) else {
            return;
        };
        if ui.epoch != epoch {
            return;
        }
        ui.page_flight = None;
        if !ui.model.accepts(seq) {
            // Else a filter timer is running, and it loads.
            if std::mem::take(&mut ui.page_again) {
                self.load_db_page(id, window, cx);
            }
            return;
        }
        ui.page_pending = false;
        match got {
            Ok(page) => {
                let rows = page.rows.len();
                ui.page_offset = offset;
                ui.model.page = Load::Ready(page);
                ui.col_widths = ui.model.column_widths(theme::DB_COLUMN_MAX_CHARS);
                let names = (ui.model.page.ready())
                    .map(|page| page.columns.as_slice())
                    .unwrap_or_default();
                for (chars, name) in ui.col_widths.iter_mut().zip(names) {
                    let head = name.chars().take(theme::DB_COLUMN_MAX_CHARS).count()
                        + theme::DB_SORT_MARK_CHARS;
                    *chars = (*chars).max(theme::DB_COLUMN_MIN_CHARS).max(head);
                }
                // A cell being edited belongs to the rows that were just replaced.
                ui.model.editing = None;
                if ui.model.focus == DbFocus::Cell {
                    ui.model.focus = DbFocus::Grid;
                }
                let wanted = ui.goto_row.take().filter(|row| *row < rows);
                ui.model.selected = match wanted {
                    Some(row) => Some(CellAt { row, col: 0 }),
                    None => ui.model.selected.filter(|at| at.row < rows),
                };
                if let Some(at) = ui.model.selected {
                    ui.grid_scroll
                        .scroll_to_item(at.row, ScrollStrategy::Nearest);
                }
            }
            Err(message) => {
                ui.goto_row = None;
                ui.model.page = Load::Failed(message);
            }
        }
        cx.notify();
    }

    /// The table, a filter, the sort or the global filter changed: back to the first page.
    pub(crate) fn db_browse_changed(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(ui) = self.dbs.get_mut(&id) {
            ui.model.offset = 0;
            ui.model.selected = None;
            ui.goto_row = None;
            // Other rows come: they are read from the first one.
            ui.grid_scroll.scroll_to_item(0, ScrollStrategy::Top);
        }
        self.load_db_page(id, window, cx);
        self.save_db_pane_state(id, cx);
    }

    /// A filter field changed: the page reloads 200 ms after the last keystroke. The timer
    /// remembers the model's `seq`; any newer keystroke or load bumps it, so only the last timer loads.
    pub(crate) fn db_filter_edited(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.dbs.get_mut(&id) else {
            return;
        };
        // The filter decides the rows: whatever page was shown, the next one is the first.
        // Jumps wait for the timer's request (`page_pending`).
        ui.model.offset = 0;
        ui.model.selected = None;
        ui.goto_row = None;
        ui.page_pending = true;
        // The timer loads (and saves) this view, not the reply of a page in flight.
        ui.page_again = false;
        let seq = ui.model.next_seq();
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(theme::DB_FILTER_DELAY).await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                if shell.dbs.get(&id).is_some_and(|ui| ui.model.accepts(seq)) {
                    shell.db_browse_changed(id, window, cx);
                }
            });
        })
        .detach();
    }

    /// A pick in the table menu.
    pub(crate) fn pick_db_table(
        &mut self,
        id: Ulid,
        table: DbTableRef,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.commit_db_edit(id, cx);
        let Some(ui) = self.dbs.get_mut(&id) else {
            return;
        };
        if ui.model.table.as_ref() != Some(&table) {
            ui.model.select_table(table);
            ui.model.focus = DbFocus::Grid;
            ui.grid_side.set_offset(gpui::Point::default());
            self.db_browse_changed(id, window, cx);
        }
    }

    /// A click on a column header: ascending, descending, off.
    pub(crate) fn db_sort_column(
        &mut self,
        id: Ulid,
        column: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(ui) = self.dbs.get_mut(&id) {
            ui.model.sort = db_grid::next_sort(ui.model.sort.as_ref(), &column);
        }
        self.db_browse_changed(id, window, cx);
    }

    /// Clear filters: every field empties, one reload.
    pub(crate) fn db_clear_filters(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(ui) = self.dbs.get_mut(&id) {
            db_grid::clear_filters(&mut ui.model);
        }
        self.db_browse_changed(id, window, cx);
    }

    /// A footer button, or PageUp / PageDown.
    pub(crate) fn db_jump(
        &mut self,
        id: Ulid,
        jump: Jump,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.dbs.get_mut(&id) else {
            return;
        };
        // PageUp / PageDown page the table: the results have no pages.
        if ui.model.area != Area::Browse {
            return;
        }
        if ui.page_pending {
            return;
        }
        let (shown, total, truncated) = match &ui.model.page {
            Load::Ready(page) => (page.rows.len(), page.total, page.truncated),
            _ => return,
        };
        let allowed = db_grid::paging(ui.page_offset, shown, total, truncated);
        let ok = match jump {
            Jump::First => allowed.first,
            Jump::Prev => allowed.prev,
            Jump::Next => allowed.next,
            Jump::Last => allowed.last,
        };
        if !ok {
            return;
        }
        ui.model.offset = db_grid::jump_offset(jump, ui.page_offset, shown, total, truncated);
        ui.model.selected = None;
        ui.goto_row = None;
        ui.grid_scroll.scroll_to_item(0, ScrollStrategy::Top);
        self.load_db_page(id, window, cx);
    }

    /// Enter in the "Go to row" field: the page holding the row loads, the row's first cell is selected.
    pub(crate) fn db_goto_row(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.dbs.get_mut(&id) else {
            return;
        };
        if ui.page_pending {
            return;
        }
        let (rows, total, truncated) = match &ui.model.page {
            Load::Ready(page) => (page.rows.len(), page.total, page.truncated),
            _ => return,
        };
        let Some(row) = db_grid::row_number(ui.goto.as_str(), total) else {
            return;
        };
        ui.model.focus = DbFocus::Grid;
        let at = row - 1;
        let shown = ui.page_offset..ui.page_offset + rows as u64;
        if shown.contains(&at) {
            // The row is on this page: select it, no request.
            let index = (at - ui.page_offset) as usize;
            ui.model.selected = Some(CellAt { row: index, col: 0 });
            ui.grid_scroll.scroll_to_item(index, ScrollStrategy::Center);
            cx.notify();
            return;
        }
        // A page cut by the reply size does not start on a page boundary: ask from the row itself.
        let (offset, index) = if truncated {
            (at, 0)
        } else if let Some(target) = db_grid::row_target(ui.goto.as_str(), total) {
            target
        } else {
            return;
        };
        ui.model.offset = offset;
        ui.goto_row = Some(index);
        self.load_db_page(id, window, cx);
    }

    /// Browse / Execute.
    pub(crate) fn db_set_area(
        &mut self,
        id: Ulid,
        area: Area,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.commit_db_edit(id, cx);
        let Some(ui) = self.dbs.get_mut(&id) else {
            return;
        };
        ui.model.area = area;
        ui.model.focus = match area {
            Area::Browse => DbFocus::Grid,
            Area::Execute => DbFocus::Sql,
        };
        window.focus(&ui.focus, cx);
        if area == Area::Execute {
            self.highlight_sql(id, false, window, cx);
        }
        cx.notify();
    }

    /// Gives the pane's keyboard to `focus` (a field or the grid).
    pub(crate) fn db_focus_field(
        &mut self,
        id: Ulid,
        focus: DbFocus,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if focus != DbFocus::Cell {
            self.commit_db_edit(id, cx);
        }
        let Some(ui) = self.dbs.get_mut(&id) else {
            return;
        };
        ui.model.focus = focus;
        window.focus(&ui.focus, cx);
        cx.notify();
    }

    /// `DbFilter` (Ctrl+F): the Browse area, the global filter focused with its text selected.
    pub(crate) fn db_filter_command(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.db_set_area(id, Area::Browse, window, cx);
        if let Some(ui) = self.dbs.get_mut(&id) {
            ui.model.global.select_all();
        }
        self.db_focus_field(id, DbFocus::Global, window, cx);
    }

    /// The header's "Edit connection".
    pub(crate) fn edit_db_connection(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection_id) = self.dbs.get(&id).map(|ui| ui.connection) else {
            return;
        };
        let found = (self.db_connections.iter().flatten())
            .find(|c| c.id == connection_id)
            .cloned();
        if let Some(connection) = found {
            self.open_db_dialog(Some(connection), window, cx);
        }
    }

    /// The header's "Disconnect": the engine closes, the pane offers Retry. Pending edits stay.
    pub(crate) fn disconnect_db(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.commit_db_edit(id, cx);
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        let Some(ui) = self.dbs.get_mut(&id) else {
            return;
        };
        // Bumping `seq` drops the page replies still on their way; the epoch is bumped too so a
        // `db.tables` reply of the closed engine is dropped.
        ui.model.next_seq();
        ui.page_pending = false;
        ui.epoch += 1;
        end_db_run(ui, "Disconnected.");
        ui.model.conn = ConnState::Failed("Disconnected.".into());
        ui.model.tables = Load::Failed("Disconnected.".into());
        ui.model.page = Load::Idle;
        let call = connection.call::<()>(Request::DbClose(DbCloseParams {
            pane: id,
            forget: false,
        }));
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            if let Err(error) = call.await {
                let message = format!("{error:#}");
                let _ = Shell::answer(&this, cx, |shell, _, cx| shell.toast_error(message, cx));
            }
        })
        .detach();
    }

    /// The password form: `db.save` with the typed password (the daemon stores it in the
    /// keyring), then the tables load again.
    pub(crate) fn submit_db_password(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        let Some(ui) = self.dbs.get(&id) else {
            return;
        };
        let typed = ui.model.password.as_str().to_owned();
        let saved = (self.db_connections.iter().flatten())
            .find(|c| c.id == ui.connection)
            .cloned();
        let Some(saved) = saved.filter(|_| !typed.is_empty()) else {
            return;
        };
        let call = connection.call::<DbConnection>(Request::DbSave(DbSaveParams {
            connection: saved,
            password: Some(Secret(typed)),
        }));
        cx.spawn_in(window, async move |this, cx| {
            let got = call.await.map_err(|error| format!("{error:#}"));
            let _ = Shell::answer(&this, cx, |shell, window, cx| match got {
                Ok(_) => {
                    if let Some(ui) = shell.dbs.get_mut(&id) {
                        ui.model.password.clear();
                    }
                    shell.load_db_tables(id, window, cx);
                }
                Err(message) => shell.toast_error(message, cx),
            });
        })
        .detach();
    }

    /// Opens a header popover (the table picker or `⋯`).
    pub(crate) fn open_db_menu(
        &mut self,
        menu: DbMenu,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.begin_menu(window, cx);
        self.db_menu = Some(menu);
        self.finish_menu(window.last_input_was_keyboard(), window, cx);
    }

    /// The rows of a header popover.
    pub(crate) fn db_menu_rows(&self, menu: DbMenu) -> Rows {
        match menu {
            DbMenu::Tables(id) => {
                let Some(ui) = self.dbs.get(&id) else {
                    return vec![MenuRow::Note("This pane is gone.".into())];
                };
                let Load::Ready(tables) = &ui.model.tables else {
                    return vec![MenuRow::Note("Loading tables…".into())];
                };
                let mut rows: Rows = Vec::new();
                for (heading, views) in [("TABLES", false), ("VIEWS", true)] {
                    let group: Vec<&DbTable> = tables.iter().filter(|t| t.view == views).collect();
                    if group.is_empty() {
                        continue;
                    }
                    if !rows.is_empty() {
                        rows.push(MenuRow::Separator);
                    }
                    rows.push(MenuRow::Heading(heading.into()));
                    for table in group {
                        let open = ui.model.table.as_ref() == Some(&table.table);
                        let picked = table.table.clone();
                        rows.push(
                            MenuItem::new(
                                db_grid::table_label(&table.table),
                                act(move |shell, window, cx| {
                                    shell.pick_db_table(id, picked.clone(), window, cx);
                                }),
                            )
                            .checked(open)
                            .row(),
                        );
                    }
                }
                rows
            }
            DbMenu::More(id) => vec![
                MenuItem::new(
                    "Refresh schema",
                    act(move |shell, window, cx| shell.load_db_tables(id, window, cx)),
                )
                .lead(Lead::Icon(Icon::RotateCw))
                .row(),
                MenuItem::new(
                    "Edit connection",
                    act(move |shell, window, cx| shell.edit_db_connection(id, window, cx)),
                )
                .lead(Lead::Icon(Icon::Pencil))
                .row(),
                MenuRow::Separator,
                MenuItem::new(
                    "Disconnect",
                    act(move |shell, window, cx| shell.disconnect_db(id, window, cx)),
                )
                .lead(Lead::Icon(Icon::Unlink))
                .row(),
            ],
        }
    }

    /// The selected cell of the grid the pane shows, as a mutable slot.
    fn db_selection(ui: &mut DbPaneUi) -> &mut Option<CellAt> {
        match ui.model.area {
            Area::Browse => &mut ui.model.selected,
            Area::Execute => &mut ui.result_selected,
        }
    }

    /// Rows and columns of the grid the pane shows.
    fn db_dims(ui: &DbPaneUi) -> (usize, usize) {
        match ui.model.area {
            Area::Browse => match &ui.model.page {
                Load::Ready(page) => (page.rows.len(), page.columns.len()),
                _ => (0, 0),
            },
            Area::Execute => match &ui.model.result {
                Load::Ready(reply) => db_execute::shown_rows(reply)
                    .map_or((0, 0), |shown| (shown.rows.len(), shown.columns.len())),
                _ => (0, 0),
            },
        }
    }

    /// Arrow keys, Home and End.
    fn db_move_selection(&mut self, id: Ulid, step: Step, cx: &mut Context<'_, Self>) {
        let Some(ui) = self.dbs.get_mut(&id) else {
            return;
        };
        let (rows, cols) = Self::db_dims(ui);
        let area = ui.model.area;
        let slot = Self::db_selection(ui);
        let Some(next) = db_grid::step_selection(*slot, step, rows, cols) else {
            return;
        };
        *slot = Some(next);
        let scroll = match area {
            Area::Browse => &ui.grid_scroll,
            Area::Execute => &ui.result_scroll,
        };
        scroll.scroll_to_item(next.row, ScrollStrategy::Nearest);
        cx.notify();
    }

    /// Keys of the grid: arrows move the selection, PageUp / PageDown page the data.
    pub(crate) fn db_grid_key(
        &mut self,
        id: Ulid,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(key) = db_grid::grid_key(&event.keystroke) else {
            return;
        };
        cx.stop_propagation();
        match key {
            GridKey::Move(step) => self.db_move_selection(id, step, cx),
            GridKey::PageUp => self.db_jump(id, Jump::Prev, window, cx),
            GridKey::PageDown => self.db_jump(id, Jump::Next, window, cx),
            GridKey::Enter => self.db_enter_cell(id, window, cx),
            GridKey::Copy => self.copy_db_cell(id, cx),
        }
    }

    /// A click on a grid cell: it is selected and the grid has the keyboard.
    pub(crate) fn select_db_cell(
        &mut self,
        id: Ulid,
        kind: GridKind,
        at: CellAt,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // Clicking another cell ends the edit in progress, like Enter.
        let leaving = (self.dbs.get(&id))
            .and_then(|ui| ui.model.editing.as_ref())
            .is_some_and(|(editing, _)| *editing != at);
        if leaving {
            self.commit_db_edit(id, cx);
        }
        let Some(ui) = self.dbs.get_mut(&id) else {
            return;
        };
        match kind {
            GridKind::Browse => ui.model.selected = Some(at),
            GridKind::Result => ui.result_selected = Some(at),
        }
        // A click inside the open editor keeps the editor's keyboard.
        if ui.model.editing.is_none() {
            ui.model.focus = DbFocus::Grid;
        }
        window.focus(&ui.focus, cx);
        cx.notify();
    }
}

impl Shell {
    /// Why cell `at` cannot be edited right now, or `None`.
    pub(crate) fn db_cell_reason(&self, id: Ulid, at: CellAt) -> Option<&'static str> {
        let ui = self.dbs.get(&id)?;
        if ui.writing {
            return Some("Writing the changes…");
        }
        let connection = (self.db_connections.iter().flatten()).find(|c| c.id == ui.connection);
        let table = ui.model.table_def()?;
        let column = table.columns.get(at.col)?;
        let (cell, _) = ui.model.shown(at)?;
        connection
            .and_then(|connection| db_grid::read_only_reason(connection, table, column, cell))
            .or_else(|| ui.model.read_only_reason(at))
    }

    /// Double-click or Enter: the cell becomes a field with its value selected. A read-only
    /// cell says why instead.
    pub(crate) fn start_db_edit(
        &mut self,
        id: Ulid,
        at: CellAt,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(reason) = self.db_cell_reason(id, at) {
            return self.toast_info(reason, cx);
        }
        let Some(ui) = self.dbs.get_mut(&id) else {
            return;
        };
        let Some((cell, _)) = ui.model.shown(at) else {
            return;
        };
        let mut input = Input::from(db_grid::edit_start_text(cell));
        input.select_all();
        ui.model.selected = Some(at);
        ui.model.editing = Some((at, input));
        ui.model.focus = DbFocus::Cell;
        window.focus(&ui.focus, cx);
        cx.notify();
    }

    /// Enter in the editor (or a click elsewhere): the typed text is staged, the grid has the keyboard.
    pub(crate) fn commit_db_edit(&mut self, id: Ulid, cx: &mut Context<'_, Self>) {
        let Some(ui) = self.dbs.get_mut(&id) else {
            return;
        };
        let Some((at, input)) = ui.model.editing.take() else {
            return;
        };
        if ui.model.focus == DbFocus::Cell {
            ui.model.focus = DbFocus::Grid;
        }
        let was_null = (ui.model.shown(at)).is_some_and(|(cell, _)| matches!(cell, DbCell::Null));
        if let Some(text) = db_grid::edit_text(was_null, input.as_str()) {
            // `false` (unchanged, or not editable): nothing to mark.
            let _ = ui.model.stage(at, Some(text));
        }
        cx.notify();
    }

    /// Esc in the editor.
    pub(crate) fn cancel_db_edit(&mut self, id: Ulid, cx: &mut Context<'_, Self>) {
        let Some(ui) = self.dbs.get_mut(&id) else {
            return;
        };
        ui.model.editing = None;
        if ui.model.focus == DbFocus::Cell {
            ui.model.focus = DbFocus::Grid;
        }
        cx.notify();
    }

    /// Keys of the inline editor: text edits, Enter stages, Esc cancels.
    pub(crate) fn db_cell_key(
        &mut self,
        id: Ulid,
        event: &KeyDownEvent,
        cx: &mut Context<'_, Self>,
    ) {
        cx.stop_propagation();
        let keystroke = &event.keystroke;
        if let Some(edit) = field_edit(keystroke, cx) {
            let input = (self.dbs.get_mut(&id)).and_then(|ui| ui.model.editing.as_mut());
            if let Some((_, input)) = input {
                edit.apply(input, cx);
            }
            cx.notify();
            return;
        }
        if keystroke.key == "tab" {
            // Commit and move to the next (Shift: previous) cell, like a spreadsheet.
            self.commit_db_edit(id, cx);
            let step = if keystroke.modifiers.shift {
                Step::Left
            } else {
                Step::Right
            };
            self.db_move_selection(id, step, cx);
            return;
        }
        if keystroke.modifiers.modified() {
            return;
        }
        match keystroke.key.as_str() {
            "enter" => self.commit_db_edit(id, cx),
            "escape" => self.cancel_db_edit(id, cx),
            _ => {}
        }
    }

    /// Enter on the grid: edit the selected cell of the Browse area.
    fn db_enter_cell(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        let at = (self.dbs.get(&id))
            .filter(|ui| ui.model.area == Area::Browse)
            .and_then(|ui| ui.model.selected);
        if let Some(at) = at {
            self.start_db_edit(id, at, window, cx);
        }
    }

    /// Ctrl+C on the grid, and the menu's "Copy value": the selected cell's text.
    pub(crate) fn copy_db_cell(&mut self, id: Ulid, cx: &mut Context<'_, Self>) {
        let text = self.dbs.get(&id).and_then(|ui| match ui.model.area {
            Area::Browse => {
                let at = ui.model.selected?;
                let (cell, _) = ui.model.shown(at)?;
                Some(db_grid::copy_text(cell))
            }
            Area::Execute => {
                let at = ui.result_selected?;
                let Load::Ready(reply) = &ui.model.result else {
                    return None;
                };
                let shown = db_execute::shown_rows(reply)?;
                Some(db_grid::copy_text(shown.rows.get(at.row)?.get(at.col)?))
            }
        });
        if let Some(text) = text {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }

    /// `DbWrite` (Ctrl+S) and the Write Changes button: every pending edit in one `db.write`.
    /// The daemon runs them in a transaction: all or nothing.
    pub(crate) fn write_db(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        // An edit still open is part of what the user sees as typed.
        self.commit_db_edit(id, cx);
        if self
            .dbs
            .get(&id)
            .is_none_or(|ui| ui.writing || ui.model.pending_count() == 0)
        {
            return;
        }
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        let Some(ui) = self.dbs.get_mut(&id) else {
            return;
        };
        let params = DbWriteParams {
            target: DbTarget {
                pane: id,
                connection: ui.connection,
            },
            edits: ui.model.edits(),
        };
        ui.writing = true;
        let call = connection.call::<DbWriteReply>(Request::DbWrite(params));
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let got = call.await.map_err(|error| format!("{error:#}"));
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                shell.db_written(id, got, window, cx);
            });
        })
        .detach();
    }

    fn db_written(
        &mut self,
        id: Ulid,
        got: Result<DbWriteReply, String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.dbs.get_mut(&id) else {
            return;
        };
        ui.writing = false;
        match got {
            Ok(DbWriteReply::Written) => {
                ui.model.written();
                // The page shows what is stored now; no toast, the tint going away says it.
                self.reload_db_page_here(id, window, cx);
            }
            Ok(DbWriteReply::Conflict { index, current }) => {
                ui.model.conflict(index, current);
                self.toast_error(
                    "A value changed since it was loaded. Nothing was written.",
                    cx,
                );
            }
            Err(message) => self.toast_error(message, cx),
        }
        cx.notify();
    }

    /// Reads the page on screen again (same offset, filters and sort); the selection stays.
    fn reload_db_page_here(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(ui) = self.dbs.get_mut(&id)
            && !ui.page_pending
        {
            ui.model.offset = ui.page_offset;
        }
        self.load_db_page(id, window, cx);
    }

    /// `DbRevert` and the Revert button: asks, then every pending edit is dropped.
    pub(crate) fn revert_db(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(ui) = self.dbs.get(&id) else {
            return;
        };
        if ui.writing {
            return;
        }
        let count = ui.model.pending_count();
        if count == 0 {
            // Nothing to discard: Revert closes a cell editor that is open.
            return self.cancel_db_edit(id, cx);
        }
        self.confirm_discard_db(
            count,
            Some("The cells go back to the values in the database."),
            move |shell| shell.dbs.contains_key(&id),
            Box::new(move |shell, _, cx| {
                if let Some(ui) = shell.dbs.get_mut(&id) {
                    ui.model.revert_all();
                    ui.model.editing = None;
                    if ui.model.focus == DbFocus::Cell {
                        ui.model.focus = DbFocus::Grid;
                    }
                }
                cx.notify();
            }),
            window,
            cx,
        );
    }

    /// Right click on a Browse cell: the cell is selected and its menu opens at the pointer.
    pub(crate) fn open_db_cell_menu(
        &mut self,
        id: Ulid,
        at: CellAt,
        position: gpui::Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.select_db_cell(id, GridKind::Browse, at, window, cx);
        self.begin_menu(window, cx);
        self.db_cell_menu = Some(DbCellMenu {
            pane: id,
            at,
            position,
        });
        self.finish_menu(window.last_input_was_keyboard(), window, cx);
    }

    /// Set NULL, Revert cell, Copy value; a conflicting cell adds Reload row and (when the row
    /// still exists) Keep mine.
    pub(crate) fn db_cell_menu_rows(&self, menu: &DbCellMenu) -> Rows {
        let (id, at) = (menu.pane, menu.at);
        let Some(ui) = self.dbs.get(&id) else {
            return vec![MenuRow::Note("This pane is gone.".into())];
        };
        let shown = ui.model.shown(at);
        let is_null = shown.is_some_and(|(cell, _)| matches!(cell, DbCell::Null));
        let pending = shown.and_then(|(_, pending)| pending);
        let editable = shown.is_some() && self.db_cell_reason(id, at).is_none();
        let mut rows: Rows = vec![
            MenuItem::new(
                "Set NULL",
                act(move |shell, _, cx| shell.db_set_null(id, at, cx)),
            )
            .enabled(editable && !is_null)
            .row(),
            MenuItem::new(
                "Revert cell",
                act(move |shell, _, cx| shell.db_revert_cell(id, at, cx)),
            )
            .enabled(pending.is_some() && !ui.writing)
            .row(),
            MenuItem::new(
                "Copy value",
                act(move |shell, _, cx| shell.copy_db_cell(id, cx)),
            )
            .row(),
        ];
        if let Some(conflict) = pending.and_then(|pending| pending.conflict.as_ref()) {
            rows.push(MenuRow::Separator);
            rows.push(
                MenuItem::new(
                    "Reload row",
                    act(move |shell, window, cx| {
                        // Drop my change to the cell and read the row again.
                        shell.db_revert_cell(id, at, cx);
                        shell.reload_db_page_here(id, window, cx);
                    }),
                )
                .row(),
            );
            // A row that is gone has no value to keep.
            if conflict.is_some()
                && let Some(index) = db_grid::pending_index(&ui.model, at)
            {
                rows.push(
                    MenuItem::new(
                        "Keep mine",
                        act(move |shell, _, cx| shell.db_keep_mine(id, index, cx)),
                    )
                    .row(),
                );
            }
        }
        rows
    }

    fn db_set_null(&mut self, id: Ulid, at: CellAt, cx: &mut Context<'_, Self>) {
        if let Some(ui) = self.dbs.get_mut(&id) {
            let _ = ui.model.stage(at, None);
        }
        cx.notify();
    }

    fn db_revert_cell(&mut self, id: Ulid, at: CellAt, cx: &mut Context<'_, Self>) {
        if let Some(ui) = self.dbs.get_mut(&id)
            && !ui.writing
        {
            ui.model.revert_cell(at);
        }
        cx.notify();
    }

    /// "Keep mine": the edit stays, with the value the database holds now as its `old`, so the next write compares against it.
    fn db_keep_mine(&mut self, id: Ulid, index: usize, cx: &mut Context<'_, Self>) {
        if let Some(ui) = self.dbs.get_mut(&id)
            && !ui.writing
        {
            ui.model.keep_mine(index);
        }
        cx.notify();
    }
}
