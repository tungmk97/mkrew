use serde_json::json;
use ulid::Ulid;

use crate::*;

fn sid() -> Ulid {
    Ulid::from_parts(1_700_000_000_000, 7)
}

fn round_trip(message: &Message) -> serde_json::Value {
    let value = serde_json::to_value(message).unwrap();
    let back: Message = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(&back, message);
    value
}

fn check(request: Request, method: &str, params: serde_json::Value) {
    let value = round_trip(&Message::Request { id: 1, request });
    assert_eq!(value["method"], method);
    assert_eq!(value["params"], params);
}

#[test]
fn when_has_the_spec_wire_shape() {
    assert_eq!(
        serde_json::to_value(When::Once(5)).unwrap(),
        json!({"once": 5})
    );
    assert_eq!(
        serde_json::to_value(When::Cron("0 9 * * 1-5".into())).unwrap(),
        json!({"cron": "0 9 * * 1-5"})
    );
}

#[test]
fn every_schedule_request_round_trips_with_its_method_name() {
    let id = sid();
    check(
        Request::ScheduleList(ScheduleListParams {
            project_id: Some(id),
        }),
        "schedule.list",
        json!({"project_id": id}),
    );
    check(
        Request::ScheduleCreate(ScheduleCreateParams {
            project_id: id,
            name: "triage".into(),
            action: ScheduleAction::Agent,
            agent_profile: None,
            prompt: "triage".into(),
            command: String::new(),
            target: ScheduleTarget::Task,
            worktree: true,
            when: When::Cron("0 9 * * 1-5".into()),
            grace_min: 60,
            enabled: true,
        }),
        "schedule.create",
        json!({"project_id": id, "name": "triage", "action": "agent", "agent_profile": null,
               "prompt": "triage", "command": "", "target": "task", "worktree": true,
               "when": {"cron": "0 9 * * 1-5"}, "grace_min": 60, "enabled": true}),
    );
    check(
        Request::ScheduleUpdate(ScheduleUpdateParams {
            id,
            enabled: Some(false),
            ..Default::default()
        }),
        "schedule.update",
        json!({"id": id, "enabled": false}),
    );
    check(
        Request::ScheduleDelete(ScheduleRef { id }),
        "schedule.delete",
        json!({"id": id}),
    );
    check(
        Request::ScheduleRunNow(ScheduleRef { id }),
        "schedule.run_now",
        json!({"id": id}),
    );
    check(
        Request::ScheduleRuns(ScheduleRunsParams { id, limit: 10 }),
        "schedule.runs",
        json!({"id": id, "limit": 10}),
    );
}

#[test]
fn create_defaults_fill_missing_fields() {
    let params: ScheduleCreateParams = serde_json::from_value(json!({
        "project_id": sid(), "name": "n", "prompt": "p", "when": {"once": 9}
    }))
    .unwrap();
    assert_eq!(params.action, ScheduleAction::Agent);
    assert_eq!(params.target, ScheduleTarget::Session);
    assert_eq!(params.grace_min, DEFAULT_GRACE_MIN);
    assert!(params.enabled);
    let runs: ScheduleRunsParams = serde_json::from_value(json!({"id": sid()})).unwrap();
    assert_eq!(runs.limit, DEFAULT_RUNS_LIMIT);
}

#[test]
fn update_tells_a_missing_agent_from_null() {
    let id = sid();
    let parse = |v| serde_json::from_value::<ScheduleUpdateParams>(v).unwrap();
    assert_eq!(parse(json!({"id": id})).agent_profile, None);
    assert_eq!(
        parse(json!({"id": id, "agent_profile": null})).agent_profile,
        Some(None)
    );
    assert_eq!(
        parse(json!({"id": id, "agent_profile": "omp"})).agent_profile,
        Some(Some("omp".into()))
    );
    let clear = ScheduleUpdateParams {
        id,
        agent_profile: Some(None),
        ..Default::default()
    };
    assert_eq!(
        serde_json::to_value(&clear).unwrap(),
        json!({"id": id, "agent_profile": null})
    );
}

#[test]
fn schedule_changed_event_round_trips() {
    let value = round_trip(&Message::Event(Event::ScheduleChanged(
        ScheduleChangedEvent { project_id: sid() },
    )));
    assert_eq!(value["event"], "schedule.changed");
    assert_eq!(value["data"], json!({"project_id": sid()}));
}

#[test]
fn run_status_uses_snake_case() {
    assert_eq!(
        serde_json::to_value(RunStatus::SkippedBusy).unwrap(),
        json!("skipped_busy")
    );
}
