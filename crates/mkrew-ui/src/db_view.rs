//! The model of one database pane (ADR 0123, SPEC §20N): the area shown, the state of the
//! connection, the tables, the page on screen with its filters, sort and offset, the cell edits
//! waiting for Write Changes, the SQL tabs and the request counter that drops stale replies.
//! Pure and tested headlessly; `shell/db*.rs` draws it and talks to the daemon.

use std::borrow::Cow;
use std::fmt;

use mkrew_protocol::{
    Cell, DB_PAGE_ROWS, DbBrowseState, DbConnection, DbEdit, DbFilter, DbPage, DbPageParams,
    DbPaneState, DbQueryReply, DbSecret, DbSort, DbSqlTab, DbTable, DbTableRef, DbTarget,
    ErrorCode, Outcome, ResponseError,
};
use serde::de::DeserializeOwned;
use ulid::Ulid;

use crate::editor::Editor;
use crate::text_box::Input;

/// The narrowest a grid column is drawn, in chars.
const MIN_COLUMN_CHARS: usize = 4;

/// Why a key column cannot be edited, for the cell's tooltip.
pub const KEY_READ_ONLY: &str = "Key columns are read only";

/// The part of the pane that is shown (Structure is a later part of the plan).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Area {
    #[default]
    Browse,
    Execute,
}

/// A value read from the daemon.
#[derive(Debug, Clone, PartialEq)]
pub enum Load<T> {
    Idle,
    Loading,
    Ready(T),
    Failed(String),
}

impl<T> Load<T> {
    /// The value once it is there.
    pub fn ready(&self) -> Option<&T> {
        match self {
            Load::Ready(value) => Some(value),
            _ => None,
        }
    }
}

/// Why a daemon call gave no value: the error code when the daemon sent one, and the text to show.
#[derive(Debug, Clone, PartialEq)]
pub struct Failure {
    pub code: Option<ErrorCode>,
    pub message: String,
}

/// A daemon reply as the pane reads it: the value, or the [`Failure`].
pub fn reply_of<T: DeserializeOwned>(reply: anyhow::Result<Outcome>) -> Result<T, Failure> {
    match reply {
        Ok(outcome) => outcome.into_result().map_err(|error| match error {
            ResponseError::Daemon(body) => Failure {
                code: Some(body.code),
                message: body.message,
            },
            ResponseError::Decode(error) => Failure {
                code: None,
                message: format!("invalid response from the daemon: {error}"),
            },
        }),
        Err(error) => Err(Failure {
            code: None,
            message: format!("{error:#}"),
        }),
    }
}

/// How the pane stands with its connection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnState {
    Connecting,
    Ready,
    Failed(String),
    /// The keyring entry of the connection is gone: the pane asks for the password.
    NeedsPassword,
    /// The daemon no longer lists the connection.
    Removed,
}

impl ConnState {
    /// What a failed request leaves: a missing keyring secret (`NotFound` for a connection
    /// that is still listed and keeps its password in the keyring) asks for the password,
    /// anything else is shown as the failure it is.
    pub fn of_failure(failure: &Failure, connection: Option<&DbConnection>) -> ConnState {
        let missing_password = failure.code == Some(ErrorCode::NotFound)
            && connection.is_some_and(|connection| connection.secret == DbSecret::Keyring);
        if missing_password {
            ConnState::NeedsPassword
        } else {
            ConnState::Failed(failure.message.clone())
        }
    }

    /// [`Self::of_failure`] for connection `id` against the last `db.list` (`None`: it has
    /// not arrived yet). A connection the arrived list lacks is `Removed`.
    pub fn of_failure_in(failure: &Failure, list: Option<&[DbConnection]>, id: Ulid) -> ConnState {
        match list {
            Some(list) if !list.iter().any(|c| c.id == id) => ConnState::Removed,
            _ => ConnState::of_failure(failure, list.and_then(|l| l.iter().find(|c| c.id == id))),
        }
    }
}

/// Whether a pane's state is dropped: its workspace's tabs are loaded (not cleared by a
/// reconnect, not loading) and none of them has its leaf. Until then the pane waits.
pub fn pane_is_gone(leaf_listed: bool, tabs_loaded: bool, tabs_loading: bool) -> bool {
    !leaf_listed && tabs_loaded && !tabs_loading
}

/// A cell of the page on screen: row and column index.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CellAt {
    pub row: usize,
    pub col: usize,
}

/// What a staged edit is of: one column of one row of one table, the row named by its key
/// cells as loaded.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct EditKey {
    pub table: DbTableRef,
    pub key: Vec<Cell>,
    pub column: String,
}

/// A staged edit. `conflict`: `Some(Some(now))` the cell changed under us to `now`,
/// `Some(None)` the row is gone, `None` no conflict.
#[derive(Debug, Clone, PartialEq)]
pub struct Pending {
    pub old: Cell,
    pub new: Cell,
    pub conflict: Option<Option<Cell>>,
}

/// What has the keyboard inside the pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Focus {
    Grid,
    /// The filter field of this column.
    Filter(usize),
    Global,
    /// The cell editor.
    Cell,
    Sql,
    Password,
    /// The footer's "Go to row" field.
    Goto,
}

/// One SQL tab: its title and its text.
#[derive(Debug, Clone)]
pub struct SqlTab {
    pub title: String,
    pub editor: Editor,
}

impl SqlTab {
    /// An empty tab named `SQL <n>`.
    pub fn numbered(n: usize) -> SqlTab {
        SqlTab {
            title: format!("SQL {n}"),
            editor: Editor::new(""),
        }
    }
}

/// Everything the pane knows. The shell keeps one per database leaf.
#[derive(Clone)]
pub struct DbPane {
    /// The connection the pane's leaf names.
    pub connection: Ulid,
    pub area: Area,
    pub conn: ConnState,
    pub tables: Load<Vec<DbTable>>,
    /// The table Browse shows (`None`: none picked yet, or the database has none).
    pub table: Option<DbTableRef>,
    pub page: Load<DbPage>,
    /// Row offset of `page` in the filtered, sorted table.
    pub offset: u64,
    /// One filter field per column of the shown table, in column order.
    pub filters: Vec<Input>,
    /// "Filter in any column".
    pub global: Input,
    pub sort: Option<(String, DbSort)>,
    pub selected: Option<CellAt>,
    /// The cell being edited and its text.
    pub editing: Option<(CellAt, Input)>,
    /// Staged cell edits in staging order, which is the write order.
    pub pending: Vec<(EditKey, Pending)>,
    pub tabs: Vec<SqlTab>,
    pub current: usize,
    pub result: Load<DbQueryReply>,
    pub running: bool,
    pub focus: Focus,
    /// The password typed for a pane whose keyring entry is gone.
    pub password: Input,
    /// Number of the newest `db.tables` or `db.page` request; only its reply fills the pane.
    /// (Execute, `db.query`, has its own run serial.)
    pub seq: u64,
    /// Saved filters, held until the table list says which column each one belongs to.
    pub restored: Vec<DbFilter>,
}

/// Prints every field but hides the typed password: an `Input`'s `Debug` shows its text and its
/// undo snapshots.
impl fmt::Debug for DbPane {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("DbPane")
            .field("connection", &self.connection)
            .field("area", &self.area)
            .field("conn", &self.conn)
            .field("tables", &self.tables)
            .field("table", &self.table)
            .field("page", &self.page)
            .field("offset", &self.offset)
            .field("filters", &self.filters)
            .field("global", &self.global)
            .field("sort", &self.sort)
            .field("selected", &self.selected)
            .field("editing", &self.editing)
            .field("pending", &self.pending)
            .field("tabs", &self.tabs)
            .field("current", &self.current)
            .field("result", &self.result)
            .field("running", &self.running)
            .field("focus", &self.focus)
            .field("password", &"***")
            .field("seq", &self.seq)
            .field("restored", &self.restored)
            .finish()
    }
}

impl DbPane {
    /// A pane that has not connected yet, with the saved `state` (default: one empty SQL tab).
    pub fn new(connection: Ulid, state: DbPaneState) -> DbPane {
        let DbPaneState {
            tabs,
            current,
            browse,
        } = state;
        let mut tabs: Vec<SqlTab> = tabs
            .into_iter()
            .map(|tab| SqlTab {
                title: tab.title,
                editor: Editor::new(&tab.sql),
            })
            .collect();
        if tabs.is_empty() {
            tabs.push(SqlTab::numbered(1));
        }
        let current = current.min(tabs.len().saturating_sub(1));
        DbPane {
            connection,
            area: Area::Browse,
            conn: ConnState::Connecting,
            tables: Load::Idle,
            table: browse.table,
            page: Load::Idle,
            offset: 0,
            filters: Vec::new(),
            global: Input::from(browse.global),
            sort: browse.sort,
            selected: None,
            editing: None,
            pending: Vec::new(),
            tabs,
            current,
            result: Load::Idle,
            running: false,
            focus: Focus::Grid,
            password: Input::default(),
            seq: 0,
            restored: browse.filters,
        }
    }

    /// What `db.pane_save` stores: the SQL tabs and the Browse view (never the pending edits).
    pub fn state(&self) -> DbPaneState {
        DbPaneState {
            tabs: self
                .tabs
                .iter()
                .map(|tab| DbSqlTab {
                    title: tab.title.clone(),
                    sql: tab.editor.text(),
                })
                .collect(),
            current: self.current,
            browse: DbBrowseState {
                table: self.table.clone(),
                filters: match self.table_def() {
                    Some(def) if !self.filters.is_empty() => self.active_filters(def),
                    _ => self.restored.clone(),
                },
                global: self.global.as_str().to_owned(),
                sort: self.sort.clone(),
            },
        }
    }

    /// Starts a new request: bumps and returns the number its reply must carry back.
    pub fn next_seq(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    /// Whether a reply numbered `seq` is still the newest request's.
    pub fn accepts(&self, seq: u64) -> bool {
        seq == self.seq
    }

    /// The definition of the shown table, once the table list is there.
    pub fn table_def(&self) -> Option<&DbTable> {
        let table = self.table.as_ref()?;
        self.tables.ready()?.iter().find(|def| def.table == *table)
    }

    /// The filters that hold text, by column name.
    fn active_filters(&self, def: &DbTable) -> Vec<DbFilter> {
        def.columns
            .iter()
            .zip(&self.filters)
            .filter(|(_, input)| !input.trim().is_empty())
            .map(|(column, input)| DbFilter {
                column: column.name.clone(),
                text: input.as_str().to_owned(),
            })
            .collect()
    }

    /// The `db.page` of the view on screen; `None` without a table.
    pub fn page_params(&self, target: DbTarget) -> Option<DbPageParams> {
        let def = self.table_def()?;
        Some(DbPageParams {
            target,
            table: def.table.clone(),
            offset: self.offset,
            limit: DB_PAGE_ROWS,
            filters: self.active_filters(def),
            global: self.global.trim().to_owned(),
            sort: self.sort.clone(),
        })
    }

    /// The table list arrived: the saved table stays when it is still there, else the first
    /// one is shown; the edits of tables that are gone are dropped, the edits of the others stay.
    pub fn set_tables(&mut self, tables: Vec<DbTable>) {
        // What was typed, by column name, before the list replaces the definitions.
        let filters = std::mem::take(&mut self.filters);
        let typed: Vec<(String, Input)> = match self.table_def() {
            Some(def) => (def.columns.iter())
                .map(|column| column.name.clone())
                .zip(filters)
                .collect(),
            None => Vec::new(),
        };
        self.pending
            .retain(|(key, _)| tables.iter().any(|def| def.table == key.table));
        let kept = self
            .table
            .take()
            .filter(|table| tables.iter().any(|def| def.table == *table));
        let first = tables.first().map(|def| def.table.clone());
        self.tables = Load::Ready(tables);
        match kept {
            Some(table) => {
                self.table = Some(table);
                self.size_filters(typed);
            }
            None => {
                self.reset_view();
                if let Some(table) = first {
                    self.select_table(table);
                }
            }
        }
    }

    /// Shows `table` with an empty view: no filter, sort, offset, page or selection. The staged
    /// edits belong to the pane and stay.
    pub fn select_table(&mut self, table: DbTableRef) {
        self.reset_view();
        self.table = Some(table);
        self.size_filters(Vec::new());
    }

    fn reset_view(&mut self) {
        self.restored.clear();
        self.filters.clear();
        self.global.clear();
        self.sort = None;
        self.offset = 0;
        self.page = Load::Idle;
        self.selected = None;
        self.editing = None;
    }

    /// One filter field per column of the shown table: the saved filters fill their columns
    /// once, and `typed` (name, field) pairs of the table as it was carry their text over by
    /// column name.
    fn size_filters(&mut self, mut typed: Vec<(String, Input)>) {
        let Some(def) = self.table_def() else {
            return;
        };
        let filters = def
            .columns
            .iter()
            .map(|column| {
                if let Some(saved) = self
                    .restored
                    .iter()
                    .find(|saved| saved.column == column.name)
                {
                    return Input::from(saved.text.as_str());
                }
                (typed.iter().position(|(name, _)| *name == column.name))
                    .map_or_else(Input::default, |at| typed.swap_remove(at).1)
            })
            .collect();
        self.filters = filters;
        self.restored.clear();
    }

    /// Stages `text` (`None`: NULL) for the cell `at`. `false`, and nothing changes, when the
    /// table cannot be edited (a view, no key), the column is a key column (see
    /// [`DbPane::read_only_reason`]) or a blob, the cell is a blob or a cut long text, or the
    /// value is the one shown already. Typing the loaded value back drops the edit.
    pub fn stage(&mut self, at: CellAt, text: Option<String>) -> bool {
        let Some(def) = self.table_def() else {
            return false;
        };
        let Some(page) = self.page.ready() else {
            return false;
        };
        let (Some(row), Some(name)) = (page.rows.get(at.row), page.columns.get(at.col)) else {
            return false;
        };
        let (Some(loaded), Some(column)) = (
            row.cells.get(at.col),
            def.columns.iter().find(|column| column.name == *name),
        ) else {
            return false;
        };
        if !def.editable
            || column.key
            || column.blob
            || matches!(loaded, Cell::Blob(_) | Cell::Long(_))
        {
            return false;
        }
        let new = match text {
            None => Cell::Null,
            Some(text) if column.number => Cell::Number(text),
            Some(text) => Cell::Text(text),
        };
        let key = EditKey {
            table: def.table.clone(),
            key: row.key.clone(),
            column: column.name.clone(),
        };
        let loaded = loaded.clone();
        let staged = self.pending.iter().position(|(staged, _)| *staged == key);
        let (old, shown) = match staged {
            Some(index) => {
                let pending = &self.pending[index].1;
                (pending.old.clone(), pending.new.clone())
            }
            None => (loaded.clone(), loaded),
        };
        if same(&new, &shown) {
            return false;
        }
        if same(&new, &old) {
            if let Some(index) = staged {
                self.pending.remove(index);
            }
            return true;
        }
        match staged {
            Some(index) => {
                let pending = &mut self.pending[index].1;
                pending.new = new;
                pending.conflict = None;
            }
            None => {
                self.pending.push((
                    key,
                    Pending {
                        old,
                        new,
                        conflict: None,
                    },
                ));
            }
        }
        true
    }

    /// Why the cell `at` cannot be edited, for its tooltip: a key column is read only (a key
    /// edit plus another edit of the same row can never be written).
    pub fn read_only_reason(&self, at: CellAt) -> Option<&'static str> {
        let name = self.page.ready()?.columns.get(at.col)?;
        (self.table_def()?.columns.iter())
            .any(|column| column.key && column.name == *name)
            .then_some(KEY_READ_ONLY)
    }

    /// The cell `at` as drawn: its staged value when an edit of the same row (by key, so it
    /// follows the row across pages and sorts) waits, else the loaded one.
    pub fn shown(&self, at: CellAt) -> Option<(&Cell, Option<&Pending>)> {
        let page = self.page.ready()?;
        let row = page.rows.get(at.row)?;
        let loaded = row.cells.get(at.col)?;
        let staged = match (page.columns.get(at.col), self.table.as_ref()) {
            (Some(name), Some(table)) if !self.pending.is_empty() => self
                .pending
                .iter()
                .find(|(key, _)| key.column == *name && key.key == row.key && key.table == *table)
                .map(|(_, pending)| pending),
            _ => None,
        };
        Some(match staged {
            Some(pending) => (&pending.new, Some(pending)),
            None => (loaded, None),
        })
    }

    /// The key of the edit of the cell `at`, from the page on screen.
    fn edit_key_at(&self, at: CellAt) -> Option<EditKey> {
        let page = self.page.ready()?;
        Some(EditKey {
            table: self.table.clone()?,
            key: page.rows.get(at.row)?.key.clone(),
            column: page.columns.get(at.col)?.clone(),
        })
    }

    /// Drops the staged edit of the cell `at`.
    pub fn revert_cell(&mut self, at: CellAt) {
        if let Some(target) = self.edit_key_at(at) {
            self.pending.retain(|(key, _)| *key != target);
        }
    }

    /// Drops every staged edit.
    pub fn revert_all(&mut self) {
        self.pending.clear();
    }

    pub fn pending_count(&self) -> usize {
        self.pending.len()
    }

    /// The `db.write` payload, in staging order (the index a conflict reports).
    pub fn edits(&self) -> Vec<DbEdit> {
        let defs = self.tables.ready().map(Vec::as_slice).unwrap_or_default();
        self.pending
            .iter()
            .map(|(key, pending)| DbEdit {
                table: key.table.clone(),
                key: (defs.iter().find(|def| def.table == key.table))
                    .map(key_names)
                    .unwrap_or_default()
                    .into_iter()
                    .zip(key.key.iter().cloned())
                    .collect(),
                column: key.column.clone(),
                old: pending.old.clone(),
                new: pending.new.clone(),
            })
            .collect()
    }

    /// The write went through: nothing is pending any more.
    pub fn written(&mut self) {
        self.pending.clear();
    }

    /// The daemon refused edit `index`: the cell holds `current` now, `None` when the row is gone.
    pub fn conflict(&mut self, index: usize, current: Option<Cell>) {
        if let Some((_, pending)) = self.pending.get_mut(index) {
            pending.conflict = Some(current);
        }
    }

    /// "Keep mine": the current value becomes the loaded one, so the next write compares against
    /// it. A row that is gone has no value to keep: nothing changes.
    pub fn keep_mine(&mut self, index: usize) {
        let Some((_, pending)) = self.pending.get_mut(index) else {
            return;
        };
        if let Some(Some(current)) = pending.conflict.clone() {
            pending.old = current;
            pending.conflict = None;
        }
    }

    /// Chars per column: the widest of the header and the loaded rows, kept within
    /// `4..=max_chars`.
    pub fn column_widths(&self, max_chars: usize) -> Vec<usize> {
        let Some(page) = self.page.ready() else {
            return Vec::new();
        };
        let most = max_chars.max(MIN_COLUMN_CHARS);
        page.columns
            .iter()
            .enumerate()
            .map(|(at, name)| {
                let widest = (page.rows.iter())
                    .filter_map(|row| row.cells.get(at))
                    .map(|cell| cell_chars(cell, most))
                    .max()
                    .unwrap_or(0);
                name.chars()
                    .take(most + 1)
                    .count()
                    .max(widest)
                    .clamp(MIN_COLUMN_CHARS, most)
            })
            .collect()
    }
}

/// The names `DbEdit::key` carries for `def`: `rowid` for a rowid table, else the key columns.
fn key_names(def: &DbTable) -> Vec<String> {
    if def.rowid {
        vec!["rowid".to_owned()]
    } else {
        (def.columns.iter())
            .filter(|column| column.key)
            .map(|column| column.name.clone())
            .collect()
    }
}

/// The text of a cell that holds one; NULL and blobs hold none.
fn text_of(cell: &Cell) -> Option<&str> {
    match cell {
        Cell::Text(text) | Cell::Number(text) | Cell::Long(text) => Some(text),
        Cell::Null | Cell::Blob(_) => None,
    }
}

/// Whether two cells hold the same value: a text and a number cell compare by their text (a
/// column without a declared type loads integers as numbers whatever the editor stages).
fn same(a: &Cell, b: &Cell) -> bool {
    text_of(a) == text_of(b)
}

/// The chars of the cell as drawn, counted up to `cap + 1` (a wider cell is cut anyway).
fn cell_chars(cell: &Cell, cap: usize) -> usize {
    match cell {
        Cell::Text(text) | Cell::Number(text) => text.chars().take(cap + 1).count(),
        // The head, and one char for the ellipsis.
        Cell::Long(head) => head.chars().take(cap + 1).count() + 1,
        Cell::Null | Cell::Blob(_) => cell_label(cell).chars().count(),
    }
}

/// What the grid draws for `cell`: `NULL`, the text, `<blob 1.2 KB>`, or a cut text with an
/// ellipsis.
pub fn cell_label(cell: &Cell) -> Cow<'_, str> {
    match cell {
        Cell::Null => "NULL".into(),
        Cell::Text(text) | Cell::Number(text) => text.as_str().into(),
        Cell::Long(head) => format!("{head}…").into(),
        Cell::Blob(len) => format!("<blob {}>", size_label(*len)).into(),
    }
}

/// `12 B`, then one decimal in KB, MB or GB.
fn size_label(bytes: u64) -> String {
    const UNITS: [&str; 3] = ["KB", "MB", "GB"];
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.0;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    format!("{value:.1} {}", UNITS[unit])
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::{DbColumn, DbKind, DbRow, DbSsl};

    use super::*;

    fn table_ref(name: &str) -> DbTableRef {
        DbTableRef {
            schema: None,
            name: name.to_owned(),
        }
    }

    fn column(name: &str, key: bool, number: bool, blob: bool) -> DbColumn {
        DbColumn {
            name: name.to_owned(),
            type_name: String::new(),
            key,
            foreign: false,
            number,
            blob,
        }
    }

    /// `users(id integer primary key, name text, avatar blob)`.
    fn users(editable: bool) -> DbTable {
        DbTable {
            table: table_ref("users"),
            view: !editable,
            columns: vec![
                column("id", true, true, false),
                column("name", false, false, false),
                column("avatar", false, false, true),
            ],
            rowid: false,
            editable,
        }
    }

    fn orders() -> DbTable {
        DbTable {
            table: table_ref("orders"),
            view: false,
            columns: vec![
                column("id", true, true, false),
                column("total", false, true, false),
            ],
            rowid: false,
            editable: true,
        }
    }

    fn page(rows: &[(i64, &str)]) -> DbPage {
        DbPage {
            columns: vec!["id".into(), "name".into(), "avatar".into()],
            rows: rows
                .iter()
                .map(|(id, name)| DbRow {
                    key: vec![Cell::Number(id.to_string())],
                    cells: vec![
                        Cell::Number(id.to_string()),
                        Cell::Text((*name).to_owned()),
                        Cell::Blob(12),
                    ],
                })
                .collect(),
            total: Some(rows.len() as u64),
            truncated: false,
        }
    }

    /// A pane on `users` (orders is the other table) showing `page`.
    fn pane_with(page: DbPage) -> DbPane {
        let mut pane = DbPane::new(Ulid::new(), DbPaneState::default());
        pane.set_tables(vec![users(true), orders()]);
        pane.page = Load::Ready(page);
        pane
    }

    fn at(row: usize, col: usize) -> CellAt {
        CellAt { row, col }
    }

    fn connection(secret: DbSecret) -> DbConnection {
        DbConnection {
            id: Ulid::new(),
            project_id: Ulid::new(),
            name: "main".into(),
            kind: DbKind::Postgres,
            path: None,
            host: Some("localhost".into()),
            port: None,
            database: Some("app".into()),
            user: None,
            ssl: DbSsl::default(),
            read_only: false,
            secret,
            env_file: None,
            env_key: None,
            has_password: false,
        }
    }

    #[test]
    fn a_pane_is_gone_only_when_its_loaded_tabs_lack_its_leaf() {
        // Tabs not loaded (a reconnect clears them) or loading: the pane waits.
        assert!(!pane_is_gone(false, false, false));
        assert!(!pane_is_gone(false, true, true));
        assert!(!pane_is_gone(false, false, true));
        // Loaded, and the leaf is there.
        assert!(!pane_is_gone(true, true, false));
        // Loaded, and the leaf is not.
        assert!(pane_is_gone(false, true, false));
    }

    #[test]
    fn a_failure_of_a_connection_the_list_lacks_is_removed() {
        let failure = Failure {
            code: None,
            message: "boom".into(),
        };
        let kept = connection(DbSecret::Keyring);
        let list = [kept.clone()];
        let gone = Ulid::new();
        assert_eq!(
            ConnState::of_failure_in(&failure, Some(&list), gone),
            ConnState::Removed
        );
        assert_eq!(
            ConnState::of_failure_in(&failure, Some(&list), kept.id),
            ConnState::Failed("boom".into())
        );
        // The list has not arrived: nobody is removed yet.
        assert_eq!(
            ConnState::of_failure_in(&failure, None, gone),
            ConnState::Failed("boom".into())
        );
    }

    #[test]
    fn the_saved_state_comes_back_as_it_went() {
        let state = DbPaneState {
            tabs: vec![
                DbSqlTab {
                    title: "Report".into(),
                    sql: "select 1;\nselect 2".into(),
                },
                DbSqlTab {
                    title: "SQL 2".into(),
                    sql: String::new(),
                },
            ],
            current: 1,
            browse: DbBrowseState {
                table: Some(table_ref("users")),
                filters: vec![DbFilter {
                    column: "name".into(),
                    text: "ann".into(),
                }],
                global: "x".into(),
                sort: Some(("id".into(), DbSort::Desc)),
            },
        };
        let mut pane = DbPane::new(Ulid::new(), state.clone());
        // Before the table list arrives the saved filters are held as they were.
        assert_eq!(pane.state(), state);
        // After it they sit in the field of their column and still save the same.
        pane.set_tables(vec![users(true)]);
        assert_eq!(pane.filters[1].as_str(), "ann");
        assert_eq!(pane.state(), state);
    }

    #[test]
    fn a_pane_without_saved_state_starts_with_one_empty_sql_tab() {
        let pane = DbPane::new(Ulid::new(), DbPaneState::default());
        assert_eq!(pane.tabs.len(), 1);
        assert_eq!(
            pane.state().tabs,
            [DbSqlTab {
                title: "SQL 1".into(),
                sql: String::new()
            }]
        );
        // A saved `current` past the end falls back to the last tab.
        let state = DbPaneState {
            tabs: vec![DbSqlTab {
                title: "A".into(),
                sql: "x".into(),
            }],
            current: 9,
            ..DbPaneState::default()
        };
        assert_eq!(DbPane::new(Ulid::new(), state).current, 0);
    }

    #[test]
    fn only_the_newest_request_is_accepted() {
        let mut pane = DbPane::new(Ulid::new(), DbPaneState::default());
        let first = pane.next_seq();
        let second = pane.next_seq();
        assert_ne!(first, second);
        assert!(
            !pane.accepts(first),
            "a slower reply of an older page is dropped"
        );
        assert!(pane.accepts(second));
    }

    #[test]
    fn a_page_request_carries_the_filters_the_global_text_the_sort_and_the_offset() {
        let mut pane = pane_with(page(&[(1, "ann")]));
        let target = DbTarget {
            pane: Ulid::new(),
            connection: pane.connection,
        };
        pane.filters[1] = Input::from(">=b");
        pane.filters[0] = Input::from("  ");
        pane.global = Input::from("  zed ");
        pane.sort = Some(("name".into(), DbSort::Asc));
        pane.offset = 500;
        let params = pane.page_params(target).unwrap();
        assert_eq!(params.table, table_ref("users"));
        assert_eq!(
            params.filters,
            [DbFilter {
                column: "name".into(),
                text: ">=b".into()
            }],
            "a blank field is no filter"
        );
        assert_eq!(params.global, "zed");
        assert_eq!(params.sort, Some(("name".into(), DbSort::Asc)));
        assert_eq!((params.offset, params.limit), (500, DB_PAGE_ROWS));
        assert_eq!(params.target, target);
        // No table, no request.
        let empty = DbPane::new(Ulid::new(), DbPaneState::default());
        assert!(empty.page_params(target).is_none());
    }

    #[test]
    fn staging_the_loaded_value_changes_nothing_and_a_new_value_shows_on_its_row() {
        let mut pane = pane_with(page(&[(1, "ann"), (2, "bob")]));
        assert!(!pane.stage(at(0, 1), Some("ann".into())), "unchanged");
        assert_eq!(pane.pending_count(), 0);
        assert!(pane.stage(at(1, 1), Some("rob".into())));
        let (cell, pending) = pane.shown(at(1, 1)).unwrap();
        assert_eq!(cell, &Cell::Text("rob".into()));
        assert_eq!(pending.unwrap().old, Cell::Text("bob".into()));
        let (cell, pending) = pane.shown(at(0, 1)).unwrap();
        assert_eq!((cell, pending), (&Cell::Text("ann".into()), None));
        // The same text again is a no-op; the loaded text typed back drops the edit.
        assert!(!pane.stage(at(1, 1), Some("rob".into())));
        assert!(pane.stage(at(1, 1), Some("bob".into())));
        assert_eq!(pane.pending_count(), 0);
    }

    #[test]
    fn null_is_a_value_and_a_number_column_stages_a_number() {
        let mut pane = pane_with(page(&[(1, "ann")]));
        assert!(pane.stage(at(0, 1), None));
        assert_eq!(pane.shown(at(0, 1)).unwrap().0, &Cell::Null);
        // A number column of another table (the key column `id` is read only).
        pane.select_table(table_ref("orders"));
        pane.page = Load::Ready(DbPage {
            columns: vec!["id".into(), "total".into()],
            rows: vec![DbRow {
                key: vec![Cell::Number("1".into())],
                cells: vec![Cell::Number("1".into()), Cell::Number("5".into())],
            }],
            total: None,
            truncated: false,
        });
        assert!(pane.stage(at(0, 1), Some("10".into())));
        assert_eq!(pane.edits()[1].new, Cell::Number("10".into()));
        pane.select_table(table_ref("users"));
        pane.page = Load::Ready(page(&[(1, "ann")]));
        // NULL typed over NULL changes nothing.
        assert!(!pane.stage(at(0, 1), None));
    }

    #[test]
    fn cells_that_cannot_be_edited_are_refused() {
        // A view, or a table without a key.
        let mut pane = pane_with(page(&[(1, "ann")]));
        pane.tables = Load::Ready(vec![users(false)]);
        assert!(!pane.stage(at(0, 1), Some("x".into())));
        // A blob column.
        let mut pane = pane_with(page(&[(1, "ann")]));
        assert!(!pane.stage(at(0, 2), Some("x".into())));
        // A text cut at 16 KiB, and a blob that sits in an untyped column.
        for cell in [Cell::Long("aaaa".into()), Cell::Blob(3)] {
            let mut loaded = page(&[(1, "ann")]);
            loaded.rows[0].cells[1] = cell;
            pane.page = Load::Ready(loaded);
            assert!(!pane.stage(at(0, 1), Some("x".into())));
        }
        // A cell past the page.
        assert!(!pane.stage(at(9, 1), Some("x".into())));
        assert!(!pane.stage(at(0, 9), Some("x".into())));
        assert_eq!(pane.pending_count(), 0);
    }

    #[test]
    fn a_pending_edit_follows_its_row_when_the_page_changes() {
        let mut pane = pane_with(page(&[(1, "ann"), (2, "bob")]));
        assert!(pane.stage(at(0, 1), Some("anna".into())));
        // Sorted the other way: row id 1 is now the second row.
        pane.page = Load::Ready(page(&[(3, "cy"), (1, "ann")]));
        assert_eq!(pane.shown(at(1, 1)).unwrap().0, &Cell::Text("anna".into()));
        assert_eq!(pane.shown(at(0, 1)).unwrap().1, None);
        // Another table with the same key shows nothing of it, and the edit still waits.
        pane.select_table(table_ref("orders"));
        pane.page = Load::Ready(page(&[(1, "x")]));
        assert_eq!(pane.shown(at(0, 1)).unwrap().1, None);
        assert_eq!(pane.pending_count(), 1);
    }

    #[test]
    fn revert_drops_one_cell_or_all_and_edits_keep_the_staging_order() {
        let mut pane = pane_with(page(&[(1, "ann"), (2, "bob")]));
        pane.stage(at(1, 1), Some("rob".into()));
        pane.stage(at(0, 1), Some("anna".into()));
        let edits = pane.edits();
        assert_eq!(
            edits[0],
            DbEdit {
                table: table_ref("users"),
                key: vec![("id".into(), Cell::Number("2".into()))],
                column: "name".into(),
                old: Cell::Text("bob".into()),
                new: Cell::Text("rob".into()),
            }
        );
        assert_eq!(edits[1].new, Cell::Text("anna".into()));
        pane.revert_cell(at(1, 1));
        assert_eq!(pane.pending_count(), 1);
        assert_eq!(pane.edits()[0].new, Cell::Text("anna".into()));
        pane.revert_all();
        assert_eq!(pane.pending_count(), 0);
        assert!(pane.edits().is_empty());
    }

    #[test]
    fn a_rowid_table_is_keyed_by_rowid() {
        let mut def = users(true);
        def.rowid = true;
        for column in &mut def.columns {
            column.key = false;
        }
        let mut pane = DbPane::new(Ulid::new(), DbPaneState::default());
        pane.set_tables(vec![def]);
        pane.page = Load::Ready(DbPage {
            columns: vec!["name".into()],
            rows: vec![DbRow {
                key: vec![Cell::Number("7".into())],
                cells: vec![Cell::Text("ann".into())],
            }],
            total: None,
            truncated: false,
        });
        assert!(pane.stage(at(0, 0), Some("anna".into())));
        assert_eq!(
            pane.edits()[0].key,
            [("rowid".to_owned(), Cell::Number("7".into()))]
        );
    }

    #[test]
    fn a_conflict_marks_the_edit_and_keep_mine_adopts_the_current_value() {
        let mut pane = pane_with(page(&[(1, "ann")]));
        pane.stage(at(0, 1), Some("anna".into()));
        pane.conflict(0, Some(Cell::Text("zed".into())));
        let (_, pending) = pane.shown(at(0, 1)).unwrap();
        assert_eq!(
            pending.unwrap().conflict,
            Some(Some(Cell::Text("zed".into())))
        );
        pane.keep_mine(0);
        let edit = &pane.edits()[0];
        assert_eq!(edit.old, Cell::Text("zed".into()));
        assert_eq!(edit.new, Cell::Text("anna".into()));
        assert_eq!(pane.pending[0].1.conflict, None);
        // The row is gone: there is nothing to keep, the mark stays.
        pane.conflict(0, None);
        pane.keep_mine(0);
        assert_eq!(pane.pending[0].1.conflict, Some(None));
        // A new value typed after a conflict clears the mark: the user changed their mind.
        assert!(pane.stage(at(0, 1), Some("annabel".into())));
        assert_eq!(pane.pending[0].1.conflict, None);
    }

    #[test]
    fn a_successful_write_clears_every_edit() {
        let mut pane = pane_with(page(&[(1, "ann"), (2, "bob")]));
        pane.stage(at(0, 1), Some("anna".into()));
        pane.stage(at(1, 1), Some("rob".into()));
        pane.written();
        assert_eq!(pane.pending_count(), 0);
        assert_eq!(pane.shown(at(0, 1)).unwrap().1, None);
    }

    #[test]
    fn column_widths_fit_the_header_or_the_widest_row_within_the_clamp() {
        let mut pane = pane_with(page(&[(1, "ann"), (2, "a very long name indeed")]));
        // id: 2 chars (header) but at least 4; name: 23 chars; avatar: `<blob 12 B>`, 11 chars.
        assert_eq!(pane.column_widths(40), [4, 23, 11]);
        assert_eq!(pane.column_widths(10), [4, 10, 10]);
        assert_eq!(
            pane.column_widths(2),
            [4, 4, 4],
            "the floor wins over a tiny max"
        );
        pane.page = Load::Idle;
        assert!(pane.column_widths(40).is_empty());
    }

    #[test]
    fn a_reloaded_table_list_keeps_the_table_and_the_edits_of_tables_that_remain() {
        let mut pane = pane_with(page(&[(1, "ann")]));
        pane.filters[1] = Input::from("a");
        pane.stage(at(0, 1), Some("anna".into()));
        pane.set_tables(vec![users(true), orders()]);
        assert_eq!(pane.table, Some(table_ref("users")));
        assert_eq!(pane.filters[1].as_str(), "a", "typed filters stay");
        assert_eq!(pane.pending_count(), 1);
        // The table went away: the first one is shown, its filters and edits go.
        pane.set_tables(vec![orders()]);
        assert_eq!(pane.table, Some(table_ref("orders")));
        assert!(pane.filters.iter().all(|filter| filter.is_empty()));
        assert_eq!(pane.pending_count(), 0);
        // No tables at all: no table.
        pane.set_tables(Vec::new());
        assert_eq!(pane.table, None);
        assert!(
            pane.page_params(DbTarget {
                pane: Ulid::new(),
                connection: pane.connection
            })
            .is_none()
        );
    }

    #[test]
    fn typed_filters_follow_their_column_name_when_the_columns_change() {
        let mut pane = pane_with(page(&[(1, "ann")]));
        pane.filters[1] = Input::from("a");
        // Same column count, other order: the text stays with `name`.
        let mut def = users(true);
        def.columns.swap(0, 1);
        pane.set_tables(vec![def, orders()]);
        assert_eq!(pane.filters[0].as_str(), "a");
        assert!(pane.filters[1..].iter().all(|filter| filter.is_empty()));
    }

    #[test]
    fn edits_name_the_keys_of_the_table_as_it_is_now() {
        let mut pane = pane_with(page(&[(1, "ann")]));
        assert!(pane.stage(at(0, 1), Some("anna".into())));
        let mut def = users(true);
        def.columns[0].name = "uid".into();
        pane.set_tables(vec![def, orders()]);
        assert_eq!(
            pane.edits()[0].key,
            [("uid".to_owned(), Cell::Number("1".into()))]
        );
    }

    #[test]
    fn key_columns_are_read_only_and_say_why() {
        let mut pane = pane_with(page(&[(1, "ann")]));
        assert!(!pane.stage(at(0, 0), Some("10".into())));
        assert_eq!(pane.pending_count(), 0);
        assert_eq!(pane.read_only_reason(at(0, 0)), Some(KEY_READ_ONLY));
        assert_eq!(pane.read_only_reason(at(0, 1)), None);
    }

    #[test]
    fn debug_output_hides_the_typed_password() {
        let mut pane = pane_with(page(&[(1, "ann")]));
        pane.password = Input::from("hunter2");
        pane.password.insert("-swordfish");
        let shown = format!("{pane:?}");
        assert!(!shown.contains("hunter2") && !shown.contains("swordfish"));
        assert!(shown.contains("users"), "the other fields show");
    }

    #[test]
    fn a_cut_text_is_one_char_wider_than_its_head() {
        let mut pane = pane_with(page(&[(1, "ann")]));
        pane.page = Load::Ready(DbPage {
            columns: vec!["c".into()],
            rows: vec![DbRow {
                key: Vec::new(),
                cells: vec![Cell::Long("abcdefgh".into())],
            }],
            total: None,
            truncated: false,
        });
        assert_eq!(pane.column_widths(40), [9]);
        assert_eq!(pane.column_widths(6), [6]);
    }

    #[test]
    fn choosing_a_table_starts_its_view_empty() {
        let mut pane = pane_with(page(&[(1, "ann")]));
        pane.filters[1] = Input::from("a");
        pane.global = Input::from("g");
        pane.sort = Some(("id".into(), DbSort::Asc));
        pane.offset = 500;
        pane.selected = Some(at(0, 0));
        pane.select_table(table_ref("orders"));
        assert_eq!(pane.filters.len(), 2, "one field per column of orders");
        assert!(pane.filters.iter().all(|filter| filter.is_empty()));
        assert!(pane.global.is_empty());
        assert_eq!(
            (pane.sort.clone(), pane.offset, pane.selected),
            (None, 0, None)
        );
        assert_eq!(pane.page, Load::Idle);
    }

    #[test]
    fn a_missing_keyring_secret_asks_for_the_password_and_everything_else_fails() {
        let keyring = connection(DbSecret::Keyring);
        let env = connection(DbSecret::EnvPassword);
        let missing = Failure {
            code: Some(ErrorCode::NotFound),
            message: "no password saved".into(),
        };
        assert_eq!(
            ConnState::of_failure(&missing, Some(&keyring)),
            ConnState::NeedsPassword
        );
        // Typing a password does not bring back a missing env var.
        assert_eq!(
            ConnState::of_failure(&missing, Some(&env)),
            ConnState::Failed("no password saved".into())
        );
        assert_eq!(
            ConnState::of_failure(&missing, None),
            ConnState::Failed("no password saved".into())
        );
        let refused = Failure {
            code: Some(ErrorCode::InvalidState),
            message: "connection refused".into(),
        };
        assert_eq!(
            ConnState::of_failure(&refused, Some(&keyring)),
            ConnState::Failed("connection refused".into())
        );
    }

    #[test]
    fn a_reply_is_a_value_or_a_failure_with_its_code() {
        let value = reply_of::<Vec<String>>(Ok(Outcome::Result(serde_json::json!(["a"])))).unwrap();
        assert_eq!(value, ["a"]);
        let gone = reply_of::<()>(Ok(Outcome::error(
            ErrorCode::NotFound,
            "no such connection",
        )))
        .unwrap_err();
        assert_eq!(
            gone,
            Failure {
                code: Some(ErrorCode::NotFound),
                message: "no such connection".into()
            }
        );
        let shape = reply_of::<Vec<String>>(Ok(Outcome::Result(serde_json::json!(3)))).unwrap_err();
        assert_eq!(shape.code, None);
        assert!(
            shape
                .message
                .starts_with("invalid response from the daemon")
        );
        let lost =
            reply_of::<()>(Err(anyhow::anyhow!("the daemon connection is closed"))).unwrap_err();
        assert_eq!(lost.message, "the daemon connection is closed");
    }

    #[test]
    fn the_grid_text_of_a_cell() {
        assert_eq!(cell_label(&Cell::Null), "NULL");
        assert_eq!(cell_label(&Cell::Number("42".into())), "42");
        assert_eq!(cell_label(&Cell::Long("abc".into())), "abc…");
        assert_eq!(cell_label(&Cell::Blob(12)), "<blob 12 B>");
        assert_eq!(cell_label(&Cell::Blob(1_200)), "<blob 1.2 KB>");
        assert_eq!(cell_label(&Cell::Blob(5 * 1024 * 1024)), "<blob 5.0 MB>");
    }
}
