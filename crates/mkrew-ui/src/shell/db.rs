//! Database panes (ADR 0123): the Shell's state per database leaf, the daemon calls that fill
//! it (`db.pane`, `db.tables`), and what closing a pane asks and tells the daemon.

use mkrew_protocol::{
    DbCloseParams, DbConnection, DbListParams, DbPaneParams, DbPaneState, DbTable, DbTablesParams,
    DbTarget,
};
use mkrew_ui::db_view::{self, ConnState, Failure};

use crate::*;

/// The answers of the question asked when a pane with unwritten edits closes.
const DISCARD_ANSWERS: [&str; 2] = ["Discard", "Cancel"];

/// What runs once "Discard" was answered.
type DiscardThen = Box<dyn FnOnce(&mut Shell, &mut Window, &mut Context<'_, Shell>)>;

/// What runs once `db.list` answered (it also runs when the list could not be read).
pub(crate) type DbListThen = Box<dyn FnOnce(&mut Shell, &mut Window, &mut Context<'_, Shell>)>;

/// One database pane's live state, keyed by its leaf id in `Shell.dbs`.
// The scroll handles and the save counter are read from Task 11 on; Task 13, the last to read
// them, deletes this attribute (an unfulfilled expectation says when).
#[expect(
    dead_code,
    reason = "fields read by the grid, editor and save of Tasks 11 to 13"
)]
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
    pub(crate) sql_scroll: UniformListScrollHandle,
    pub(crate) sql_drag: scrollbar::Drag,
    pub(crate) result_scroll: UniformListScrollHandle,
    pub(crate) result_drag: scrollbar::Drag,
    /// Left edge of the text of the field being typed in, for the IME and the caret.
    pub(crate) text_left: Rc<Cell<Pixels>>,
    /// Bumped by every change of the saved state; a save sent 1 s later runs only if it is
    /// still the newest (`save_db_pane_state`).
    pub(crate) save_serial: u64,
}

/// The open context menu of a result cell: which pane, which cell, where the pointer was.
#[expect(dead_code, reason = "read by the cell menu of Task 12")]
pub(crate) struct DbCellMenu {
    pub(crate) pane: Ulid,
    pub(crate) at: db_view::CellAt,
    pub(crate) position: gpui::Point<Pixels>,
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
    /// order of the two replies does not matter (`ConnState::of_failure` never says it).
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
            ui.restart = true;
            ui.model.running = false;
            if ui.model.conn != ConnState::Removed {
                ui.model.conn = ConnState::Connecting;
            }
            ui.model.tables = db_view::Load::Idle;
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
            self.dbs.remove(&id);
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
                    sql_scroll: UniformListScrollHandle::new(),
                    sql_drag: scrollbar::Drag::default(),
                    result_scroll: UniformListScrollHandle::new(),
                    result_drag: scrollbar::Drag::default(),
                    text_left: Rc::new(Cell::new(px(0.0))),
                    save_serial: 0,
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
        ui.model.tables = db_view::Load::Loading;
        ui.model.conn = ConnState::Connecting;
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
        _window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.dbs.get_mut(&id) else {
            return;
        };
        match reply {
            Ok(tables) => {
                ui.model.conn = ConnState::Ready;
                ui.model.set_tables(tables);
            }
            Err(failure) => {
                ui.model.conn = ConnState::of_failure_in(
                    &failure,
                    self.db_connections.as_deref(),
                    ui.connection,
                );
                ui.model.tables = db_view::Load::Failed(failure.message);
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
        let reply = connection.request(Request::DbClose(DbCloseParams { pane: id, forget }));
        cx.background_executor()
            .spawn(async move {
                match reply.await {
                    Ok(Outcome::Result(_)) => {}
                    Ok(Outcome::Error(body)) => {
                        tracing::warn!(%id, "db.close failed: {}", body.message);
                    }
                    Err(error) => tracing::warn!(%id, "db.close failed: {error:#}"),
                }
            })
            .detach();
    }

    /// Unwritten edits of `pending` cells are about to be dropped: asks "Discard {n} unsaved
    /// changes?" (Discard / Cancel) and runs `then` on Discard only.
    /// `still_valid` is checked again after the answer: a pane or tab that went meanwhile asks nothing.
    pub(crate) fn confirm_discard_db(
        &mut self,
        pending: usize,
        still_valid: impl FnOnce(&Shell) -> bool + 'static,
        then: DiscardThen,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let answer = window.prompt(
            PromptLevel::Critical,
            &format!("Discard {pending} unsaved changes?"),
            None,
            &DISCARD_ANSWERS,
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
        let pending = self.dbs.get(&id).map_or(0, |ui| ui.model.pending_count());
        if pending == 0 {
            return self.forget_db_pane(id, project_id, window, cx);
        }
        self.confirm_discard_db(
            pending,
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
        match command {
            Command::DbNewConnection => self.open_db_dialog(None, window, cx),
            // Task 11: the Browse view.
            Command::DbFilter
            | Command::DbRefresh
            | Command::DbShowBrowse
            | Command::DbShowExecute => {}
            // Task 12: cell edits.
            Command::DbWrite | Command::DbRevert => {}
            // Task 13: Execute.
            Command::DbExecute | Command::DbExecuteLine | Command::DbStop => {}
            // Not a database command.
            _ => {}
        }
    }
}
