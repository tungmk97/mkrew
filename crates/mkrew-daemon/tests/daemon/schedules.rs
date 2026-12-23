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
