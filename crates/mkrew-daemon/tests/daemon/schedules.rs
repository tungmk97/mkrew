use super::*;

/// 2100-01-01: always in the future for these tests.
const FAR: i64 = 4_102_444_800_000;

fn create(project: &Project, name: &str, when: When) -> ScheduleCreateParams {
    ScheduleCreateParams {
        project_id: project.id,
        name: name.into(),
        action: ScheduleAction::Agent,
        agent_profile: Some("fake".into()),
        prompt: "scheduled hello".into(),
        command: String::new(),
        target: ScheduleTarget::Session,
        worktree: false,
        when,
        grace_min: 60,
        enabled: true,
    }
}

fn update(id: Ulid) -> ScheduleUpdateParams {
    ScheduleUpdateParams {
        id,
        ..Default::default()
    }
}

#[test]
fn schedules_are_created_listed_updated_and_deleted_with_events() {
    let env = Env::new();
    env.write_fake_profile();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let made: Schedule = client
        .call(Request::ScheduleCreate(create(
            &project,
            "nightly",
            When::Cron("0 2 * * *".into()),
        )))
        .into_result()
        .unwrap();
    client.wait_event(&Event::ScheduleChanged(ScheduleChangedEvent {
        project_id: project.id,
    }));
    assert!(made.next_run_at.is_some());
    let listed: Vec<Schedule> = client
        .call(Request::ScheduleList(ScheduleListParams {
            project_id: Some(project.id),
        }))
        .into_result()
        .unwrap();
    assert_eq!(listed, vec![made.clone()]);
    let runs: Vec<ScheduleRun> = client
        .call(Request::ScheduleRuns(ScheduleRunsParams {
            id: made.id,
            limit: 20,
        }))
        .into_result()
        .unwrap();
    assert!(runs.is_empty());
    let changed = Event::ScheduleChanged(ScheduleChangedEvent {
        project_id: project.id,
    });

    client.events.clear();
    let off: Schedule = client
        .call(Request::ScheduleUpdate(ScheduleUpdateParams {
            enabled: Some(false),
            ..update(made.id)
        }))
        .into_result()
        .unwrap();
    assert_eq!((off.enabled, off.next_run_at), (false, None));
    client.wait_event(&changed);
    client.events.clear();
    let cleared: Schedule = client
        .call(Request::ScheduleUpdate(ScheduleUpdateParams {
            agent_profile: Some(None),
            ..update(made.id)
        }))
        .into_result()
        .unwrap();
    assert_eq!(cleared.agent_profile, None);
    client.wait_event(&changed);

    client.events.clear();
    client
        .call(Request::ScheduleDelete(ScheduleRef { id: made.id }))
        .into_result::<()>()
        .unwrap();
    client.wait_event(&changed);
    assert_eq!(
        error_code(client.call(Request::ScheduleDelete(ScheduleRef { id: made.id }))),
        ErrorCode::NotFound
    );
    client.stop();
}

#[test]
fn invalid_schedules_are_refused_with_a_reason() {
    let env = Env::new();
    env.write_fake_profile();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    for params in [
        create(&project, "past", When::Once(1)),
        create(&project, "six", When::Cron("0 0 9 * * *".into())),
        create(&project, " ", When::Once(FAR)),
    ] {
        assert_eq!(
            error_code(client.call(Request::ScheduleCreate(params))),
            ErrorCode::InvalidRequest
        );
    }
    let ghost = ScheduleCreateParams {
        agent_profile: Some("no-such-agent".into()),
        ..create(&project, "ghost", When::Once(FAR))
    };
    assert!(
        client
            .call(Request::ScheduleCreate(ghost))
            .into_result::<Schedule>()
            .is_err()
    );
    client.stop();
}

#[test]
fn a_schedule_whose_profile_file_is_gone_can_still_be_disabled() {
    let env = Env::new();
    env.write_fake_profile();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let made: Schedule = client
        .call(Request::ScheduleCreate(create(
            &project,
            "orphan",
            When::Once(FAR),
        )))
        .into_result()
        .unwrap();
    std::fs::remove_file(env.dir.path().join("config/agents/fake.toml")).unwrap();
    let off: Schedule = client
        .call(Request::ScheduleUpdate(ScheduleUpdateParams {
            enabled: Some(false),
            ..update(made.id)
        }))
        .into_result()
        .unwrap();
    assert!(!off.enabled);
    client.stop();
}

#[test]
fn a_disabled_once_schedule_in_the_past_cannot_be_enabled() {
    let env = Env::new();
    env.write_fake_profile();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let made: Schedule = client
        .call(Request::ScheduleCreate(ScheduleCreateParams {
            enabled: false,
            ..create(&project, "done", When::Once(1))
        }))
        .into_result()
        .unwrap();
    let on = ScheduleUpdateParams {
        enabled: Some(true),
        ..update(made.id)
    };
    assert_eq!(
        error_code(client.call(Request::ScheduleUpdate(on))),
        ErrorCode::InvalidRequest
    );
    client.stop();
}

#[test]
fn a_new_time_enables_a_finished_once_schedule_and_a_past_time_is_refused() {
    let env = Env::new();
    env.write_fake_profile();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let made: Schedule = client
        .call(Request::ScheduleCreate(create(
            &project,
            "once",
            When::Once(FAR),
        )))
        .into_result()
        .unwrap();
    let off: Schedule = client
        .call(Request::ScheduleUpdate(ScheduleUpdateParams {
            enabled: Some(false),
            ..update(made.id)
        }))
        .into_result()
        .unwrap();
    assert!(!off.enabled);
    let again: Schedule = client
        .call(Request::ScheduleUpdate(ScheduleUpdateParams {
            when: Some(When::Once(FAR + 60_000)),
            ..update(made.id)
        }))
        .into_result()
        .unwrap();
    assert!(again.enabled);
    assert_eq!(again.next_run_at, Some(FAR + 60_000));
    let past = ScheduleUpdateParams {
        when: Some(When::Once(1)),
        ..update(made.id)
    };
    assert_eq!(
        error_code(client.call(Request::ScheduleUpdate(past))),
        ErrorCode::InvalidRequest
    );
    client.stop();
}

fn now() -> i64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    i64::try_from(since.unwrap().as_millis()).unwrap()
}

fn runs(client: &mut Client, id: Ulid) -> Vec<ScheduleRun> {
    client
        .call(Request::ScheduleRuns(ScheduleRunsParams { id, limit: 50 }))
        .into_result()
        .unwrap()
}

/// The newest run matching `pred`, waiting up to `secs`.
fn wait_run(
    client: &mut Client,
    id: Ulid,
    secs: u64,
    pred: impl Fn(&ScheduleRun) -> bool,
) -> ScheduleRun {
    let deadline = Instant::now() + Duration::from_secs(secs);
    loop {
        if let Some(run) = runs(client, id).into_iter().find(|r| pred(r)) {
            return run;
        }
        assert!(Instant::now() < deadline, "no matching run of {id}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn run_now(client: &mut Client, id: Ulid) -> ScheduleRun {
    client
        .call(Request::ScheduleRunNow(ScheduleRef { id }))
        .into_result()
        .unwrap()
}

#[test]
fn a_once_schedule_spawns_the_agent_in_the_scheduled_tab_with_its_prompt() {
    let env = Env::new();
    env.write_fake_profile_with_prompt("fake-type", "type");
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let params = ScheduleCreateParams {
        agent_profile: Some("fake-type".into()),
        ..create(&project, "hello", When::Once(now() + 1_500))
    };
    let made: Schedule = client
        .call(Request::ScheduleCreate(params))
        .into_result()
        .unwrap();
    let run = wait_run(&mut client, made.id, 20, |_| true);
    assert_eq!(run.status, RunStatus::Started, "{:?}", run.error);
    let session_id = run.session_id.unwrap();
    let tabs = list_tabs(&mut client, &project);
    let tab = tabs
        .iter()
        .find(|t| t.title == "Scheduled")
        .expect("Scheduled tab");
    assert!(tab.layout.to_string().contains(&session_id.to_string()));
    assert_eq!(
        client.session(session_id).title.as_deref(),
        Some("⏰ hello")
    );
    // The typed prompt answers the fake's question, so the run ends on its own. Read from the log:
    // output frames start at an attach, which can come after the prompt.
    client.wait_state(session_id, SessionState::Exited);
    let log = session_log(&env, session_id);
    assert!(log.contains("scheduled hello"), "{log}");
    let after: Vec<Schedule> = client
        .call(Request::ScheduleList(ScheduleListParams {
            project_id: Some(project.id),
        }))
        .into_result()
        .unwrap();
    assert_eq!((after[0].enabled, after[0].next_run_at), (false, None));
    assert_eq!(after[0].last_run.as_ref().map(|r| r.id), Some(run.id));
    client.stop();
}

#[test]
fn a_run_due_while_stopped_fires_once_inside_grace_and_is_missed_past_it() {
    let env = Env::new();
    env.write_fake_profile();
    let (mut daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let inside: Schedule = client
        .call(Request::ScheduleCreate(create(
            &project,
            "inside",
            When::Once(now() + 5_000),
        )))
        .into_result()
        .unwrap();
    let late_params = ScheduleCreateParams {
        grace_min: 0,
        ..create(&project, "late", When::Once(now() + 5_000))
    };
    let late: Schedule = client
        .call(Request::ScheduleCreate(late_params))
        .into_result()
        .unwrap();
    client.stop();
    daemon.wait_exit();
    std::thread::sleep(Duration::from_millis(6_500));
    let (_daemon, mut client) = env.start();
    let fired = wait_run(&mut client, inside.id, 20, |_| true);
    assert_eq!(fired.status, RunStatus::Started, "{:?}", fired.error);
    assert_eq!(
        wait_run(&mut client, late.id, 20, |_| true).status,
        RunStatus::Missed
    );
    std::thread::sleep(Duration::from_millis(1_500));
    assert_eq!(runs(&mut client, inside.id).len(), 1, "fired twice");
    client.stop();
}

#[test]
fn run_now_ignores_busy_but_the_timer_skips_while_the_last_run_works() {
    let env = Env::new();
    env.write_fake_profile();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let made: Schedule = client
        .call(Request::ScheduleCreate(create(
            &project,
            "busy",
            When::Cron("* * * * *".into()),
        )))
        .into_result()
        .unwrap();
    let first = run_now(&mut client, made.id);
    assert!(first.manual);
    // The default scenario stops at its question, so the session stays busy.
    client.wait_state(first.session_id.unwrap(), SessionState::NeedsInput);
    let second = run_now(&mut client, made.id);
    assert_eq!(second.status, RunStatus::Started);
    let timed = wait_run(&mut client, made.id, 70, |r| !r.manual && r.at >= second.at);
    assert_eq!(timed.status, RunStatus::SkippedBusy);
    client.stop();
}

#[test]
fn task_target_creates_a_card_and_runs_it_in_a_worktree() {
    let env = Env::new();
    env.write_fake_profile();
    init_repo(&env.repo());
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let params = ScheduleCreateParams {
        target: ScheduleTarget::Task,
        worktree: true,
        ..create(&project, "card", When::Once(FAR))
    };
    let made: Schedule = client
        .call(Request::ScheduleCreate(params))
        .into_result()
        .unwrap();
    let run = run_now(&mut client, made.id);
    assert_eq!(run.status, RunStatus::Started, "{:?}", run.error);
    let task = list_tasks(&mut client, &project)
        .into_iter()
        .find(|t| Some(t.id) == run.task_id)
        .unwrap();
    assert!(task.title.starts_with("card · "));
    assert!(task.worktree);
    client.stop();
}

#[test]
fn a_command_schedule_types_into_a_shell_pane() {
    let env = Env::new();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let params = ScheduleCreateParams {
        action: ScheduleAction::Command,
        agent_profile: None,
        command: shell_line("echo sched-ok", "echo sched-ok"),
        ..create(&project, "echo", When::Once(FAR))
    };
    let made: Schedule = client
        .call(Request::ScheduleCreate(params))
        .into_result()
        .unwrap();
    let run = run_now(&mut client, made.id);
    assert_eq!(run.status, RunStatus::Started, "{:?}", run.error);
    let session_id = run.session_id.unwrap();
    client.attach(session_id);
    client.wait_output(session_id, "sched-ok");
    // The next run takes the quiet shell's pane but must not end it: a silent command also
    // reads as idle.
    client.wait_state(session_id, SessionState::Idle);
    let next = run_now(&mut client, made.id);
    assert_eq!(next.status, RunStatus::Started, "{:?}", next.error);
    let tabs = list_tabs(&mut client, &project);
    assert!(
        tabs.iter()
            .all(|t| !t.layout.to_string().contains(&session_id.to_string()))
    );
    // A kill would take a moment to show.
    std::thread::sleep(Duration::from_secs(1));
    assert_ne!(client.session(session_id).state, SessionState::Exited);
    client.stop();
}

#[test]
fn a_missing_default_agent_records_a_failed_run() {
    let env = Env::new();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let params = ScheduleCreateParams {
        agent_profile: None,
        ..create(&project, "nobody", When::Once(now() + 1_000))
    };
    let made: Schedule = client
        .call(Request::ScheduleCreate(params))
        .into_result()
        .unwrap();
    let run = wait_run(&mut client, made.id, 20, |_| true);
    assert_eq!(run.status, RunStatus::Failed);
    assert!(run.error.unwrap().contains("default agent"));
    // The notice is written just after the run row.
    let deadline = Instant::now() + TIMEOUT;
    while !std::fs::read_to_string(env.notifications())
        .unwrap_or_default()
        .contains("⏰ nobody")
    {
        assert!(Instant::now() < deadline, "no failure notice");
        std::thread::sleep(Duration::from_millis(50));
    }
    client.stop();
}

#[test]
fn an_archived_workspace_does_not_fire() {
    let env = Env::new();
    env.write_fake_profile();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let made: Schedule = client
        .call(Request::ScheduleCreate(create(
            &project,
            "quiet",
            When::Once(now() + 5_000),
        )))
        .into_result()
        .unwrap();
    client
        .call(Request::ProjectArchive(ProjectRef {
            project_id: project.id,
        }))
        .into_result::<Project>()
        .unwrap();
    std::thread::sleep(Duration::from_millis(6_500));
    assert!(runs(&mut client, made.id).is_empty());
    let refused = client.call(Request::ScheduleRunNow(ScheduleRef { id: made.id }));
    assert_eq!(error_code(refused), ErrorCode::InvalidState);
    client.stop();
}
