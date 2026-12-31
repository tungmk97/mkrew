//! Session states from the fake agent: hooks, screen, attachments, env, the file watcher.

use super::*;

#[test]
fn fake_agent_session_reaches_needs_input_and_is_killed() {
    let env = Env::new();
    env.write_fake_profile();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());

    let spawned: SessionSpawnResult = client.spawn(&project, "fake").into_result().unwrap();
    let id = spawned.session_id;
    // The prompt is only visible on the emulated screen: the PTY works end to end.
    let session = client.wait_state(id, SessionState::NeedsInput);
    assert_eq!((session.cols, session.rows), (80, 24));
    let event = client.wait_event_where(|e| {
        matches!(e, Event::SessionState(s) if s.session_id == id && s.state == SessionState::NeedsInput)
    });
    let Event::SessionState(event) = event else {
        unreachable!()
    };
    // Found by the screen pattern; the event and the stored row agree.
    assert_eq!(event.source, StateSource::Screen);
    assert_eq!(session.state_source, StateSource::Screen);
    assert_eq!(event.changed_at, session.state_changed_at);
    assert!(event.changed_at >= session.started_at);
    // Entering needs_input notifies (SPEC §8).
    let notice = env.wait_notification(id);
    assert_eq!(notice["project_id"], project.id.to_string());
    assert_eq!(notice["body"], "Needs input");
    let status: DaemonStatusResult = client.call(Request::DaemonStatus).into_result().unwrap();
    assert_eq!(status.sessions, 1);

    let kill = |session_id, force| Request::SessionKill(SessionKillParams { session_id, force });
    client.call(kill(id, true)).into_result::<()>().unwrap();
    let session = client.wait_state(id, SessionState::Exited);
    assert!(session.ended_at.is_some());
    client.wait_event(&Event::SessionExited(SessionExitedEvent {
        session_id: id,
        exit_code: session.exit_code,
    }));
    // Killing an exited session is fine; an unknown one is not found.
    client.call(kill(id, false)).into_result::<()>().unwrap();
    assert_eq!(
        error_code(client.call(kill(Ulid::new(), false))),
        ErrorCode::NotFound
    );

    let log = session_log(&env, id);
    assert!(log.contains("Do you want to proceed? (y/n)"), "{log}");
    client.stop();
}

/// A pasted image lands in the session's attachments dir; bad params are rejected
/// (SPEC §20B.5).
#[test]
fn attachments_are_saved_per_session_and_bad_ones_rejected() {
    let env = Env::new();
    env.write_fake_profile();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let spawned: SessionSpawnResult = client.spawn(&project, "fake").into_result().unwrap();
    let id = spawned.session_id;

    let image = vec![0x89, b'P', b'N', b'G', 0, 1, 2];
    let saved: AttachmentSaveResult = client
        .call(save_attachment(
            AttachmentOwner::Session(id),
            "png",
            image.clone(),
        ))
        .into_result()
        .unwrap();
    let path = PathBuf::from(&saved.path);
    let dir = env.data_dir().join("attachments").join(id.to_string());
    assert_eq!(path.parent().unwrap(), dir);
    assert_eq!(path.extension().unwrap(), "png");
    assert_eq!(std::fs::read(&path).unwrap(), image);

    let too_big = vec![0; 10 * 1024 * 1024 + 1];
    for request in [
        save_attachment(AttachmentOwner::Session(id), "exe", vec![1]),
        save_attachment(AttachmentOwner::Session(id), "png", Vec::new()),
        save_attachment(AttachmentOwner::Session(id), "png", too_big),
    ] {
        assert_eq!(error_code(client.call(request)), ErrorCode::InvalidRequest);
    }
    assert_eq!(
        error_code(client.call(save_attachment(
            AttachmentOwner::Session(Ulid::new()),
            "png",
            vec![1]
        ))),
        ErrorCode::NotFound
    );
    assert_eq!(dir.read_dir().unwrap().count(), 1);
    client.stop();
}

/// A project image (New task dialog) lands under `attachments/projects/<project_id>/`; an
/// unknown project is `not_found`, a session id is not a project id (SPEC §20B.5, ADR 0095).
#[test]
fn attachments_are_saved_per_project_and_unknown_projects_rejected() {
    let env = Env::new();
    env.write_fake_profile();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());

    let image = vec![0x89, b'P', b'N', b'G', 3];
    let saved: AttachmentSaveResult = client
        .call(save_attachment(
            AttachmentOwner::Project(project.id),
            "webp",
            image.clone(),
        ))
        .into_result()
        .unwrap();
    let path = PathBuf::from(&saved.path);
    let dir = env
        .data_dir()
        .join("attachments")
        .join("projects")
        .join(project.id.to_string());
    assert_eq!(path.parent().unwrap(), dir);
    assert_eq!(path.extension().unwrap(), "webp");
    assert_eq!(std::fs::read(&path).unwrap(), image);

    assert_eq!(
        error_code(client.call(save_attachment(
            AttachmentOwner::Project(Ulid::new()),
            "png",
            vec![1]
        ))),
        ErrorCode::NotFound
    );
    let spawned: SessionSpawnResult = client.spawn(&project, "fake").into_result().unwrap();
    assert_eq!(
        error_code(client.call(save_attachment(
            AttachmentOwner::Project(spawned.session_id),
            "png",
            vec![1]
        ))),
        ErrorCode::NotFound
    );
    assert_eq!(
        error_code(client.call(save_attachment(
            AttachmentOwner::Project(project.id),
            "exe",
            vec![1]
        ))),
        ErrorCode::InvalidRequest
    );
    assert_eq!(dir.read_dir().unwrap().count(), 1);
    client.stop();
}

#[test]
fn hook_reports_drive_the_state_of_live_sessions_only() {
    let env = Env::new();
    env.write_fake_profile();
    // The fake profile with hooks enabled.
    let path = env
        .dir
        .path()
        .join("config")
        .join("agents")
        .join("fake.toml");
    let fake = std::fs::read_to_string(&path).unwrap();
    let hooked = fake.replace("mode = \"screen\"", "mode = \"hook+screen\"");
    assert_ne!(hooked, fake);
    env.write_profile("hooked", &hooked);
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let spawned: SessionSpawnResult = client.spawn(&project, "hooked").into_result().unwrap();
    let id = spawned.session_id;
    let started = client.session(id);
    // The fake agent's first output may already have moved the state on the screen (a loaded
    // machine); until then the daemon's own start state holds.
    match started.state_source {
        StateSource::Daemon => assert_eq!(started.state_changed_at, started.started_at),
        StateSource::Screen => {}
        other => panic!("unexpected state source before any hook: {other:?}"),
    }

    // Only a live session may report, and only for a known agent.
    let unknown = client.hook(Ulid::new(), "fake", "busy", Value::Null);
    assert_eq!(error_code(unknown), ErrorCode::NotFound);
    let unknown_agent = client.hook(id, "gemini", "busy", Value::Null);
    assert_eq!(error_code(unknown_agent), ErrorCode::InvalidRequest);

    // needs_input first: the fake agent's first output may already have made it `working`.
    let native = json!({"session_id": "native-1"});
    client
        .hook(id, "fake", "needs_input", native)
        .into_result::<()>()
        .unwrap();
    let session = client.wait_state(id, SessionState::NeedsInput);
    assert_eq!(session.state_source, StateSource::Hook);
    assert_eq!(session.native_session_id.as_deref(), Some("native-1"));
    client.wait_event_where(|e| {
        matches!(e, Event::SessionState(s)
            if s.session_id == id && s.state == SessionState::NeedsInput
                && s.source == StateSource::Hook && s.changed_at == session.state_changed_at)
    });
    client
        .hook(id, "fake", "busy", Value::Null)
        .into_result::<()>()
        .unwrap();
    let session = client.wait_state(id, SessionState::Working);
    assert_eq!(session.state_source, StateSource::Hook);
    // A known agent's unknown event changes nothing.
    client
        .hook(id, "fake", "thinking", Value::Null)
        .into_result::<()>()
        .unwrap();
    client
        .hook(id, "fake", "done", Value::Null)
        .into_result::<()>()
        .unwrap();
    let session = client.wait_state(id, SessionState::Done);
    assert_eq!(session.state_source, StateSource::Hook);
    // Hook events take priority: the fake agent's own (y/n) prompt does not override `done`.
    std::thread::sleep(Duration::from_millis(1_500));
    assert_eq!(client.session(id).state, SessionState::Done);

    // The raw reports are not stored.
    let events = live_store(&env).session_events(id, "hook").unwrap();
    assert!(events.is_empty(), "{events:?}");

    // Exited sessions are rejected; the exit itself comes from the daemon.
    let kill = Request::SessionKill(SessionKillParams {
        session_id: id,
        force: true,
    });
    client.call(kill).into_result::<()>().unwrap();
    let session = client.wait_state(id, SessionState::Exited);
    assert_eq!(session.state_source, StateSource::Daemon);
    assert_eq!(session.native_session_id.as_deref(), Some("native-1"));
    let late = client.hook(id, "fake", "busy", Value::Null);
    assert_eq!(error_code(late), ErrorCode::InvalidState);
    client.stop();
}

/// omp reports the answer to its question itself, so a dialog that keeps redrawing (a ticking
/// elapsed time) must not end `needs_input` once the 10 s hook window is over.
#[test]
fn an_omp_question_needs_input_until_omp_reports_the_answer() {
    let env = Env::new();
    let scenario = env.dir.path().join("asking.toml");
    std::fs::write(
        &scenario,
        "[[step]]\naction = \"spinner\"\ntext = \"Waiting\"\nms = 60000\n",
    )
    .unwrap();
    env.write_fake_profile_as(
        "asking",
        &format!("['--scenario', '{}']", scenario.display()),
    );
    let path = env.dir.path().join("config/agents/asking.toml");
    let screen = std::fs::read_to_string(&path).unwrap();
    let hooked = screen.replace("mode = \"screen\"", "mode = \"hook+screen\"");
    assert_ne!(hooked, screen);
    env.write_profile("asking", &hooked);
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let spawned: SessionSpawnResult = client.spawn(&project, "asking").into_result().unwrap();
    let id = spawned.session_id;
    client.wait_state(id, SessionState::Working);

    client
        .hook(id, "omp", "needs_input", Value::Null)
        .into_result::<()>()
        .unwrap();
    let asked = client.wait_state(id, SessionState::NeedsInput);
    // Neither a resize nor the redraws around it end the wait.
    client.call(resize(id, 100)).into_result::<()>().unwrap();
    std::thread::sleep(Duration::from_secs(12));
    let waiting = client.session(id);
    assert_eq!(waiting.state, SessionState::NeedsInput);
    assert_eq!(waiting.state_changed_at, asked.state_changed_at);

    client
        .hook(id, "omp", "busy", Value::Null)
        .into_result::<()>()
        .unwrap();
    let session = client.wait_state(id, SessionState::Working);
    assert_eq!(session.state_source, StateSource::Hook);
    client.stop();
}

/// ADR 0015: what a TUI redraws after `session.resize` is not work, a prompt drawn then is
/// still seen, and output after the settle window is work again.
#[test]
fn a_redraw_after_a_resize_is_not_work() {
    let env = Env::new();
    let scenario = env.dir.path().join("resized.toml");
    // Each `ask` waits for the test's Enter; what follows it is the "redraw".
    let steps = [
        "action = \"ask\"\ntext = \"ready>\"",
        "action = \"print\"\ntext = \"redrawn\"",
        "action = \"ask\"\ntext = \">\"",
        "action = \"print\"\ntext = \"more work\"",
        "action = \"ask\"\ntext = \">\"",
        "action = \"ask\"",
        "action = \"print\"\ntext = \"answered 1\"",
        "action = \"print\"\ntext = \"answered 2\"",
        "action = \"print\"\ntext = \"answered 3\"",
        "action = \"print\"\ntext = \"answered 4\"",
        "action = \"print\"\ntext = \"answered 5\"",
        "action = \"ask\"\ntext = \">\"",
    ];
    std::fs::write(
        &scenario,
        steps.map(|s| format!("[[step]]\n{s}\n")).concat(),
    )
    .unwrap();
    env.write_fake_profile_as(
        "resized",
        &format!("['--scenario', '{}']", scenario.display()),
    );
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let spawned: SessionSpawnResult = client.spawn(&project, "resized").into_result().unwrap();
    let id = spawned.session_id;
    let idle = client.wait_state(id, SessionState::Idle);

    redraw_while_resizing(&mut client, id, "redrawn");
    // Past the window (500 ms) the screen has been classified, and it did not count.
    std::thread::sleep(Duration::from_secs(1));
    let after = client.session(id);
    assert_eq!(
        (after.state, after.state_changed_at),
        (SessionState::Idle, idle.state_changed_at)
    );

    // The same kind of output is work now.
    client.input(id, b"\r").into_result::<()>().unwrap();
    client.wait_event_where(|e| {
        matches!(e, Event::SessionState(s) if s.session_id == id
            && s.state == SessionState::Working && s.changed_at > idle.state_changed_at)
    });
    client.wait_state(id, SessionState::Idle);

    redraw_while_resizing(&mut client, id, "Do you want to proceed?");
    client.wait_state(id, SessionState::NeedsInput);

    // Answered inside a window, the prompt scrolled out of the last rows: the wait is over.
    redraw_while_resizing(&mut client, id, "answered 5");
    client.wait_state(id, SessionState::Idle);
    client.stop();
}

/// Enter right after a resize, then more resizes (a divider drag) until `wanted` is on the
/// screen: the output lands inside the settle window however slow the machine is.
fn redraw_while_resizing(client: &mut Client, id: Ulid, wanted: &str) {
    let deadline = Instant::now() + TIMEOUT;
    let mut cols = 100;
    let mut entered = false;
    loop {
        cols = if cols == 100 { 90 } else { 100 };
        client.call(resize(id, cols)).into_result::<()>().unwrap();
        if !entered {
            client.input(id, b"\r").into_result::<()>().unwrap();
            entered = true;
        }
        let screen: SessionReadResult = client.call(read(id, 24)).into_result().unwrap();
        if screen.lines.iter().any(|line| line.contains(wanted)) {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "no {wanted:?} in {:?}",
            screen.lines
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn resize(session_id: Ulid, cols: u16) -> Request {
    Request::SessionResize(SessionResizeParams {
        session_id,
        cols,
        rows: 24,
    })
}

/// A redraw can move an old prompt line past the cursor: only the settled screen is read.
#[test]
fn an_old_prompt_passing_by_in_a_redraw_is_not_a_question() {
    let env = Env::new();
    let mut steps = vec![
        "action = \"ask\"\ntext = \"ready>\"".to_owned(),
        "action = \"print\"\ntext = \"Do you want to proceed? (y/n)\"".to_owned(),
        "action = \"sleep\"\nms = 100".to_owned(),
    ];
    steps.extend((1..=5).map(|n| format!("action = \"print\"\ntext = \"history {n}\"")));
    steps.push("action = \"ask\"\ntext = \">\"".to_owned());
    let (_daemon, mut client, id) = spawn_scenario(&env, &steps);
    let idle = client.wait_state(id, SessionState::Idle);

    redraw_while_resizing(&mut client, id, "history 5");
    std::thread::sleep(Duration::from_secs(1));
    let after = client.session(id);
    assert_eq!(
        (after.state, after.state_changed_at),
        (SessionState::Idle, idle.state_changed_at)
    );
    client.stop();
}

/// A wait that a hook reported (a Copilot approval, a Claude question) has no prompt the
/// patterns know: the redraw of a resize must not end it, also after the 10 s hook window.
#[test]
fn a_resize_redraw_keeps_a_needs_input_that_a_hook_set() {
    let env = Env::new();
    let scenario = env.dir.path().join("hooked.toml");
    std::fs::write(
        &scenario,
        "[[step]]\naction = \"ask\"\ntext = \"ready>\"\n\
         [[step]]\naction = \"print\"\ntext = \"redrawn\"\n\
         [[step]]\naction = \"ask\"\ntext = \">\"\n",
    )
    .unwrap();
    env.write_fake_profile_as(
        "hooked",
        &format!("['--scenario', '{}']", scenario.display()),
    );
    let path = env.dir.path().join("config/agents/hooked.toml");
    let screen = std::fs::read_to_string(&path).unwrap();
    let hooked = screen.replace("mode = \"screen\"", "mode = \"hook+screen\"");
    assert_ne!(hooked, screen);
    env.write_profile("hooked", &hooked);
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let spawned: SessionSpawnResult = client.spawn(&project, "hooked").into_result().unwrap();
    let id = spawned.session_id;
    client.wait_state(id, SessionState::Idle);

    client
        .hook(id, "fake", "needs_input", Value::Null)
        .into_result::<()>()
        .unwrap();
    let asked = client.wait_state(id, SessionState::NeedsInput);
    // The hook window is fixed at 10 s; after it the screen is read again.
    std::thread::sleep(Duration::from_secs(11));
    redraw_while_resizing(&mut client, id, "redrawn");
    std::thread::sleep(Duration::from_secs(1));
    let after = client.session(id);
    assert_eq!(
        (after.state, after.state_changed_at),
        (SessionState::NeedsInput, asked.state_changed_at)
    );
    client.stop();
}

/// The redraw of a resize is not the agent's reaction to a delivered text: the next queued
/// one waits.
#[test]
fn a_resize_after_a_delivery_does_not_release_the_next_send() {
    let env = Env::new();
    let steps = [
        "action = \"ask\"\ntext = \"ready>\"",
        "action = \"print\"\ntext = \"got it\"",
        "action = \"ask\"\ntext = \">\"",
        "action = \"ask\"\ntext = \">\"",
    ]
    .map(str::to_owned);
    let (_daemon, mut client, id) = spawn_scenario(&env, &steps);
    let idle = client.wait_state(id, SessionState::Idle);

    // Pipelined, so the resize reaches the session before the echo of "one".
    client.send(send(id, "one"));
    client.send(resize(id, 100));
    let two = client.send(send(id, "two"));
    loop {
        let (answered, outcome) = client.response();
        if answered == two {
            assert!(outcome.into_result::<SessionSendResult>().unwrap().queued);
            break;
        }
    }
    // The queue is announced empty after "one" left, then with "two", then empty again.
    let empty = |e: &Event| matches!(e, Event::SessionQueue(q) if q.items.is_empty());
    let deadline = Instant::now() + TIMEOUT;
    let delivered = loop {
        let held = client.events.iter().position(
            |e| matches!(e, Event::SessionQueue(q) if q.items.iter().any(|i| i.text == "two")),
        );
        if let Some(at) = held
            && let Some(n) = client.events[at..].iter().position(empty)
        {
            break at + n;
        }
        assert!(Instant::now() < deadline, "\"two\" never delivered");
        std::thread::sleep(Duration::from_millis(20));
        client.call(Request::DaemonStatus);
    };
    // It was delivered only after the agent worked and rested.
    let states: Vec<SessionState> = client.events[..delivered]
        .iter()
        .filter_map(|e| match e {
            Event::SessionState(s) if s.changed_at > idle.state_changed_at => Some(s.state),
            _ => None,
        })
        .collect();
    assert_eq!(states, [SessionState::Working, SessionState::Idle]);
    client.stop();
}

/// A session of the fake agent running `steps` (each the body of one `[[step]]`).
fn spawn_scenario(env: &Env, steps: &[String]) -> (Daemon, Client, Ulid) {
    let scenario = env.dir.path().join("steps.toml");
    let text: String = steps.iter().map(|s| format!("[[step]]\n{s}\n")).collect();
    std::fs::write(&scenario, text).unwrap();
    env.write_fake_profile_as(
        "steps",
        &format!("['--scenario', '{}']", scenario.display()),
    );
    let (daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let spawned: SessionSpawnResult = client.spawn(&project, "steps").into_result().unwrap();
    (daemon, client, spawned.session_id)
}

#[test]
fn screen_only_profiles_ignore_hooks_but_take_the_native_id() {
    let env = Env::new();
    env.write_fake_profile();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let spawned: SessionSpawnResult = client.spawn(&project, "fake").into_result().unwrap();
    let id = spawned.session_id;
    client
        .hook(id, "fake", "done", json!({"session_id": "n"}))
        .into_result::<()>()
        .unwrap();
    // The screen still decides: the fake agent's prompt makes it needs_input, not done.
    let session = client.wait_state(id, SessionState::NeedsInput);
    assert_eq!(session.state_source, StateSource::Screen);
    assert_eq!(session.native_session_id.as_deref(), Some("n"));
    client.stop();
}

/// The M3 e2e: every state transition, as `session.state` events, for a screen-mode agent,
/// a hooked agent and an omp-like agent, all running at once in one daemon.
#[test]
fn fake_agents_go_through_every_state_transition() {
    use SessionState::*;
    use StateSource::{Daemon as D, Hook as H, Screen as S};

    let env = Env::new();
    // `mk` next to the fake agent: its `hook` steps run `mk hook fake <event>`.
    built_bin("mk");
    // Quiet gaps far beyond each profile's `idle_after`, so a stalled daemon still sees Idle.
    let omp_scenario = env.dir.path().join("omp-scenario.toml");
    std::fs::write(&omp_scenario, OMP_SCENARIO).unwrap();
    for (name, scenario) in [("screen", SCREEN_SCENARIO), ("hooks", HOOK_SCENARIO)] {
        let path = env.dir.path().join(format!("{name}.toml"));
        std::fs::write(&path, scenario).unwrap();
        env.write_fake_profile_as(name, &format!("['--scenario', '{}']", path.display()));
    }
    let profiles = env.dir.path().join("config").join("agents");
    // Agent start-up under a loaded test run (and a first `mk hook` run that the virus scanner
    // holds up for seconds) must not look like a quiet (idle) period.
    let idle_after = |text: String, ms: &str| {
        let changed = text.replace("idle_after_ms = 1000", &format!("idle_after_ms = {ms}"));
        assert_ne!(changed, text);
        changed
    };
    let screen = std::fs::read_to_string(profiles.join("screen.toml")).unwrap();
    // 6 s: a starved agent process (seen at 2 s under parallel test runs) between two spinner
    // frames must not read as quiet; the scenario's final quiet gap is 20 s.
    env.write_profile("screen", &idle_after(screen, "6000"));
    // Idle only shows after the 10 s hook window anyway, so a long quiet period costs nothing;
    // 15 s outlasts a first `mk hook` run held up for seconds (the scenario's busy gap is 30 s).
    let hooks = std::fs::read_to_string(profiles.join("hooks.toml")).unwrap();
    let hooks = idle_after(hooks, "15000").replace("mode = \"screen\"", "mode = \"hook+screen\"");
    assert!(hooks.contains("hook+screen"), "{hooks}");
    env.write_profile("hooks", &hooks);
    // The shipped omp profile, running a copy of the fake agent's `omp` scenario with longer
    // quiet gaps; its 3 s `idle_after` is raised like the others (a stalled agent or a late
    // ConPTY flush must not read as quiet).
    let omp = include_str!("../../../../agents/omp.toml")
        .replace(
            "command = \"omp\"",
            &format!(
                "command = '{}'\nargs = ['--scenario', '{}']",
                built_bin("mkrew-fakeagent").display(),
                omp_scenario.display()
            ),
        )
        .replace("idle_after_ms = 3000", "idle_after_ms = 6000");
    assert!(
        omp.contains("--scenario") && omp.contains("idle_after_ms = 6000"),
        "{omp}"
    );
    env.write_profile("omp", &omp);

    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let ids: Vec<Ulid> = ["screen", "hooks", "omp"]
        .iter()
        .map(|profile| {
            let spawned: SessionSpawnResult =
                client.spawn(&project, profile).into_result().unwrap();
            spawned.session_id
        })
        .collect();
    // Sessions are created `starting` (no event); `client.events` holds every change since
    // the spawn, so the first recorded event is the transition out of `starting`.
    let mut states = record_states(&mut client, &ids);
    // ponytail: on Windows the PTY reader can deliver ConPTY's last output before the wait
    // thread reports the exit, which reads as one screen `working` right before `exited`
    // (seen on CI only). Drop that blip; every earlier transition is still checked exactly.
    for list in states.values_mut() {
        let n = list.len();
        if n >= 2 && list[n - 2] == (Working, S) && list[n - 1] == (Exited, D) {
            list.remove(n - 2);
        }
    }

    // Screen mode never reports done: only a hook can say a turn finished.
    assert_eq!(
        states[&ids[0]],
        [
            (Working, S),
            (NeedsInput, S),
            (Working, S),
            (Idle, S),
            (Exited, D)
        ]
    );
    assert_eq!(
        states[&ids[1]],
        [
            (Working, S),
            (NeedsInput, H),
            (Working, H),
            (Idle, S),
            (Done, H),
            (Exited, D)
        ]
    );
    // omp: spinner redraws are working, each quiet gap is idle; no patterns, no hooks.
    assert_eq!(
        states[&ids[2]],
        [
            (Working, S),
            (Idle, S),
            (Working, S),
            (Idle, S),
            (Exited, D)
        ]
    );
    for id in &ids {
        assert_eq!(client.session(*id).exit_code, Some(0));
    }
    client.stop();
}

/// Hooks inside the pane run the daemon's own `mk` (SPEC §6, ADR 0059).
#[test]
fn session_env_names_the_daemons_mk() {
    let env = Env::new();
    let script = if cfg!(windows) {
        "command = 'cmd.exe'\nargs = ['/c', 'echo', 'mk=[%MKREW_MK%]']"
    } else {
        "command = 'sh'\nargs = ['-c', 'echo \"mk=[$MKREW_MK]\"']"
    };
    env.write_profile("probe", &format!("name = \"Probe\"\n{script}\n"));
    let mk = env.data_dir().join("bin").join("mk.exe");
    let (_daemon, mut client) = env.start_with(&[(mkrew_daemon::ENV_MK_EXE, mk.as_path())]);
    let project = client.add_project(&env.repo());
    let spawned: SessionSpawnResult = client.spawn(&project, "probe").into_result().unwrap();
    client.wait_state(spawned.session_id, SessionState::Exited);
    let log = session_log(&env, spawned.session_id);
    assert!(log.contains(&format!("mk=[{}]", mk.display())), "{log}");
    client.stop();
}

#[test]
fn session_env_cwd_and_exit_code_reach_the_store() {
    let env = Env::new();
    let script = if cfg!(windows) {
        "command = 'cmd.exe'\nargs = ['/c', 'echo', 'id=%MKREW_SESSION_ID%', 'term=%TERM%', '&', 'cd', '&', 'exit', '3']"
    } else {
        "command = 'sh'\nargs = ['-c', 'echo id=$MKREW_SESSION_ID term=$TERM; pwd; exit 3']"
    };
    env.write_profile("probe", &format!("name = \"Probe\"\n{script}\n"));
    let (_daemon, mut client) = env.start();
    let repo = env.repo();
    let project = client.add_project(&repo);

    let spawned: SessionSpawnResult = client.spawn(&project, "probe").into_result().unwrap();
    let id = spawned.session_id;
    let session = client.wait_state(id, SessionState::Exited);
    assert_eq!(session.exit_code, Some(3));

    let log = session_log(&env, id);
    assert!(log.contains(&format!("id={id}")), "{log}");
    assert!(log.contains("term=xterm-256color"), "{log}");
    let repo_name = repo.file_name().unwrap().to_string_lossy().into_owned();
    assert!(log.contains(&repo_name), "cwd missing: {log}");
    client.stop();
}

#[test]
fn file_watcher_records_changed_files_of_live_sessions_except_ignored_ones() {
    let env = Env::new();
    let repo = env.repo();
    std::fs::write(repo.join(".gitignore"), "*.log\n").unwrap();
    for dir in ["src", "target", "node_modules"] {
        std::fs::create_dir_all(repo.join(dir)).unwrap();
    }
    // Ignored writes first: once `src/lib.rs` is recorded, their batch has been handled too.
    let scenario = env.dir.path().join("writer.toml");
    let mut steps = String::new();
    for path in ["target/a.o", "node_modules/b.js", "debug.log", "src/lib.rs"] {
        steps +=
            &format!("[[step]]\naction = \"write_file\"\npath = \"{path}\"\ncontent = \"x\"\n\n");
    }
    std::fs::write(&scenario, steps + "[[step]]\naction = \"ask\"\n").unwrap();
    env.write_fake_profile_as(
        "writer",
        &format!("['--scenario', '{}']", scenario.display()),
    );
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&repo);
    let spawned: SessionSpawnResult = client.spawn(&project, "writer").into_result().unwrap();
    let id = spawned.session_id;
    client.wait_state(id, SessionState::NeedsInput);

    let deadline = Instant::now() + Duration::from_secs(10);
    while !changed_files(&env, id).contains("src/lib.rs") {
        assert!(Instant::now() < deadline, "src/lib.rs never recorded");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(
        changed_files(&env, id),
        BTreeSet::from(["src/lib.rs".to_owned()])
    );
    client.stop();
}

/// One watcher batch is one `files_changed` row, however many sessions are live, and
/// `doc.list` still names the changed Markdown file (ADR 0060).
#[test]
fn one_batch_is_stored_once_for_all_live_sessions() {
    let env = Env::new();
    let repo = env.repo();
    std::fs::create_dir_all(repo.join("docs")).unwrap();
    let writer = env.dir.path().join("writer.toml");
    std::fs::write(
        &writer,
        "[[step]]\naction = \"write_file\"\npath = \"docs/plan.md\"\ncontent = \"# Plan\"\n\n\
         [[step]]\naction = \"ask\"\n",
    )
    .unwrap();
    let idle = env.dir.path().join("idle.toml");
    std::fs::write(&idle, "[[step]]\naction = \"ask\"\n").unwrap();
    env.write_fake_profile_as("writer", &format!("['--scenario', '{}']", writer.display()));
    env.write_fake_profile_as("idle", &format!("['--scenario', '{}']", idle.display()));
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&repo);
    for profile in ["idle", "idle"] {
        let spawned: SessionSpawnResult = client.spawn(&project, profile).into_result().unwrap();
        client.wait_state(spawned.session_id, SessionState::NeedsInput);
    }
    let spawned: SessionSpawnResult = client.spawn(&project, "writer").into_result().unwrap();
    client.wait_state(spawned.session_id, SessionState::NeedsInput);

    let rows = || {
        live_store(&env)
            .project_session_events(project.id, "files_changed", 0)
            .unwrap()
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    while !rows()
        .iter()
        .any(|(_, e)| e.payload["paths"].to_string().contains("docs/plan.md"))
    {
        assert!(Instant::now() < deadline, "docs/plan.md never recorded");
        std::thread::sleep(Duration::from_millis(50));
    }
    let rows = rows();
    let mut times: Vec<i64> = rows.iter().map(|(_, e)| e.at).collect();
    times.dedup();
    assert_eq!(
        times.len(),
        rows.len(),
        "a batch was stored more than once: {rows:?}"
    );

    let docs = doc_list(&mut client, &project);
    let plan = docs
        .iter()
        .find(|d| d.file_path == "docs/plan.md")
        .expect("plan listed");
    assert!(
        plan.last_session_id.is_some() && plan.last_changed_at.is_some(),
        "{plan:?}"
    );
    client.stop();
}
