//! The conformance suite every engine must pass (ADR 0123). SQLite runs it always; PostgreSQL
//! runs it when `MKREW_TEST_PG_URL` is set and skips with a printed note otherwise.

use futures_util::FutureExt;
use mkrew_core::db::{BuildError, Dialect};
use mkrew_protocol::{
    Cell, DB_CELL_BYTES_MAX, DB_QUERY_ROWS_MAX, DB_REPLY_BYTES_MAX, DbEdit, DbFilter, DbOutcome,
    DbPage, DbPageParams, DbSort, DbSsl, DbTable, DbTableRef, DbTarget, DbWriteReply,
};
use std::panic::AssertUnwindSafe;
use std::path::Path;
use std::str::FromStr;
use std::time::{Duration, Instant};
use tokio_postgres::Config;
use ulid::Ulid;

use super::engine::Engine;
use super::sqlite::SqliteEngine;
use super::{DbError, Resolved, ssl_of};

/// How one engine's database is reached.
pub(crate) struct Fixture {
    pub dialect: Dialect,
    /// The schema the fixture tables live in (`None` for SQLite).
    pub schema: Option<String>,
    /// The same data through a read-only connection.
    pub read_only: Resolved,
    /// Connecting to this fails (no such file, nothing listening).
    pub missing: Resolved,
}

impl Fixture {
    fn table(&self, name: &str) -> DbTableRef {
        DbTableRef {
            schema: self.schema.clone(),
            name: name.into(),
        }
    }

    fn postgres(&self) -> bool {
        matches!(self.dialect, Dialect::Postgres)
    }
}

fn find<'a>(tables: &'a [DbTable], fx: &Fixture, name: &str) -> &'a DbTable {
    let wanted = fx.table(name);
    tables
        .iter()
        .find(|t| t.table == wanted)
        .unwrap_or_else(|| panic!("tables() lacks {name}"))
}

fn params(fx: &Fixture, table: &str, offset: u64, limit: u32) -> DbPageParams {
    DbPageParams {
        target: DbTarget {
            pane: Ulid::new(),
            connection: Ulid::new(),
        },
        table: fx.table(table),
        offset,
        limit,
        filters: Vec::new(),
        global: String::new(),
        sort: None,
    }
}

fn filter(column: &str, text: &str) -> DbFilter {
    DbFilter {
        column: column.into(),
        text: text.into(),
    }
}

fn text(s: &str) -> Cell {
    Cell::Text(s.into())
}

fn num(s: &str) -> Cell {
    Cell::Number(s.into())
}

/// The first column of every row, as text.
fn firsts(page: &DbPage) -> Vec<String> {
    page.rows
        .iter()
        .map(|row| match &row.cells[0] {
            Cell::Number(s) | Cell::Text(s) => s.clone(),
            other => panic!("not a number or text: {other:?}"),
        })
        .collect()
}

fn edit(fx: &Fixture, table: &str, id: &str, column: &str, old: Cell, new: Cell) -> DbEdit {
    DbEdit {
        table: fx.table(table),
        key: vec![("id".into(), num(id))],
        column: column.into(),
        old,
        new,
    }
}

pub(crate) async fn suite(engine: &Engine, fx: Fixture) {
    let tables = engine.tables().await.unwrap();
    metadata(&tables, &fx);
    browse(engine, &tables, &fx).await;
    cells(engine, &tables, &fx).await;
    quoting(engine, &tables, &fx).await;
    big_table(engine, &tables, &fx).await;
    writes(engine, &tables, &fx).await;
    execute(engine, &fx).await;
    cancel(engine).await;
    read_only(&tables, &fx).await;
    assert!(
        matches!(
            Engine::connect(fx.missing.clone()).await,
            Err(DbError::Connect(_))
        ),
        "a database that is not there fails to connect"
    );
}

fn metadata(tables: &[DbTable], fx: &Fixture) {
    let artists = find(tables, fx, "artists");
    assert!(!artists.view && !artists.rowid && artists.editable);
    let names: Vec<_> = artists.columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["id", "name", "country"]);
    assert!(artists.columns[0].key && artists.columns[0].number);
    assert!(!artists.columns[1].key && !artists.columns[1].number);
    assert!(artists.columns[1].type_name.eq_ignore_ascii_case("text"));

    let tracks = find(tables, fx, "tracks");
    let col = |name: &str| tracks.columns.iter().find(|c| c.name == name).unwrap();
    assert!(col("artist_id").foreign && !col("title").foreign);
    assert!(col("seconds").number && col("rating").number && !col("title").number);
    assert!(col("cover").blob && !col("lyrics").blob);

    let tags = find(tables, fx, "tags");
    assert_eq!(tags.columns.iter().filter(|c| c.key).count(), 2);
    assert!(
        tags.editable && !tags.rowid,
        "a WITHOUT ROWID table keeps its declared key"
    );

    let view = find(tables, fx, "loud_tracks");
    assert!(view.view && !view.editable);

    let notes = find(tables, fx, "notes");
    if fx.postgres() {
        assert!(
            !notes.rowid && !notes.editable,
            "no key and no rowid: read only"
        );
    } else {
        assert!(
            notes.rowid && notes.editable,
            "a SQLite table without a key is keyed by rowid"
        );
    }

    let items = find(tables, fx, "Order Items");
    let names: Vec<_> = items.columns.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["id", "select", "a\"b"]);

    assert!(tables.iter().all(|t| !t.table.name.starts_with("sqlite_")));
    if !fx.postgres() {
        assert!(tables.iter().all(|t| t.table.schema.is_none()));
    }
}

async fn browse(engine: &Engine, tables: &[DbTable], fx: &Fixture) {
    let artists = find(tables, fx, "artists");
    let all = engine
        .page(artists, &params(fx, "artists", 0, 500))
        .await
        .unwrap();
    assert_eq!(all.columns, ["id", "name", "country"]);
    assert_eq!((all.total, all.truncated), (Some(3), false));
    assert_eq!(firsts(&all), ["1", "2", "3"]);
    assert_eq!(all.rows[0].key, [num("1")]);
    assert_eq!(all.rows[0].cells, [num("1"), text("Ada"), text("UK")]);
    assert_eq!(all.rows[2].cells[2], Cell::Null);

    // Paging: stable order, the total does not change with the offset.
    let first = engine
        .page(artists, &params(fx, "artists", 0, 2))
        .await
        .unwrap();
    let second = engine
        .page(artists, &params(fx, "artists", 2, 2))
        .await
        .unwrap();
    assert_eq!(
        (firsts(&first), first.total),
        (["1", "2"].map(String::from).to_vec(), Some(3))
    );
    assert_eq!(
        (firsts(&second), second.total),
        (["3"].map(String::from).to_vec(), Some(3))
    );

    // Every filter form.
    let cases: Vec<(DbFilter, Vec<&str>)> = vec![
        (filter("name", "ad"), vec!["1"]),
        (filter("name", "=Cher"), vec!["3"]),
        (filter("name", "!=Cher"), vec!["1", "2"]),
        (filter("id", ">1"), vec!["2", "3"]),
        (filter("id", "<2"), vec!["1"]),
        (filter("id", ">=2"), vec!["2", "3"]),
        (filter("id", "<=2"), vec!["1", "2"]),
        (filter("id", "1~2"), vec!["1", "2"]),
        (filter("country", "NULL"), vec!["3"]),
        (filter("country", "!NULL"), vec!["1", "2"]),
        // `%` and `_` are text, not wildcards.
        (filter("name", "%"), vec![]),
        (filter("name", "_"), vec![]),
        (filter("name", "zzz"), vec![]),
    ];
    for (f, expected) in cases {
        let mut p = params(fx, "artists", 0, 500);
        p.filters = vec![f.clone()];
        let page = engine.page(artists, &p).await.unwrap();
        assert_eq!(firsts(&page), expected, "filter {f:?}");
        assert_eq!(page.total, Some(expected.len() as u64), "count of {f:?}");
    }

    // Two filters are ANDed.
    let mut p = params(fx, "artists", 0, 500);
    p.filters = vec![filter("id", ">1"), filter("name", "h")];
    assert_eq!(firsts(&engine.page(artists, &p).await.unwrap()), ["3"]);

    // The global filter is an OR over every column.
    for (global, expected) in [("ö", vec!["2"]), ("uk", vec!["1"]), ("%", vec![])] {
        let mut p = params(fx, "artists", 0, 500);
        p.global = global.into();
        let page = engine.page(artists, &p).await.unwrap();
        assert_eq!(firsts(&page), expected, "global {global:?}");
    }

    // Sort, ties broken by the key.
    let mut p = params(fx, "artists", 0, 500);
    p.sort = Some(("name".into(), DbSort::Desc));
    assert_eq!(
        firsts(&engine.page(artists, &p).await.unwrap()),
        ["3", "2", "1"]
    );
    let tracks = find(tables, fx, "tracks");
    let mut p = params(fx, "tracks", 0, 500);
    p.sort = Some(("artist_id".into(), DbSort::Desc));
    let page = engine.page(tracks, &p).await.unwrap();
    assert_eq!(firsts(&page), ["5", "6", "3", "4", "1", "2"]);
}

async fn cells(engine: &Engine, tables: &[DbTable], fx: &Fixture) {
    let tracks = find(tables, fx, "tracks");
    let page = engine
        .page(tracks, &params(fx, "tracks", 0, 500))
        .await
        .unwrap();
    let at = |name: &str| tracks.columns.iter().position(|c| c.name == name).unwrap();
    assert_eq!(page.rows[0].cells[at("cover")], Cell::Blob(4));
    assert_eq!(page.rows[0].cells[at("lyrics")], Cell::Null);
    assert_eq!(page.rows[0].cells[at("seconds")], num("200"));
    assert_eq!(page.rows[0].cells[at("rating")], num("4.5"));
    assert_eq!(page.rows[0].cells[at("title")], text("Intro"));
    assert_eq!(page.rows[2].cells[at("rating")], Cell::Null);
    let Cell::Long(head) = &page.rows[1].cells[at("lyrics")] else {
        panic!("a 20 KB text is a Long cell");
    };
    assert_eq!(head.len(), DB_CELL_BYTES_MAX);
    assert!(head.bytes().all(|b| b == b'a'));

    // A key that is not a number reads as text.
    let tags = find(tables, fx, "tags");
    let page = engine
        .page(tags, &params(fx, "tags", 0, 500))
        .await
        .unwrap();
    assert_eq!(
        page.rows[0].key,
        [text("pop"), num("5")],
        "rows come in key order"
    );
    assert_eq!(page.rows[1].key, [text("rock"), num("1")]);
}

async fn quoting(engine: &Engine, tables: &[DbTable], fx: &Fixture) {
    let items = find(tables, fx, "Order Items");
    let page = engine
        .page(items, &params(fx, "Order Items", 0, 500))
        .await
        .unwrap();
    assert_eq!(page.columns, ["id", "select", "a\"b"]);
    assert_eq!(page.rows[1].cells, [num("2"), text("y"), text("q")]);

    let mut p = params(fx, "Order Items", 0, 500);
    p.filters = vec![filter("select", "y")];
    assert_eq!(firsts(&engine.page(items, &p).await.unwrap()), ["2"]);
    p.filters = vec![filter("a\"b", "=r")];
    assert_eq!(firsts(&engine.page(items, &p).await.unwrap()), ["3"]);
    p.filters = Vec::new();
    p.sort = Some(("a\"b".into(), DbSort::Desc));
    assert_eq!(
        firsts(&engine.page(items, &p).await.unwrap()),
        ["3", "2", "1"]
    );
    p.sort = None;
    p.global = "q".into();
    assert_eq!(firsts(&engine.page(items, &p).await.unwrap()), ["2"]);
}

async fn big_table(engine: &Engine, tables: &[DbTable], fx: &Fixture) {
    let big = find(tables, fx, "big");
    let page = engine.page(big, &params(fx, "big", 0, 500)).await.unwrap();
    assert_eq!(
        (page.rows.len(), page.total, page.truncated),
        (500, Some(30_000), false)
    );
    assert_eq!(page.rows[0].cells[0], num("1"));
    let last = engine
        .page(big, &params(fx, "big", 29_900, 500))
        .await
        .unwrap();
    assert_eq!(last.rows.len(), 100);
    assert_eq!(last.rows[99].cells[0], num("30000"));

    // `>abc` on an integer column: SQLite compares as text and finds nothing (an empty page);
    // PostgreSQL either compares as text too or rejects the value. Never a panic, never a hang.
    let mut p = params(fx, "big", 0, 500);
    p.filters = vec![filter("n", ">abc")];
    match engine.page(big, &p).await {
        Ok(page) => assert!(page.rows.len() <= 500),
        Err(DbError::Query(_)) => {}
        Err(other) => panic!("unexpected error {other:?}"),
    }
}

async fn writes(engine: &Engine, tables: &[DbTable], fx: &Fixture) {
    // A write of several edits, across tables, quoted names and a NULL.
    let written = engine
        .write(
            tables,
            &[
                edit(fx, "artists", "1", "country", text("UK"), text("GB")),
                edit(fx, "artists", "2", "country", text("IS"), Cell::Null),
                edit(fx, "tracks", "1", "seconds", num("200"), num("201")),
                edit(fx, "Order Items", "1", "select", text("x"), text("x2")),
            ],
        )
        .await
        .unwrap();
    assert_eq!(written, DbWriteReply::Written);
    let artists = find(tables, fx, "artists");
    let page = engine
        .page(artists, &params(fx, "artists", 0, 500))
        .await
        .unwrap();
    assert_eq!(page.rows[0].cells[2], text("GB"));
    assert_eq!(page.rows[1].cells[2], Cell::Null);
    let tracks = find(tables, fx, "tracks");
    let page = engine
        .page(tracks, &params(fx, "tracks", 0, 1))
        .await
        .unwrap();
    let seconds = tracks
        .columns
        .iter()
        .position(|c| c.name == "seconds")
        .unwrap();
    assert_eq!(page.rows[0].cells[seconds], num("201"));
    let items = find(tables, fx, "Order Items");
    let page = engine
        .page(items, &params(fx, "Order Items", 0, 500))
        .await
        .unwrap();
    assert_eq!(page.rows[0].cells[1], text("x2"));

    // (a) The value changed after it was loaded: nothing of the write stays.
    engine
        .query("UPDATE artists SET country = 'FR' WHERE id = 3")
        .await
        .unwrap();
    let reply = engine
        .write(
            tables,
            &[
                edit(fx, "artists", "2", "name", text("Björk"), text("Bjork")),
                edit(fx, "artists", "3", "country", Cell::Null, text("DE")),
            ],
        )
        .await
        .unwrap();
    assert_eq!(
        reply,
        DbWriteReply::Conflict {
            index: 1,
            current: Some(text("FR"))
        }
    );
    let page = engine
        .page(artists, &params(fx, "artists", 0, 500))
        .await
        .unwrap();
    assert_eq!(
        page.rows[1].cells[1],
        text("Björk"),
        "the first edit was rolled back"
    );
    assert_eq!(page.rows[2].cells[2], text("FR"));

    // (b) The row is gone: `current` is None and the earlier edit is rolled back.
    engine
        .query(r#"DELETE FROM "Order Items" WHERE id = 2"#)
        .await
        .unwrap();
    let reply = engine
        .write(
            tables,
            &[
                edit(fx, "Order Items", "3", "select", text("z"), text("z2")),
                edit(fx, "Order Items", "2", "a\"b", text("q"), text("q2")),
            ],
        )
        .await
        .unwrap();
    assert_eq!(
        reply,
        DbWriteReply::Conflict {
            index: 1,
            current: None
        }
    );
    let page = engine
        .page(items, &params(fx, "Order Items", 0, 500))
        .await
        .unwrap();
    assert_eq!(
        page.rows[1].cells[1],
        text("z"),
        "the first edit was rolled back"
    );

    // Views and tables without a key refuse edits.
    let view_edit = edit(fx, "loud_tracks", "3", "title", text("Hunter"), text("x"));
    assert!(matches!(
        engine.write(tables, &[view_edit]).await,
        Err(DbError::Build(BuildError::NotEditable))
    ));
    let unknown = edit(fx, "artists", "1", "nope", text("a"), text("b"));
    assert!(matches!(
        engine.write(tables, &[unknown]).await,
        Err(DbError::Build(BuildError::UnknownColumn(_)))
    ));
    if fx.postgres() {
        let keyless = DbEdit {
            table: fx.table("notes"),
            key: vec![("body".into(), text("first"))],
            column: "stars".into(),
            old: num("1"),
            new: num("5"),
        };
        assert!(matches!(
            engine.write(tables, &[keyless]).await,
            Err(DbError::Build(BuildError::NotEditable))
        ));
    } else {
        // A SQLite table without a key is edited by rowid.
        let by_rowid = DbEdit {
            table: fx.table("notes"),
            key: vec![("rowid".into(), num("1"))],
            column: "stars".into(),
            old: num("1"),
            new: num("5"),
        };
        assert_eq!(
            engine.write(tables, &[by_rowid]).await.unwrap(),
            DbWriteReply::Written
        );
        let notes = find(tables, fx, "notes");
        let page = engine
            .page(notes, &params(fx, "notes", 0, 500))
            .await
            .unwrap();
        assert_eq!(page.rows[0].key, [num("1")]);
        assert_eq!(page.rows[0].cells[1], num("5"));
    }
}

async fn execute(engine: &Engine, fx: &Fixture) {
    let reply = engine
        .query("SELECT id, name FROM artists ORDER BY id")
        .await
        .unwrap();
    let [one] = reply.statements.as_slice() else {
        panic!("one statement")
    };
    assert_eq!(
        (one.line, one.sql.as_str()),
        (1, "SELECT id, name FROM artists ORDER BY id")
    );
    match &one.outcome {
        DbOutcome::Rows {
            columns,
            rows,
            truncated,
        } => {
            assert_eq!(columns, &["id", "name"]);
            assert_eq!(rows.len(), 3);
            assert!(!truncated);
        }
        other => panic!("{other:?}"),
    }

    let reply = engine
        .query("UPDATE notes SET stars = 9 WHERE body = 'first'")
        .await
        .unwrap();
    assert!(matches!(
        reply.statements[0].outcome,
        DbOutcome::Affected(1)
    ));
    let reply = engine
        .query("CREATE TABLE scratch (x integer); DROP TABLE scratch")
        .await
        .unwrap();
    assert!(
        reply
            .statements
            .iter()
            .all(|s| matches!(s.outcome, DbOutcome::Affected(0))),
        "DDL affects no rows: {:?}",
        reply.statements
    );

    // The first error stops the script and carries its line.
    let reply = engine
        .query("SELECT 1;\nSELECT * FROM no_such_table;\nSELECT 2")
        .await
        .unwrap();
    assert_eq!(reply.statements.len(), 2);
    assert_eq!(reply.statements[1].line, 2);
    let DbOutcome::Error(message) = &reply.statements[1].outcome else {
        panic!("an error")
    };
    assert!(message.contains("no_such_table"), "{message}");

    // The row cap.
    let reply = engine.query("SELECT n, label FROM big").await.unwrap();
    let DbOutcome::Rows {
        rows, truncated, ..
    } = &reply.statements[0].outcome
    else {
        panic!()
    };
    assert_eq!((rows.len(), *truncated), (DB_QUERY_ROWS_MAX, true));
    let reply = engine
        .query("SELECT n FROM big WHERE n <= 100")
        .await
        .unwrap();
    let DbOutcome::Rows {
        rows, truncated, ..
    } = &reply.statements[0].outcome
    else {
        panic!()
    };
    assert_eq!((rows.len(), *truncated), (100, false));

    // The byte cap: 16,000-character cells stop long before 10,000 rows.
    let wide = if fx.postgres() {
        "SELECT repeat('a', 16000) FROM big"
    } else {
        "SELECT replace(hex(zeroblob(8000)), '0', 'a') FROM big"
    };
    let reply = engine.query(wide).await.unwrap();
    let DbOutcome::Rows {
        rows, truncated, ..
    } = &reply.statements[0].outcome
    else {
        panic!()
    };
    assert!(
        *truncated && rows.len() < DB_QUERY_ROWS_MAX,
        "{} rows",
        rows.len()
    );
    let bytes: usize = rows.iter().map(|row| super::engine::cells_bytes(row)).sum();
    assert!(bytes <= DB_REPLY_BYTES_MAX + 16_000 * 2, "{bytes} bytes");
}

/// One Stop while the query runs ends it, wherever it lands: a Stop that arrives before the
/// statement starts still cancels it. The timeout keeps a regression from hanging the suite.
async fn cancel(engine: &Engine) {
    let slow =
        "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) FROM c";
    let stopped = tokio::time::timeout(Duration::from_secs(10), async {
        let stopper = async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            engine.cancel();
        };
        let (reply, ()) = tokio::join!(engine.query(slow), stopper);
        reply
    })
    .await
    .expect("cancel stops the query within 10 s");
    assert!(
        matches!(stopped, Err(DbError::Cancelled)),
        "a cancelled query is Cancelled"
    );

    // The engine is usable afterwards.
    let reply = engine.query("SELECT 1").await.unwrap();
    assert!(matches!(
        reply.statements[0].outcome,
        DbOutcome::Rows { .. }
    ));
}

async fn read_only(tables: &[DbTable], fx: &Fixture) {
    let ro = Engine::connect(fx.read_only.clone()).await.unwrap();
    let attempt = edit(fx, "artists", "1", "name", text("Ada"), text("Ada2"));
    let result = ro.write(tables, &[attempt]).await;
    assert!(
        matches!(result, Err(DbError::Query(_))),
        "a read-only connection refuses a write"
    );
    let reply = ro.query("UPDATE artists SET name = 'x'").await.unwrap();
    assert!(matches!(reply.statements[0].outcome, DbOutcome::Error(_)));
    let artists = find(tables, fx, "artists");
    let page = ro
        .page(artists, &params(fx, "artists", 0, 500))
        .await
        .unwrap();
    assert_eq!(page.rows[0].cells[1], text("Ada"), "and reads still work");
}

pub(crate) const SQLITE_FIXTURE: &str = r#"
CREATE TABLE artists (id INTEGER PRIMARY KEY, name TEXT NOT NULL, country TEXT);
INSERT INTO artists VALUES (1, 'Ada', 'UK'), (2, 'Björk', 'IS'), (3, 'Cher', NULL);
CREATE TABLE tracks (
  id INTEGER PRIMARY KEY,
  artist_id INTEGER NOT NULL REFERENCES artists(id),
  title TEXT NOT NULL,
  seconds INTEGER,
  rating REAL,
  cover BLOB,
  lyrics TEXT
);
INSERT INTO tracks VALUES
  (1, 1, 'Intro', 200, 4.5, x'00010203', NULL),
  (2, 1, 'Long Song', 180, 3.5, NULL, replace(hex(zeroblob(10000)), '0', 'a')),
  (3, 2, 'Hunter', 240, NULL, NULL, NULL),
  (4, 2, 'Joga', 300, 5.5, NULL, NULL),
  (5, 3, 'Believe', 210, 2.5, NULL, NULL),
  (6, 3, 'Strong Enough', 190, NULL, NULL, NULL);
CREATE TABLE tags (tag TEXT NOT NULL, track_id INTEGER NOT NULL, note TEXT, PRIMARY KEY (tag, track_id)) WITHOUT ROWID;
INSERT INTO tags VALUES ('rock', 1, NULL), ('pop', 5, 'x');
CREATE TABLE notes (body TEXT, stars INTEGER);
INSERT INTO notes VALUES ('first', 1), ('second', NULL), (NULL, 3);
CREATE TABLE "Order Items" (id INTEGER PRIMARY KEY, "select" TEXT, "a""b" TEXT);
INSERT INTO "Order Items" VALUES (1, 'x', 'p'), (2, 'y', 'q'), (3, 'z', 'r');
CREATE VIEW loud_tracks AS SELECT id, title FROM tracks WHERE seconds > 200;
CREATE TABLE big (n INTEGER PRIMARY KEY, label TEXT);
WITH RECURSIVE s(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM s WHERE n < 30000)
  INSERT INTO big SELECT n, 'row ' || n FROM s;
"#;

fn sqlite_file(dir: &Path) -> std::path::PathBuf {
    let path = dir.join("fixture.db");
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch(SQLITE_FIXTURE).unwrap();
    path
}

#[tokio::test]
async fn sqlite_conforms() {
    let dir = tempfile::tempdir().unwrap();
    let path = sqlite_file(dir.path());
    let engine = Engine::connect(Resolved::Sqlite {
        path: path.clone(),
        read_only: false,
    })
    .await
    .unwrap();
    let fixture = Fixture {
        dialect: Dialect::Sqlite,
        schema: None,
        read_only: Resolved::Sqlite {
            path,
            read_only: true,
        },
        missing: Resolved::Sqlite {
            path: dir.path().join("gone.db"),
            read_only: false,
        },
    };
    suite(&engine, fixture).await;
    assert!(
        !dir.path().join("gone.db").exists(),
        "connecting never creates a file"
    );
}

/// A SQLite file with `sql` run in it, and an engine on it.
async fn sqlite_with(sql: &str) -> (tempfile::TempDir, std::path::PathBuf, Engine) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.db");
    rusqlite::Connection::open(&path)
        .unwrap()
        .execute_batch(sql)
        .unwrap();
    let engine = Engine::connect(Resolved::Sqlite {
        path: path.clone(),
        read_only: false,
    })
    .await
    .unwrap();
    (dir, path, engine)
}

const SLOW: &str =
    "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c) SELECT count(*) FROM c";

#[tokio::test]
async fn a_script_of_wide_selects_shares_one_reply_budget() {
    let (_dir, _path, engine) = sqlite_with(SQLITE_FIXTURE).await;
    let wide = "SELECT replace(hex(zeroblob(8000)), '0', 'a') FROM big";
    let reply = engine
        .query(&format!("{wide};\n{wide};\n{wide}"))
        .await
        .unwrap();
    assert_eq!(reply.statements.len(), 3, "later statements still run");
    let mut bytes = 0;
    for (i, statement) in reply.statements.iter().enumerate() {
        let DbOutcome::Rows {
            rows, truncated, ..
        } = &statement.outcome
        else {
            panic!()
        };
        assert!(*truncated, "statement {i}");
        if i > 0 {
            assert!(
                rows.is_empty(),
                "the budget is spent: statement {i} returns no rows"
            );
        }
        bytes += rows
            .iter()
            .map(|row| super::engine::cells_bytes(row))
            .sum::<usize>();
    }
    assert!(bytes <= DB_REPLY_BYTES_MAX + 16_100, "{bytes} bytes");
    let json = serde_json::to_vec(&reply).unwrap();
    assert!(
        json.len() < mkrew_protocol::MAX_FRAME_LEN,
        "{} bytes",
        json.len()
    );
}

#[tokio::test]
async fn a_page_stops_at_the_byte_budget() {
    let (_dir, _path, engine) = sqlite_with(
        "CREATE TABLE wide (id INTEGER PRIMARY KEY, a TEXT, b TEXT, c TEXT);
         WITH RECURSIVE s(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM s WHERE n < 500)
           INSERT INTO wide SELECT n, replace(hex(zeroblob(8192)), '0', 'a'),
             replace(hex(zeroblob(8192)), '0', 'b'), replace(hex(zeroblob(8192)), '0', 'c') FROM s;",
    )
    .await;
    let tables = engine.tables().await.unwrap();
    let wide = &tables[0];
    let fx = Fixture {
        dialect: Dialect::Sqlite,
        schema: None,
        read_only: Resolved::Sqlite {
            path: "unused".into(),
            read_only: true,
        },
        missing: Resolved::Sqlite {
            path: "unused".into(),
            read_only: true,
        },
    };
    let page = engine
        .page(wide, &params(&fx, "wide", 0, 500))
        .await
        .unwrap();
    assert!(
        page.truncated && page.rows.len() < 500,
        "{} rows",
        page.rows.len()
    );
    assert_eq!(page.total, Some(500), "the count is not cut");
}

#[tokio::test]
async fn stop_cancels_the_running_request_and_the_ones_waiting_behind_it() {
    let (_dir, _path, engine) = sqlite_with(SQLITE_FIXTURE).await;
    let (running, waiting) = tokio::time::timeout(Duration::from_secs(10), async {
        let first = engine.query(SLOW);
        tokio::pin!(first);
        let second = engine.query("SELECT 1");
        tokio::pin!(second);
        // The first request holds the connection before the second one is made.
        tokio::select! { _ = &mut first => panic!("ended early"), () = tokio::time::sleep(Duration::from_millis(200)) => {} }
        tokio::select! { _ = &mut second => panic!("ran early"), () = tokio::time::sleep(Duration::from_millis(200)) => {} }
        engine.cancel();
        (first.await, second.await)
    })
    .await
    .expect("Stop ends both requests");
    assert!(matches!(running, Err(DbError::Cancelled)), "{running:?}");
    assert!(matches!(waiting, Err(DbError::Cancelled)), "{waiting:?}");

    // A request made after the Stop is not affected by it.
    let reply = engine.query("SELECT 1").await.unwrap();
    assert!(matches!(
        reply.statements[0].outcome,
        DbOutcome::Rows { .. }
    ));
}

#[tokio::test]
async fn a_page_timeout_ends_that_page_only() {
    let dir = tempfile::tempdir().unwrap();
    let path = sqlite_file(dir.path());
    let sqlite = SqliteEngine::connect(path, false).await.unwrap();
    let engine = Engine::Sqlite(sqlite.with_page_timeout(Duration::ZERO));
    let tables = engine.tables().await.unwrap();
    let fx = Fixture {
        dialect: Dialect::Sqlite,
        schema: None,
        read_only: Resolved::Sqlite {
            path: "unused".into(),
            read_only: true,
        },
        missing: Resolved::Sqlite {
            path: "unused".into(),
            read_only: true,
        },
    };
    let mut p = params(&fx, "big", 0, 500);
    p.global = "zzz".into(); // scans all 30,000 rows
    let (page, other) = tokio::join!(
        engine.page(find(&tables, &fx, "big"), &p),
        engine.query("SELECT 1")
    );
    assert!(matches!(page, Err(DbError::Timeout)), "{page:?}");
    assert!(
        other.is_ok(),
        "the timeout did not cancel the other request: {other:?}"
    );
}

#[tokio::test]
async fn a_changed_value_under_an_untyped_key_is_a_conflict_not_a_missing_row() {
    let (_dir, _path, engine) =
        sqlite_with("CREATE TABLE t (k PRIMARY KEY, v); INSERT INTO t VALUES (1, 'a');").await;
    let tables = engine.tables().await.unwrap();
    engine.query("UPDATE t SET v = 'c'").await.unwrap();
    let stale = DbEdit {
        table: DbTableRef {
            schema: None,
            name: "t".into(),
        },
        key: vec![("k".into(), num("1"))],
        column: "v".into(),
        old: text("a"),
        new: text("b"),
    };
    let reply = engine.write(&tables, &[stale]).await.unwrap();
    assert_eq!(
        reply,
        DbWriteReply::Conflict {
            index: 0,
            current: Some(text("c"))
        }
    );
}

#[tokio::test]
async fn a_write_refuses_while_an_execute_transaction_is_open() {
    let (_dir, _path, engine) =
        sqlite_with("CREATE TABLE t (id INTEGER PRIMARY KEY, v); INSERT INTO t VALUES (1, 'a');")
            .await;
    let tables = engine.tables().await.unwrap();
    run_ok(&engine, "BEGIN; UPDATE t SET v = 'x' WHERE id = 1").await;
    let edit = DbEdit {
        table: DbTableRef {
            schema: None,
            name: "t".into(),
        },
        key: vec![("id".into(), num("1"))],
        column: "v".into(),
        old: text("x"),
        new: text("y"),
    };
    let refused = engine.write(&tables, &[edit]).await.unwrap_err();
    assert!(
        matches!(&refused, DbError::Query(m) if m.contains("still open")),
        "{refused:?}"
    );
    let reply = engine.query("SELECT v FROM t").await.unwrap();
    let DbOutcome::Rows { rows, .. } = &reply.statements[0].outcome else {
        panic!("rows")
    };
    assert_eq!(
        rows,
        &[vec![text("x")]],
        "the uncommitted change is still there"
    );
    run_ok(&engine, "ROLLBACK").await;
    let reply = engine.query("SELECT v FROM t").await.unwrap();
    let DbOutcome::Rows { rows, .. } = &reply.statements[0].outcome else {
        panic!("rows")
    };
    assert_eq!(
        rows,
        &[vec![text("a")]],
        "the transaction was never committed"
    );
}

/// The fixture in PostgreSQL's dialect; created in a fresh schema (`search_path` is set).
pub(crate) const PG_FIXTURE: &str = r#"
CREATE TABLE artists (id integer PRIMARY KEY, name text NOT NULL, country text);
INSERT INTO artists VALUES (1, 'Ada', 'UK'), (2, 'Björk', 'IS'), (3, 'Cher', NULL);
CREATE TABLE tracks (
  id integer PRIMARY KEY,
  artist_id integer NOT NULL REFERENCES artists(id),
  title text NOT NULL,
  seconds integer,
  rating double precision,
  cover bytea,
  lyrics text
);
INSERT INTO tracks VALUES
  (1, 1, 'Intro', 200, 4.5, decode('00010203', 'hex'), NULL),
  (2, 1, 'Long Song', 180, 3.5, NULL, repeat('a', 20000)),
  (3, 2, 'Hunter', 240, NULL, NULL, NULL),
  (4, 2, 'Joga', 300, 5.5, NULL, NULL),
  (5, 3, 'Believe', 210, 2.5, NULL, NULL),
  (6, 3, 'Strong Enough', 190, NULL, NULL, NULL);
CREATE TABLE tags (tag text NOT NULL, track_id integer NOT NULL, note text, PRIMARY KEY (tag, track_id));
INSERT INTO tags VALUES ('rock', 1, NULL), ('pop', 5, 'x');
CREATE TABLE notes (body text, stars integer);
INSERT INTO notes VALUES ('first', 1), ('second', NULL), (NULL, 3);
CREATE TABLE "Order Items" (id integer PRIMARY KEY, "select" text, "a""b" text);
INSERT INTO "Order Items" VALUES (1, 'x', 'p'), (2, 'y', 'q'), (3, 'z', 'r');
CREATE VIEW loud_tracks AS SELECT id, title FROM tracks WHERE seconds > 200;
CREATE TABLE big (n integer PRIMARY KEY, label text);
WITH RECURSIVE s(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM s WHERE n < 30000)
  INSERT INTO big SELECT n, 'row ' || n FROM s;
"#;

async fn run_ok(engine: &Engine, sql: &str) {
    let reply = engine.query(sql).await.unwrap();
    for statement in &reply.statements {
        assert!(
            !matches!(statement.outcome, DbOutcome::Error(_)),
            "{}: {:?}",
            statement.sql,
            statement.outcome
        );
    }
}

/// The server ends the session: `closed()` turns true on its own.
async fn closed_after_the_server_ends_the_session(resolved: Resolved) {
    let engine = Engine::connect(resolved).await.unwrap();
    assert!(!engine.closed());
    // The answer is an error or a dropped connection; either is fine.
    let _ = engine
        .query("SELECT pg_terminate_backend(pg_backend_pid())")
        .await;
    let deadline = Instant::now() + Duration::from_secs(5);
    while !engine.closed() {
        assert!(Instant::now() < deadline, "closed() never became true");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn postgres_conforms() {
    let Ok(url) = std::env::var("MKREW_TEST_PG_URL") else {
        eprintln!("MKREW_TEST_PG_URL is not set: skipping the PostgreSQL conformance suite");
        return;
    };
    let base = Config::from_str(&url).expect("MKREW_TEST_PG_URL is a PostgreSQL URL");
    let ssl = ssl_of(base.get_ssl_mode());
    let schema = format!("mkrew_test_{}", Ulid::new().to_string().to_lowercase());

    // One admin connection builds and drops the schema; the suite's engines see it through
    // `search_path`, so the statements the suite types need no schema prefix.
    let admin = Engine::connect(Resolved::Postgres {
        config: base.clone(),
        ssl,
        read_only: false,
    })
    .await
    .unwrap();
    run_ok(&admin, &format!("CREATE SCHEMA {schema}")).await;
    run_ok(&admin, &format!("SET search_path TO {schema}")).await;
    run_ok(&admin, PG_FIXTURE).await;

    let scoped = |read_only: bool| {
        let mut config = base.clone();
        config.options(format!("-c search_path={schema}"));
        Resolved::Postgres {
            config,
            ssl,
            read_only,
        }
    };
    let outcome = AssertUnwindSafe(async {
        let engine = Engine::connect(scoped(false)).await.unwrap();
        let mut nowhere = Config::new();
        nowhere.host("127.0.0.1").port(1).user("nobody");
        let fixture = Fixture {
            dialect: Dialect::Postgres,
            schema: Some(schema.clone()),
            read_only: scoped(true),
            missing: Resolved::Postgres {
                config: nowhere,
                ssl: DbSsl::Disable,
                read_only: false,
            },
        };
        suite(&engine, fixture).await;
        closed_after_the_server_ends_the_session(scoped(false)).await;
    })
    .catch_unwind()
    .await;
    // The schema goes even when the suite failed.
    run_ok(&admin, &format!("DROP SCHEMA {schema} CASCADE")).await;
    if let Err(panic) = outcome {
        std::panic::resume_unwind(panic);
    }
}
