//! Attach, output streaming, paste back-pressure, send queue, `session.read`.

use super::*;

#[test]
fn daemon_stop_terminates_live_sessions() {
    let env = Env::new();
    env.write_fake_profile();
    let (mut daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let spawned: SessionSpawnResult = client.spawn(&project, "fake").into_result().unwrap();
    client.wait_state(spawned.session_id, SessionState::NeedsInput);

    let started = Instant::now();
    client.stop();
    assert!(daemon.wait_exit().success());
    // Under the daemon's 5 s kill grace: the graceful close (ConPTY close / SIGHUP) worked.
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "{:?}",
        started.elapsed()
    );

    let sessions = Store::open(&env.data_dir().join("mkrew.db"))
        .unwrap()
        .list_sessions(None)
        .unwrap();
    assert_eq!(sessions[0].state, SessionState::Exited);
}

#[test]
fn attach_streams_output_and_reattach_restores_the_screen() {
    let env = Env::new();
    env.write_fake_profile();
    let (_daemon, mut first) = env.start();
    let project = first.add_project(&env.repo());
    let spawned: SessionSpawnResult = first.spawn(&project, "fake").into_result().unwrap();
    let id = spawned.session_id;
    first.wait_state(id, SessionState::NeedsInput);

    let attached: SessionAttachResult = first.attach(id).into_result().unwrap();
    assert_eq!(attached.state, SessionState::NeedsInput);
    assert_eq!((attached.snapshot.cols, attached.snapshot.rows), (80, 24));
    let screen = screen_text(&attached.snapshot);
    assert!(screen.contains("Plan: edit src/main.rs"), "{screen}");
    assert!(screen.contains("Do you want to proceed? (y/n)"), "{screen}");

    let resize = |cols, rows| {
        Request::SessionResize(SessionResizeParams {
            session_id: id,
            cols,
            rows,
        })
    };
    first.call(resize(100, 30)).into_result::<()>().unwrap();
    assert_eq!(
        error_code(first.call(resize(0, 30))),
        ErrorCode::InvalidRequest
    );
    // Applied by the session task right after the reply.
    let deadline = Instant::now() + TIMEOUT;
    while (first.session(id).cols, first.session(id).rows) != (100, 30) {
        assert!(Instant::now() < deadline, "resize not saved");
        std::thread::sleep(Duration::from_millis(20));
    }
    first
        .call(Request::SessionDetach(SessionRef { session_id: id }))
        .into_result::<()>()
        .unwrap();
    // Output queued before the detach reply (e.g. ConPTY repainting after the resize) is fine.
    let before_detach = first.output.get(&id).map_or(0, Vec::len);

    // Another client re-attaches: the screen comes from the daemon's emulator, at the new size.
    let mut second = Client::connect(&env.socket).unwrap();
    second.hello().unwrap();
    let again: SessionAttachResult = second.attach(id).into_result().unwrap();
    assert_eq!((again.snapshot.cols, again.snapshot.rows), (100, 30));
    let screen = screen_text(&again.snapshot);
    assert!(screen.contains("Do you want to proceed? (y/n)"), "{screen}");

    // Input reaches the agent; its output streams back as binary frames.
    second.input(id, b"y\r").into_result::<()>().unwrap();
    second.wait_output(id, "Edited src/main.rs");
    second.wait_state(id, SessionState::Exited);
    first.call(Request::DaemonStatus);
    assert_eq!(
        first.output.get(&id).map_or(0, Vec::len),
        before_detach,
        "detached client got output"
    );

    assert_eq!(error_code(second.attach(id)), ErrorCode::InvalidState);
    assert_eq!(error_code(second.input(id, b"x")), ErrorCode::InvalidState);
    assert_eq!(error_code(second.attach(Ulid::new())), ErrorCode::NotFound);
    second.stop();
}

#[test]
fn slow_attached_client_gets_a_snapshot_instead_of_stalling_the_session() {
    let env = Env::new();
    env.write_fake_profile_as("flood", "['--scenario', 'flood']");
    let (_daemon, mut slow) = env.start();
    let project = slow.add_project(&env.repo());
    let spawned: SessionSpawnResult = slow.spawn(&project, "flood").into_result().unwrap();
    let id = spawned.session_id;
    slow.attach(id)
        .into_result::<SessionAttachResult>()
        .unwrap();

    // `slow` stops reading. The session must keep running and the daemon keep answering. The
    // flood is CPU-bound (~13 s alone, several times that on a loaded machine), so a wall-clock
    // deadline would test the machine: wait for the exit while the session log keeps growing,
    // and fail only when it makes no progress for `TIMEOUT` (a real stall).
    let log_path = env.data_dir().join("sessions").join(format!("{id}.log"));
    let mut other = Client::connect(&env.socket).unwrap();
    other.hello().unwrap();
    let (mut logged, mut deadline) = (0, Instant::now() + TIMEOUT);
    let session = loop {
        let session = other.session(id);
        if session.state == SessionState::Exited {
            break session;
        }
        let len = std::fs::metadata(&log_path).map_or(0, |m| m.len());
        // The log rotates, so its size also drops: any change is progress.
        if len != logged {
            (logged, deadline) = (len, Instant::now() + TIMEOUT);
        }
        assert!(
            Instant::now() < deadline,
            "session stalled at {len} log bytes in {:?}",
            session.state
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(session.exit_code, Some(0));

    // Its queue overflowed: the dropped output was replaced by a fresh snapshot.
    let deadline = Instant::now() + TIMEOUT;
    let snapshot = loop {
        let found = slow.events.iter().find_map(|e| match e {
            Event::SessionSnapshot(s) if s.session_id == id => Some(s.snapshot.clone()),
            _ => None,
        });
        if let Some(snapshot) = found {
            break snapshot;
        }
        assert!(Instant::now() < deadline, "no session.snapshot event");
        slow.call(Request::DaemonStatus);
    };
    assert_eq!((snapshot.cols, snapshot.rows), (80, 24));
    let received = slow.output.get(&id).map_or(0, Vec::len);
    // The log rotates to `.log.1`: the live file alone can hold just the tail of the output.
    let rotated = std::path::PathBuf::from(format!("{}.1", log_path.display()));
    let log: u64 = [&log_path, &rotated]
        .iter()
        .filter_map(|p| std::fs::metadata(p).ok())
        .map(|m| m.len())
        .sum();
    assert!(
        (received as u64) < log,
        "received {received} of {log} bytes: nothing was dropped"
    );
    slow.stop();
}

#[test]
fn big_paste_to_a_child_that_does_not_read_leaves_the_daemon_responsive() {
    let env = Env::new();
    // The sleeper prints a line and then never reads its input.
    let scenario = env.dir.path().join("sleeper.toml");
    std::fs::write(
        &scenario,
        "[[step]]\naction = \"print\"\ntext = \"Sleeper ready.\"\n\n\
         [[step]]\naction = \"sleep\"\nms = 120000\n",
    )
    .unwrap();
    env.write_fake_profile_as(
        "sleeper",
        &format!("['--scenario', '{}']", scenario.display()),
    );
    env.write_fake_profile();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let sleeper: SessionSpawnResult = client.spawn(&project, "sleeper").into_result().unwrap();
    let sleeper = sleeper.session_id;
    let attached: SessionAttachResult = client.attach(sleeper).into_result().unwrap();
    // Printed before the attach it is in the snapshot, after it in the output frames.
    if !screen_text(&attached.snapshot).contains("Sleeper ready.") {
        client.wait_output(sleeper, "Sleeper ready.");
    }

    // A 4 MiB paste on its own connection; it may wait until the session is killed. In lines:
    // a Linux PTY in cooked mode drops input past its line buffer while no line is complete,
    // so one 4 MiB line never backs up there and the check below would be a race.
    let socket = env.socket.clone();
    let (done_tx, done) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut paster = Client::connect(&socket).unwrap();
        paster.hello().unwrap();
        let line = [[b'a'; 63].as_slice(), b"\n"].concat();
        let outcome = paster.input(sleeper, &line.repeat(64 * 1024));
        let _ = done_tx.send(outcome);
    });
    std::thread::sleep(Duration::from_millis(500));

    // Other sessions and the daemon keep working while the paste is pending.
    let fake: SessionSpawnResult = client.spawn(&project, "fake").into_result().unwrap();
    let fake = fake.session_id;
    client.wait_state(fake, SessionState::NeedsInput);
    client.input(fake, b"y\r").into_result::<()>().unwrap();
    let session = client.wait_state(fake, SessionState::Exited);
    assert_eq!(session.exit_code, Some(0));
    let status: DaemonStatusResult = client.call(Request::DaemonStatus).into_result().unwrap();
    assert_eq!(status.sessions, 1);
    // Otherwise the OS absorbed the paste and this test proves nothing.
    assert!(done.try_recv().is_err(), "the paste is not backed up");

    // The sleeper's own task still handles commands: a kill ends it and the paste.
    let kill = SessionKillParams {
        session_id: sleeper,
        force: true,
    };
    client
        .call(Request::SessionKill(kill))
        .into_result::<()>()
        .unwrap();
    client.wait_state(sleeper, SessionState::Exited);
    let outcome = done
        .recv_timeout(TIMEOUT)
        .expect("the paste never returned");
    // Normally cut short by the exit; `ok` if the last chunks were queued just before.
    if outcome.clone().into_result::<()>().is_err() {
        assert_eq!(error_code(outcome), ErrorCode::InvalidState);
    }
    client.stop();
}

#[test]
fn send_while_working_is_queued_until_the_agent_asks_and_wait_sees_it_finish() {
    let env = Env::new();
    env.write_fake_profile();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let spawned: SessionSpawnResult = client.spawn(&project, "fake").into_result().unwrap();
    let id = spawned.session_id;

    let working: SessionWaitResult = client
        .call(wait(id, &[SessionState::Working], Some(15_000)))
        .into_result()
        .unwrap();
    assert_eq!(working.state, SessionState::Working);
    // Queued while working, delivered once the prompt shows; the agent then finishes.
    client
        .call(send(id, "y"))
        .into_result::<SessionSendResult>()
        .unwrap();
    let done: SessionWaitResult = client
        .call(wait(
            id,
            &[SessionState::Idle, SessionState::Done],
            Some(30_000),
        ))
        .into_result()
        .unwrap();
    // The agent exits right after answering: exit ends every wait.
    assert!(
        matches!(done.state, SessionState::Idle | SessionState::Exited),
        "{done:?}"
    );
    let session = client.wait_state(id, SessionState::Exited);
    assert_eq!(session.exit_code, Some(0));
    assert!(session_log(&env, id).contains("Done."));

    // An exited session answers at once; sending to it is refused.
    let exited: SessionWaitResult = client
        .call(wait(id, &[SessionState::NeedsInput], None))
        .into_result()
        .unwrap();
    assert_eq!(
        exited,
        SessionWaitResult {
            state: SessionState::Exited,
            exit_code: Some(0)
        }
    );
    assert_eq!(
        error_code(client.call(send(id, "y"))),
        ErrorCode::InvalidState
    );
    client.stop();
}

/// Texts sent while the agent works wait with a `send_id`; one removed from the queue is never
/// typed, the other is, and `session.queue` follows every change (SPEC §20B.2).
#[test]
fn a_queued_text_removed_while_working_is_never_typed() {
    let env = Env::new();
    let scenario = env.dir.path().join("twice.toml");
    let tail = "[[step]]\naction = \"print\"\ntext = \"step\"\n\n".repeat(4);
    std::fs::write(
        &scenario,
        format!(
            "[[step]]\naction = \"spinner\"\ntext = \"Working\"\nms = 4000\n\n\
             [[step]]\naction = \"ask\"\n\n{tail}\
             [[step]]\naction = \"ask\"\n\n{tail}\
             [[step]]\naction = \"print\"\ntext = \"Done.\"\n"
        ),
    )
    .unwrap();
    env.write_fake_profile_as(
        "twice",
        &format!("['--scenario', '{}']", scenario.display()),
    );
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let spawned: SessionSpawnResult = client.spawn(&project, "twice").into_result().unwrap();
    let id = spawned.session_id;
    client.wait_state(id, SessionState::Working);

    let kept: SessionSendResult = client.call(send(id, "kept-answer")).into_result().unwrap();
    let removed: SessionSendResult = client
        .call(send(id, "removed-answer"))
        .into_result()
        .unwrap();
    assert!(kept.queued && removed.queued, "{kept:?} {removed:?}");
    assert_ne!(kept.send_id, removed.send_id);
    let both = vec![
        QueuedSend {
            send_id: kept.send_id,
            text: "kept-answer".into(),
        },
        QueuedSend {
            send_id: removed.send_id,
            text: "removed-answer".into(),
        },
    ];
    client.wait_event(&Event::SessionQueue(SessionQueueEvent {
        session_id: id,
        items: both,
    }));
    client
        .call(unqueue(id, removed.send_id))
        .into_result::<()>()
        .unwrap();
    assert_eq!(
        error_code(client.call(unqueue(id, removed.send_id))),
        ErrorCode::NotFound
    );
    client.wait_event(&Event::SessionQueue(SessionQueueEvent {
        session_id: id,
        items: vec![QueuedSend {
            send_id: kept.send_id,
            text: "kept-answer".into(),
        }],
    }));

    // The first question takes the kept text; once written it can no longer be removed.
    client.wait_event(&Event::SessionQueue(SessionQueueEvent {
        session_id: id,
        items: Vec::new(),
    }));
    assert_eq!(
        error_code(client.call(unqueue(id, kept.send_id))),
        ErrorCode::NotFound
    );
    client.wait_state(id, SessionState::NeedsInput);
    client
        .call(send(id, "last-answer"))
        .into_result::<SessionSendResult>()
        .unwrap();
    let session = client.wait_state(id, SessionState::Exited);
    assert_eq!(session.exit_code, Some(0));
    let log = session_log(&env, id);
    assert!(log.contains("kept-answer"), "{log}");
    assert!(log.contains("last-answer"), "{log}");
    assert!(!log.contains("removed-answer"), "{log}");
    client.stop();
}

/// A session that exits with texts still waiting announces an empty queue.
#[test]
fn exiting_with_queued_texts_announces_an_empty_queue() {
    let env = Env::new();
    let scenario = env.dir.path().join("slow.toml");
    std::fs::write(
        &scenario,
        "[[step]]\naction = \"spinner\"\ntext = \"Working\"\nms = 20000\n",
    )
    .unwrap();
    env.write_fake_profile_as("slow", &format!("['--scenario', '{}']", scenario.display()));
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let spawned: SessionSpawnResult = client.spawn(&project, "slow").into_result().unwrap();
    let id = spawned.session_id;
    client.wait_state(id, SessionState::Working);
    let sent: SessionSendResult = client.call(send(id, "later")).into_result().unwrap();
    assert!(sent.queued, "{sent:?}");
    let kill = Request::SessionKill(SessionKillParams {
        session_id: id,
        force: true,
    });
    client.call(kill).into_result::<()>().unwrap();
    client.wait_event(&Event::SessionQueue(SessionQueueEvent {
        session_id: id,
        items: Vec::new(),
    }));
    client.wait_state(id, SessionState::Exited);
    client.stop();
}

#[test]
fn session_read_shows_the_prompt_line_and_the_answer_goes_through() {
    let env = Env::new();
    env.write_fake_profile();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let spawned: SessionSpawnResult = client.spawn(&project, "fake").into_result().unwrap();
    let id = spawned.session_id;
    let session = client.wait_state(id, SessionState::NeedsInput);

    // Read without attaching: the last non-blank line is the agent's question.
    let last: SessionReadResult = client.call(read(id, 1)).into_result().unwrap();
    assert_eq!(last.lines.len(), 1, "{last:?}");
    assert!(last.lines[0].contains("(y/n)"), "{last:?}");
    assert_eq!(last.state, SessionState::NeedsInput);
    assert_eq!(last.state_changed_at, session.state_changed_at);
    // More lines than the screen has: every non-blank row, top to bottom.
    let all: SessionReadResult = client.call(read(id, 200)).into_result().unwrap();
    assert!(all.lines.iter().all(|l| !l.trim().is_empty()), "{all:?}");
    assert_eq!(
        all.lines.first().map(String::as_str),
        Some("Fake agent ready.")
    );
    assert_eq!(all.lines.last(), last.lines.last());

    for lines in [0, 201] {
        assert_eq!(
            error_code(client.call(read(id, lines))),
            ErrorCode::InvalidRequest
        );
    }
    assert_eq!(
        error_code(client.call(read(Ulid::new(), 1))),
        ErrorCode::NotFound
    );

    // Quick reply: written at once (not queued), the agent finishes and exits.
    let sent: SessionSendResult = client.call(send(id, "y")).into_result().unwrap();
    assert!(!sent.queued, "{sent:?}");
    let session = client.wait_state(id, SessionState::Exited);
    assert_eq!(session.exit_code, Some(0));
    assert!(session_log(&env, id).contains("Done."));
    assert_eq!(
        error_code(client.call(read(id, 1))),
        ErrorCode::InvalidState
    );
    client.stop();
}

/// A repository with a staged change to `a.txt` whose `pre-commit` hook creates `hooked` beside
/// the repository, then waits there for `go` (about a minute at most, so a failed test leaves no
/// shell behind).
fn waiting_commit(env: &Env) -> PathBuf {
    let repo = env.repo();
    init_repo(&repo);
    for (key, value) in [
        ("user.name", "t"),
        ("user.email", "t@t"),
        ("commit.gpgsign", "false"),
        ("core.hooksPath", ".git/hooks"),
    ] {
        git(&repo, &["config", key, value]);
    }
    let hook = repo.join(".git/hooks/pre-commit");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(
        &hook,
        "#!/bin/sh\n: > ../hooked\ni=0\nwhile [ ! -f ../go ] && [ $i -lt 600 ]; do sleep 0.1; i=$((i+1)); done\ntest -f ../go\n",
    )
    .unwrap();
    #[cfg(unix)]
    std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    std::fs::write(repo.join("a.txt"), "changed\n").unwrap();
    git(&repo, &["add", "a.txt"]);
    repo
}

fn wait_until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + TIMEOUT;
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn commit_two(project: &Project) -> Request {
    Request::GitCommit(GitCommitParams {
        project_id: project.id,
        worktree_task_id: None,
        repo: None,
        message: "two".into(),
    })
}

fn working_status(project: &Project) -> Request {
    Request::GitStatus(GitStatusParams {
        project_id: project.id,
        worktree_task_id: None,
        repo: None,
        mode: GitMode::Working,
        since: None,
    })
}

#[test]
fn typing_and_reading_go_on_while_a_commit_waits_for_its_hook() {
    let env = Env::new();
    env.write_fake_profile();
    let repo = waiting_commit(&env);
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&repo);
    let spawned: SessionSpawnResult = client.spawn(&project, "fake").into_result().unwrap();
    let id = spawned.session_id;
    client.wait_state(id, SessionState::NeedsInput);

    let commit = client.send(commit_two(&project));
    let hooked = env.dir.path().join("hooked");
    wait_until("the hook did not start", || hooked.exists());
    // `call` asserts that the next reply is its own: the commit's has not come.
    client.input(id, b"zq7").into_result::<()>().unwrap();
    wait_until("no echo", || {
        let shown: SessionReadResult = client.call(read(id, 5)).into_result().unwrap();
        shown.lines.iter().any(|line| line.contains("zq7"))
    });

    std::fs::write(env.dir.path().join("go"), "").unwrap();
    let (got, outcome) = client.response();
    assert_eq!(got, commit);
    outcome.into_result::<GitCommitResult>().unwrap();
    client.stop();
}

#[test]
fn git_writes_of_one_connection_keep_their_order() {
    let env = Env::new();
    let repo = waiting_commit(&env);
    std::fs::write(repo.join("b.txt"), "b\n").unwrap();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&repo);

    let commit = client.send(commit_two(&project));
    let stage = client.send(Request::GitStage(GitStageParams {
        project_id: project.id,
        worktree_task_id: None,
        repo: None,
        paths: vec!["b.txt".into()],
        hunk: None,
    }));
    let hooked = env.dir.path().join("hooked");
    wait_until("the hook did not start", || hooked.exists());
    // Not a synchronization: it gives a stage that jumps the queue the time to show itself.
    std::thread::sleep(Duration::from_secs(1));
    assert_eq!(git(&repo, &["diff", "--cached", "--name-only"]), "a.txt");

    std::fs::write(env.dir.path().join("go"), "").unwrap();
    let (first, committed) = client.response();
    let (second, staged) = client.response();
    assert_eq!((first, second), (commit, stage));
    committed.into_result::<GitCommitResult>().unwrap();
    staged.into_result::<()>().unwrap();
    // The commit holds what was staged before it; the later stage is still in the index.
    let committed = git(&repo, &["show", "--name-only", "--format=", "HEAD"]);
    assert_eq!(committed, "a.txt");
    assert_eq!(git(&repo, &["diff", "--cached", "--name-only"]), "b.txt");
    client.stop();
}

/// Gives the repository of [`waiting_commit`] a bare `origin` beside it, `main` pushed there.
fn add_origin(env: &Env, repo: &Path) -> PathBuf {
    let remote = env.dir.path().join("remote.git");
    std::fs::create_dir(&remote).unwrap();
    git(&remote, &["init", "-q", "--bare", "-b", "main"]);
    git(&remote, &["config", "core.hooksPath", "hooks"]);
    git(repo, &["remote", "add", "origin", "../remote.git"]);
    git(repo, &["push", "-q", "-u", "origin", "main"]);
    remote
}

fn push(project: &Project) -> Request {
    Request::GitPush(GitRemoteParams {
        project_id: project.id,
        worktree_task_id: None,
        repo: None,
    })
}

#[test]
fn a_push_waiting_for_its_remote_does_not_hold_later_git_writes() {
    let env = Env::new();
    let repo = waiting_commit(&env);
    let remote = add_origin(&env, &repo);
    std::fs::write(env.dir.path().join("go"), "").unwrap();
    git(&repo, &["commit", "-q", "-m", "two"]);
    std::fs::write(repo.join("b.txt"), "b\n").unwrap();
    // The remote's hook waits for `received-go`, about a minute at most.
    let hook = remote.join("hooks/pre-receive");
    std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
    std::fs::write(
        &hook,
        "#!/bin/sh\n: > ../received\ni=0\nwhile [ ! -f ../received-go ] && [ $i -lt 600 ]; do sleep 0.1; i=$((i+1)); done\ntest -f ../received-go\n",
    )
    .unwrap();
    #[cfg(unix)]
    std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&repo);

    let push = client.send(push(&project));
    let received = env.dir.path().join("received");
    wait_until("the push did not reach the remote", || received.exists());
    // `call` asserts that the next reply is its own: the push's has not come.
    let stage = Request::GitStage(GitStageParams {
        project_id: project.id,
        worktree_task_id: None,
        repo: None,
        paths: vec!["b.txt".into()],
        hunk: None,
    });
    client.call(stage).into_result::<()>().unwrap();
    assert_eq!(git(&repo, &["diff", "--cached", "--name-only"]), "b.txt");

    std::fs::write(env.dir.path().join("received-go"), "").unwrap();
    let (got, outcome) = client.response();
    assert_eq!(got, push);
    outcome.into_result::<()>().unwrap();
    client.stop();
}

#[test]
fn a_push_sent_right_after_a_commit_contains_it() {
    let env = Env::new();
    let repo = waiting_commit(&env);
    let remote = add_origin(&env, &repo);
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&repo);

    let commit = client.send(commit_two(&project));
    let push = client.send(push(&project));
    let hooked = env.dir.path().join("hooked");
    wait_until("the hook did not start", || hooked.exists());
    // Not a synchronization: it gives a push that jumps the queue the time to show itself.
    std::thread::sleep(Duration::from_secs(1));
    std::fs::write(env.dir.path().join("go"), "").unwrap();
    let (first, committed) = client.response();
    let (second, pushed) = client.response();
    assert_eq!((first, second), (commit, push));
    committed.into_result::<GitCommitResult>().unwrap();
    pushed.into_result::<()>().unwrap();
    assert_eq!(git(&remote, &["log", "-1", "--format=%s", "main"]), "two");
    client.stop();
}

/// A request that keeps its workspace watched, then `watch.release` at once: no watch stays.
fn assert_release_leaves_no_watch(watching: impl Fn(&Project) -> Request) {
    let env = Env::new();
    let repo = env.repo();
    init_repo(&repo);
    let other = env.dir.path().join("other");
    std::fs::create_dir(&other).unwrap();
    init_repo(&other);
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&repo);
    let sentinel = client.add_project(&other);

    client.send(watching(&project));
    client.send(Request::WatchRelease(WatchReleaseParams {
        project_id: project.id,
        worktree_task_id: None,
    }));
    for _ in 0..2 {
        client.response().1.into_result::<Value>().unwrap();
    }
    let watched = client.call(working_status(&sentinel));
    watched.into_result::<GitStatus>().unwrap();
    client.events.clear();
    // Written first: were its folder still watched, its event would come before the sentinel's.
    std::fs::write(repo.join("unseen.rs"), "").unwrap();
    std::thread::sleep(Duration::from_millis(200));
    std::fs::write(other.join("seen.rs"), "").unwrap();
    let of = |id: Ulid| move |e: &Event| matches!(e, Event::GitChanged(c) if c.project_id == id);
    client.wait_event_where(of(sentinel.id));
    let stale = client.events.iter().any(of(project.id));
    assert!(!stale, "{:?}", client.events);
    client.stop();
}

#[test]
fn a_release_sent_right_after_a_git_read_leaves_no_watch() {
    assert_release_leaves_no_watch(working_status);
}

#[test]
fn a_release_sent_right_after_a_file_search_leaves_no_watch() {
    assert_release_leaves_no_watch(|project| {
        Request::FsFind(FsFindParams {
            project_id: project.id,
            worktree_task_id: None,
            query: "a".into(),
            limit: 10,
        })
    });
}

#[test]
fn a_release_sent_right_after_a_doc_list_leaves_no_watch() {
    assert_release_leaves_no_watch(|project| {
        Request::DocList(DocListParams {
            project_id: project.id,
        })
    });
}

#[test]
fn git_reads_of_one_connection_run_four_at_a_time() {
    let env = Env::new();
    let repo = env.repo();
    init_repo(&repo);
    let started = env.dir.path().join("started");
    std::fs::create_dir(&started).unwrap();
    // A clean filter `git status` has to run for `a.txt`: it records itself, then waits.
    std::fs::write(
        env.dir.path().join("clean.sh"),
        ": > ../started/$$\ni=0\nwhile [ ! -f ../go ] && [ $i -lt 600 ]; do sleep 0.1; i=$((i+1)); done\nexec cat\n",
    )
    .unwrap();
    git(&repo, &["config", "filter.slow.clean", "sh ../clean.sh"]);
    std::fs::write(repo.join(".git/info/attributes"), "a.txt filter=slow\n").unwrap();
    // Same size, new time: only the content can tell whether it changed.
    std::fs::write(repo.join("a.txt"), "b\n").unwrap();
    std::fs::write(repo.join("new.txt"), "n\n").unwrap();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&repo);

    let running = || std::fs::read_dir(&started).unwrap().count();
    // Not a synchronization: these pauses give git the time to start all it is going to.
    let settle = || std::thread::sleep(Duration::from_secs(2));
    let mut reads = vec![client.send(working_status(&project))];
    wait_until("the filter did not run", || running() > 0);
    settle();
    // One read alone runs the filter this often.
    let per_read = running();
    reads.extend((0..5).map(|_| client.send(working_status(&project))));
    wait_until("four reads did not start", || running() >= 4 * per_read);
    settle();
    assert_eq!(running(), 4 * per_read);
    // A write does not wait for a free place among the reads.
    let stage = Request::GitStage(GitStageParams {
        project_id: project.id,
        worktree_task_id: None,
        repo: None,
        paths: vec!["new.txt".into()],
        hunk: None,
    });
    client.call(stage).into_result::<()>().unwrap();

    std::fs::write(env.dir.path().join("go"), "").unwrap();
    let mut answered: Vec<u64> = reads
        .iter()
        .map(|_| {
            let (id, outcome) = client.response();
            outcome.into_result::<GitStatus>().unwrap();
            id
        })
        .collect();
    answered.sort_unstable();
    assert_eq!(answered, reads);
    client.stop();
}

#[test]
fn a_checkout_sent_right_after_a_push_does_not_change_what_is_pushed() {
    let env = Env::new();
    let repo = waiting_commit(&env);
    let remote = add_origin(&env, &repo);
    let tree = git(&repo, &["rev-parse", "main^{tree}"]);
    let elsewhere = git(
        &repo,
        &["commit-tree", &tree, "-p", "main", "-m", "elsewhere"],
    );
    git(&repo, &["branch", "other", &elsewhere]);
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&repo);

    let commit = client.send(commit_two(&project));
    let push = client.send(push(&project));
    let checkout = client.send(Request::GitCheckout(GitCheckoutParams {
        project_id: project.id,
        worktree_task_id: None,
        repo: None,
        branch: "other".into(),
    }));
    let hooked = env.dir.path().join("hooked");
    wait_until("the hook did not start", || hooked.exists());
    std::fs::write(env.dir.path().join("go"), "").unwrap();
    let mut answered = BTreeSet::new();
    for _ in 0..3 {
        let (id, outcome) = client.response();
        outcome.into_result::<Value>().unwrap();
        answered.insert(id);
    }
    assert_eq!(answered, BTreeSet::from([commit, push, checkout]));
    assert_eq!(git(&repo, &["branch", "--show-current"]), "other");
    assert_eq!(git(&remote, &["log", "-1", "--format=%s", "main"]), "two");
    assert_eq!(
        git(&remote, &["branch", "--format=%(refname:short)"]),
        "main"
    );
    client.stop();
}

#[test]
fn marks_set_just_before_they_are_asked_for_are_in_the_answer() {
    let env = Env::new();
    let repo = waiting_commit(&env);
    for name in ["b.txt", "c.txt"] {
        std::fs::write(repo.join(name), "new\n").unwrap();
    }
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&repo);
    let mark = |path: &str| {
        Request::GitSetViewed(GitSetViewedParams {
            diff: GitDiffParams {
                project_id: project.id,
                worktree_task_id: None,
                repo: None,
                path: path.into(),
                mode: GitMode::Working,
                staged: false,
                commit: None,
                since: None,
            },
            viewed: true,
        })
    };

    // A commit held by its hook: the marks wait behind it, so the question cannot win by luck.
    client.send(commit_two(&project));
    client.send(mark("b.txt"));
    client.send(mark("c.txt"));
    let asked = client.send(Request::GitViewed(GitStatusParams {
        project_id: project.id,
        worktree_task_id: None,
        repo: None,
        mode: GitMode::Working,
        since: None,
    }));
    let hooked = env.dir.path().join("hooked");
    wait_until("the hook did not start", || hooked.exists());
    let go = env.dir.path().join("go");
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(1));
        std::fs::write(go, "").unwrap();
    });
    let viewed = loop {
        let (id, outcome) = client.response();
        if id == asked {
            break outcome.into_result::<Vec<ViewedFile>>().unwrap();
        }
    };
    let mut paths: Vec<&str> = viewed.iter().map(|file| file.path.as_str()).collect();
    paths.sort_unstable();
    assert_eq!(paths, ["b.txt", "c.txt"]);
    release.join().unwrap();
    client.stop();
}

#[test]
fn a_task_merge_waits_for_the_commit_sent_before_it() {
    let env = Env::new();
    let repo = waiting_commit(&env);
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&repo);

    client.send(commit_two(&project));
    // No such task: answered at once, unless it waits for the commit first.
    let merge = client.send(Request::TaskMerge(TaskConfirmParams {
        task_id: Ulid::new(),
        confirm: true,
    }));
    let hooked = env.dir.path().join("hooked");
    wait_until("the hook did not start", || hooked.exists());
    let go = env.dir.path().join("go");
    let release = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(1));
        std::fs::write(go, "").unwrap();
    });
    let (first, _) = client.response();
    // Either reply may be written first, but none before the commit is made.
    assert_eq!(
        git(&repo, &["log", "-1", "--format=%s"]),
        "two",
        "reply to {first} came early"
    );
    let (second, _) = client.response();
    assert!(first == merge || second == merge);
    release.join().unwrap();
    client.stop();
}

#[test]
fn a_released_project_lists_its_files_anew() {
    let env = Env::new();
    let repo = env.repo();
    init_repo(&repo);
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&repo);
    let found = |client: &mut Client| -> Vec<FsMatch> {
        let find = Request::FsFind(FsFindParams {
            project_id: project.id,
            worktree_task_id: None,
            query: "later".into(),
            limit: 10,
        });
        client.call(find).into_result().unwrap()
    };

    assert_eq!(found(&mut client), []);
    let release = Request::WatchRelease(WatchReleaseParams {
        project_id: project.id,
        worktree_task_id: None,
    });
    client.call(release).into_result::<()>().unwrap();
    // Unwatched now: nothing would tell the daemon about this file.
    std::fs::write(repo.join("later.rs"), "").unwrap();
    assert_eq!(found(&mut client).len(), 1);
    client.stop();
}

#[test]
fn a_connection_that_drops_during_a_commit_leaves_the_daemon_serving() {
    let env = Env::new();
    let repo = waiting_commit(&env);
    let (_daemon, mut first) = env.start();
    let project = first.add_project(&repo);
    first.send(commit_two(&project));
    let hooked = env.dir.path().join("hooked");
    wait_until("the hook did not start", || hooked.exists());
    drop(first);

    let mut second = Client::connect(&env.socket).unwrap();
    second.hello().unwrap();
    let status = second.call(working_status(&project));
    status.into_result::<GitStatus>().unwrap();
    // The job outlives its connection: the commit still lands.
    std::fs::write(env.dir.path().join("go"), "").unwrap();
    wait_until("no commit", || {
        git(&repo, &["log", "-1", "--format=%s"]) == "two"
    });
    second.stop();
}
