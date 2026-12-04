use super::*;
use crate::message::{Message, Outcome, Request};
use crate::{Frame, MAX_FRAME_LEN, encode};
use serde_json::json;

fn id(n: u64) -> Ulid {
    Ulid::from_parts(1_700_000_000_000, u128::from(n))
}

fn target() -> DbTarget {
    DbTarget {
        pane: id(1),
        connection: id(2),
    }
}

fn ids() -> (String, String, String) {
    (id(1).to_string(), id(2).to_string(), id(3).to_string())
}

fn postgres() -> DbConnection {
    DbConnection {
        id: id(2),
        project_id: id(3),
        name: "prod".into(),
        kind: DbKind::Postgres,
        path: None,
        host: Some("db.local".into()),
        port: Some(5432),
        database: Some("app".into()),
        user: Some("me".into()),
        ssl: DbSsl::Require,
        read_only: true,
        secret: DbSecret::Keyring,
        env_file: None,
        env_key: None,
        has_password: false,
    }
}

fn postgres_json() -> serde_json::Value {
    json!({
        "id": id(2).to_string(),
        "project_id": id(3).to_string(),
        "name": "prod",
        "kind": "postgres",
        "path": null,
        "host": "db.local",
        "port": 5432,
        "database": "app",
        "user": "me",
        "ssl": "require",
        "read_only": true,
        "secret": "keyring",
        "env_file": null,
        "env_key": null,
        "has_password": false,
    })
}

fn users() -> DbTableRef {
    DbTableRef {
        schema: Some("public".into()),
        name: "users".into(),
    }
}

/// The request as a frame on the wire: its method name and params, and back again. Also
/// `is_db` must agree with the `db.` prefix, so a new variant left out of it fails here.
fn check(request: Request, method: &str, params: serde_json::Value) {
    assert_eq!(request.is_db(), method.starts_with("db."), "{method}");
    let message = Message::Request { id: 7, request };
    let value = serde_json::to_value(&message).unwrap();
    assert_eq!(
        value,
        json!({"type": "request", "id": 7, "method": method, "params": params})
    );
    let back: Message = serde_json::from_value(value).unwrap();
    assert_eq!(back, message);
}

#[test]
fn every_db_request_has_its_wire_name_and_params() {
    let (pane, connection, project) = ids();
    check(
        Request::DbList(DbListParams {
            project_id: Some(id(3)),
        }),
        "db.list",
        json!({"project_id": project}),
    );
    check(
        Request::DbList(DbListParams { project_id: None }),
        "db.list",
        json!({"project_id": null}),
    );
    check(
        Request::DbSave(DbSaveParams {
            connection: postgres(),
            password: Some(Secret("hunter2".into())),
        }),
        "db.save",
        json!({"connection": postgres_json(), "password": "hunter2"}),
    );
    check(
        Request::DbRemove(DbRemoveParams { id: id(2) }),
        "db.remove",
        json!({"id": connection}),
    );
    check(
        Request::DbTest(DbTestParams {
            connection: postgres(),
            password: None,
        }),
        "db.test",
        json!({"connection": postgres_json(), "password": null}),
    );
    check(
        Request::DbTables(DbTablesParams { target: target() }),
        "db.tables",
        json!({"pane": pane, "connection": connection}),
    );
    check(
        Request::DbPage(DbPageParams {
            target: target(),
            table: users(),
            offset: 1000,
            limit: 500,
            filters: vec![DbFilter {
                column: "name".into(),
                text: "ann".into(),
            }],
            global: "x".into(),
            sort: Some(("name".into(), DbSort::Desc)),
        }),
        "db.page",
        json!({
            "pane": pane,
            "connection": connection,
            "table": {"schema": "public", "name": "users"},
            "offset": 1000,
            "limit": 500,
            "filters": [{"column": "name", "text": "ann"}],
            "global": "x",
            "sort": ["name", "desc"],
        }),
    );
    check(
        Request::DbQuery(DbQueryParams {
            target: target(),
            sql: "select 1".into(),
        }),
        "db.query",
        json!({"pane": pane, "connection": connection, "sql": "select 1"}),
    );
    check(
        Request::DbCancel(DbCancelParams { pane: id(1) }),
        "db.cancel",
        json!({"pane": pane}),
    );
    check(
        Request::DbWrite(DbWriteParams {
            target: target(),
            edits: vec![DbEdit {
                table: users(),
                key: vec![("id".into(), Cell::Number("1".into()))],
                column: "name".into(),
                old: Cell::Text("a".into()),
                new: Cell::Null,
            }],
        }),
        "db.write",
        json!({
            "pane": pane,
            "connection": connection,
            "edits": [{
                "table": {"schema": "public", "name": "users"},
                "key": [["id", {"number": "1"}]],
                "column": "name",
                "old": {"text": "a"},
                "new": "null",
            }],
        }),
    );
    check(
        Request::DbPane(DbPaneParams { pane: id(1) }),
        "db.pane",
        json!({"pane": pane}),
    );
    check(
        Request::DbPaneSave(DbPaneSaveParams {
            target: target(),
            state: DbPaneState {
                tabs: vec![DbSqlTab {
                    title: "SQL 1".into(),
                    sql: "select 1".into(),
                }],
                current: 0,
                browse: DbBrowseState {
                    table: Some(users()),
                    filters: vec![],
                    global: String::new(),
                    sort: None,
                },
            },
        }),
        "db.pane_save",
        json!({
            "pane": pane,
            "connection": connection,
            "state": {
                "tabs": [{"title": "SQL 1", "sql": "select 1"}],
                "current": 0,
                "browse": {
                    "table": {"schema": "public", "name": "users"},
                    "filters": [],
                    "global": "",
                    "sort": null,
                },
            },
        }),
    );
    check(
        Request::DbClose(DbCloseParams {
            pane: id(1),
            forget: true,
        }),
        "db.close",
        json!({"pane": pane, "forget": true}),
    );
}

#[test]
fn a_secret_never_prints_and_serializes_as_a_plain_string() {
    let secret = Secret("hunter2".into());
    assert_eq!(format!("{secret:?}"), "***");
    assert_eq!(serde_json::to_value(&secret).unwrap(), json!("hunter2"));
    assert_eq!(
        serde_json::from_value::<Secret>(json!("hunter2")).unwrap(),
        secret
    );
    // Inside a request the derived `Debug` of the owner shows the stars too.
    let save = DbSaveParams {
        connection: postgres(),
        password: Some(secret),
    };
    let shown = format!("{save:?}");
    assert!(!shown.contains("hunter2"), "{shown}");
    assert!(shown.contains("password: Some(***)"), "{shown}");
}

#[test]
fn cells_have_one_json_shape_each() {
    let cells = [
        (Cell::Null, json!("null")),
        (Cell::Text("a;b".into()), json!({"text": "a;b"})),
        (Cell::Number("1.50".into()), json!({"number": "1.50"})),
        (Cell::Blob(1_048_576), json!({"blob": 1_048_576})),
        (Cell::Long("head".into()), json!({"long": "head"})),
    ];
    for (cell, shape) in cells {
        assert_eq!(serde_json::to_value(&cell).unwrap(), shape);
        assert_eq!(serde_json::from_value::<Cell>(shape).unwrap(), cell);
    }
    // A blob longer than 4 GiB keeps its length.
    let huge = Cell::Blob(u64::from(u32::MAX) + 1);
    let back: Cell = serde_json::from_value(serde_json::to_value(&huge).unwrap()).unwrap();
    assert_eq!(back, huge);
}

#[test]
fn a_minimal_connection_gets_its_defaults() {
    let minimal = json!({
        "id": id(2).to_string(),
        "project_id": id(3).to_string(),
        "name": "local",
        "kind": "sqlite",
    });
    let connection: DbConnection = serde_json::from_value(minimal).unwrap();
    assert_eq!(
        connection,
        DbConnection {
            id: id(2),
            project_id: id(3),
            name: "local".into(),
            kind: DbKind::Sqlite,
            path: None,
            host: None,
            port: None,
            database: None,
            user: None,
            ssl: DbSsl::Prefer,
            read_only: false,
            secret: DbSecret::None,
            env_file: None,
            env_key: None,
            has_password: false,
        }
    );
}

#[test]
fn optional_params_default_when_missing() {
    let (pane, connection, _) = ids();
    let list: DbListParams = serde_json::from_value(json!({})).unwrap();
    assert_eq!(list.project_id, None);
    let page: DbPageParams = serde_json::from_value(json!({
        "pane": pane,
        "connection": connection,
        "table": {"name": "t"},
        "offset": 0,
        "limit": 10,
    }))
    .unwrap();
    assert_eq!(
        (page.table.schema, page.filters, page.global, page.sort),
        (None, vec![], String::new(), None)
    );
    let close: DbCloseParams = serde_json::from_value(json!({"pane": pane})).unwrap();
    assert!(!close.forget);
    // A pane saved before it had any state, and an older state without the browse part.
    let state: DbPaneState = serde_json::from_value(json!({})).unwrap();
    assert_eq!(state, DbPaneState::default());
    let partial: DbPaneState =
        serde_json::from_value(json!({"tabs": [{"title": "a", "sql": ""}]})).unwrap();
    assert_eq!(
        (partial.tabs.len(), partial.current, partial.browse),
        (1, 0, DbBrowseState::default())
    );
}

#[test]
fn replies_have_their_json_shapes() {
    let rows = DbOutcome::Rows {
        columns: vec!["a".into()],
        rows: vec![vec![Cell::Number("1".into())]],
        truncated: false,
    };
    assert_eq!(
        serde_json::to_value(&rows).unwrap(),
        json!({"rows": {"columns": ["a"], "rows": [[{"number": "1"}]], "truncated": false}})
    );
    assert_eq!(
        serde_json::to_value(DbOutcome::Affected(3)).unwrap(),
        json!({"affected": 3})
    );
    assert_eq!(
        serde_json::to_value(DbOutcome::Error("boom".into())).unwrap(),
        json!({"error": "boom"})
    );
    assert_eq!(
        serde_json::to_value(DbWriteReply::Written).unwrap(),
        json!("written")
    );
    let conflict = DbWriteReply::Conflict {
        index: 2,
        current: Some(Cell::Text("x".into())),
    };
    assert_eq!(
        serde_json::to_value(&conflict).unwrap(),
        json!({"conflict": {"index": 2, "current": {"text": "x"}}})
    );
    // `None` means the row is gone; it survives the round trip as `None`, not `Null`.
    let gone = DbWriteReply::Conflict {
        index: 0,
        current: None,
    };
    let back: DbWriteReply = serde_json::from_value(serde_json::to_value(&gone).unwrap()).unwrap();
    assert_eq!(back, gone);
    let statement = DbStatement {
        line: 3,
        sql: "select 1".into(),
        millis: 12,
        outcome: DbOutcome::Affected(0),
    };
    assert_eq!(
        serde_json::to_value(DbQueryReply {
            statements: vec![statement]
        })
        .unwrap(),
        json!({"statements": [{"line": 3, "sql": "select 1", "millis": 12, "outcome": {"affected": 0}}]})
    );
    let page = DbPage {
        columns: vec!["id".into()],
        rows: vec![DbRow {
            key: vec![Cell::Number("1".into())],
            cells: vec![Cell::Number("1".into())],
        }],
        total: None,
        truncated: false,
    };
    let back: DbPage = serde_json::from_value(serde_json::to_value(&page).unwrap()).unwrap();
    assert_eq!(back, page);
}

#[test]
fn a_reply_at_the_byte_cap_fits_one_frame() {
    let text = "a".repeat(DB_CELL_BYTES_MAX);
    let rows = DB_REPLY_BYTES_MAX / DB_CELL_BYTES_MAX;
    let page = DbPage {
        columns: vec!["c".into()],
        rows: (0..rows)
            .map(|n| DbRow {
                key: vec![Cell::Number(n.to_string())],
                cells: vec![Cell::Text(text.clone())],
            })
            .collect(),
        total: Some(u64::try_from(rows).unwrap()),
        truncated: true,
    };
    let frame = Frame::Message(Message::Response {
        id: u64::MAX,
        outcome: Outcome::ok(&page).unwrap(),
    });
    let encoded = encode(&frame).unwrap();
    assert!(encoded.len() - 4 <= MAX_FRAME_LEN);
}

#[test]
fn a_reply_at_the_cap_of_control_characters_fits_one_frame() {
    // Worst case: every byte of a cell is a control character, 6 bytes in JSON (`\u0001`).
    // Engines count `mkrew_core::db::json_len` against DB_REPLY_BYTES_MAX and stop after the
    // row that crosses it, so the reply holds one row more than the cap allows.
    let text = "\u{1}".repeat(DB_CELL_BYTES_MAX);
    let cell_json = 6 * DB_CELL_BYTES_MAX;
    let rows = DB_REPLY_BYTES_MAX / cell_json + 1;
    let page = DbPage {
        columns: vec!["c".into()],
        rows: (0..rows)
            .map(|n| DbRow {
                key: vec![Cell::Number(n.to_string())],
                cells: vec![Cell::Long(text.clone())],
            })
            .collect(),
        total: None,
        truncated: true,
    };
    let frame = Frame::Message(Message::Response {
        id: u64::MAX,
        outcome: Outcome::ok(&page).unwrap(),
    });
    let encoded = encode(&frame).unwrap();
    assert!(
        encoded.len() > DB_REPLY_BYTES_MAX,
        "the worst case really is that big"
    );
    assert!(encoded.len() - 4 <= MAX_FRAME_LEN);
}
