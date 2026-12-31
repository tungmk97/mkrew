use super::*;
use mkrew_protocol::{
    AccountState, CiState, ForgeAccount, ForgeKind, Glossary, Meeting, MeetingSource, MeetingState,
    PrDetail, PrDraft, PrLimits, PrRef, PrState, PrSummary, RepoRef, Segment, SegmentKind,
    SendState, Term, TokenSource, Verdict,
};

const DOC: CommentContext = CommentContext::Doc;

fn open(dir: &tempfile::TempDir) -> Store {
    Store::open(&dir.path().join("mkrew.db")).unwrap()
}

fn session(project_id: Ulid, started_at: i64) -> Session {
    Session {
        id: Ulid::new(),
        task_id: None,
        project_id,
        agent_profile: "fake".into(),
        kind: SessionKind::Agent,
        title: None,
        terminal_title: None,
        color: None,
        native_session_id: None,
        state: SessionState::Starting,
        state_source: StateSource::Daemon,
        state_changed_at: started_at,
        exit_code: None,
        cols: 120,
        rows: 40,
        started_at,
        ended_at: None,
        pinned: false,
        position: 0.0,
        plan_path: None,
        tsp: mkrew_protocol::TspState::Off,
    }
}

#[test]
fn open_runs_migrations_and_enables_wal() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    assert_eq!(store.schema_version().unwrap(), MIGRATIONS.len());
    let mode: String = store
        .conn
        .pragma_query_value(None, "journal_mode", |r| r.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
    // Reopening is a no-op migration-wise.
    drop(store);
    assert_eq!(open(&dir).schema_version().unwrap(), MIGRATIONS.len());
}

#[test]
fn a_commit_does_not_wait_for_the_disk() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let level: i64 = store
        .conn
        .pragma_query_value(None, "synchronous", |r| r.get(0))
        .unwrap();
    assert_eq!(level, 1, "NORMAL");
}

#[test]
fn newer_schema_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    store
        .conn
        .pragma_update(None, "user_version", MIGRATIONS.len() as i64 + 1)
        .unwrap();
    drop(store);
    let err = Store::open(&dir.path().join("mkrew.db")).err().unwrap();
    assert!(matches!(err, StoreError::SchemaTooNew { .. }), "{err}");
}

#[test]
fn backup_to_writes_a_readable_copy() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    let store = open(&dir);
    let project = store.add_project(&repo, Some("repo")).unwrap();
    let copy = dir.path().join("copy.db");
    store.backup_to(&copy).unwrap();
    let restored = Store::open(&copy).unwrap();
    assert_eq!(restored.list_projects().unwrap(), vec![project]);
    // An existing copy is never overwritten.
    assert!(store.backup_to(&copy).is_err());
}

#[test]
fn projects_persist_across_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("my-repo");
    std::fs::create_dir(&repo).unwrap();

    let added = open(&dir).add_project(&repo, None).unwrap();
    assert_eq!(added.name, "my-repo");
    assert_eq!(
        Path::new(&added.path),
        dunce::canonicalize(&repo).unwrap().as_path()
    );
    assert!(!added.path.starts_with(r"\\?\"));

    let named = open(&dir).add_project(dir.path(), Some("Root")).unwrap();
    assert_eq!(named.name, "Root");

    let listed = open(&dir).list_projects().unwrap();
    assert_eq!(listed, vec![added, named]);
}

#[test]
fn duplicate_project_path_is_rejected() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    let store = open(&dir);
    store.add_project(&repo, None).unwrap();

    // Same directory spelled differently still normalizes to one path.
    let err = store
        .add_project(&repo.join("..").join("repo"), Some("again"))
        .unwrap_err();
    assert!(matches!(err, StoreError::DuplicateProject(_)), "{err}");

    #[cfg(windows)]
    {
        let upper = PathBuf::from(repo.to_string_lossy().to_uppercase());
        let err = store.add_project(&upper, None).unwrap_err();
        assert!(matches!(err, StoreError::DuplicateProject(_)), "{err}");
    }
    assert_eq!(store.list_projects().unwrap().len(), 1);
}

#[test]
fn project_path_must_be_an_existing_directory() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let missing = store.add_project(&dir.path().join("nope"), None);
    assert!(matches!(missing, Err(StoreError::Path { .. })));

    let file = dir.path().join("file.txt");
    std::fs::write(&file, "x").unwrap();
    let not_dir = store.add_project(&file, None);
    assert!(matches!(not_dir, Err(StoreError::NotADirectory(_))));
}

#[test]
fn sessions_insert_update_list() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let a = store.add_project(dir.path(), None).unwrap();
    let repo_b = dir.path().join("b");
    std::fs::create_dir(&repo_b).unwrap();
    let b = store.add_project(&repo_b, None).unwrap();

    let mut s1 = session(a.id, 1);
    let s2 = Session {
        kind: SessionKind::Shell,
        title: Some("shell".into()),
        ..session(b.id, 2)
    };
    store.insert_session(&s1).unwrap();
    store.insert_session(&s2).unwrap();

    s1.state = SessionState::Exited;
    s1.exit_code = Some(3);
    s1.ended_at = Some(10);
    s1.native_session_id = Some("native".into());
    s1.state_source = StateSource::Hook;
    s1.state_changed_at = 9;
    s1.cols = 80;
    store.update_session(&s1).unwrap();

    assert_eq!(
        store.list_sessions(None).unwrap(),
        vec![s1.clone(), s2.clone()]
    );
    assert_eq!(store.list_sessions(Some(a.id)).unwrap(), vec![s1]);
    assert_eq!(store.list_sessions(Some(b.id)).unwrap(), vec![s2]);
}

/// A session's color is stored, changed by `update_session` (the actor's every save writes it,
/// so a live session keeps it) and cleared with `None`.
#[test]
fn session_color_is_stored_updated_and_cleared() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    let mut s = Session {
        color: Some("teal".into()),
        ..session(p.id, 1)
    };
    store.insert_session(&s).unwrap();
    assert_eq!(
        store.get_session(s.id).unwrap().color.as_deref(),
        Some("teal")
    );

    s.color = Some("red".into());
    store.update_session(&s).unwrap();
    assert_eq!(
        store.list_sessions(None).unwrap()[0].color.as_deref(),
        Some("red")
    );

    s.color = None;
    store.update_session(&s).unwrap();
    assert_eq!(store.get_session(s.id).unwrap().color, None);
}

#[test]
fn every_session_state_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    let states = [
        SessionState::Starting,
        SessionState::Working,
        SessionState::NeedsInput,
        SessionState::Idle,
        SessionState::Done,
        SessionState::Exited,
        SessionState::Unknown,
    ];
    for (i, state) in states.into_iter().enumerate() {
        let s = Session {
            state,
            ..session(p.id, i as i64)
        };
        store.insert_session(&s).unwrap();
    }
    let listed: Vec<_> = store
        .list_sessions(None)
        .unwrap()
        .into_iter()
        .map(|s| s.state)
        .collect();
    assert_eq!(listed, states);
}

#[test]
fn interrupted_sessions_are_taken_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    let live = Session {
        state: SessionState::Working,
        ..session(p.id, 1)
    };
    let ended = Session {
        state: SessionState::Exited,
        exit_code: Some(0),
        ended_at: Some(5),
        ..session(p.id, 2)
    };
    let stopped = Session {
        state: SessionState::Exited,
        ended_at: Some(6),
        ..session(p.id, 3)
    };
    for s in [&live, &ended, &stopped] {
        store.insert_session(s).unwrap();
    }
    store.mark_interrupted(stopped.id).unwrap();
    // A reboot left `live` running: stale rows are interrupted too.
    assert_eq!(store.mark_stale_sessions_exited().unwrap(), 1);

    let mut taken = store.take_interrupted_sessions().unwrap();
    taken.sort();
    let mut expected = vec![live.id, stopped.id];
    expected.sort();
    assert_eq!(
        taken, expected,
        "the session that ended by itself is not resumed"
    );
    assert!(store.take_interrupted_sessions().unwrap().is_empty());
}

#[test]
fn stale_sessions_are_marked_exited() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    let live = Session {
        state: SessionState::Working,
        ..session(p.id, 1)
    };
    let ended = Session {
        state: SessionState::Exited,
        exit_code: Some(0),
        ended_at: Some(5),
        ..session(p.id, 2)
    };
    store.insert_session(&live).unwrap();
    store.insert_session(&ended).unwrap();

    assert_eq!(store.mark_stale_sessions_exited().unwrap(), 1);
    let listed = store.list_sessions(None).unwrap();
    assert_eq!(listed[0].state, SessionState::Exited);
    assert!(listed[0].ended_at.is_some());
    assert_eq!(listed[0].state_source, StateSource::Daemon);
    assert_eq!(listed[0].state_changed_at, listed[0].ended_at.unwrap());
    assert_eq!(listed[1], ended);
    assert_eq!(store.mark_stale_sessions_exited().unwrap(), 0);
}

#[test]
fn exited_sessions_stay_listable_per_project_after_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let (a_dir, b_dir) = (dir.path().join("a"), dir.path().join("b"));
    std::fs::create_dir(&a_dir).unwrap();
    std::fs::create_dir(&b_dir).unwrap();
    let store = open(&dir);
    let a = store.add_project(&a_dir, None).unwrap();
    let b = store.add_project(&b_dir, None).unwrap();
    let ran = Session {
        state: SessionState::Working,
        ..session(a.id, 1)
    };
    store.insert_session(&ran).unwrap();
    store.insert_session(&session(b.id, 2)).unwrap();
    store.mark_stale_sessions_exited().unwrap();
    drop(store);

    let store = open(&dir);
    let listed = store.list_sessions(Some(a.id)).unwrap();
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0].id, ran.id);
    assert_eq!(listed[0].state, SessionState::Exited);
    assert_eq!(store.get_session(ran.id).unwrap(), listed[0]);
    let unknown = Ulid::new();
    assert!(matches!(
        store.get_session(unknown),
        Err(StoreError::SessionNotFound(id)) if id == unknown
    ));
}

#[test]
fn session_events_are_stored_per_session_and_kind() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    let (a, b) = (session(p.id, 1), session(p.id, 2));
    store.insert_session(&a).unwrap();
    store.insert_session(&b).unwrap();
    let first = serde_json::json!({"event": "Notification", "payload": {"session_id": "x"}});
    let second = serde_json::json!({"event": "Stop"});
    store.insert_session_event(a.id, "hook", &first, 5).unwrap();
    store
        .insert_session_event(b.id, "hook", &second, 6)
        .unwrap();
    store
        .insert_session_event(a.id, "hook", &second, 7)
        .unwrap();
    store
        .insert_session_event(a.id, "state_changed", &second, 8)
        .unwrap();

    let events = store.session_events(a.id, "hook").unwrap();
    assert_eq!(
        events,
        vec![
            SessionEvent {
                payload: first,
                at: 5
            },
            SessionEvent {
                payload: second,
                at: 7
            },
        ]
    );
}

#[test]
fn state_columns_backfill_existing_sessions() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mkrew.db");
    {
        // A database at schema 2 with one ended session.
        let conn = Connection::open(&path).unwrap();
        for sql in &MIGRATIONS[..2] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 2).unwrap();
        let project = Ulid::new().to_string();
        conn.execute(
            "INSERT INTO project (id, name, path, created_at) VALUES (?1, 'p', '/p', 0)",
            [&project],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO session (id, project_id, agent_profile, state, cols, rows, started_at,
                ended_at)
             VALUES (?1, ?2, 'fake', 'exited', 80, 24, 3, 9)",
            [Ulid::new().to_string(), project],
        )
        .unwrap();
    }
    let listed = Store::open(&path).unwrap().list_sessions(None).unwrap();
    assert_eq!(listed[0].state_source, StateSource::Daemon);
    assert_eq!(listed[0].state_changed_at, 9);
}

#[test]
fn update_unknown_session_errors() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    let err = store.update_session(&session(p.id, 0)).unwrap_err();
    assert!(matches!(err, StoreError::SessionNotFound(_)), "{err}");
}

#[test]
fn project_update_sets_and_clears_fields() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();

    let set = store
        .update_project(
            p.id,
            ProjectChanges {
                name: Some("renamed"),
                default_agent: Some(Some("claude")),
                ..ProjectChanges::default()
            },
        )
        .unwrap();
    assert_eq!(set.name, "renamed");
    assert_eq!(set.default_agent.as_deref(), Some("claude"));
    // Untouched fields stay; the change persists.
    let kept = store
        .update_project(p.id, ProjectChanges::default())
        .unwrap();
    assert_eq!(kept, set);
    assert_eq!(open(&dir).get_project(p.id).unwrap(), set);

    let cleared = store
        .update_project(
            p.id,
            ProjectChanges {
                default_agent: Some(None),
                ..ProjectChanges::default()
            },
        )
        .unwrap();
    assert_eq!(cleared.default_agent, None);
    assert_eq!(cleared.name, "renamed");

    let missing = store.update_project(
        Ulid::new(),
        ProjectChanges {
            name: Some("x"),
            ..ProjectChanges::default()
        },
    );
    assert!(matches!(missing, Err(StoreError::ProjectNotFound(_))));
}

fn run(name: &str) -> RunCommand {
    RunCommand {
        name: name.into(),
        dir: "api".into(),
        command: "uv run main.py".into(),
        env_file: Some(".env".into()),
        env: vec![("ENVIRONMENT".into(), "dev".into())],
        exit_after: false,
    }
}

#[test]
fn run_commands_are_saved_in_order_and_replaced_as_a_whole() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    assert!(p.run_commands.is_empty() && !p.run_autostart);

    let two = [
        run("BE"),
        RunCommand {
            exit_after: true,
            ..run("FE")
        },
    ];
    let saved = store
        .update_project(
            p.id,
            ProjectChanges {
                run_commands: Some(&two),
                run_autostart: Some(true),
                ..ProjectChanges::default()
            },
        )
        .unwrap();
    assert_eq!(saved.run_commands, two);
    assert!(saved.run_autostart);
    assert_eq!(open(&dir).get_project(p.id).unwrap(), saved);
    assert_eq!(
        open(&dir).list_projects().unwrap(),
        std::slice::from_ref(&saved)
    );

    // Leaving the list out keeps it; a new list replaces it.
    let renamed = store
        .update_project(
            p.id,
            ProjectChanges {
                name: Some("x"),
                ..ProjectChanges::default()
            },
        )
        .unwrap();
    assert_eq!(renamed.run_commands, two);
    let one = [run("FE")];
    let replaced = store
        .update_project(
            p.id,
            ProjectChanges {
                run_commands: Some(&one),
                ..ProjectChanges::default()
            },
        )
        .unwrap();
    assert_eq!(open(&dir).get_project(p.id).unwrap().run_commands, one);
    assert!(replaced.run_autostart);
}

#[test]
fn the_dev_command_becomes_a_run_command_named_dev() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mkrew.db");
    let (with, without) = (Ulid::new(), Ulid::new());
    {
        let conn = Connection::open(&path).unwrap();
        for sql in &MIGRATIONS[..10] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 10).unwrap();
        conn.execute(
            "INSERT INTO project (id, name, path, dev_command, created_at, dev_autostart)
             VALUES (?1, 'a', '/a', 'npm run dev', 0, 1)",
            [with.to_string()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO project (id, name, path, created_at) VALUES (?1, 'b', '/b', 1)",
            [without.to_string()],
        )
        .unwrap();
    }
    let store = Store::open(&path).unwrap();
    let a = store.get_project(with).unwrap();
    assert_eq!(
        a.run_commands,
        [RunCommand {
            name: "dev".into(),
            dir: ".".into(),
            command: "npm run dev".into(),
            env_file: None,
            env: Vec::new(),
            exit_after: false,
        }]
    );
    assert!(a.run_autostart);
    let b = store.get_project(without).unwrap();
    assert!(b.run_commands.is_empty() && !b.run_autostart);
}

#[test]
fn env_files_move_from_the_folder_to_the_workspace_root() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mkrew.db");
    let project = Ulid::new();
    {
        let conn = Connection::open(&path).unwrap();
        for sql in &MIGRATIONS[..17] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 17).unwrap();
        conn.execute(
            "INSERT INTO project (id, name, path, created_at) VALUES (?1, 'ea', '/ea', 0)",
            [project.to_string()],
        )
        .unwrap();
        let rows = [
            ("root", ".", Some(".env")),
            ("be", "./EA-BE", Some(".env")),
            ("win", r".\EA-FE\", Some(r"config\.env")),
            ("none", "web", None),
            ("api", "api", Some(".env")),
            ("dot", "./", Some(".env")),
        ];
        for (position, (name, folder, env_file)) in rows.into_iter().enumerate() {
            conn.execute(
                "INSERT INTO run_command (project_id, position, name, dir, command, env_file)
                 VALUES (?1, ?2, ?3, ?4, 'x', ?5)",
                params![project.to_string(), position as i64, name, folder, env_file],
            )
            .unwrap();
        }
    }
    let store = Store::open(&path).unwrap();
    let files: Vec<Option<String>> = store
        .get_project(project)
        .unwrap()
        .run_commands
        .into_iter()
        .map(|c| c.env_file)
        .collect();
    assert_eq!(
        files,
        [
            Some(".env".to_owned()),
            Some("./EA-BE/.env".to_owned()),
            Some(r".\EA-FE/config\.env".to_owned()),
            None,
            Some("api/.env".to_owned()),
            Some(".env".to_owned()),
        ]
    );
}

#[test]
fn project_base_is_set_kept_and_cleared_to_auto() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    assert_eq!(p.base_ref, None);

    let set = store.set_project_base(p.id, Some("develop")).unwrap();
    assert_eq!(set.base_ref.as_deref(), Some("develop"));
    assert_eq!(open(&dir).get_project(p.id).unwrap(), set);
    // Other updates keep the base.
    let renamed = store
        .update_project(
            p.id,
            ProjectChanges {
                name: Some("renamed"),
                ..ProjectChanges::default()
            },
        )
        .unwrap();
    assert_eq!(renamed.base_ref.as_deref(), Some("develop"));

    let auto = store.set_project_base(p.id, None).unwrap();
    assert_eq!(auto.base_ref, None);
    assert_eq!(store.list_projects().unwrap(), vec![auto]);

    let missing = store.set_project_base(Ulid::new(), Some("main"));
    assert!(matches!(missing, Err(StoreError::ProjectNotFound(_))));
}

#[test]
fn comment_contexts_persist_and_replies_inherit_them() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    store
        .create_comment(p.id, "a.md", CommentContext::Doc, 1, 1, "quote", "body")
        .unwrap();
    let context: String = store
        .conn
        .query_row("SELECT context FROM doc_comment", [], |row| row.get(0))
        .unwrap();
    assert_eq!(context, "doc");

    let diff = store
        .create_comment(
            p.id,
            "src/lib.rs",
            CommentContext::Diff,
            3,
            4,
            "fn a()",
            "Rename",
        )
        .unwrap();
    let reply = store.reply_comment(diff.id, "claude", "Done").unwrap();
    assert_eq!(reply.context, CommentContext::Diff);
    drop(store);
    let store = open(&dir);
    let listed = store.list_comments(p.id, Some("src/lib.rs")).unwrap();
    assert_eq!(listed, vec![diff, reply]);
}

#[test]
fn tabs_are_ordered_edited_and_persist() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let a = store.add_project(dir.path(), None).unwrap();
    let repo_b = dir.path().join("b");
    std::fs::create_dir(&repo_b).unwrap();
    let b = store.add_project(&repo_b, None).unwrap();

    let first = store.create_tab(a.id, "one", None).unwrap();
    let second = store.create_tab(a.id, "two", None).unwrap();
    let other = store.create_tab(b.id, "b", None).unwrap();
    assert_eq!((first.position, second.position), (0.0, 1.0));
    assert_eq!(other.position, 0.0);
    assert_eq!(first.layout, serde_json::Value::Null);
    let front = store.create_tab(a.id, "front", Some(-1.0)).unwrap();

    let titles = |store: &Store| -> Vec<String> {
        let tabs = store.list_tabs(a.id).unwrap();
        tabs.into_iter().map(|t| t.title).collect()
    };
    assert_eq!(titles(&store), ["front", "one", "two"]);

    store
        .arrange_tabs(a.id, &[place(&front, 5.0, None)])
        .unwrap();
    let renamed = store.rename_tab(first.id, "uno").unwrap();
    assert_eq!(renamed.title, "uno");
    let layout = serde_json::json!({"split": "vertical", "ratio": 0.5, "children": [
        {"session": "01JA"}, {"session": "01JB"}
    ]});
    let laid_out = store.set_tab_layout(second.id, &layout).unwrap();
    assert_eq!(laid_out.layout, layout);

    store.close_tab(renamed.id).unwrap();
    let reopened = open(&dir);
    assert_eq!(titles(&reopened), ["two", "front"]);
    assert_eq!(reopened.get_tab(second.id).unwrap(), laid_out);
    assert_eq!(reopened.list_tabs(b.id).unwrap(), vec![other]);

    assert!(matches!(
        store.close_tab(first.id),
        Err(StoreError::TabNotFound(_))
    ));
    assert!(matches!(
        store.rename_tab(Ulid::new(), "x"),
        Err(StoreError::TabNotFound(_))
    ));
    assert!(matches!(
        store.create_tab(Ulid::new(), "x", None),
        Err(StoreError::ProjectNotFound(_))
    ));
}

#[test]
fn tasks_are_created_edited_moved_and_persist() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let a = store.add_project(dir.path(), None).unwrap();
    let repo_b = dir.path().join("b");
    std::fs::create_dir(&repo_b).unwrap();
    let b = store.add_project(&repo_b, None).unwrap();

    let first = store
        .create_task(a.id, "one", "", None, None, false)
        .unwrap();
    let second = store
        .create_task(a.id, "two", "do it", Some("claude"), None, true)
        .unwrap();
    let other = store.create_task(b.id, "b", "", None, None, false).unwrap();
    assert_eq!((first.position, second.position), (0.0, 1.0));
    assert_eq!(other.position, 0.0);
    assert_eq!(first.status, TaskStatus::Todo);
    assert_eq!(first.agent_profile, None);
    assert_eq!(second.agent_profile.as_deref(), Some("claude"));
    assert!(!first.error_flag);
    let front = store
        .create_task(a.id, "front", "", None, Some(-1.0), false)
        .unwrap();

    let titles = |store: &Store, status: Option<TaskStatus>| -> Vec<String> {
        let tasks = store.list_tasks(Some(a.id), status).unwrap();
        tasks.into_iter().map(|t| t.title).collect()
    };
    assert_eq!(titles(&store, None), ["front", "one", "two"]);

    // Fractional drop between "one" and "two" in another column, then back in Todo.
    let moved = store.move_task(front.id, TaskStatus::Review, 0.5).unwrap();
    assert_eq!((moved.status, moved.position), (TaskStatus::Review, 0.5));
    assert!(moved.updated_at >= front.updated_at);
    assert_eq!(titles(&store, Some(TaskStatus::Todo)), ["one", "two"]);
    assert_eq!(titles(&store, Some(TaskStatus::Review)), ["front"]);
    // A new Todo card goes after the last Todo card, ignoring other columns.
    let third = store
        .create_task(a.id, "three", "", None, None, false)
        .unwrap();
    assert_eq!(third.position, 2.0);

    let edited = store
        .update_task(second.id, Some("deux"), None, Some(None), None)
        .unwrap();
    assert_eq!(edited.title, "deux");
    assert!(edited.worktree);
    assert_eq!(edited.prompt, "do it");
    assert_eq!(edited.agent_profile, None);
    let edited = store
        .update_task(second.id, None, Some(""), Some(Some("codex")), Some(false))
        .unwrap();
    assert!(!edited.worktree);
    assert_eq!(
        (edited.title.as_str(), edited.prompt.as_str()),
        ("deux", "")
    );

    let reopened = open(&dir);
    assert_eq!(titles(&reopened, None), ["one", "front", "deux", "three"]);
    assert_eq!(reopened.get_task(second.id).unwrap(), edited);
    assert_eq!(reopened.list_tasks(Some(b.id), None).unwrap(), vec![other]);
    assert_eq!(reopened.list_tasks(None, None).unwrap().len(), 5);

    assert!(matches!(
        store.move_task(Ulid::new(), TaskStatus::Done, 0.0),
        Err(StoreError::TaskNotFound(_))
    ));
    assert!(matches!(
        store.update_task(Ulid::new(), Some("x"), None, None, None),
        Err(StoreError::TaskNotFound(_))
    ));
    assert!(matches!(
        store.create_task(Ulid::new(), "x", "", None, None, false),
        Err(StoreError::ProjectNotFound(_))
    ));
}

#[test]
fn run_lifecycle_sets_status_and_error_flag_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    let task = store
        .create_task(p.id, "t", "", None, Some(3.5), false)
        .unwrap();
    let failed = store
        .set_task_status(task.id, TaskStatus::NeedsInput, true)
        .unwrap();
    assert_eq!(
        (failed.status, failed.error_flag, failed.position),
        (TaskStatus::NeedsInput, true, 3.5)
    );
    let rerun = store
        .set_task_status(task.id, TaskStatus::Running, false)
        .unwrap();
    assert!(!rerun.error_flag);
    assert_eq!(open(&dir).get_task(task.id).unwrap(), rerun);
    assert!(matches!(
        store.set_task_status(Ulid::new(), TaskStatus::Done, false),
        Err(StoreError::TaskNotFound(_))
    ));
}

#[test]
fn checkpoint_is_set_and_cleared() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    let task = store.create_task(p.id, "t", "", None, None, false).unwrap();
    let head = "0123456789abcdef0123456789abcdef01234567";
    assert_eq!(store.task_checkpoint_at(task.id).unwrap(), None);
    let set = store
        .set_task_checkpoint(task.id, Some(head), 1_234)
        .unwrap();
    assert_eq!(set.checkpoint.as_deref(), Some(head));
    assert_eq!((set.status, set.position), (task.status, task.position));
    assert_eq!(open(&dir).get_task(task.id).unwrap(), set);
    assert_eq!(store.task_checkpoint_at(task.id).unwrap(), Some(1_234));
    let cleared = store.set_task_checkpoint(task.id, None, 5_678).unwrap();
    assert_eq!(cleared.checkpoint, None);
    assert_eq!(store.task_checkpoint_at(task.id).unwrap(), None);
    assert!(matches!(
        store.set_task_checkpoint(Ulid::new(), None, 0),
        Err(StoreError::TaskNotFound(_))
    ));
    assert!(matches!(
        store.task_checkpoint_at(Ulid::new()),
        Err(StoreError::TaskNotFound(_))
    ));
}

#[test]
fn worktree_and_fanout_fields_persist() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    let parent = store
        .create_task(p.id, "fix", "", None, None, false)
        .unwrap();
    assert!(!parent.worktree);
    assert_eq!(
        (parent.worktree_path.clone(), parent.branch.clone()),
        (None, None)
    );
    assert_eq!(parent.fanout_of, None);

    let child = store
        .create_task(p.id, "fix · a", "", None, None, true)
        .unwrap();
    let other = store
        .create_task(p.id, "fix · b", "", None, None, true)
        .unwrap();
    let set = store
        .set_task_worktree(child.id, Some(("/wt/p/t", "mkrew/fix-01jx")))
        .unwrap();
    assert_eq!(set.worktree_path.as_deref(), Some("/wt/p/t"));
    assert_eq!(set.branch.as_deref(), Some("mkrew/fix-01jx"));
    let child = store.set_task_fanout_of(child.id, parent.id).unwrap();
    assert_eq!(child.fanout_of, Some(parent.id));
    let other = store.set_task_fanout_of(other.id, parent.id).unwrap();

    let reopened = open(&dir);
    assert_eq!(reopened.get_task(child.id).unwrap(), child);
    assert_eq!(
        reopened.list_fanout_children(parent.id).unwrap(),
        vec![child.clone(), other.clone()]
    );
    assert!(reopened.list_fanout_children(child.id).unwrap().is_empty());

    let removed = store.set_task_worktree(child.id, None).unwrap();
    assert_eq!((removed.worktree_path, removed.branch), (None, None));
    assert!(removed.worktree);
    assert!(matches!(
        store.set_task_worktree(Ulid::new(), None),
        Err(StoreError::TaskNotFound(_))
    ));
    assert!(matches!(
        store.set_task_fanout_of(child.id, Ulid::new()),
        Err(StoreError::TaskNotFound(_))
    ));

    // Deleting the original keeps its children as ordinary tasks.
    store.delete_task(parent.id).unwrap();
    assert_eq!(store.get_task(other.id).unwrap().fanout_of, None);
}

/// Fan-out children created within one millisecond still list in the order they were made:
/// a ULID's random part does not follow it (here the first one drew the larger id).
#[test]
fn fanout_children_list_in_creation_order() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    let parent = store
        .create_task(p.id, "fix", "", None, None, false)
        .unwrap();
    let child = |title: &str| {
        let task = store
            .create_task(p.id, title, "", None, None, true)
            .unwrap();
        store.set_task_fanout_of(task.id, parent.id).unwrap().id
    };
    let (first, second) = (child("fix · a"), child("fix · b"));
    let first_bigger = Ulid::from_parts(second.timestamp_ms(), u128::MAX);
    store
        .conn
        .execute(
            "UPDATE task SET created_at = 7, id = iif(id = ?1, ?2, id) WHERE fanout_of = ?3",
            params![
                first.to_string(),
                first_bigger.to_string(),
                parent.id.to_string()
            ],
        )
        .unwrap();
    let listed: Vec<Ulid> = (store.list_fanout_children(parent.id).unwrap())
        .iter()
        .map(|task| task.id)
        .collect();
    assert_eq!(listed, [first_bigger, second]);
}

#[test]
fn delete_task_refuses_live_sessions_and_detaches_exited_ones() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    let task = store.create_task(p.id, "t", "", None, None, false).unwrap();
    let mut old = session(p.id, 1);
    old.task_id = Some(task.id);
    old.state = SessionState::Exited;
    store.insert_session(&old).unwrap();
    let mut live = session(p.id, 2);
    live.task_id = Some(task.id);
    live.state = SessionState::NeedsInput;
    store.insert_session(&live).unwrap();

    assert!(matches!(
        store.delete_task(task.id),
        Err(StoreError::TaskHasLiveSession(_))
    ));
    assert_eq!(store.get_task(task.id).unwrap(), task);

    live.state = SessionState::Exited;
    store.update_session(&live).unwrap();
    assert_eq!(store.delete_task(task.id).unwrap(), task);
    assert!(matches!(
        store.get_task(task.id),
        Err(StoreError::TaskNotFound(_))
    ));
    let sessions = store.list_sessions(Some(p.id)).unwrap();
    assert_eq!(sessions.len(), 2);
    assert!(sessions.iter().all(|s| s.task_id.is_none()));
    assert!(matches!(
        store.delete_task(task.id),
        Err(StoreError::TaskNotFound(_))
    ));
}

#[test]
fn comment_threads_are_created_replied_and_persist() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    let store = open(&dir);
    let p = store.add_project(&repo, None).unwrap();

    let first = store
        .create_comment(p.id, "docs/plan.md", DOC, 12, 14, "Use Redis", "Why Redis?")
        .unwrap();
    assert_eq!(first.author, DocComment::USER);
    assert_eq!(first.status, CommentStatus::Open);
    assert_eq!((first.start_line, first.end_line), (Some(12), Some(14)));
    assert_eq!(first.quote.as_deref(), Some("Use Redis"));
    let other = store
        .create_comment(p.id, "README.md", DOC, 1, 1, "# Demo", "Rename")
        .unwrap();

    let reply = store
        .reply_comment(first.id, "claude", "Dropped it")
        .unwrap();
    assert_eq!(reply.parent_id, Some(first.id));
    assert_eq!(reply.file_path, "docs/plan.md");
    assert_eq!((reply.start_line, reply.quote.as_deref()), (None, None));
    // A reply to a reply joins the root's thread.
    let nested = store.reply_comment(reply.id, "user", "Thanks").unwrap();
    assert_eq!(nested.parent_id, Some(first.id));

    drop(store);
    let store = open(&dir);
    assert_eq!(
        store.list_comments(p.id, Some("docs/plan.md")).unwrap(),
        vec![first.clone(), reply, nested]
    );
    assert_eq!(store.list_comments(p.id, None).unwrap().len(), 4);
    assert_eq!(
        store.list_comments(p.id, Some("README.md")).unwrap(),
        vec![other]
    );
    assert!(store.list_comments(Ulid::new(), None).unwrap().is_empty());
    assert_eq!(store.get_comment(first.id).unwrap(), first);
}

#[test]
fn comment_status_and_sent_fields_update() {
    let dir = tempfile::tempdir().unwrap();
    let repo = dir.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    let store = open(&dir);
    let p = store.add_project(&repo, None).unwrap();
    let c = store
        .create_comment(p.id, "plan.md", DOC, 3, 3, "x", "fix")
        .unwrap();
    let s = session(p.id, 1);
    store.insert_session(&s).unwrap();

    let sent = store.mark_comment_sent(c.id, s.id, "# Plan\nx\n").unwrap();
    assert_eq!(sent.status, CommentStatus::Sent);
    assert_eq!(sent.sent_to, Some(s.id));
    assert_eq!(sent.sent_snapshot.as_deref(), Some("# Plan\nx\n"));
    assert!(sent.updated_at >= c.updated_at);

    for status in [
        CommentStatus::Addressed,
        CommentStatus::Resolved,
        CommentStatus::Outdated,
        CommentStatus::Open,
    ] {
        let updated = store.set_comment_status(c.id, status).unwrap();
        assert_eq!(updated.status, status);
        // Status changes keep the send record ("View changes" still works).
        assert_eq!(updated.sent_to, Some(s.id));
    }

    let moved = store
        .set_comment_anchor(c.id, 5, 6, CommentStatus::Outdated)
        .unwrap();
    assert_eq!((moved.start_line, moved.end_line), (Some(5), Some(6)));
    assert_eq!(moved.status, CommentStatus::Outdated);
    assert_eq!(moved.quote.as_deref(), Some("x"));
    assert!(matches!(
        store.set_comment_anchor(CommentId::new(), 1, 1, CommentStatus::Open),
        Err(StoreError::CommentNotFound(_))
    ));
}

#[test]
fn project_session_events_span_sessions_since_a_time() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    let other_dir = dir.path().join("other");
    std::fs::create_dir(&other_dir).unwrap();
    let other = store.add_project(&other_dir, None).unwrap();
    let (a, b, c) = (session(p.id, 1), session(p.id, 2), session(other.id, 3));
    for s in [&a, &b, &c] {
        store.insert_session(s).unwrap();
    }
    let paths = |p: &str| serde_json::json!({ "paths": [p] });
    store
        .insert_session_event(a.id, "files_changed", &paths("old.md"), 5)
        .unwrap();
    store
        .insert_session_event(b.id, "files_changed", &paths("b.md"), 20)
        .unwrap();
    store
        .insert_session_event(a.id, "files_changed", &paths("a.md"), 10)
        .unwrap();
    store
        .insert_session_event(a.id, "hook", &paths("hook.md"), 11)
        .unwrap();
    store
        .insert_session_event(c.id, "files_changed", &paths("c.md"), 12)
        .unwrap();

    let events = store
        .project_session_events(p.id, "files_changed", 10)
        .unwrap();
    let got: Vec<(Ulid, i64)> = events.iter().map(|(s, e)| (*s, e.at)).collect();
    assert_eq!(got, vec![(a.id, 10), (b.id, 20)]);
    assert_eq!(events[0].1.payload, paths("a.md"));
}

#[test]
fn turns_start_end_list_and_persist() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    let (a, b) = (session(p.id, 1), session(p.id, 2));
    store.insert_session(&a).unwrap();
    store.insert_session(&b).unwrap();

    let t1 = store.start_turn(a.id, 1, 100, Some("tree1")).unwrap();
    assert_eq!(
        t1,
        Turn {
            n: 1,
            started_at: 100,
            ended_at: None,
            start_tree: Some("tree1".into()),
            end_tree: None,
            files: vec![],
        }
    );
    let files = vec![
        TurnFile {
            path: "src/a.rs".into(),
            added: Some(3),
            removed: Some(1),
        },
        TurnFile {
            path: "b.md".into(),
            added: None,
            removed: None,
        },
    ];
    let ended = store.end_turn(a.id, 1, 200, Some("tree2"), &files).unwrap();
    assert_eq!(ended.ended_at, Some(200));
    assert_eq!(ended.end_tree.as_deref(), Some("tree2"));
    assert_eq!(ended.files, files);
    store.start_turn(a.id, 2, 300, Some("tree2")).unwrap();
    // Outside a git repo: no trees.
    store.start_turn(b.id, 1, 150, None).unwrap();
    let b1 = store.end_turn(b.id, 1, 160, None, &[]).unwrap();
    assert_eq!((b1.start_tree, b1.end_tree), (None, None));

    drop(store);
    let store = open(&dir);
    let turns = store.list_turns(a.id).unwrap();
    assert_eq!(turns.iter().map(|t| t.n).collect::<Vec<_>>(), vec![1, 2]);
    assert_eq!(turns[0], ended);
    assert_eq!(turns[1].ended_at, None);
    assert_eq!(store.list_turns(b.id).unwrap().len(), 1);
    assert!(store.list_turns(Ulid::new()).unwrap().is_empty());

    // Ended turns of the project's sessions only; the running one has no end yet.
    std::fs::create_dir(dir.path().join("other")).unwrap();
    let other = store.add_project(&dir.path().join("other"), None).unwrap();
    let c = session(other.id, 3);
    store.insert_session(&c).unwrap();
    store.start_turn(c.id, 1, 100, None).unwrap();
    store.end_turn(c.id, 1, 300, None, &files).unwrap();
    let since = |at| {
        let turns = store.project_turns(p.id, at).unwrap();
        turns.iter().map(|(s, t)| (*s, t.n)).collect::<Vec<_>>()
    };
    assert_eq!(since(0), vec![(b.id, 1), (a.id, 1)]);
    assert_eq!(since(161), vec![(a.id, 1)]);
    assert_eq!(since(201), vec![]);
    assert_eq!(store.project_turns(p.id, 0).unwrap()[1].1, ended);
}

#[test]
fn turn_errors() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    let s = session(p.id, 1);
    store.insert_session(&s).unwrap();
    let missing = Ulid::new();
    assert!(matches!(
        store.start_turn(missing, 1, 1, None),
        Err(StoreError::SessionNotFound(id)) if id == missing
    ));
    assert!(matches!(
        store.end_turn(s.id, 1, 2, None, &[]),
        Err(StoreError::TurnNotFound { session_id, n: 1 }) if session_id == s.id
    ));
    assert!(matches!(
        store.get_turn(s.id, 7),
        Err(StoreError::TurnNotFound { n: 7, .. })
    ));
    store.start_turn(s.id, 1, 1, None).unwrap();
    // A turn number is recorded once.
    assert!(store.start_turn(s.id, 1, 5, None).is_err());
}

#[test]
fn expired_turn_sessions_are_listed_until_their_trees_are_forgotten() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    let ended = |started_at: i64, ended_at: Option<i64>| {
        let mut s = session(p.id, started_at);
        s.ended_at = ended_at;
        store.insert_session(&s).unwrap();
        s
    };
    let old = ended(1, Some(10));
    let old_no_git = ended(2, Some(10));
    let _old_no_turns = ended(3, Some(10));
    let recent = ended(4, Some(1_000));
    let live = ended(5, None);
    store.start_turn(old.id, 1, 5, Some("t")).unwrap();
    store.start_turn(old_no_git.id, 1, 5, None).unwrap();
    store.start_turn(recent.id, 1, 5, Some("t")).unwrap();
    store.start_turn(live.id, 1, 5, Some("t")).unwrap();

    assert_eq!(
        store.sessions_with_expired_turns(500).unwrap(),
        vec![(old.id, p.id)]
    );
    store.forget_turn_trees(old.id).unwrap();
    assert!(store.sessions_with_expired_turns(500).unwrap().is_empty());
    let kept = store.list_turns(old.id).unwrap();
    assert_eq!((kept.len(), kept[0].start_tree.clone()), (1, None));
}

#[test]
fn comment_errors() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let missing = CommentId::new();
    assert!(matches!(
        store.get_comment(missing),
        Err(StoreError::CommentNotFound(id)) if id == missing
    ));
    assert!(matches!(
        store.reply_comment(missing, "user", "hi"),
        Err(StoreError::CommentNotFound(_))
    ));
    assert!(matches!(
        store.set_comment_status(missing, CommentStatus::Resolved),
        Err(StoreError::CommentNotFound(_))
    ));
    assert!(matches!(
        store.create_comment(Ulid::new(), "a.md", DOC, 1, 1, "", "x"),
        Err(StoreError::ProjectNotFound(_))
    ));

    let repo = dir.path().join("repo");
    std::fs::create_dir(&repo).unwrap();
    let p = store.add_project(&repo, None).unwrap();
    let s = session(p.id, 1);
    store.insert_session(&s).unwrap();
    assert!(matches!(
        store.mark_comment_sent(missing, s.id, ""),
        Err(StoreError::CommentNotFound(_))
    ));
    let c = store
        .create_comment(p.id, "a.md", DOC, 1, 1, "", "x")
        .unwrap();
    assert!(matches!(
        store.mark_comment_sent(c.id, Ulid::new(), ""),
        Err(StoreError::SessionNotFound(_))
    ));
    assert_eq!(store.get_comment(c.id).unwrap(), c);
}

#[test]
fn session_requires_existing_project() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    assert!(store.insert_session(&session(Ulid::new(), 0)).is_err());
}

#[test]
fn archived_projects_come_back_when_their_folder_is_added_again() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), Some("demo")).unwrap();
    let task = store.create_task(p.id, "t", "", None, None, false).unwrap();

    let archived = store.archive_project(p.id).unwrap();
    assert!(archived.archived);
    assert!(store.get_project(p.id).unwrap().archived);
    // Adding the folder again un-archives the same project: settings and tasks stay.
    let back = store.add_project(dir.path(), None).unwrap();
    assert_eq!(
        (back.id, back.name.as_str(), back.archived),
        (p.id, "demo", false)
    );
    assert_eq!(store.get_task(task.id).unwrap(), task);
    // Only an archived one comes back; an active one is still a duplicate.
    assert!(matches!(
        store.add_project(dir.path(), None),
        Err(StoreError::DuplicateProject(_))
    ));
    assert!(matches!(
        store.archive_project(Ulid::new()),
        Err(StoreError::ProjectNotFound(_))
    ));
}

#[test]
fn hidden_sessions_leave_the_list_but_keep_their_history() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    let mut gone = session(p.id, 1);
    gone.state = SessionState::Exited;
    store.insert_session(&gone).unwrap();
    let kept = session(p.id, 2);
    store.insert_session(&kept).unwrap();
    store.start_turn(gone.id, 1, 1, None).unwrap();

    store.hide_session(gone.id).unwrap();
    assert_eq!(store.list_sessions(Some(p.id)).unwrap(), vec![kept.clone()]);
    assert_eq!(store.list_sessions(None).unwrap(), vec![kept]);
    assert_eq!(store.get_session(gone.id).unwrap(), gone);
    assert_eq!(store.list_turns(gone.id).unwrap().len(), 1);
    assert!(matches!(
        store.hide_session(Ulid::new()),
        Err(StoreError::SessionNotFound(_))
    ));
}

/// A session's linked plan (ADR 0039) is stored with it, survives a reopen, and follows
/// the session's own saves (the actor owns the row): changed, then cleared.
#[test]
fn a_linked_plan_is_saved_with_the_session() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    let mut linked = session(p.id, 1);
    linked.plan_path = Some("docs/PLAN.md".into());
    store.insert_session(&linked).unwrap();
    let plain = session(p.id, 2);
    store.insert_session(&plain).unwrap();
    drop(store);

    let store = open(&dir);
    assert_eq!(
        store.get_session(linked.id).unwrap().plan_path.as_deref(),
        Some("docs/PLAN.md")
    );
    assert_eq!(
        store.list_sessions(Some(p.id)).unwrap(),
        vec![linked.clone(), plain]
    );

    linked.plan_path = Some("/elsewhere/other.md".into());
    linked.state = SessionState::Idle;
    store.update_session(&linked).unwrap();
    assert_eq!(store.get_session(linked.id).unwrap(), linked);
    linked.plan_path = None;
    store.update_session(&linked).unwrap();
    assert_eq!(store.get_session(linked.id).unwrap().plan_path, None);
}

#[test]
fn project_color_persists_and_clears() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    assert_eq!(p.color, None);
    let teal = ProjectChanges {
        color: Some(Some("teal")),
        ..ProjectChanges::default()
    };
    store.update_project(p.id, teal).unwrap();
    assert_eq!(
        open(&dir).get_project(p.id).unwrap().color.as_deref(),
        Some("teal")
    );
    let none = ProjectChanges {
        color: Some(None),
        ..ProjectChanges::default()
    };
    store.update_project(p.id, none).unwrap();
    assert_eq!(open(&dir).get_project(p.id).unwrap().color, None);
}

#[test]
fn projects_list_by_dragged_position_then_age() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let [a, b, c] = ["a", "b", "c"].map(|name| {
        let path = dir.path().join(name);
        std::fs::create_dir(&path).unwrap();
        store.add_project(&path, None).unwrap()
    });
    let names = |store: &Store| -> Vec<String> {
        let projects = store.list_projects().unwrap();
        projects.into_iter().map(|p| p.name).collect()
    };
    assert_eq!(names(&store), ["a", "b", "c"], "never moved: oldest first");
    let at = |position| ProjectChanges {
        position: Some(position),
        ..ProjectChanges::default()
    };
    // The UI numbers the dragged group 1..=n: `c` to the top.
    for (project, position) in [(&c, 1), (&a, 2), (&b, 3)] {
        store.update_project(project.id, at(position)).unwrap();
    }
    // Another change keeps the position; it survives a reopen.
    let rename = ProjectChanges {
        name: Some("a2"),
        ..ProjectChanges::default()
    };
    assert_eq!(store.update_project(a.id, rename).unwrap().position, 2);
    assert_eq!(names(&open(&dir)), ["c", "a2", "b"]);
}

#[test]
fn pinned_persists_for_workspaces_sessions_and_tabs() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    assert!(!p.pinned);

    // Workspace: another change keeps the pin.
    let pin = ProjectChanges {
        pinned: Some(true),
        ..ProjectChanges::default()
    };
    assert!(store.update_project(p.id, pin).unwrap().pinned);
    let teal = ProjectChanges {
        color: Some(Some("teal")),
        ..ProjectChanges::default()
    };
    store.update_project(p.id, teal).unwrap();
    assert!(open(&dir).get_project(p.id).unwrap().pinned);

    // Session: inserted pinned; a save that does not touch the pin keeps it; update_session
    // is what a live session's task writes, so it must carry the flag both ways.
    let mut s = Session {
        pinned: true,
        ..session(p.id, 1)
    };
    store.insert_session(&s).unwrap();
    assert!(open(&dir).get_session(s.id).unwrap().pinned);
    s.state = SessionState::Working;
    store.update_session(&s).unwrap();
    assert!(store.get_session(s.id).unwrap().pinned);
    s.pinned = false;
    store.update_session(&s).unwrap();
    assert!(!open(&dir).list_sessions(None).unwrap()[0].pinned);

    // Tab: pinning leaves the position, so unpinning returns it to its place.
    let tab = store.create_tab(p.id, "one", None).unwrap();
    assert!(!tab.pinned);
    let pinned = store.set_tab_pinned(tab.id, true).unwrap();
    assert!(pinned.pinned);
    assert_eq!(pinned.position, tab.position);
    assert_eq!(open(&dir).list_tabs(p.id).unwrap(), vec![pinned]);
    assert!(matches!(
        store.set_tab_pinned(Ulid::new(), true),
        Err(StoreError::TabNotFound(_))
    ));
}

#[test]
fn session_position_persists_through_insert_and_update() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    let mut s = Session {
        position: 1.5,
        ..session(p.id, 1)
    };
    store.insert_session(&s).unwrap();
    assert_eq!(open(&dir).get_session(s.id).unwrap().position, 1.5);
    s.position = -2.25;
    store.update_session(&s).unwrap();
    assert_eq!(open(&dir).list_sessions(None).unwrap()[0].position, -2.25);
}

#[test]
fn project_jira_keys_persist_and_clear() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    assert!(p.jira_keys.is_empty());
    let keys = ["PROJ".to_owned(), "BILL".to_owned()];
    let set = ProjectChanges {
        jira_keys: Some(&keys),
        ..ProjectChanges::default()
    };
    assert_eq!(store.update_project(p.id, set).unwrap().jira_keys, keys);
    drop(store);
    let store = open(&dir);
    assert_eq!(store.get_project(p.id).unwrap().jira_keys, keys);
    let clear = ProjectChanges {
        jira_keys: Some(&[]),
        ..ProjectChanges::default()
    };
    store.update_project(p.id, clear).unwrap();
    drop(store);
    assert!(open(&dir).get_project(p.id).unwrap().jira_keys.is_empty());
}

#[test]
fn project_default_shell_persists_and_clears() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    assert_eq!(p.default_shell, None);
    let pwsh = ProjectChanges {
        default_shell: Some(Some("pwsh")),
        ..ProjectChanges::default()
    };
    let updated = store.update_project(p.id, pwsh).unwrap();
    assert_eq!(updated.default_agent, None, "only the shell changes");
    assert_eq!(
        open(&dir)
            .get_project(p.id)
            .unwrap()
            .default_shell
            .as_deref(),
        Some("pwsh")
    );
    // Changing another field keeps it.
    let agent = ProjectChanges {
        default_agent: Some(Some("claude")),
        ..ProjectChanges::default()
    };
    store.update_project(p.id, agent).unwrap();
    assert_eq!(
        open(&dir)
            .get_project(p.id)
            .unwrap()
            .default_shell
            .as_deref(),
        Some("pwsh")
    );
    let none = ProjectChanges {
        default_shell: Some(None),
        ..ProjectChanges::default()
    };
    store.update_project(p.id, none).unwrap();
    assert_eq!(open(&dir).get_project(p.id).unwrap().default_shell, None);
}

#[test]
fn sessions_ended_before_lists_ended_sessions_hidden_or_not() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    let ended = |started, ended_at| Session {
        ended_at,
        ..session(p.id, started)
    };
    let (old, old_hidden, recent, live) = (
        ended(1, Some(10)),
        ended(2, Some(20)),
        ended(3, Some(500)),
        ended(4, None),
    );
    for s in [&old, &old_hidden, &recent, &live] {
        store.insert_session(s).unwrap();
    }
    store.hide_session(old_hidden.id).unwrap();
    let mut got = store.sessions_ended_before(100).unwrap();
    got.sort();
    let mut want = vec![old.id, old_hidden.id];
    want.sort();
    assert_eq!(got, want);
}

#[test]
fn prune_session_events_drops_only_old_rows_of_the_given_kinds() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    let s = session(p.id, 1);
    store.insert_session(&s).unwrap();
    let v = serde_json::json!({});
    for (kind, at) in [
        ("files_changed", 5),
        ("hook", 6),
        ("usage", 7),
        ("files_changed", 200),
    ] {
        store.insert_session_event(s.id, kind, &v, at).unwrap();
    }
    assert_eq!(
        store
            .prune_session_events(100, &["files_changed", "hook"])
            .unwrap(),
        2
    );
    assert_eq!(
        store.session_events(s.id, "usage").unwrap().len(),
        1,
        "usage kept"
    );
    let left = store.session_events(s.id, "files_changed").unwrap();
    assert_eq!(left.iter().map(|e| e.at).collect::<Vec<_>>(), [200]);
    assert!(store.session_events(s.id, "hook").unwrap().is_empty());
}

#[test]
fn vacuum_if_sparse_shrinks_the_file_only_when_mostly_free() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let p = store.add_project(dir.path(), None).unwrap();
    let s = session(p.id, 1);
    store.insert_session(&s).unwrap();
    let big = serde_json::json!({ "paths": ["x".repeat(2000)] });
    for at in 0..2000 {
        store
            .insert_session_event(s.id, "files_changed", &big, at)
            .unwrap();
    }
    assert!(!store.vacuum_if_sparse().unwrap(), "nothing free yet");
    store
        .prune_session_events(i64::MAX, &["files_changed"])
        .unwrap();
    store
        .conn
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE)")
        .unwrap();
    let before = std::fs::metadata(dir.path().join("mkrew.db"))
        .unwrap()
        .len();
    assert!(store.vacuum_if_sparse().unwrap());
    // WAL mode: the VACUUM output must reach the main file without a manual checkpoint.
    let wal = std::fs::metadata(dir.path().join("mkrew.db-wal")).map_or(0, |m| m.len());
    assert!(wal * 4 < before, "wal {wal} vs db {before}");
    let after = std::fs::metadata(dir.path().join("mkrew.db"))
        .unwrap()
        .len();
    assert!(after * 4 < before, "{before} -> {after}");
    assert!(!store.vacuum_if_sparse().unwrap(), "compact now");
}

#[test]
fn viewed_marks_are_kept_per_scope_and_list() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let project = store.add_project(dir.path(), None).unwrap();
    let other_dir = tempfile::tempdir().unwrap();
    let other = store.add_project(other_dir.path(), None).unwrap();
    let task = Ulid::new();
    let scope = |repo: &'static str, list: &'static str| ViewedScope {
        project_id: project.id,
        worktree_task_id: None,
        repo,
        list,
    };
    let marks = |scope: &ViewedScope<'_>| store.viewed_marks(scope).unwrap();
    let pair = |path: &str, hash: &str| (path.to_owned(), hash.to_owned());

    // Two sides of one file (staged / unstaged texts) are two rows; marking again replaces.
    store
        .add_viewed(&scope("", "working"), "a.rs", "h1")
        .unwrap();
    store
        .add_viewed(&scope("", "working"), "a.rs", "h1")
        .unwrap();
    store
        .add_viewed(&scope("", "working"), "a.rs", "h2")
        .unwrap();
    store
        .add_viewed(&scope("", "working"), "b.rs", "h3")
        .unwrap();
    assert_eq!(
        marks(&scope("", "working")),
        [pair("a.rs", "h1"), pair("a.rs", "h2"), pair("b.rs", "h3")]
    );

    // Another list, repository, task worktree and project are separate.
    store.add_viewed(&scope("", "base"), "a.rs", "h9").unwrap();
    store
        .add_viewed(&scope("fe", "working"), "a.rs", "h8")
        .unwrap();
    let in_task = ViewedScope {
        worktree_task_id: Some(task),
        ..scope("", "working")
    };
    store.add_viewed(&in_task, "a.rs", "h7").unwrap();
    let elsewhere = ViewedScope {
        project_id: other.id,
        ..scope("", "working")
    };
    store.add_viewed(&elsewhere, "a.rs", "h6").unwrap();
    assert_eq!(marks(&scope("", "base")), [pair("a.rs", "h9")]);
    assert_eq!(marks(&scope("fe", "working")), [pair("a.rs", "h8")]);
    assert_eq!(marks(&in_task), [pair("a.rs", "h7")]);
    assert_eq!(marks(&elsewhere), [pair("a.rs", "h6")]);
    assert_eq!(marks(&scope("", "working")).len(), 3);

    // One hash, or every hash of the path.
    store
        .remove_viewed(&scope("", "working"), "a.rs", Some("h1"))
        .unwrap();
    assert_eq!(
        marks(&scope("", "working")),
        [pair("a.rs", "h2"), pair("b.rs", "h3")]
    );
    store
        .remove_viewed(&scope("", "working"), "a.rs", None)
        .unwrap();
    assert_eq!(marks(&scope("", "working")), [pair("b.rs", "h3")]);
    assert_eq!(marks(&scope("", "base")).len(), 1);
}

#[test]
fn deleting_a_task_deletes_the_marks_of_its_worktree() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let project = store.add_project(dir.path(), None).unwrap();
    let task = store
        .create_task(project.id, "t", "", None, None, false)
        .unwrap();
    let scope = |worktree_task_id| ViewedScope {
        project_id: project.id,
        worktree_task_id,
        repo: "",
        list: "working",
    };
    store
        .add_viewed(&scope(Some(task.id)), "a.rs", "h1")
        .unwrap();
    store.add_viewed(&scope(None), "a.rs", "h2").unwrap();
    store.delete_task(task.id).unwrap();
    assert_eq!(store.viewed_marks(&scope(Some(task.id))).unwrap(), []);
    assert_eq!(store.viewed_marks(&scope(None)).unwrap().len(), 1);
}

// ---- database connections and panes (ADR 0123) ----

use mkrew_protocol::{DbBrowseState, DbFilter, DbSort, DbSqlTab, DbTableRef};

fn db_conn(project_id: Ulid, name: &str) -> DbConnection {
    DbConnection {
        id: Ulid::new(),
        project_id,
        name: name.into(),
        kind: DbKind::Sqlite,
        path: Some("data/app.db".into()),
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
}

fn two_projects(dir: &tempfile::TempDir, store: &Store) -> (Project, Project) {
    let (a, b) = (dir.path().join("a"), dir.path().join("b"));
    std::fs::create_dir(&a).unwrap();
    std::fs::create_dir(&b).unwrap();
    (
        store.add_project(&a, Some("a")).unwrap(),
        store.add_project(&b, Some("b")).unwrap(),
    )
}

fn names(list: Vec<DbConnection>) -> Vec<String> {
    list.into_iter().map(|c| c.name).collect()
}

fn pane_state(title: &str) -> DbPaneState {
    DbPaneState {
        tabs: vec![DbSqlTab {
            title: title.into(),
            sql: "select 1;".into(),
        }],
        current: 0,
        browse: DbBrowseState::default(),
    }
}

#[test]
fn connections_list_by_project_then_save_order_and_round_trip_every_field() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (p, q) = two_projects(&dir, &store);
    let postgres = DbConnection {
        kind: DbKind::Postgres,
        path: None,
        host: Some("db.local".into()),
        port: Some(5432),
        database: Some("app".into()),
        user: Some("me".into()),
        ssl: DbSsl::Require,
        read_only: true,
        secret: DbSecret::EnvUrl,
        env_file: Some(".env".into()),
        env_key: Some("DATABASE_URL".into()),
        ..db_conn(p.id, "zeta")
    };
    // Saved in this order, listed in this order (not alphabetically).
    assert_eq!(store.save_db_connection(&postgres).unwrap(), postgres);
    let alpha = store.save_db_connection(&db_conn(p.id, "alpha")).unwrap();
    let other = store.save_db_connection(&db_conn(q.id, "alpha")).unwrap();

    assert_eq!(
        names(store.db_connections(Some(p.id)).unwrap()),
        ["zeta", "alpha"]
    );
    assert_eq!(names(store.db_connections(Some(q.id)).unwrap()), ["alpha"]);
    let all = store.db_connections(None).unwrap();
    assert_eq!(all.len(), 3);
    let order: Vec<Ulid> = all.iter().map(|c| c.project_id).collect();
    assert_eq!(
        order.windows(2).filter(|pair| pair[0] != pair[1]).count(),
        1,
        "each project's connections are together"
    );
    assert_eq!(store.db_connection(alpha.id).unwrap(), alpha);
    assert_eq!(store.db_connection(other.id).unwrap().project_id, q.id);

    drop(store);
    let store = open(&dir);
    assert_eq!(store.db_connection(postgres.id).unwrap(), postgres);
    assert_eq!(
        names(store.db_connections(Some(p.id)).unwrap()),
        ["zeta", "alpha"]
    );

    let missing = Ulid::new();
    assert!(matches!(
        store.db_connection(missing),
        Err(StoreError::DbConnectionNotFound(id)) if id == missing
    ));
    assert!(matches!(
        store.save_db_connection(&db_conn(Ulid::new(), "x")),
        Err(StoreError::ProjectNotFound(_))
    ));
}

#[test]
fn saving_a_known_connection_updates_it_and_keeps_its_place() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (p, _) = two_projects(&dir, &store);
    let one = store.save_db_connection(&db_conn(p.id, "one")).unwrap();
    store.save_db_connection(&db_conn(p.id, "two")).unwrap();

    let edited = DbConnection {
        name: "uno".into(),
        path: Some("other.db".into()),
        read_only: true,
        ..one.clone()
    };
    assert_eq!(store.save_db_connection(&edited).unwrap(), edited);
    assert_eq!(
        names(store.db_connections(Some(p.id)).unwrap()),
        ["uno", "two"]
    );

    // `has_password` is the daemon's to set, never stored.
    let flagged = DbConnection {
        has_password: true,
        ..edited.clone()
    };
    assert!(!store.save_db_connection(&flagged).unwrap().has_password);
    assert!(!store.db_connection(one.id).unwrap().has_password);
}

#[test]
fn a_name_is_unique_per_project_only() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (p, q) = two_projects(&dir, &store);
    store.save_db_connection(&db_conn(p.id, "main")).unwrap();

    let err = store
        .save_db_connection(&db_conn(p.id, "main"))
        .unwrap_err();
    assert!(
        matches!(&err, StoreError::DuplicateDbName(name) if name == "main"),
        "{err}"
    );
    // The same name in another project is fine.
    store.save_db_connection(&db_conn(q.id, "main")).unwrap();

    // Renaming onto a taken name is refused and changes nothing.
    let second = store.save_db_connection(&db_conn(p.id, "second")).unwrap();
    let clash = DbConnection {
        name: "main".into(),
        ..second.clone()
    };
    assert!(matches!(
        store.save_db_connection(&clash),
        Err(StoreError::DuplicateDbName(_))
    ));
    assert_eq!(store.db_connection(second.id).unwrap().name, "second");
    // The refused insert left no row, and the next one still goes last.
    assert_eq!(
        names(store.db_connections(Some(p.id)).unwrap()),
        ["main", "second"]
    );
    store.save_db_connection(&db_conn(p.id, "third")).unwrap();
    assert_eq!(
        names(store.db_connections(Some(p.id)).unwrap()),
        ["main", "second", "third"]
    );
}

#[test]
fn removing_a_connection_removes_its_pane_states_only() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (p, _) = two_projects(&dir, &store);
    let gone = store.save_db_connection(&db_conn(p.id, "gone")).unwrap();
    let kept = store.save_db_connection(&db_conn(p.id, "kept")).unwrap();
    let (a, b, c) = (Ulid::new(), Ulid::new(), Ulid::new());
    for (pane, connection) in [(a, gone.id), (b, gone.id), (c, kept.id)] {
        store
            .save_db_pane(DbTarget { pane, connection }, &pane_state("t"))
            .unwrap();
    }

    store.remove_db_connection(gone.id).unwrap();
    assert_eq!(store.db_pane(a).unwrap(), None);
    assert_eq!(store.db_pane(b).unwrap(), None);
    assert_eq!(store.db_pane(c).unwrap(), Some(pane_state("t")));
    assert_eq!(names(store.db_connections(Some(p.id)).unwrap()), ["kept"]);
    assert!(matches!(
        store.db_connection(gone.id),
        Err(StoreError::DbConnectionNotFound(_))
    ));
    assert!(matches!(
        store.remove_db_connection(gone.id),
        Err(StoreError::DbConnectionNotFound(_))
    ));
}

#[test]
fn a_pane_state_round_trips_and_a_second_save_replaces_it() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (p, _) = two_projects(&dir, &store);
    let connection = store.save_db_connection(&db_conn(p.id, "main")).unwrap();
    let pane = Ulid::new();
    let target = DbTarget {
        pane,
        connection: connection.id,
    };
    assert_eq!(store.db_pane(pane).unwrap(), None);

    let state = DbPaneState {
        tabs: vec![
            DbSqlTab {
                title: "SQL 1".into(),
                sql: "select 1;".into(),
            },
            DbSqlTab {
                title: "Orders".into(),
                sql: "select *\nfrom \"Order Items\"\nwhere a = 'x;y';".into(),
            },
        ],
        current: 1,
        browse: DbBrowseState {
            table: Some(DbTableRef {
                schema: Some("public".into()),
                name: "Order Items".into(),
            }),
            filters: vec![DbFilter {
                column: "a\"b".into(),
                text: ">=5".into(),
            }],
            global: "ann".into(),
            sort: Some(("a\"b".into(), DbSort::Desc)),
        },
    };
    store.save_db_pane(target, &state).unwrap();
    drop(store);
    let store = open(&dir);
    assert_eq!(store.db_pane(pane).unwrap(), Some(state));

    store.save_db_pane(target, &DbPaneState::default()).unwrap();
    assert_eq!(store.db_pane(pane).unwrap(), Some(DbPaneState::default()));

    // A pane of a connection that is gone cannot be saved.
    let orphan = DbTarget {
        pane: Ulid::new(),
        connection: Ulid::new(),
    };
    assert!(matches!(
        store.save_db_pane(orphan, &pane_state("orphan")),
        Err(StoreError::DbConnectionNotFound(_))
    ));
    assert_eq!(store.db_pane(orphan.pane).unwrap(), None);

    store.remove_db_pane(pane).unwrap();
    assert_eq!(store.db_pane(pane).unwrap(), None);
    store.remove_db_pane(pane).unwrap();
}

#[test]
fn pruning_keeps_only_the_given_panes() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (p, _) = two_projects(&dir, &store);
    let connection = store.save_db_connection(&db_conn(p.id, "main")).unwrap();
    let (a, b, c) = (Ulid::new(), Ulid::new(), Ulid::new());
    for pane in [a, b, c] {
        store
            .save_db_pane(
                DbTarget {
                    pane,
                    connection: connection.id,
                },
                &pane_state("t"),
            )
            .unwrap();
    }

    let keep = std::collections::HashSet::from([a, c]);
    assert_eq!(store.prune_db_panes(&keep).unwrap(), 1);
    assert!(store.db_pane(a).unwrap().is_some());
    assert_eq!(store.db_pane(b).unwrap(), None);
    assert!(store.db_pane(c).unwrap().is_some());
    assert_eq!(store.prune_db_panes(&keep).unwrap(), 0);
    // The connection itself is never pruned.
    assert_eq!(names(store.db_connections(Some(p.id)).unwrap()), ["main"]);
    assert_eq!(
        store
            .prune_db_panes(&std::collections::HashSet::new())
            .unwrap(),
        2
    );
    assert_eq!(store.db_pane(a).unwrap(), None);
}

#[test]
fn migration_0024_adds_the_db_tables_to_a_populated_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mkrew.db");
    let project = Ulid::new();
    {
        let conn = Connection::open(&path).unwrap();
        for sql in &MIGRATIONS[..23] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 23).unwrap();
        conn.execute(
            "INSERT INTO project (id, name, path, created_at) VALUES (?1, 'old', '/old', 0)",
            [project.to_string()],
        )
        .unwrap();
        let tables: i64 = conn
            .query_row(
                "SELECT count(*) FROM sqlite_master WHERE name IN ('db_connection', 'db_pane')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(tables, 0, "version 23 has no database tables yet");
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), MIGRATIONS.len());
    assert_eq!(store.get_project(project).unwrap().name, "old");
    let saved = store.save_db_connection(&db_conn(project, "main")).unwrap();
    assert_eq!(store.db_connections(Some(project)).unwrap(), [saved]);
}

// ---- schedules (ADR 0127) ----

fn sched(project_id: Ulid, name: &str, when: When) -> Schedule {
    Schedule {
        id: Ulid::new(),
        project_id,
        name: name.into(),
        enabled: true,
        action: ScheduleAction::Agent,
        agent_profile: Some("omp".into()),
        prompt: "do it".into(),
        command: String::new(),
        target: ScheduleTarget::Task,
        worktree: true,
        when,
        grace_min: 30,
        next_run_at: Some(5_000),
        created_at: 1,
        updated_at: 2,
        last_run: None,
    }
}

fn run_of(schedule_id: Ulid, at: i64, status: RunStatus) -> ScheduleRun {
    ScheduleRun {
        id: Ulid::new(),
        schedule_id,
        due_at: at,
        at,
        status,
        manual: false,
        session_id: Some(Ulid::new()),
        task_id: Some(Ulid::new()),
        error: None,
    }
}

#[test]
fn schedules_round_trip_every_field_and_list_by_project() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (p, q) = two_projects(&dir, &store);
    let once = store
        .save_schedule(&sched(p.id, "once", When::Once(9_000)))
        .unwrap();
    let cron = store
        .save_schedule(&sched(q.id, "cron", When::Cron("0 9 * * 1-5".into())))
        .unwrap();
    drop(store);
    let store = open(&dir);
    assert_eq!(store.schedule(once.id).unwrap(), once);
    assert_eq!(store.schedule(cron.id).unwrap(), cron);
    assert_eq!(store.schedules(Some(p.id)).unwrap(), vec![once.clone()]);
    assert_eq!(store.schedules(None).unwrap().len(), 2);
    let renamed = Schedule {
        name: "renamed".into(),
        when: When::Cron("0 8 * * *".into()),
        ..once.clone()
    };
    assert_eq!(store.save_schedule(&renamed).unwrap(), renamed);
    let missing = Ulid::new();
    assert!(
        matches!(store.schedule(missing), Err(StoreError::ScheduleNotFound(id)) if id == missing)
    );
    assert!(matches!(
        store.save_schedule(&sched(Ulid::new(), "x", When::Once(1))),
        Err(StoreError::ProjectNotFound(_))
    ));
}

#[test]
fn due_schedules_skip_disabled_future_and_archived() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (p, q) = two_projects(&dir, &store);
    let due = store
        .save_schedule(&Schedule {
            next_run_at: Some(100),
            ..sched(p.id, "due", When::Once(100))
        })
        .unwrap();
    store
        .save_schedule(&Schedule {
            next_run_at: Some(900),
            ..sched(p.id, "later", When::Once(900))
        })
        .unwrap();
    store
        .save_schedule(&Schedule {
            enabled: false,
            next_run_at: Some(50),
            ..sched(p.id, "off", When::Once(50))
        })
        .unwrap();
    store
        .save_schedule(&Schedule {
            next_run_at: Some(10),
            ..sched(q.id, "archived", When::Once(10))
        })
        .unwrap();
    store.archive_project(q.id).unwrap();
    // A row that cannot be read is skipped, not an error for all of them.
    let bad = store
        .save_schedule(&Schedule {
            next_run_at: Some(20),
            ..sched(p.id, "bad", When::Once(20))
        })
        .unwrap();
    store
        .conn
        .execute(
            "UPDATE schedule SET id = 'x' WHERE id = ?1",
            [bad.id.to_string()],
        )
        .unwrap();
    assert_eq!(store.due_schedules(500).unwrap(), vec![due.clone()]);
    assert_eq!(store.next_schedule_at(0).unwrap(), Some(20));
    // Past the claim time: an unhandled row does not come back as "next".
    assert_eq!(store.next_schedule_at(500).unwrap(), Some(900));
    store.set_schedule_next(due.id, None, false).unwrap();
    let after = store.schedule(due.id).unwrap();
    assert_eq!((after.next_run_at, after.enabled), (None, false));
    assert_eq!(store.next_schedule_at(100).unwrap(), Some(900));
}

#[test]
fn runs_list_newest_first_prune_per_schedule_and_go_with_their_schedule() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (p, _) = two_projects(&dir, &store);
    let a = store
        .save_schedule(&sched(p.id, "a", When::Once(1)))
        .unwrap();
    let b = store
        .save_schedule(&sched(p.id, "b", When::Once(1)))
        .unwrap();
    for at in 0..5 {
        store
            .add_schedule_run(&run_of(a.id, at, RunStatus::Started))
            .unwrap();
    }
    store
        .add_schedule_run(&run_of(b.id, 0, RunStatus::Missed))
        .unwrap();
    let ats: Vec<i64> = store
        .schedule_runs(a.id, 3)
        .unwrap()
        .iter()
        .map(|r| r.at)
        .collect();
    assert_eq!(ats, [4, 3, 2]);
    assert_eq!(
        store.schedule_runs(b.id, 1).unwrap()[0].status,
        RunStatus::Missed
    );
    assert_eq!(store.prune_schedule_runs(2).unwrap(), 3);
    assert_eq!(store.schedule_runs(a.id, 10).unwrap().len(), 2);
    assert_eq!(store.schedule_runs(b.id, 10).unwrap().len(), 1);
    store.remove_schedule(a.id).unwrap();
    assert!(store.schedule_runs(a.id, 10).unwrap().is_empty());
    assert!(matches!(
        store.remove_schedule(a.id),
        Err(StoreError::ScheduleNotFound(_))
    ));
}

#[test]
fn a_run_does_not_block_deleting_its_task() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let (p, _) = two_projects(&dir, &store);
    let s = store
        .save_schedule(&sched(p.id, "a", When::Once(1)))
        .unwrap();
    let task = store.create_task(p.id, "t", "", None, None, false).unwrap();
    store
        .add_schedule_run(&ScheduleRun {
            task_id: Some(task.id),
            session_id: None,
            ..run_of(s.id, 1, RunStatus::Started)
        })
        .unwrap();
    store.delete_task(task.id).unwrap();
}

#[test]
fn migration_0025_adds_the_schedule_tables_to_a_populated_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mkrew.db");
    let project = Ulid::new();
    {
        let conn = Connection::open(&path).unwrap();
        for sql in &MIGRATIONS[..24] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 24).unwrap();
        conn.execute(
            "INSERT INTO project (id, name, path, created_at) VALUES (?1, 'old', '/old', 0)",
            [project.to_string()],
        )
        .unwrap();
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), MIGRATIONS.len());
    assert!(store.schedules(Some(project)).unwrap().is_empty());
}

fn store_with_project() -> (tempfile::TempDir, Store, Ulid) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("mkrew.db")).unwrap();
    let project = Ulid::new();
    (store.conn)
        .execute(
            "INSERT INTO project (id, name, path, created_at) VALUES (?1, 'p', '/p', 0)",
            [project.to_string()],
        )
        .unwrap();
    (dir, store, project)
}
fn meeting(project_id: Ulid, title: &str, started_at: i64) -> Meeting {
    Meeting {
        id: Ulid::new(),
        project_id,
        title: title.into(),
        started_at,
        ended_at: None,
        state: MeetingState::Live,
    }
}

fn segment(seq: u32, start_ms: i64, text: &str, translation: Option<&str>) -> Segment {
    Segment {
        seq,
        kind: SegmentKind::Speech,
        source: MeetingSource::Client,
        speaker: Some("1".into()),
        start_ms,
        end_ms: start_ms + 500,
        text: text.into(),
        translation: translation.map(Into::into),
    }
}

#[test]
fn a_meeting_keeps_its_segments_in_spoken_order() {
    let (_dir, store, project) = store_with_project();
    let m = meeting(project, "Weekly", 1_000);
    store.add_meeting(&m, None).unwrap();
    store
        .save_segments(
            m.id,
            &[
                segment(0, 900, "later", None),
                segment(1, 100, "first", None),
            ],
        )
        .unwrap();
    // The same row again with its translation: replaced, not added.
    store
        .save_segments(m.id, &[segment(1, 100, "first", Some("đầu tiên"))])
        .unwrap();
    store.set_meeting_info(m.id, None, Some("my note")).unwrap();
    let detail = store.meeting_detail(m.id).unwrap();
    assert_eq!(detail.notes, "my note");
    let rows: Vec<_> = detail
        .segments
        .iter()
        .map(|s| (s.seq, s.translation.as_deref()))
        .collect();
    assert_eq!(rows, [(1, Some("đầu tiên")), (0, None)]);
}

#[test]
fn segments_and_title_read_back_as_saved() {
    let (_dir, store, project) = store_with_project();
    let m = meeting(project, "A", 0);
    store.add_meeting(&m, None).unwrap();
    let gap = Segment {
        kind: SegmentKind::Gap,
        source: MeetingSource::Me,
        speaker: None,
        ..segment(0, 0, "", None)
    };
    let reset = Segment {
        kind: SegmentKind::SpeakersReset,
        ..segment(1, 500, "", None)
    };
    let mut speech = segment(2, 1_000, "hel", None);
    store
        .save_segments(m.id, &[gap.clone(), reset.clone(), speech.clone()])
        .unwrap();
    speech.text = "hello".into();
    speech.end_ms = 2_000;
    store
        .save_segments(m.id, std::slice::from_ref(&speech))
        .unwrap();
    store.set_meeting_info(m.id, Some("B"), None).unwrap();
    let detail = store.meeting_detail(m.id).unwrap();
    assert_eq!(detail.meeting.title, "B");
    assert_eq!(detail.segments, [gap, reset, speech]);
}

#[test]
fn ending_a_meeting_again_keeps_its_first_end() {
    let (_dir, store, project) = store_with_project();
    let (a, b) = (meeting(project, "A", 0), meeting(project, "B", 0));
    store.add_meeting(&a, None).unwrap();
    store.end_meeting(a.id, 5).unwrap();
    store.add_meeting(&b, None).unwrap();
    store.interrupt_live_meetings().unwrap();
    let (a, b) = (
        store.end_meeting(a.id, 9).unwrap(),
        store.end_meeting(b.id, 9).unwrap(),
    );
    assert_eq!((a.state, a.ended_at), (MeetingState::Ended, Some(5)));
    assert_eq!((b.state, b.ended_at), (MeetingState::Interrupted, Some(0)));
}

#[test]
fn meetings_are_found_by_title_text_translation_and_notes() {
    let (_dir, store, project) = store_with_project();
    let (a, b) = (
        meeting(project, "Budget 100%", 1),
        meeting(project, "Weekly", 2),
    );
    store.add_meeting(&a, None).unwrap();
    store.add_meeting(&b, None).unwrap();
    store
        .save_segments(
            b.id,
            &[segment(
                0,
                0,
                "the rollback plan",
                Some("kế hoạch khôi phục"),
            )],
        )
        .unwrap();
    store
        .set_meeting_info(b.id, None, Some("call Anna"))
        .unwrap();
    let found = |q: &str| -> Vec<Ulid> {
        store
            .meetings(project, Some(q))
            .unwrap()
            .into_iter()
            .map(|m| m.id)
            .collect()
    };
    assert_eq!(
        store.meetings(project, None).unwrap()[0].id,
        b.id,
        "newest first"
    );
    assert_eq!(found("100%"), [a.id]);
    assert_eq!(found("rollback"), [b.id]);
    assert_eq!(found("khôi phục"), [b.id]);
    assert_eq!(found("anna"), [b.id]);
    assert_eq!(found("KHÔI PHỤC"), [b.id], "upper case query");
    let c = meeting(project, "Đầu tiên", 0);
    store.add_meeting(&c, None).unwrap();
    assert_eq!(found("đầu"), [c.id], "upper case title");
    assert!(
        found("%").contains(&a.id) && !found("%").contains(&b.id),
        "% is plain text"
    );
}

#[test]
fn a_live_meeting_is_interrupted_at_its_last_segment() {
    let (_dir, store, project) = store_with_project();
    let (a, b) = (meeting(project, "A", 10_000), meeting(project, "B", 20_000));
    store.add_meeting(&a, None).unwrap();
    store.add_meeting(&b, None).unwrap();
    store
        .save_segments(a.id, &[segment(0, 1_000, "x", None)])
        .unwrap();
    assert_eq!(store.interrupt_live_meetings().unwrap(), 2);
    let (a, b) = (store.meeting(a.id).unwrap(), store.meeting(b.id).unwrap());
    assert_eq!(
        (a.state, a.ended_at),
        (MeetingState::Interrupted, Some(11_500))
    );
    assert_eq!(
        (b.state, b.ended_at),
        (MeetingState::Interrupted, Some(20_000))
    );
}

#[test]
fn a_live_meeting_is_not_removed_and_an_ended_one_goes_with_its_rows() {
    let (_dir, store, project) = store_with_project();
    let m = meeting(project, "A", 0);
    store.add_meeting(&m, None).unwrap();
    store
        .save_segments(m.id, &[segment(0, 0, "x", None)])
        .unwrap();
    assert!(matches!(
        store.remove_meeting(m.id),
        Err(StoreError::MeetingLive(_))
    ));
    assert_eq!(store.end_meeting(m.id, 5).unwrap().ended_at, Some(5));
    store.remove_meeting(m.id).unwrap();
    assert!(matches!(
        store.meeting(m.id),
        Err(StoreError::MeetingNotFound(_))
    ));
    let left: i64 = store
        .conn
        .query_row("SELECT COUNT(*) FROM meeting_segment", [], |r| r.get(0))
        .unwrap();
    assert_eq!(left, 0);
}

#[test]
fn a_summary_and_a_recording_are_kept_and_the_summary_is_searched() {
    let (_dir, store, project) = store_with_project();
    let (m, plain) = (meeting(project, "A", 0), meeting(project, "B", 0));
    store.add_meeting(&m, Some("/r/a.wav")).unwrap();
    store.add_meeting(&plain, None).unwrap();
    let detail = store.meeting_detail(plain.id).unwrap();
    assert_eq!((detail.summary, detail.recording), (None, None));
    assert_eq!(store.meeting_recording(plain.id).unwrap(), None);
    store
        .set_meeting_summary(m.id, "## Summary\nGửi báo giá")
        .unwrap();
    let detail = store.meeting_detail(m.id).unwrap();
    assert_eq!(detail.summary.as_deref(), Some("## Summary\nGửi báo giá"));
    assert_eq!(detail.recording.as_deref(), Some("/r/a.wav"));
    assert_eq!(store.meetings(project, Some("BÁO GIÁ")).unwrap().len(), 1);
    // A meeting deleted while its summary was written.
    assert!(matches!(
        store.set_meeting_summary(Ulid::new(), "x"),
        Err(StoreError::MeetingNotFound(_))
    ));
}

#[test]
fn a_glossary_is_replaced_in_order() {
    let (_dir, store, project) = store_with_project();
    assert_eq!(store.glossary(project).unwrap(), Glossary::default());
    let term = |s: &str| Term {
        source: s.into(),
        target: None,
    };
    let first = Glossary {
        description: "d".into(),
        terms: vec![term("b"), term("a")],
    };
    store.save_glossary(project, &first).unwrap();
    assert_eq!(store.glossary(project).unwrap(), first);
    let second = Glossary {
        description: String::new(),
        terms: vec![term("c")],
    };
    store.save_glossary(project, &second).unwrap();
    assert_eq!(store.glossary(project).unwrap(), second);
}

#[test]
fn migration_0026_adds_the_meeting_tables_to_a_populated_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mkrew.db");
    let project = Ulid::new();
    {
        let conn = Connection::open(&path).unwrap();
        for sql in &MIGRATIONS[..25] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 25).unwrap();
        conn.execute(
            "INSERT INTO project (id, name, path, created_at) VALUES (?1, 'old', '/old', 0)",
            [project.to_string()],
        )
        .unwrap();
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), MIGRATIONS.len());
    assert!(store.meetings(project, None).unwrap().is_empty());
}

#[test]
fn migration_0029_adds_the_forge_tables_to_a_database_of_0028() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mkrew.db");
    let project = Ulid::new();
    {
        let conn = Connection::open(&path).unwrap();
        for sql in &MIGRATIONS[..28] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 28).unwrap();
        conn.execute(
            "INSERT INTO project (id, name, path, created_at) VALUES (?1, 'old', '/old', 0)",
            [project.to_string()],
        )
        .unwrap();
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(store.schema_version().unwrap(), MIGRATIONS.len());
    assert!(store.security_findings(project, None).unwrap().is_empty());
    assert!(store.forge_accounts().unwrap().is_empty());
}

fn forge_account(store: &Store) -> ForgeAccount {
    let account = ForgeAccount {
        id: Ulid::new(),
        kind: ForgeKind::Gitlab,
        base_url: "https://git.example.com".into(),
        login: "lan".into(),
        version: Some("17.1.0".into()),
        source: TokenSource::Keyring,
        created_at: 5,
        state: AccountState::Ok,
        message: None,
        synced_at: None,
    };
    store.add_forge_account(&account).unwrap();
    account
}

fn pr_draft(body: &str) -> PrDraft {
    PrDraft {
        id: Ulid::new(),
        author: "user".into(),
        body: body.into(),
        finished: true,
        anchor: None,
        quote: String::new(),
        head: "h1".into(),
        diff_hash: None,
        outdated: false,
    }
}

fn pr_detail(account_id: Ulid, number: u64, loaded_at: i64) -> PrDetail {
    PrDetail {
        summary: PrSummary {
            pr: PrRef {
                account_id,
                path: "acme/shop".into(),
                number,
            },
            title: "T".into(),
            author: None,
            url: String::new(),
            state: PrState::Open,
            draft: false,
            source_branch: "a".into(),
            target_branch: "main".into(),
            head: "h1".into(),
            updated_at: 0,
            ci: CiState::None,
            open_threads: None,
            needs_me: false,
            mine: false,
        },
        description: String::new(),
        base_sha: "b".into(),
        start_sha: "s".into(),
        reviewers: vec![],
        jobs: vec![],
        commits: vec![],
        threads: vec![],
        limits: PrLimits::default(),
        loaded_at,
        reviewed_head: None,
        checkout_task: None,
    }
}

#[test]
fn a_review_survives_reopening_and_goes_with_its_account() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let account = forge_account(&store);
    let pr = PrRef {
        account_id: account.id,
        path: "acme/shop".into(),
        number: 12,
    };
    assert_eq!(store.pr_review(&pr).unwrap().review.drafts, []);
    let (first, second) = (pr_draft("one"), pr_draft("two"));
    store.save_pr_draft(&pr, &first).unwrap();
    store.save_pr_draft(&pr, &second).unwrap();
    let better = PrDraft {
        body: "one, better".into(),
        ..first.clone()
    };
    store.save_pr_draft(&pr, &better).unwrap();
    store
        .set_pr_review(&pr, "Looks good", Verdict::Approve)
        .unwrap();
    store.set_draft_server_id(second.id, Some("77")).unwrap();
    store.set_summary_server_id(&pr, Some("78")).unwrap();
    drop(store);

    let store = open(&dir);
    let stored = store.pr_review(&pr).unwrap();
    assert_eq!(stored.review.summary, "Looks good");
    assert_eq!(stored.review.verdict, Verdict::Approve);
    let bodies: Vec<_> = stored
        .review
        .drafts
        .iter()
        .map(|d| d.body.as_str())
        .collect();
    assert_eq!(bodies, ["one, better", "two"]);
    assert_eq!(stored.server_ids[&second.id], "77");
    assert_eq!(stored.summary_server_id.as_deref(), Some("78"));
    // Two comments and the unsent summary.
    assert_eq!(store.forge_draft_count(account.id).unwrap(), 3);
    store.remove_forge_account(account.id).unwrap();
    assert_eq!(store.forge_draft_count(account.id).unwrap(), 0);
    assert!(matches!(
        store.remove_forge_account(account.id),
        Err(StoreError::ForgeAccountNotFound(id)) if id == account.id
    ));
}

#[test]
fn a_review_being_sent_cannot_be_edited_and_a_restart_makes_it_unknown() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let pr = PrRef {
        account_id: forge_account(&store).id,
        path: "acme/shop".into(),
        number: 1,
    };
    let draft = pr_draft("x");
    store.save_pr_draft(&pr, &draft).unwrap();
    store.begin_send(&pr, "h1", "b1", "s1", 100).unwrap();
    store.set_draft_server_id(draft.id, Some("77")).unwrap();
    store.set_summary_server_id(&pr, Some("78")).unwrap();
    assert!(matches!(
        store.save_pr_draft(&pr, &draft),
        Err(StoreError::PrReviewLocked)
    ));
    assert!(matches!(
        store.remove_pr_draft(&pr, draft.id),
        Err(StoreError::PrReviewLocked)
    ));
    assert!(matches!(
        store.set_pr_review(&pr, "late", Verdict::Comment),
        Err(StoreError::PrReviewLocked)
    ));
    assert_eq!(store.interrupted_sends().unwrap(), 1);
    let stored = store.pr_review(&pr).unwrap();
    assert_eq!(
        (stored.review.state, stored.started_at),
        (SendState::Unknown, 100)
    );
    // Unknown is locked too: its drafts may be on the host already.
    assert!(matches!(
        store.save_pr_draft(&pr, &draft),
        Err(StoreError::PrReviewLocked)
    ));
    // Sending again keeps the time of the first try and what already arrived.
    store.begin_send(&pr, "h2", "b2", "s2", 200).unwrap();
    let stored = store.pr_review(&pr).unwrap();
    assert_eq!(stored.server_ids[&draft.id], "77");
    assert_eq!(stored.summary_server_id.as_deref(), Some("78"));
    // Partial can be edited.
    store
        .set_send_state(&pr, SendState::Partial, Some("no verdict"))
        .unwrap();
    let stored = store.pr_review(&pr).unwrap();
    assert_eq!((stored.head.as_str(), stored.started_at), ("h2", 100));
    assert_eq!(stored.review.message.as_deref(), Some("no verdict"));
    store.remove_pr_draft(&pr, draft.id).unwrap();
    store.clear_pr_review(&pr).unwrap();
    assert_eq!(store.pr_review(&pr).unwrap().review.state, SendState::Draft);
}

#[test]
fn a_locked_draft_cannot_be_reached_through_another_pr() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let account_id = forge_account(&store).id;
    let at = |number| PrRef {
        account_id,
        path: "acme/shop".into(),
        number,
    };
    let draft = pr_draft("sent");
    store.save_pr_draft(&at(1), &draft).unwrap();
    store.begin_send(&at(1), "h1", "b1", "s1", 100).unwrap();
    let changed = PrDraft {
        body: "changed".into(),
        ..draft.clone()
    };
    assert!(matches!(
        store.save_pr_draft(&at(2), &changed),
        Err(StoreError::PrDraftNotFound(id)) if id == draft.id
    ));
    store.remove_pr_draft(&at(2), draft.id).unwrap();
    assert_eq!(store.pr_review(&at(1)).unwrap().review.drafts, [draft]);
}

#[test]
fn old_closed_prs_go_but_not_those_with_drafts() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let account = forge_account(&store).id;
    for number in [1, 2, 3] {
        let mut detail = pr_detail(account, number, 1_000);
        detail.summary.state = if number == 3 {
            PrState::Open
        } else {
            PrState::Closed
        };
        store.save_pr_detail(&detail).unwrap();
    }
    let at = |number| PrRef {
        account_id: account,
        path: "acme/shop".into(),
        number,
    };
    store.save_pr_draft(&at(2), &pr_draft("x")).unwrap();
    assert_eq!(store.prune_prs(2_000).unwrap(), 1);
    assert!(store.pr_detail(&at(1)).unwrap().is_none());
    assert!(store.pr_detail(&at(2)).unwrap().is_some());
    assert!(store.pr_detail(&at(3)).unwrap().is_some());
}

#[test]
fn only_a_review_with_content_keeps_a_closed_pr() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let account = forge_account(&store).id;
    let at = |number| PrRef {
        account_id: account,
        path: "acme/shop".into(),
        number,
    };
    for number in 1..=4 {
        let mut detail = pr_detail(account, number, 1_000);
        detail.summary.state = PrState::Closed;
        store.save_pr_detail(&detail).unwrap();
    }
    // 1: emptied again. 2: a summary. 3: a verdict. 4: a lost answer.
    let draft = pr_draft("x");
    store.save_pr_draft(&at(1), &draft).unwrap();
    store.remove_pr_draft(&at(1), draft.id).unwrap();
    store
        .set_pr_review(&at(2), "Looks good", Verdict::Comment)
        .unwrap();
    store.set_pr_review(&at(3), "", Verdict::Approve).unwrap();
    store.begin_send(&at(4), "h1", "b1", "s1", 100).unwrap();
    store.interrupted_sends().unwrap();
    assert_eq!(store.prune_prs(2_000).unwrap(), 1);
    assert!(store.pr_detail(&at(1)).unwrap().is_none());
    for number in 2..=4 {
        assert!(store.pr_detail(&at(number)).unwrap().is_some(), "{number}");
    }
}

#[test]
fn a_reload_keeps_the_reviewed_head_and_the_list_is_cached_apart() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let account = forge_account(&store).id;
    let detail = pr_detail(account, 1, 10);
    let pr = &detail.summary.pr;
    store.save_pr_detail(&detail).unwrap();
    store.set_reviewed_head(pr, "h1").unwrap();
    store.save_pr_draft(pr, &pr_draft("x")).unwrap();
    store.save_pr_detail(&detail).unwrap();
    let read = store.pr_detail(pr).unwrap().unwrap();
    assert_eq!(read.reviewed_head.as_deref(), Some("h1"));
    assert_eq!(store.pr_review(pr).unwrap().review.drafts.len(), 1);

    assert_eq!(store.pr_list(account, "acme/shop").unwrap(), None);
    let list = vec![detail.summary.clone()];
    store.save_pr_list(account, "acme/shop", &list, 20).unwrap();
    assert_eq!(
        store.pr_list(account, "acme/shop").unwrap(),
        Some((list, 20))
    );
}

#[test]
fn a_closed_pr_is_kept_while_the_task_of_its_checkout_exists() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let project = store.add_project(dir.path(), None).unwrap();
    let task = store
        .create_task(project.id, "review", "", None, None, false)
        .unwrap();
    let mut detail = pr_detail(forge_account(&store).id, 1, 1_000);
    detail.summary.state = PrState::Closed;
    store.save_pr_detail(&detail).unwrap();
    let pr = &detail.summary.pr;
    store.set_checkout_task(pr, task.id).unwrap();
    assert_eq!(store.prune_prs(2_000).unwrap(), 0);
    store.delete_task(task.id).unwrap();
    assert_eq!(store.prune_prs(2_000).unwrap(), 1);
}

#[test]
fn the_task_of_a_pr_checkout_has_its_worktree_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let project = store.add_project(dir.path(), None).unwrap();
    let place = |id: Ulid| (format!("/w/{id}"), "mkrew/review".to_owned());
    let task = store
        .create_task_in_worktree(project.id, "Review !12", place)
        .unwrap();
    let read = store.get_task(task.id).unwrap();
    assert_eq!(read, task);
    assert!(read.worktree);
    assert_eq!(read.worktree_path, Some(format!("/w/{}", task.id)));
    assert_eq!(read.branch.as_deref(), Some("mkrew/review"));
}

#[test]
fn a_task_a_pr_points_at_can_still_be_deleted() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let project = store.add_project(dir.path(), None).unwrap();
    let task = store
        .create_task(project.id, "review", "", None, None, false)
        .unwrap();
    let detail = pr_detail(forge_account(&store).id, 1, 10);
    store.save_pr_detail(&detail).unwrap();
    store
        .set_checkout_task(&detail.summary.pr, task.id)
        .unwrap();
    let read = store.pr_detail(&detail.summary.pr).unwrap().unwrap();
    assert_eq!(read.checkout_task, Some(task.id));
    // A reload keeps the link.
    store.save_pr_detail(&detail).unwrap();
    let read = store.pr_detail(&detail.summary.pr).unwrap().unwrap();
    assert_eq!(read.checkout_task, Some(task.id));
    store.delete_task(task.id).unwrap();
    let read = store.pr_detail(&detail.summary.pr).unwrap().unwrap();
    assert_eq!(read.checkout_task, None);
}

#[test]
fn accounts_and_repo_links_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let project = store.add_project(dir.path(), None).unwrap();
    let account = forge_account(&store);
    // Connecting the same login again keeps the row.
    store
        .add_forge_account(&ForgeAccount {
            source: TokenSource::Gh,
            version: None,
            ..account.clone()
        })
        .unwrap();
    store.set_forge_version(account.id, Some("17.2.0")).unwrap();
    let expected = ForgeAccount {
        source: TokenSource::Gh,
        version: Some("17.2.0".into()),
        ..account.clone()
    };
    assert_eq!(store.forge_accounts().unwrap(), [expected]);

    let at = RepoRef {
        project_id: project.id,
        repo: "api".into(),
    };
    assert_eq!(store.forge_link(&at).unwrap(), (None, None));
    store
        .set_forge_link(&at, Some("origin"), Some(account.id))
        .unwrap();
    assert_eq!(
        store.forge_link(&at).unwrap(),
        (Some("origin".into()), Some(account.id))
    );
    store.remove_forge_account(account.id).unwrap();
    assert_eq!(
        store.forge_link(&at).unwrap(),
        (Some("origin".into()), None)
    );
}

#[test]
fn a_corrupt_cached_pr_or_draft_keeps_its_text_out_of_the_error() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let detail = pr_detail(forge_account(&store).id, 1, 10);
    let pr = &detail.summary.pr;
    store.save_pr_detail(&detail).unwrap();
    store.save_pr_draft(pr, &pr_draft("x")).unwrap();
    // serde_json quotes a value of the wrong type in its own message.
    store
        .conn
        .execute_batch(
            r#"UPDATE pr_cache SET json = '{"summary":"private words"}';
               UPDATE pr_draft SET json = '{"finished":"private words"}';"#,
        )
        .unwrap();
    for error in [
        store.pr_detail(pr).unwrap_err(),
        store.pr_review(pr).unwrap_err(),
    ] {
        assert!(matches!(error, StoreError::Corrupt { .. }), "{error}");
        assert!(!error.to_string().contains("private"), "{error}");
    }
}

#[test]
fn pr_draft_moves_only_if_it_is_still_the_one_that_was_read() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let pr = PrRef {
        account_id: forge_account(&store).id,
        path: "acme/shop".into(),
        number: 1,
    };
    let read = pr_draft("x");
    let moved = PrDraft {
        head: "h2".into(),
        ..read.clone()
    };
    store.save_pr_draft(&pr, &read).unwrap();
    // Typed into while git ran.
    let typed = PrDraft {
        body: "xy".into(),
        ..read.clone()
    };
    store.save_pr_draft(&pr, &typed).unwrap();
    assert!(!store.move_pr_draft(&pr, &read, &moved).unwrap());
    assert_eq!(store.pr_draft(&pr, read.id).unwrap(), Some(typed));
    store.save_pr_draft(&pr, &read).unwrap();
    store.begin_send(&pr, "h1", "b1", "s1", 1).unwrap();
    assert!(!store.move_pr_draft(&pr, &read, &moved).unwrap());
    store.set_send_state(&pr, SendState::Partial, None).unwrap();
    assert!(store.move_pr_draft(&pr, &read, &moved).unwrap());
    assert_eq!(
        store.pr_review(&pr).unwrap().review.drafts,
        std::slice::from_ref(&moved)
    );
    // A removed one does not come back.
    store.remove_pr_draft(&pr, read.id).unwrap();
    assert!(!store.move_pr_draft(&pr, &moved, &read).unwrap());
    assert_eq!(store.pr_draft(&pr, read.id).unwrap(), None);
}

#[test]
fn an_old_open_pr_goes_once_a_newer_list_has_it_no_more() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let account = forge_account(&store).id;
    let project = store.add_project(dir.path(), None).unwrap();
    let task = store
        .create_task(project.id, "review", "", None, None, false)
        .unwrap();
    let at = |path: &str, number| PrRef {
        account_id: account,
        path: path.into(),
        number,
    };
    // 1: gone from the list. 2: in it. 3: a summary typed. 4: checked out. 5: loaded lately.
    // 6: loaded after the list was.
    for (number, loaded_at) in [(1, 10), (2, 10), (3, 10), (4, 10), (5, 3_000), (6, 1_500)] {
        let mut detail = pr_detail(account, number, loaded_at);
        detail.summary.state = PrState::Open;
        store.save_pr_detail(&detail).unwrap();
    }
    store
        .set_pr_review(&at("acme/shop", 3), "Looks good", Verdict::Comment)
        .unwrap();
    store
        .set_checkout_task(&at("acme/shop", 4), task.id)
        .unwrap();
    let listed = vec![pr_detail(account, 2, 10).summary];
    store
        .save_pr_list(account, "acme/shop", &listed, 1_000)
        .unwrap();
    // A repository whose list was never loaded, and one whose list stops at the page cap.
    for (path, listed) in [("acme/nolist", None), ("acme/big", Some(PR_LIST_CAP))] {
        let mut detail = pr_detail(account, 1_000, 10);
        detail.summary.pr.path = path.into();
        detail.summary.state = PrState::Open;
        store.save_pr_detail(&detail).unwrap();
        if let Some(count) = listed {
            let mut one = detail.summary;
            let listed: Vec<PrSummary> = (1..=count as u64)
                .map(|number| {
                    one.pr.number = number;
                    one.clone()
                })
                .collect();
            store.save_pr_list(account, path, &listed, 1_000).unwrap();
        }
    }
    assert_eq!(store.prune_prs(2_000).unwrap(), 1);
    assert!(store.pr_detail(&at("acme/shop", 1)).unwrap().is_none());
    for number in 2..=6 {
        let kept = store.pr_detail(&at("acme/shop", number)).unwrap();
        assert!(kept.is_some(), "{number}");
    }
    for path in ["acme/nolist", "acme/big"] {
        assert!(
            store.pr_detail(&at(path, 1_000)).unwrap().is_some(),
            "{path}"
        );
    }
}

fn group(name: &str) -> TabGroup {
    TabGroup {
        id: Ulid::new(),
        name: name.into(),
        color: Some("teal".into()),
        collapsed: false,
    }
}

fn place(tab: &TerminalTab, position: f64, group: Option<&TabGroup>) -> TabPlace {
    TabPlace {
        tab_id: tab.id,
        position,
        group: group.cloned(),
    }
}

#[test]
fn arranged_tabs_share_one_group_value_and_persist() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let project = store.add_project(dir.path(), None).unwrap().id;
    let a = store.create_tab(project, "a", None).unwrap();
    let b = store.create_tab(project, "b", None).unwrap();
    let mut api = group("api");
    let changed = store
        .arrange_tabs(
            project,
            &[place(&a, 0.0, Some(&api)), place(&b, 1.0, Some(&api))],
        )
        .unwrap();
    assert_eq!(changed.len(), 2);

    // Renaming through one tab renames the group on every tab of it.
    api.name = "backend".into();
    let changed = store
        .arrange_tabs(project, &[place(&a, 0.0, Some(&api))])
        .unwrap();
    assert_eq!(changed.len(), 2);
    drop(store);
    let tabs = open(&dir).list_tabs(project).unwrap();
    assert!(tabs.iter().all(|tab| tab.group.as_ref() == Some(&api)));
}

#[test]
fn a_refused_arrange_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let project = store.add_project(dir.path(), None).unwrap().id;
    let a = store.create_tab(project, "a", None).unwrap();
    let pinned = store.create_tab(project, "p", None).unwrap();
    store.set_tab_pinned(pinned.id, true).unwrap();
    let before = store.list_tabs(project).unwrap();

    let api = group("api");
    let odd = TabGroup {
        color: Some("mauve".into()),
        ..group("odd")
    };
    let mut stranger = a.clone();
    stranger.id = Ulid::new();
    for second in [
        place(&pinned, 1.0, Some(&api)),
        place(&stranger, 1.0, None),
        place(&a, 1.0, Some(&odd)),
    ] {
        let sent = [place(&a, 9.0, None), second];
        assert!(matches!(
            store.arrange_tabs(project, &sent),
            Err(StoreError::TabPlace(_))
        ));
    }
    assert_eq!(store.list_tabs(project).unwrap(), before);
}

#[test]
fn new_and_unpinned_tabs_keep_groups_whole() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let project = store.add_project(dir.path(), None).unwrap().id;
    let [a, b, c] = ["a", "b", "c"].map(|t| store.create_tab(project, t, None).unwrap());
    let api = group("api");
    // The strip: a and c in the group (0 and 2), b pinned with its old position 1 between.
    store.set_tab_pinned(b.id, true).unwrap();
    store
        .arrange_tabs(
            project,
            &[place(&a, 0.0, Some(&api)), place(&c, 2.0, Some(&api))],
        )
        .unwrap();

    let inside = store.create_tab(project, "in", Some(0.5)).unwrap();
    assert_eq!(inside.group, Some(api.clone()));
    let after = store.create_tab(project, "after", None).unwrap();
    assert_eq!(after.group, None);

    let unpinned = store.set_tab_pinned(b.id, false).unwrap();
    assert_eq!(unpinned.group, None);
    assert!(unpinned.position > 2.0 && unpinned.position < after.position);

    // Pinning takes a tab out of its group; unpinning one that is not pinned changes nothing.
    assert_eq!(store.set_tab_pinned(c.id, true).unwrap().group, None);
    assert_eq!(store.set_tab_pinned(a.id, false).unwrap().group, Some(api));
}

#[test]
fn migration_0030_keeps_the_tabs_of_a_populated_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mkrew.db");
    let [project, tab] = [Ulid::new(), Ulid::new()];
    {
        let conn = Connection::open(&path).unwrap();
        for sql in &MIGRATIONS[..29] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 29).unwrap();
        conn.execute(
            "INSERT INTO project (id, name, path, created_at) VALUES (?1, 'old', '/old', 0)",
            [project.to_string()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO terminal_tab (id, project_id, title, position, layout)
             VALUES (?1, ?2, 'T', 0, 'null')",
            [tab.to_string(), project.to_string()],
        )
        .unwrap();
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(store.get_tab(tab).unwrap().group, None);
    // A value that cannot be read is no group, not a lost tab.
    store
        .conn
        .execute("UPDATE terminal_tab SET tab_group = 'nonsense'", [])
        .unwrap();
    assert_eq!(store.get_tab(tab).unwrap().group, None);
}
