//! The SQLite engine. The connection sits behind a std mutex and is used only inside
//! `spawn_blocking`; its interrupt handle stays outside the mutex, so `cancel` never waits for
//! the query it stops.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use mkrew_core::db::{Dialect, Param, Sql, count_sql, page_sql, split_statements, text_cell};
use mkrew_protocol::{
    Cell, DB_CELL_BYTES_MAX, DB_QUERY_ROWS_MAX, DB_REPLY_BYTES_MAX, DbColumn, DbEdit, DbOutcome,
    DbPage, DbPageParams, DbQueryReply, DbRow, DbStatement, DbTable, DbTableRef, DbWriteReply,
};
use rusqlite::types::{Value, ValueRef};
use rusqlite::{Connection, InterruptHandle, OpenFlags, OptionalExtension, params_from_iter};

use super::DbError;
use super::engine::{
    COUNT_TIMEOUT, OPEN_TRANSACTION, PAGE_TIMEOUT, cells_bytes, key_len, write_steps,
};

/// VM instructions between two looks of the progress handler at the clock and the epoch.
const PROGRESS_OPS: i32 = 1000;

/// What the progress handler of the connection checks.
struct Limits {
    /// The epoch the running request started in.
    epoch: u64,
    /// Abort the running statement after this.
    deadline: Option<Instant>,
}

/// State shared between the connection's requests, `cancel` and the progress handler.
struct Shared {
    /// Bumped by `cancel`: a request that started in an older epoch is cancelled.
    epoch: AtomicU64,
    limits: Mutex<Limits>,
}

impl Shared {
    /// True when the running statement must stop (the handler's answer).
    fn must_stop(&self) -> bool {
        let limits = self.limits.lock().unwrap_or_else(PoisonError::into_inner);
        limits.epoch != self.epoch.load(Ordering::SeqCst)
            || limits
                .deadline
                .is_some_and(|deadline| Instant::now() >= deadline)
    }

    fn set_deadline(&self, after: Option<Duration>) {
        let mut limits = self.limits.lock().unwrap_or_else(PoisonError::into_inner);
        limits.deadline = after.map(|after| Instant::now() + after);
    }
}

/// One request while it holds the connection.
struct Request<'a> {
    shared: &'a Shared,
    /// The epoch read before the request waited for the connection.
    start: u64,
}

impl Request<'_> {
    /// `Cancelled` when a Stop came after this request was made.
    fn check(&self) -> Result<(), DbError> {
        if self.shared.epoch.load(Ordering::SeqCst) == self.start {
            Ok(())
        } else {
            Err(DbError::Cancelled)
        }
    }

    /// A SQLite error as the request's error: an interrupted statement is `Cancelled` when a
    /// Stop came, `Timeout` when the deadline passed, else a plain `Query` error.
    fn err(&self, e: rusqlite::Error) -> DbError {
        if e.sqlite_error_code() == Some(rusqlite::ErrorCode::OperationInterrupted) {
            if self.check().is_err() {
                return DbError::Cancelled;
            }
            let limits = self
                .shared
                .limits
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if limits
                .deadline
                .is_some_and(|deadline| Instant::now() >= deadline)
            {
                return DbError::Timeout;
            }
        }
        DbError::Query(e.to_string())
    }
}

/// A SQLite file opened for one pane.
pub struct SqliteEngine {
    conn: Arc<Mutex<Connection>>,
    interrupt: InterruptHandle,
    shared: Arc<Shared>,
    /// How long a page's rows may take.
    page_timeout: Duration,
}

fn query_err(e: rusqlite::Error) -> DbError {
    DbError::Query(e.to_string())
}

impl SqliteEngine {
    /// Opens an existing file (never creates one), read-only when asked; waits up to 5 s on a
    /// lock, so an agent writing at the same time does not fail a read.
    pub async fn connect(path: PathBuf, read_only: bool) -> Result<Self, DbError> {
        let shared = Arc::new(Shared {
            epoch: AtomicU64::new(0),
            limits: Mutex::new(Limits {
                epoch: 0,
                deadline: None,
            }),
        });
        let handler = Arc::clone(&shared);
        let opened = tokio::task::spawn_blocking(move || {
            let access = if read_only {
                OpenFlags::SQLITE_OPEN_READ_ONLY
            } else {
                OpenFlags::SQLITE_OPEN_READ_WRITE
            };
            let fail = |e: rusqlite::Error| DbError::Connect(format!("{}: {e}", path.display()));
            let conn = Connection::open_with_flags(&path, access | OpenFlags::SQLITE_OPEN_NO_MUTEX)
                .map_err(fail)?;
            conn.busy_timeout(Duration::from_secs(5)).map_err(fail)?;
            conn.progress_handler(PROGRESS_OPS, Some(move || handler.must_stop()))
                .map_err(fail)?;
            // Opening is lazy: reading the schema proves the file is a database.
            conn.query_row("SELECT count(*) FROM sqlite_schema", [], |row| {
                row.get::<_, i64>(0)
            })
            .map_err(fail)?;
            Ok::<_, DbError>(conn)
        })
        .await
        .map_err(|e| DbError::Internal(format!("database task failed: {e}")))??;
        Ok(Self {
            interrupt: opened.get_interrupt_handle(),
            conn: Arc::new(Mutex::new(opened)),
            shared,
            page_timeout: PAGE_TIMEOUT,
        })
    }

    /// The same engine with another page deadline, so a test needs no 30 s statement.
    #[cfg(test)]
    pub(crate) fn with_page_timeout(mut self, page_timeout: Duration) -> Self {
        self.page_timeout = page_timeout;
        self
    }

    /// Runs `work` on a blocking thread with the connection. Requests of one pane queue on the
    /// mutex. A Stop sent while this request waits (or runs) cancels it; one sent before the
    /// request was made does not.
    async fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&mut Connection, &Request<'_>) -> Result<T, DbError> + Send + 'static,
    ) -> Result<T, DbError> {
        let start = self.shared.epoch.load(Ordering::SeqCst);
        let conn = Arc::clone(&self.conn);
        let shared = Arc::clone(&self.shared);
        tokio::task::spawn_blocking(move || {
            let mut conn = conn.lock().unwrap_or_else(PoisonError::into_inner);
            *shared.limits.lock().unwrap_or_else(PoisonError::into_inner) = Limits {
                epoch: start,
                deadline: None,
            };
            let request = Request {
                shared: &shared,
                start,
            };
            request.check()?;
            work(&mut conn, &request)
        })
        .await
        .map_err(|e| DbError::Internal(format!("database task failed: {e}")))?
    }

    /// Every table and view of the main database.
    pub async fn tables(&self) -> Result<Vec<DbTable>, DbError> {
        self.run(|conn, request| read_tables(conn).map_err(|e| request.err(e)))
            .await
    }

    /// One page of rows and the count behind the same filters. The rows stop after the page
    /// timeout (`Timeout`); a count that takes longer than [`COUNT_TIMEOUT`] is `None`.
    pub async fn page(&self, table: &DbTable, page: &DbPageParams) -> Result<DbPage, DbError> {
        let select = page_sql(Dialect::Sqlite, table, page)?;
        let count = count_sql(Dialect::Sqlite, table, page)?;
        let keys = key_len(table);
        let columns: Vec<String> = table.columns.iter().map(|c| c.name.clone()).collect();
        let page_timeout = self.page_timeout;
        self.run(move |conn, request| {
            request.shared.set_deadline(Some(page_timeout));
            let (rows, truncated) = read_page(conn, &select, keys).map_err(|e| request.err(e))?;
            request.shared.set_deadline(Some(COUNT_TIMEOUT));
            let counted = conn.query_row(
                &count.text,
                params_from_iter(count.params.iter().map(value)),
                |row| row.get::<_, i64>(0),
            );
            let total = match counted {
                Ok(n) => u64::try_from(n).ok(),
                Err(e) => match request.err(e) {
                    DbError::Timeout => None,
                    other => return Err(other),
                },
            };
            request.shared.set_deadline(None);
            Ok(DbPage {
                columns,
                rows,
                total,
                truncated,
            })
        })
        .await
    }

    /// Runs a script statement by statement.
    pub async fn query(&self, sql: &str) -> Result<DbQueryReply, DbError> {
        let sql = sql.to_owned();
        self.run(move |conn, request| run_script(conn, request, &sql))
            .await
    }

    /// Applies the edits in one transaction.
    pub async fn write(
        &self,
        tables: &[DbTable],
        edits: &[DbEdit],
    ) -> Result<DbWriteReply, DbError> {
        let steps = write_steps(Dialect::Sqlite, tables, edits)?;
        self.run(move |conn, request| {
            if !conn.is_autocommit() {
                return Err(DbError::Query(OPEN_TRANSACTION.to_owned()));
            }
            let tx = conn.transaction().map_err(|e| request.err(e))?;
            for (index, step) in steps.iter().enumerate() {
                request.check()?;
                let params = params_from_iter(step.update.params.iter().map(value));
                let changed = tx
                    .execute(&step.update.text, params)
                    .map_err(|e| request.err(e))?;
                if changed != 1 {
                    tx.rollback().map_err(query_err)?;
                    let params = params_from_iter(step.current.params.iter().map(value));
                    let current = conn
                        .query_row(&step.current.text, params, |row| row.get_ref(0).map(cell))
                        .optional()
                        .map_err(|e| request.err(e))?;
                    return Ok(DbWriteReply::Conflict { index, current });
                }
            }
            tx.commit().map_err(query_err)?;
            Ok(DbWriteReply::Written)
        })
        .await
    }

    /// Stops the request running now and every request already waiting for the connection;
    /// requests made afterwards are not affected.
    pub fn cancel(&self) {
        self.shared.epoch.fetch_add(1, Ordering::SeqCst);
        self.interrupt.interrupt();
    }

    /// A file connection does not drop.
    pub fn closed(&self) -> bool {
        false
    }
}

fn value(param: &Param) -> Value {
    match param {
        Param::Null => Value::Null,
        Param::Text(s) => Value::Text(s.clone()),
        Param::Int(n) => Value::Integer(*n),
        Param::Real(x) => Value::Real(*x),
    }
}

fn cell(value: ValueRef<'_>) -> Cell {
    match value {
        ValueRef::Null => Cell::Null,
        ValueRef::Integer(n) => Cell::Number(n.to_string()),
        // `{:?}` keeps the point: 3.0 reads as `3.0`, not `3`.
        ValueRef::Real(x) => Cell::Number(format!("{x:?}")),
        // A cell is cut to `DB_CELL_BYTES_MAX` anyway: do not copy more than that (plus a few
        // bytes, so a cut text still reads as longer than the limit).
        ValueRef::Text(bytes) => {
            let head = &bytes[..bytes.len().min(DB_CELL_BYTES_MAX + 4)];
            text_cell(String::from_utf8_lossy(head).into_owned())
        }
        ValueRef::Blob(bytes) => Cell::Blob(bytes.len() as u64),
    }
}

fn row_cells(row: &rusqlite::Row<'_>, count: usize) -> rusqlite::Result<Vec<Cell>> {
    (0..count).map(|i| row.get_ref(i).map(cell)).collect()
}

/// SQLite's type affinity of a declared type (https://sqlite.org/datatype3.html, 3.1): numbers
/// are the INTEGER, REAL and NUMERIC affinities.
fn affinity_is_number(declared: &str) -> bool {
    let d = declared.to_ascii_uppercase();
    if d.contains("INT") {
        return true;
    }
    if d.contains("CHAR") || d.contains("CLOB") || d.contains("TEXT") {
        return false;
    }
    if d.is_empty() || d.contains("BLOB") {
        return false;
    }
    // REAL, FLOA, DOUB and everything else is REAL or NUMERIC.
    true
}

fn read_tables(conn: &Connection) -> rusqlite::Result<Vec<DbTable>> {
    // (name, is a view, WITHOUT ROWID) of the tables and views of the main database.
    let mut objects: Vec<(String, bool, bool)> = Vec::new();
    let mut list = conn.prepare("PRAGMA table_list")?;
    let mut rows = list.query([])?;
    while let Some(row) = rows.next()? {
        let (schema, name, kind): (String, String, String) =
            (row.get("schema")?, row.get("name")?, row.get("type")?);
        if schema == "main" && (kind == "table" || kind == "view") && !name.starts_with("sqlite_") {
            objects.push((name, kind == "view", row.get::<_, i64>("wr")? == 1));
        }
    }
    objects.sort();

    let mut columns_sql = conn.prepare(
        "SELECT name, type, pk FROM pragma_table_xinfo(?1) WHERE hidden IN (0, 2, 3) ORDER BY cid",
    )?;
    let mut foreign_sql = conn.prepare(r#"SELECT "from" FROM pragma_foreign_key_list(?1)"#)?;
    let mut tables = Vec::with_capacity(objects.len());
    for (name, view, without_rowid) in objects {
        let foreign: HashSet<String> = foreign_sql
            .query_map([&name], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let columns = columns_sql
            .query_map([&name], |row| {
                let (name, declared, pk): (String, String, i64) =
                    (row.get(0)?, row.get(1)?, row.get(2)?);
                Ok(DbColumn {
                    foreign: foreign.contains(&name),
                    key: pk > 0,
                    number: affinity_is_number(&declared),
                    blob: declared.to_ascii_uppercase().contains("BLOB"),
                    type_name: declared,
                    name,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        // A table without a declared key is keyed by rowid unless it is WITHOUT ROWID (which
        // always has a key).
        let rowid = !view && !without_rowid && !columns.iter().any(|c| c.key);
        tables.push(DbTable {
            table: DbTableRef { schema: None, name },
            view,
            columns,
            rowid,
            editable: !view,
        });
    }
    Ok(tables)
}

/// The rows of a page and whether the byte budget cut it short.
fn read_page(conn: &Connection, sql: &Sql, keys: usize) -> rusqlite::Result<(Vec<DbRow>, bool)> {
    let mut stmt = conn.prepare(&sql.text)?;
    let count = stmt.column_count();
    let mut rows = stmt.query(params_from_iter(sql.params.iter().map(value)))?;
    let mut out = Vec::new();
    let mut bytes = 0usize;
    while let Some(row) = rows.next()? {
        if bytes > DB_REPLY_BYTES_MAX {
            return Ok((out, true));
        }
        let mut cells = row_cells(row, count)?;
        bytes += cells_bytes(&cells);
        let rest = cells.split_off(keys);
        out.push(DbRow {
            key: cells,
            cells: rest,
        });
    }
    Ok((out, false))
}

/// Runs the statements of `sql`; `bytes` is one budget for the whole reply, so a script of
/// wide SELECTs cannot outgrow a frame: once it is spent, later SELECTs still run but return no
/// rows and `truncated`.
fn run_script(
    conn: &Connection,
    request: &Request<'_>,
    sql: &str,
) -> Result<DbQueryReply, DbError> {
    let mut statements = Vec::new();
    let mut bytes = 0usize;
    for statement in split_statements(sql) {
        request.check()?;
        let text = sql.get(statement.range.clone()).unwrap_or_default().trim();
        let started = Instant::now();
        let outcome = match run_one(conn, text, &mut bytes) {
            Ok(outcome) => outcome,
            // Stop is not a statement error: the whole request is cancelled.
            Err(e) if e.sqlite_error_code() == Some(rusqlite::ErrorCode::OperationInterrupted) => {
                return Err(request.err(e));
            }
            Err(e) => DbOutcome::Error(e.to_string()),
        };
        let failed = matches!(outcome, DbOutcome::Error(_));
        statements.push(DbStatement {
            line: statement.line,
            sql: text.to_owned(),
            millis: u64::try_from(started.elapsed().as_millis()).unwrap_or(u64::MAX),
            outcome,
        });
        if failed {
            break;
        }
    }
    Ok(DbQueryReply { statements })
}

fn run_one(conn: &Connection, text: &str, bytes: &mut usize) -> rusqlite::Result<DbOutcome> {
    let mut stmt = conn.prepare(text)?;
    if stmt.column_count() == 0 {
        // `changes()` would repeat the last DML's count for DDL: count the difference.
        let before = conn.total_changes();
        stmt.execute([])?;
        return Ok(DbOutcome::Affected(conn.total_changes() - before));
    }
    let columns: Vec<String> = stmt.column_names().into_iter().map(str::to_owned).collect();
    let count = columns.len();
    let mut rows = stmt.query([])?;
    let mut out: Vec<Vec<Cell>> = Vec::new();
    let mut truncated = false;
    while let Some(row) = rows.next()? {
        if out.len() >= DB_QUERY_ROWS_MAX || *bytes > DB_REPLY_BYTES_MAX {
            truncated = true;
            break;
        }
        let cells = row_cells(row, count)?;
        *bytes += cells_bytes(&cells);
        out.push(cells);
    }
    Ok(DbOutcome::Rows {
        columns,
        rows: out,
        truncated,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declared_types_follow_the_affinity_rules() {
        for number in [
            "INTEGER",
            "BIGINT",
            "int",
            "REAL",
            "DOUBLE PRECISION",
            "FLOAT",
            "NUMERIC(10,2)",
            "DECIMAL",
            "BOOLEAN",
        ] {
            assert!(affinity_is_number(number), "{number}");
        }
        for other in ["TEXT", "VARCHAR(20)", "NVARCHAR", "CLOB", "BLOB", ""] {
            assert!(!affinity_is_number(other), "{other:?}");
        }
    }

    #[test]
    fn values_map_to_cells() {
        assert_eq!(cell(ValueRef::Null), Cell::Null);
        assert_eq!(cell(ValueRef::Integer(-7)), Cell::Number("-7".into()));
        assert_eq!(cell(ValueRef::Real(3.0)), Cell::Number("3.0".into()));
        assert_eq!(cell(ValueRef::Text(b"abc")), Cell::Text("abc".into()));
        assert_eq!(cell(ValueRef::Blob(b"abcd")), Cell::Blob(4));
        assert!(matches!(
            cell(ValueRef::Text(&[b'a'; 20_000])),
            Cell::Long(_)
        ));
    }
}
