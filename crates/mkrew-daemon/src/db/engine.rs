//! The engine of one pane: a SQLite file or a PostgreSQL server behind one set of calls
//! (ADR 0123). An enum, not a trait object: two engines, no `async_trait`.

use std::time::Duration;

use mkrew_core::db::{Dialect, Param, Sql, json_len, quote_ident, table_sql, update_sql};
use mkrew_protocol::{
    Cell, DbColumn, DbEdit, DbPage, DbPageParams, DbQueryReply, DbTable, DbWriteReply,
};

use super::sqlite::SqliteEngine;
use super::{DbError, Resolved};

/// A Browse page (rows and count) must finish within this.
pub const PAGE_TIMEOUT: Duration = Duration::from_secs(30);
/// PostgreSQL counts past this answer `total: None` ("of many").
pub const COUNT_TIMEOUT: Duration = Duration::from_secs(2);
/// Connecting must finish within this.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// One pane's database connection.
pub enum Engine {
    Sqlite(SqliteEngine),
}

impl Engine {
    /// Opens the connection `resolved` describes.
    pub async fn connect(resolved: Resolved) -> Result<Engine, DbError> {
        match resolved {
            Resolved::Sqlite { path, read_only } => Ok(Engine::Sqlite(
                SqliteEngine::connect(path, read_only).await?,
            )),
            // Replaced by the real arm in the PostgreSQL task (Task 6, Step 6).
            Resolved::Postgres { .. } => Err(DbError::Connect(
                "PostgreSQL is not built into this step.".into(),
            )),
        }
    }

    /// Every table and view with its columns.
    pub async fn tables(&self) -> Result<Vec<DbTable>, DbError> {
        match self {
            Engine::Sqlite(e) => e.tables().await,
        }
    }

    /// One Browse page, stopped after [`PAGE_TIMEOUT`].
    pub async fn page(&self, table: &DbTable, page: &DbPageParams) -> Result<DbPage, DbError> {
        let work = async {
            match self {
                Engine::Sqlite(e) => e.page(table, page).await,
            }
        };
        match tokio::time::timeout(PAGE_TIMEOUT, work).await {
            Ok(result) => result,
            Err(_) => {
                self.cancel();
                Err(DbError::Timeout)
            }
        }
    }

    /// Runs the statements of `sql` one after the other, each on its own, and stops after the
    /// first error. Execute has no timeout: the user has Stop.
    pub async fn query(&self, sql: &str) -> Result<DbQueryReply, DbError> {
        match self {
            Engine::Sqlite(e) => e.query(sql).await,
        }
    }

    /// Applies `edits` in one transaction; the first edit that does not change exactly one row
    /// rolls everything back and is reported.
    pub async fn write(
        &self,
        tables: &[DbTable],
        edits: &[DbEdit],
    ) -> Result<DbWriteReply, DbError> {
        match self {
            Engine::Sqlite(e) => e.write(tables, edits).await,
        }
    }

    /// Stops the running request, which then fails with [`DbError::Cancelled`].
    pub fn cancel(&self) {
        match self {
            Engine::Sqlite(e) => e.cancel(),
        }
    }

    /// The connection is gone (PostgreSQL: the server or the network ended it); the next
    /// request builds a new engine.
    pub fn closed(&self) -> bool {
        match self {
            Engine::Sqlite(e) => e.closed(),
        }
    }
}

/// How one selected value of a page reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Shape {
    pub number: bool,
    pub blob: bool,
}

fn shape_of(column: &DbColumn) -> Shape {
    Shape {
        number: column.number,
        blob: column.blob,
    }
}

/// Key cells at the front of a page row: none for a read-only table, the rowid for a rowid
/// table, else the key columns in column order.
pub(crate) fn key_len(table: &DbTable) -> usize {
    if !table.editable {
        0
    } else if table.rowid {
        1
    } else {
        table.columns.iter().filter(|c| c.key).count()
    }
}

/// The shape of every value a page row selects: the key cells, then every column.
#[allow(dead_code)] // read by the PostgreSQL engine (Task 6)
pub(crate) fn page_shape(table: &DbTable) -> Vec<Shape> {
    let key: Vec<Shape> = if key_len(table) == 0 {
        Vec::new()
    } else if table.rowid {
        vec![Shape {
            number: true,
            blob: false,
        }]
    } else {
        table
            .columns
            .iter()
            .filter(|c| c.key)
            .map(shape_of)
            .collect()
    };
    key.into_iter()
        .chain(table.columns.iter().map(shape_of))
        .collect()
}

/// Bytes a reply spends on `cells` (what `DB_REPLY_BYTES_MAX` counts): the JSON-escaped length
/// of each text (`json_len`, so escapes never push a reply past the 16 MiB frame) plus a
/// small overhead per cell for quotes, separators and the variant tag.
pub(crate) fn cells_bytes(cells: &[Cell]) -> usize {
    const CELL_OVERHEAD: usize = 16;
    cells
        .iter()
        .map(|cell| {
            CELL_OVERHEAD
                + match cell {
                    Cell::Text(s) | Cell::Number(s) | Cell::Long(s) => json_len(s),
                    Cell::Null | Cell::Blob(_) => 0,
                }
        })
        .sum()
}

/// One edit, ready to run: its UPDATE, the SELECT that reads the cell's current value after a
/// conflict, and how that value reads.
pub(crate) struct WriteStep {
    pub update: Sql,
    pub current: Sql,
    #[allow(dead_code)] // read by the PostgreSQL engine (Task 6); SQLite reads values as they are
    pub shape: Shape,
}

/// Builds every step before the database is touched, so a bad edit fails early.
pub(crate) fn write_steps(
    dialect: Dialect,
    tables: &[DbTable],
    edits: &[DbEdit],
) -> Result<Vec<WriteStep>, DbError> {
    edits
        .iter()
        .map(|edit| {
            let table = tables
                .iter()
                .find(|t| t.table == edit.table)
                .ok_or_else(|| DbError::Query(format!("no table {}", edit.table.name)))?;
            let update = update_sql(dialect, table, edit)?;
            let shape = table.columns.iter().find(|c| c.name == edit.column).map_or(
                Shape {
                    number: false,
                    blob: false,
                },
                shape_of,
            );
            Ok(WriteStep {
                update,
                current: current_sql(dialect, edit),
                shape,
            })
        })
        .collect()
}

/// `SELECT <column> FROM <table> WHERE <key> = <value> AND ..`. PostgreSQL compares and reads
/// as text, so every key type works with one text parameter; SQLite applies the column's
/// affinity to the bound text.
fn current_sql(dialect: Dialect, edit: &DbEdit) -> Sql {
    let mut params = Vec::with_capacity(edit.key.len());
    let mut conditions = Vec::with_capacity(edit.key.len());
    for (i, (column, cell)) in edit.key.iter().enumerate() {
        let n = i + 1;
        params.push(match cell {
            Cell::Text(s) | Cell::Number(s) | Cell::Long(s) => Param::Text(s.clone()),
            Cell::Null | Cell::Blob(_) => Param::Null,
        });
        conditions.push(match dialect {
            Dialect::Sqlite => format!("{} = ?{n}", quote_ident(column)),
            Dialect::Postgres => format!("{}::text = ${n}", quote_ident(column)),
        });
    }
    let column = quote_ident(&edit.column);
    let select = match dialect {
        Dialect::Sqlite => column,
        Dialect::Postgres => format!("{column}::text"),
    };
    Sql {
        text: format!(
            "SELECT {select} FROM {} WHERE {}",
            table_sql(&edit.table),
            conditions.join(" AND ")
        ),
        params,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mkrew_protocol::DbTableRef;

    fn column(name: &str, key: bool) -> DbColumn {
        DbColumn {
            name: name.into(),
            type_name: "text".into(),
            key,
            foreign: false,
            number: false,
            blob: false,
        }
    }

    fn table(columns: Vec<DbColumn>, editable: bool, rowid: bool) -> DbTable {
        DbTable {
            table: DbTableRef {
                schema: None,
                name: "t".into(),
            },
            view: false,
            columns,
            rowid,
            editable,
        }
    }

    #[test]
    fn key_cells_lead_a_page_row_only_when_the_table_is_editable() {
        let keyed = table(
            vec![column("a", false), column("b", true), column("c", true)],
            true,
            false,
        );
        assert_eq!(key_len(&keyed), 2);
        assert_eq!(page_shape(&keyed).len(), 5);
        let rowid = table(vec![column("a", false)], true, true);
        assert_eq!(key_len(&rowid), 1);
        assert!(page_shape(&rowid)[0].number);
        let view = table(vec![column("a", true)], false, false);
        assert_eq!(key_len(&view), 0);
        assert_eq!(page_shape(&view).len(), 1);
    }

    #[test]
    fn reply_bytes_count_the_escaped_text_and_a_per_cell_overhead() {
        let plain = cells_bytes(&[Cell::Text("abcd".into())]);
        let escaped = cells_bytes(&[Cell::Text("\"\n\\\u{1}".into())]);
        assert_eq!(plain, 16 + 4);
        // Four characters that each need an escape take more than four bytes on the wire.
        assert!(escaped > 16 + 4, "{escaped}");
        assert_eq!(cells_bytes(&[Cell::Null, Cell::Blob(9)]), 32);
    }

    #[test]
    fn the_conflict_select_binds_the_key_and_quotes_every_name() {
        let edit = DbEdit {
            table: DbTableRef {
                schema: Some("s".into()),
                name: "Order Items".into(),
            },
            key: vec![
                ("id".into(), Cell::Number("7".into())),
                ("a\"b".into(), Cell::Text("x".into())),
            ],
            column: "select".into(),
            old: Cell::Null,
            new: Cell::Null,
        };
        let sqlite = current_sql(Dialect::Sqlite, &edit);
        assert_eq!(
            sqlite.text,
            r#"SELECT "select" FROM "s"."Order Items" WHERE "id" = ?1 AND "a""b" = ?2"#
        );
        assert!(
            matches!(sqlite.params.as_slice(), [Param::Text(a), Param::Text(b)] if a == "7" && b == "x")
        );
        let pg = current_sql(Dialect::Postgres, &edit);
        assert_eq!(
            pg.text,
            r#"SELECT "select"::text FROM "s"."Order Items" WHERE "id"::text = $1 AND "a""b"::text = $2"#
        );
    }
}
