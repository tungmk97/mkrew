use super::*;
use crate::message::{Event, Message, Request};
use serde_json::json;

fn id(n: u128) -> Ulid {
    Ulid::from_parts(1_700_000_000_000, n)
}

fn wire(request: Request) -> serde_json::Value {
    let message = Message::Request { id: 7, request };
    let value = serde_json::to_value(&message).unwrap();
    assert_eq!(
        serde_json::from_value::<Message>(value.clone()).unwrap(),
        message
    );
    value
}

#[test]
fn requests_have_their_wire_names_and_are_meeting_requests() {
    let glossary = Glossary {
        description: "Payments".into(),
        terms: vec![Term {
            source: "rollback".into(),
            target: None,
        }],
    };
    let all = [
        (
            "meeting.list",
            Request::MeetingList(MeetingListParams {
                project_id: id(1),
                query: None,
            }),
        ),
        ("meeting.get", Request::MeetingGet(MeetingRef { id: id(2) })),
        ("meeting.status", Request::MeetingStatus),
        ("meeting.devices", Request::MeetingDevices),
        (
            "meeting.probe",
            Request::MeetingProbe(MeetingProbeParams::default()),
        ),
        (
            "meeting.set_key",
            Request::MeetingSetKey(MeetingSetKeyParams {
                key: Secret("k".into()),
            }),
        ),
        ("meeting.test_key", Request::MeetingTestKey),
        (
            "meeting.start",
            Request::MeetingStart(MeetingStartParams {
                project_id: id(1),
                title: "Weekly".into(),
                output: String::new(),
                input: String::new(),
                translate: true,
                record: true,
            }),
        ),
        (
            "meeting.set",
            Request::MeetingSet(MeetingSetParams::default()),
        ),
        ("meeting.stop", Request::MeetingStop),
        (
            "meeting.update_info",
            Request::MeetingUpdateInfo(MeetingInfoParams {
                id: id(2),
                title: None,
                notes: Some("n".into()),
            }),
        ),
        (
            "meeting.remove",
            Request::MeetingRemove(MeetingRef { id: id(2) }),
        ),
        (
            "meeting.summarize",
            Request::MeetingSummarize(MeetingRef { id: id(2) }),
        ),
        (
            "glossary.get",
            Request::GlossaryGet(GlossaryRef { project_id: id(1) }),
        ),
        (
            "glossary.save",
            Request::GlossarySave(GlossarySaveParams {
                project_id: id(1),
                glossary,
            }),
        ),
    ];
    for (name, request) in all {
        assert!(request.is_meeting(), "{name}");
        assert_eq!(wire(request)["method"], name);
    }
    assert!(!Request::DaemonStatus.is_meeting());
}

#[test]
fn the_key_never_shows_in_debug() {
    let request = Request::MeetingSetKey(MeetingSetKeyParams {
        key: Secret("abc123".into()),
    });
    assert!(!format!("{request:?}").contains("abc123"));
}

#[test]
fn an_update_event_keeps_its_segments() {
    let event = Event::MeetingUpdate(MeetingUpdate {
        id: id(2),
        rev: 3,
        segments: vec![Segment {
            seq: 0,
            kind: SegmentKind::Speech,
            source: MeetingSource::Client,
            speaker: Some("1".into()),
            start_ms: 0,
            end_ms: 900,
            text: "Hello".into(),
            translation: Some("Xin chao".into()),
        }],
        pending: vec![PendingText {
            source: MeetingSource::Me,
            speaker: None,
            text: "And".into(),
            start_ms: 1_000,
            row: None,
        }],
    });
    assert!(event.is_meeting());
    let value = serde_json::to_value(Message::Event(event.clone())).unwrap();
    assert_eq!(value["event"], "meeting.update");
    assert_eq!(value["data"]["segments"][0]["source"], json!("client"));
    assert_eq!(
        serde_json::from_value::<Message>(value).unwrap(),
        Message::Event(event)
    );
}

#[test]
fn every_meeting_event_has_its_wire_name() {
    let update = MeetingUpdate {
        id: id(2),
        rev: 1,
        segments: Vec::new(),
        pending: Vec::new(),
    };
    let level = MeetingLevel {
        client: 0.5,
        me: 0.0,
    };
    let all = [
        ("meeting.update", Event::MeetingUpdate(update)),
        (
            "meeting.status",
            Event::MeetingStatus(MeetingStatus::default()),
        ),
        ("meeting.level", Event::MeetingLevel(level)),
        (
            "meeting.summary",
            Event::MeetingSummary(MeetingSummaryEvent {
                id: id(2),
                state: SummaryState::Done("## Summary".into()),
            }),
        ),
    ];
    for (name, event) in all {
        assert!(event.is_meeting(), "{name}");
        let value = serde_json::to_value(Message::Event(event)).unwrap();
        assert_eq!(value["event"], name);
    }
}
