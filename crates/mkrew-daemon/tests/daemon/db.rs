//! `db.*` (ADR 0123) through the real socket: a SQLite file in the project folder. Passwords
//! are not exercised here (the real keyring is not touched): `secret` stays `none`.

use mkrew_protocol::{
    Cell, DB_QUERY_ROWS_MAX, DbCancelParams, DbCloseParams, DbConnection, DbEdit, DbFilter, DbKind,
    DbListParams, DbOutcome, DbPage, DbPageParams, DbPaneParams, DbPaneSaveParams, DbPaneState,
    DbQueryParams, DbQueryReply, DbRemoveParams, DbSaveParams, DbSecret, DbSqlTab, DbSsl, DbTable,
    DbTableRef, DbTablesParams, DbTarget, DbWriteParams, DbWriteReply,
};
use serde::de::DeserializeOwned;
use std::collections::HashSet;

use super::*;

fn ask<T: DeserializeOwned>(client: &mut Client, request: Request) -> T {
    client.call(request).into_result().unwrap()
}

fn connection(project: Ulid, name: &str, path: &str) -> DbConnection {
    DbConnection {
        id: Ulid::new(),
        project_id: project,
        name: name.into(),
        kind: DbKind::Sqlite,
        path: Some(path.into()),
        host: None,
        port: None,
        database: None,
        user: None,
        ssl: DbSsl::default(),
        read_only: false,
        secret: DbSecret::default(),
        env_file: None,
        env_key: None,
        has_password: false,
    }
}

fn save(client: &mut Client, connection: &DbConnection) -> DbConnection {
    let params = DbSaveParams {
        connection: connection.clone(),
        password: None,
    };
    ask(client, Request::DbSave(params))
}

fn table(name: &str) -> DbTableRef {
    DbTableRef {
        schema: None,
        name: name.into(),
    }
}

fn page_of(target: DbTarget, name: &str, filters: Vec<DbFilter>) -> Request {
    Request::DbPage(DbPageParams {
        target,
        table: table(name),
        offset: 0,
        limit: 500,
        filters,
        global: String::new(),
        sort: None,
    })
}

fn query_of(target: DbTarget, sql: &str) -> Request {
    Request::DbQuery(DbQueryParams {
        target,
        sql: sql.into(),
    })
}

fn country_edit(old: &str, new: &str) -> DbEdit {
    DbEdit {
        table: table("artists"),
        key: vec![("id".into(), Cell::Number("1".into()))],
        column: "country".into(),
        old: Cell::Text(old.into()),
        new: Cell::Text(new.into()),
    }
}

/// `data.db` with three artists and a 30,000-row table.
fn fixture_file(path: &Path) {
    rusqlite::Connection::open(path)
        .unwrap()
        .execute_batch(
            "CREATE TABLE artists (id INTEGER PRIMARY KEY, name TEXT NOT NULL, country TEXT);
             INSERT INTO artists VALUES (1, 'Ada', 'UK'), (2, 'Bjork', 'IS'), (3, 'Cher', NULL);
             CREATE TABLE big (n INTEGER PRIMARY KEY, label TEXT);
             WITH RECURSIVE s(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM s WHERE n < 30000)
               INSERT INTO big SELECT n, 'row ' || n FROM s;",
        )
        .unwrap();
}

#[test]
fn a_sqlite_connection_browses_edits_and_queries() {
    let env = Env::new();
    let repo = env.repo();
    git(&repo, &["init", "-q", "-b", "main"]);
    fixture_file(&repo.join("data.db"));
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&repo);

    let saved = save(&mut client, &connection(project.id, "main", "data.db"));
    assert!(!saved.has_password);
    let listed: Vec<DbConnection> = ask(
        &mut client,
        Request::DbList(DbListParams {
            project_id: Some(project.id),
        }),
    );
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].name, "main");
    let target = DbTarget {
        pane: Ulid::new(),
        connection: saved.id,
    };

    // db.tables: the schema, with keys.
    let tables: Vec<DbTable> = ask(&mut client, Request::DbTables(DbTablesParams { target }));
    let artists = tables.iter().find(|t| t.table.name == "artists").unwrap();
    assert!(artists.editable && artists.columns[0].key);
    assert!(tables.iter().any(|t| t.table.name == "big"));

    // db.page with a filter.
    let by_name = vec![DbFilter {
        column: "name".into(),
        text: "=Ada".into(),
    }];
    let page: DbPage = ask(&mut client, page_of(target, "artists", by_name.clone()));
    assert_eq!(page.total, Some(1));
    assert_eq!(page.rows[0].key, [Cell::Number("1".into())]);
    assert_eq!(
        page.rows[0].cells,
        [
            Cell::Number("1".into()),
            Cell::Text("Ada".into()),
            Cell::Text("UK".into())
        ]
    );

    // db.write, then the page shows it; the same edit again is a conflict.
    let edits = vec![country_edit("UK", "GB")];
    let reply: DbWriteReply = ask(
        &mut client,
        Request::DbWrite(DbWriteParams {
            target,
            edits: edits.clone(),
        }),
    );
    assert_eq!(reply, DbWriteReply::Written);
    let page: DbPage = ask(&mut client, page_of(target, "artists", by_name));
    assert_eq!(page.rows[0].cells[2], Cell::Text("GB".into()));
    let reply: DbWriteReply = ask(
        &mut client,
        Request::DbWrite(DbWriteParams { target, edits }),
    );
    assert_eq!(
        reply,
        DbWriteReply::Conflict {
            index: 0,
            current: Some(Cell::Text("GB".into()))
        }
    );

    // db.query: a good statement, then an error stops the script.
    let reply: DbQueryReply = ask(
        &mut client,
        query_of(target, "SELECT 1;\nSELECT * FROM nope;\nSELECT 2"),
    );
    assert_eq!(reply.statements.len(), 2);
    assert!(matches!(
        reply.statements[0].outcome,
        DbOutcome::Rows { .. }
    ));
    assert_eq!(reply.statements[1].line, 2);
    let DbOutcome::Error(message) = &reply.statements[1].outcome else {
        panic!("an error")
    };
    assert!(message.contains("nope"), "{message}");

    // A 30,000-row table: a page is 500 rows with the full count; Execute stops at the cap.
    let page: DbPage = ask(&mut client, page_of(target, "big", Vec::new()));
    assert_eq!(
        (page.rows.len(), page.total, page.truncated),
        (500, Some(30_000), false)
    );
    let reply: DbQueryReply = ask(&mut client, query_of(target, "SELECT n, label FROM big"));
    let DbOutcome::Rows {
        rows, truncated, ..
    } = &reply.statements[0].outcome
    else {
        panic!("rows")
    };
    assert_eq!((rows.len(), *truncated), (DB_QUERY_ROWS_MAX, true));

    // db.pane_save / db.pane round trip; db.close with forget deletes it; the default returns.
    let state = DbPaneState {
        tabs: vec![DbSqlTab {
            title: "SQL 1".into(),
            sql: "select 1".into(),
        }],
        current: 0,
        ..DbPaneState::default()
    };
    let saved_state = DbPaneSaveParams {
        target,
        state: state.clone(),
    };
    let _: () = ask(&mut client, Request::DbPaneSave(saved_state));
    let back: DbPaneState = ask(
        &mut client,
        Request::DbPane(DbPaneParams { pane: target.pane }),
    );
    assert_eq!(back, state);
    let _: () = ask(
        &mut client,
        Request::DbClose(DbCloseParams {
            pane: target.pane,
            forget: true,
        }),
    );
    let back: DbPaneState = ask(
        &mut client,
        Request::DbPane(DbPaneParams { pane: target.pane }),
    );
    assert_eq!(back, DbPaneState::default());

    // The pane connects again after db.close.
    let again: Vec<DbTable> = ask(&mut client, Request::DbTables(DbTablesParams { target }));
    assert_eq!(again.len(), tables.len());
    client.stop();
}

#[test]
fn stop_cancels_a_slow_query_while_other_requests_answer() {
    let env = Env::new();
    let repo = env.repo();
    git(&repo, &["init", "-q", "-b", "main"]);
    fixture_file(&repo.join("data.db"));
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&repo);
    let saved = save(&mut client, &connection(project.id, "main", "data.db"));
    let target = DbTarget {
        pane: Ulid::new(),
        connection: saved.id,
    };
    // Connect first, so the cancel below finds an engine.
    let _: Vec<DbTable> = ask(&mut client, Request::DbTables(DbTablesParams { target }));

    // Finite, so a lost cancel fails the assertions below instead of hanging the test.
    let slow = "WITH RECURSIVE c(x) AS (SELECT 1 UNION ALL SELECT x+1 FROM c WHERE x < 300000000) SELECT count(*) FROM c";
    let query_id = client.send(query_of(target, slow));
    std::thread::sleep(Duration::from_millis(500));

    // The read loop is free: `project.list` answers while the query runs (the query's own
    // reply has not come).
    let list_id = client.send(Request::ProjectList);
    let (id, outcome) = client.response();
    assert_eq!(id, list_id, "the slow query answered before project.list");
    let projects: Vec<Project> = outcome.into_result().unwrap();
    assert_eq!(projects.len(), 1);

    // A cancel that lands before the query starts does nothing, so repeat it until the query
    // answers. Cancel replies come at once, so every read below is bounded by the query itself
    // (finite) and the deadline.
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut cancels = HashSet::new();
    let mut query_reply = None;
    while query_reply.is_none() {
        assert!(Instant::now() < deadline, "the query was never cancelled");
        cancels.insert(client.send(Request::DbCancel(DbCancelParams { pane: target.pane })));
        // Cancel replies and the query's reply may pass each other.
        while query_reply.is_none() && !cancels.is_empty() {
            let (id, outcome) = client.response();
            if id == query_id {
                query_reply = Some(outcome);
            } else {
                assert!(cancels.remove(&id), "unexpected reply {id}");
                outcome.into_result::<()>().unwrap();
            }
        }
        if query_reply.is_none() {
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    while !cancels.is_empty() {
        let (id, outcome) = client.response();
        assert!(cancels.remove(&id), "unexpected reply {id}");
        outcome.into_result::<()>().unwrap();
    }
    match query_reply.unwrap() {
        Outcome::Error(body) => {
            assert_eq!(body.code, ErrorCode::InvalidState);
            assert_eq!(body.message, "cancelled");
        }
        other => panic!("expected `cancelled`, got {other:?}"),
    }

    // The engine still works after a cancel.
    let reply: DbQueryReply = ask(&mut client, query_of(target, "SELECT 1"));
    assert!(matches!(
        reply.statements[0].outcome,
        DbOutcome::Rows { .. }
    ));
    client.stop();
}

#[test]
fn bad_connections_fail_cleanly_and_panes_survive_a_restart() {
    let env = Env::new();
    let repo = env.repo();
    git(&repo, &["init", "-q", "-b", "main"]);
    fixture_file(&repo.join("data.db"));
    let (mut daemon, mut client) = env.start();
    let project = client.add_project(&repo);

    let good = save(&mut client, &connection(project.id, "main", "data.db"));
    // The same name again is refused.
    let twin = DbSaveParams {
        connection: connection(project.id, "main", "data.db"),
        password: None,
    };
    assert_eq!(
        error_code(client.call(Request::DbSave(twin))),
        ErrorCode::AlreadyExists
    );
    // A connection without a name or path is refused before it is stored.
    let nameless = DbSaveParams {
        connection: connection(project.id, " ", "data.db"),
        password: None,
    };
    assert_eq!(
        error_code(client.call(Request::DbSave(nameless))),
        ErrorCode::InvalidRequest
    );

    // A file that is not there: InvalidRequest with the path in the message.
    let missing = save(&mut client, &connection(project.id, "gone", "missing.db"));
    let lost = DbTarget {
        pane: Ulid::new(),
        connection: missing.id,
    };
    match client.call(Request::DbTables(DbTablesParams { target: lost })) {
        Outcome::Error(body) => {
            assert_eq!(body.code, ErrorCode::InvalidRequest);
            assert!(
                body.message.starts_with("File not found:"),
                "{}",
                body.message
            );
        }
        other => panic!("{other:?}"),
    }

    // Pane state survives a daemon restart, and the same pane loads its tables again.
    let target = DbTarget {
        pane: Ulid::new(),
        connection: good.id,
    };
    let state = DbPaneState {
        tabs: vec![DbSqlTab {
            title: "SQL 1".into(),
            sql: "select * from artists".into(),
        }],
        ..DbPaneState::default()
    };
    let _: () = ask(
        &mut client,
        Request::DbPaneSave(DbPaneSaveParams {
            target,
            state: state.clone(),
        }),
    );
    let _: Vec<DbTable> = ask(&mut client, Request::DbTables(DbTablesParams { target }));
    // The daemon prunes the state of panes no tab shows when it starts: a tab shows this one.
    let tab: TerminalTab = ask(&mut client, create_tab(&project, "data"));
    let layout = json!({"db": good.id.to_string(), "id": target.pane.to_string()});
    let _: () = ask(
        &mut client,
        Request::TabSetLayout(TabSetLayoutParams {
            tab_id: tab.id,
            layout,
        }),
    );
    client.stop();
    daemon.wait_exit();

    let (_daemon, mut client) = env.start();
    let back: DbPaneState = ask(
        &mut client,
        Request::DbPane(DbPaneParams { pane: target.pane }),
    );
    assert_eq!(back, state);
    let tables: Vec<DbTable> = ask(&mut client, Request::DbTables(DbTablesParams { target }));
    assert!(tables.iter().any(|t| t.table.name == "artists"));

    // Removing the connection: its panes answer NotFound, and the list is shorter.
    let _: () = ask(
        &mut client,
        Request::DbRemove(DbRemoveParams { id: good.id }),
    );
    assert_eq!(
        error_code(client.call(Request::DbTables(DbTablesParams { target }))),
        ErrorCode::NotFound
    );
    let listed: Vec<DbConnection> = ask(
        &mut client,
        Request::DbList(DbListParams {
            project_id: Some(project.id),
        }),
    );
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, missing.id);
    client.stop();
}
