//! Database panes (ADR 0123): the Shell's state per database leaf, the daemon calls that fill
//! it (`db.pane`, `db.tables`), and what closing a pane asks and tells the daemon.

use mkrew_protocol::{DbCloseParams, DbPaneParams, DbPaneState, DbTable, DbTablesParams, DbTarget};
use mkrew_ui::db_view::{self, ConnState, Failure};

use crate::*;

/// The answers of the question asked when a pane with unwritten edits closes.
const DISCARD_ANSWERS: [&str; 2] = ["Discard", "Cancel"];

/// What runs once "Discard" was answered.
type DiscardThen = Box<dyn FnOnce(&mut Shell, &mut Window, &mut Context<'_, Shell>)>;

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
    #[expect(dead_code, reason = "called by the keys of Tasks 10 to 13")]
    pub(crate) fn focused_db(&self, window: &Window) -> Option<Ulid> {
        match self.focused_key(window)? {
            PaneKey::Db(id) => Some(id),
            _ => None,
        }
    }

    /// What the tab and the drag chip of pane `id` say: its connection's name.
    pub(crate) fn db_title(&self, id: Ulid) -> &str {
        (self.dbs.get(&id))
            .and_then(|ui| self.db_connections.iter().find(|c| c.id == ui.connection))
            .map_or("Database", |connection| connection.name.as_str())
    }

    /// Stores the connections `db.list` answered and marks the pane of every connection it no
    /// longer lists `Removed` (a failed request never says so: `ConnState::of_failure`).
    #[expect(dead_code, reason = "called by `refresh_db_connections` of Task 10")]
    pub(crate) fn set_db_connections(
        &mut self,
        connections: Vec<mkrew_protocol::DbConnection>,
        cx: &mut Context<'_, Self>,
    ) {
        self.db_connections = connections;
        for ui in self.dbs.values_mut() {
            if !(self.db_connections.iter()).any(|c| c.id == ui.connection) {
                ui.model.conn = ConnState::Removed;
            }
        }
        cx.notify();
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
        let loading = &self.loading_tabs;
        let gone: Vec<Ulid> = (self.dbs.iter())
            .filter(|(id, ui)| !leaves.contains_key(id) && !loading.contains(&ui.project))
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
                continue;
            }
            self.dbs.insert(
                id,
                DbPaneUi {
                    project,
                    connection,
                    model: db_view::DbPane::new(connection, DbPaneState::default()),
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
        let connection_id = ui.connection;
        let call = connection.call::<DbPaneState>(Request::DbPane(DbPaneParams { pane: id }));
        cx.spawn_in(window, async move |this, cx| {
            let state = call.await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                let Some(ui) = shell.dbs.get_mut(&id) else {
                    return;
                };
                match state {
                    Ok(state) => ui.model = db_view::DbPane::new(connection_id, state),
                    Err(error) => tracing::warn!(%id, "db.pane failed: {error:#}"),
                }
                shell.load_db_tables(id, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Reads the table list of pane `id` (`db.tables`), which also connects it.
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
        ui.model.tables = db_view::Load::Loading;
        ui.model.conn = ConnState::Connecting;
        let target = DbTarget {
            pane: id,
            connection: ui.connection,
        };
        let call = connection.request(Request::DbTables(DbTablesParams { target }));
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let reply = db_view::reply_of::<Vec<DbTable>>(call.await);
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                shell.db_tables_loaded(id, reply, window, cx);
            });
        })
        .detach();
    }

    /// `db.tables` answered. A missing keyring password asks for it; any other failure is shown
    /// in the pane.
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
                let listed = self.db_connections.iter().find(|c| c.id == ui.connection);
                ui.model.conn = ConnState::of_failure(&failure, listed);
                ui.model.tables = db_view::Load::Failed(failure.message);
            }
        }
        cx.notify();
    }

    /// Tells the daemon to close pane `id`'s connection; `forget` also deletes its saved state.
    /// Fire and forget: a failure is only logged.
    fn send_db_close(&self, id: Ulid, forget: bool, cx: &App) {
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
}
