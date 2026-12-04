//! Params, results and cells of the Database pane's `db.*` requests (spec 2026-12-02, ADR 0123).
//!
//! A password, or a URL holding one, travels only inside [`Secret`], whose `Debug` prints `***`.
//! No reply carries one: [`DbConnection::has_password`] only says that a keyring entry exists.

use serde::{Deserialize, Serialize};
use ulid::Ulid;

/// Rows in one Browse page.
pub const DB_PAGE_ROWS: u32 = 500;
/// Rows an Execute result keeps.
pub const DB_QUERY_ROWS_MAX: usize = 10_000;
/// A reply stops adding rows once its cells take this many bytes as JSON text (engines count
/// `mkrew_core::db::json_len` of each cell; frames are capped at 16 MiB).
pub const DB_REPLY_BYTES_MAX: usize = 8 * 1024 * 1024;
/// A text cell longer than this is sent as [`Cell::Long`] with its first this-many bytes.
pub const DB_CELL_BYTES_MAX: usize = 16 * 1024;

/// The database engine of a connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DbKind {
    Sqlite,
    Postgres,
}

/// TLS policy of a PostgreSQL connection, with the meaning libpq gives the same words.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DbSsl {
    Disable,
    #[default]
    Prefer,
    Require,
}

/// Where the password of a connection comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DbSecret {
    /// No password (SQLite, or PostgreSQL with trust or `.pgpass`).
    #[default]
    None,
    /// The OS keyring, under the connection's id.
    Keyring,
    /// `env_key` of `env_file` (or of the daemon's environment) holds the password.
    EnvPassword,
    /// `env_key` holds a whole `postgres://` URL; host, port, database, user and SSL are ignored.
    EnvUrl,
}

/// A password or a URL holding one. `Debug` prints `***`; serde is transparent (a plain string).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secret(pub String);

impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("***")
    }
}

/// A saved connection; it belongs to one workspace (project).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbConnection {
    pub id: Ulid,
    pub project_id: Ulid,
    /// Unique inside the project.
    pub name: String,
    pub kind: DbKind,
    /// SQLite: the file, relative to the project folder or absolute.
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub database: Option<String>,
    #[serde(default)]
    pub user: Option<String>,
    #[serde(default)]
    pub ssl: DbSsl,
    #[serde(default)]
    pub read_only: bool,
    #[serde(default)]
    pub secret: DbSecret,
    /// Relative to the project folder.
    #[serde(default)]
    pub env_file: Option<String>,
    #[serde(default)]
    pub env_key: Option<String>,
    /// Set by the daemon in `db.list` replies: a keyring entry exists. Ignored on save.
    #[serde(default)]
    pub has_password: bool,
}

/// One value of a row.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Cell {
    Null,
    Text(String),
    /// A number as the database prints it (exact text, no float round trip).
    Number(String),
    /// A binary value: only its length in bytes.
    Blob(u64),
    /// A text longer than [`DB_CELL_BYTES_MAX`], cut to its first bytes; read only in the grid.
    Long(String),
}

/// A table or view by name; `schema` is `None` for SQLite and the default schema.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DbTableRef {
    #[serde(default)]
    pub schema: Option<String>,
    pub name: String,
}

/// One column of a table, as the catalog describes it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbColumn {
    pub name: String,
    /// Declared type: the SQLite declared type (`""` when none), PostgreSQL `format_type(..)`.
    pub type_name: String,
    /// Part of the primary key.
    pub key: bool,
    /// Part of a foreign key.
    pub foreign: bool,
    /// Shown right-aligned in the mono font.
    pub number: bool,
    /// `bytea` or BLOB affinity: shown as [`Cell::Blob`], never editable.
    pub blob: bool,
}

/// A table or view with its columns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbTable {
    pub table: DbTableRef,
    pub view: bool,
    pub columns: Vec<DbColumn>,
    /// SQLite rowid table without a declared primary key: rows are keyed by `rowid`.
    pub rowid: bool,
    /// Cells can be edited: a table (not a view) with a primary key or a rowid.
    pub editable: bool,
}

/// The pane and the saved connection a request works on; the daemon keeps one engine per pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct DbTarget {
    pub pane: Ulid,
    pub connection: Ulid,
}

/// Sort direction of a column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DbSort {
    Asc,
    Desc,
}

/// The text typed in a column's filter field (the syntax is `mkrew_core::db::parse_filter`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbFilter {
    pub column: String,
    pub text: String,
}

/// Params of `db.list`: one project, or every project when `None`.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DbListParams {
    #[serde(default)]
    pub project_id: Option<Ulid>,
}

/// Params of `db.save`: `password` only when `secret` is `keyring` and the user typed one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbSaveParams {
    pub connection: DbConnection,
    #[serde(default)]
    pub password: Option<Secret>,
}

/// Params of `db.remove`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbRemoveParams {
    pub id: Ulid,
}

/// Params of `db.test`: the connection as typed in the dialog, nothing is saved.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbTestParams {
    pub connection: DbConnection,
    #[serde(default)]
    pub password: Option<Secret>,
}

/// Params of `db.tables`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbTablesParams {
    #[serde(flatten)]
    pub target: DbTarget,
}

/// Params of `db.page`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbPageParams {
    #[serde(flatten)]
    pub target: DbTarget,
    pub table: DbTableRef,
    pub offset: u64,
    /// At most [`DB_PAGE_ROWS`].
    pub limit: u32,
    #[serde(default)]
    pub filters: Vec<DbFilter>,
    /// An OR of "contains" over every column.
    #[serde(default)]
    pub global: String,
    #[serde(default)]
    pub sort: Option<(String, DbSort)>,
}

/// One row of a page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbRow {
    /// One cell per key column (rowid tables: the rowid).
    pub key: Vec<Cell>,
    pub cells: Vec<Cell>,
}

/// Reply of `db.page`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbPage {
    pub columns: Vec<String>,
    pub rows: Vec<DbRow>,
    /// `None` when counting took too long (PostgreSQL).
    pub total: Option<u64>,
    /// Rows stopped at [`DB_REPLY_BYTES_MAX`].
    pub truncated: bool,
}

/// Params of `db.query`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbQueryParams {
    #[serde(flatten)]
    pub target: DbTarget,
    pub sql: String,
}

/// What one statement of Execute produced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DbOutcome {
    /// At most [`DB_QUERY_ROWS_MAX`] rows; `truncated` when more existed.
    Rows {
        columns: Vec<String>,
        rows: Vec<Vec<Cell>>,
        truncated: bool,
    },
    /// Rows changed by a statement that returns none.
    Affected(u64),
    Error(String),
}

/// One executed statement with its timing and outcome.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbStatement {
    /// 1-based line of the statement's first token.
    pub line: u32,
    /// Its text, trimmed.
    pub sql: String,
    pub millis: u64,
    pub outcome: DbOutcome,
}

/// Reply of `db.query`; it stops after the first [`DbOutcome::Error`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbQueryReply {
    pub statements: Vec<DbStatement>,
}

/// Params of `db.cancel`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbCancelParams {
    pub pane: Ulid,
}

/// One staged cell change: the row is found by `key`, and only while `old` is still there.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbEdit {
    pub table: DbTableRef,
    /// Key column name and value; rowid tables: `("rowid", value)`.
    pub key: Vec<(String, Cell)>,
    pub column: String,
    pub old: Cell,
    pub new: Cell,
}

/// Params of `db.write`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbWriteParams {
    #[serde(flatten)]
    pub target: DbTarget,
    pub edits: Vec<DbEdit>,
}

/// Reply of `db.write`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DbWriteReply {
    /// Every edit was applied in one transaction.
    Written,
    /// Edit `index` found another value (`None`: the row is gone); nothing was written.
    Conflict { index: usize, current: Option<Cell> },
}

/// One SQL editor tab of a pane.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbSqlTab {
    pub title: String,
    pub sql: String,
}

/// What Browse shows, kept so a pane comes back as it was.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DbBrowseState {
    #[serde(default)]
    pub table: Option<DbTableRef>,
    #[serde(default)]
    pub filters: Vec<DbFilter>,
    #[serde(default)]
    pub global: String,
    #[serde(default)]
    pub sort: Option<(String, DbSort)>,
}

/// The saved state of a pane (never pending edits).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DbPaneState {
    #[serde(default)]
    pub tabs: Vec<DbSqlTab>,
    /// Index into `tabs` of the tab in front.
    #[serde(default)]
    pub current: usize,
    #[serde(default)]
    pub browse: DbBrowseState,
}

/// Params of `db.pane`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbPaneParams {
    pub pane: Ulid,
}

/// Params of `db.pane_save`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbPaneSaveParams {
    #[serde(flatten)]
    pub target: DbTarget,
    pub state: DbPaneState,
}

/// Params of `db.close`: `forget` also deletes the pane's saved state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DbCloseParams {
    pub pane: Ulid,
    #[serde(default)]
    pub forget: bool,
}

#[cfg(test)]
mod tests;
