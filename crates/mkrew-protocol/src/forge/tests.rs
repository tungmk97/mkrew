use super::*;
use crate::message::{Event, Message, Request};

fn pr() -> PrRef {
    PrRef {
        account_id: Ulid::from_parts(1_700_000_000_000, 1),
        path: "acme/shop".into(),
        number: 12,
    }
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
fn requests_have_their_wire_names_and_are_forge_requests() {
    let all = [
        ("forge.accounts", Request::ForgeAccounts),
        ("forge.review", Request::ForgeReview(pr())),
        (
            "forge.submit",
            Request::ForgeSubmit(ForgeSubmitParams {
                at: RepoRef {
                    project_id: Ulid::from_parts(1, 2),
                    repo: String::new(),
                },
                pr: pr(),
                head: "abc".into(),
                other_drafts: 0,
            }),
        ),
        ("forge.unlock", Request::ForgeUnlock(pr())),
        (
            "forge.viewing",
            Request::ForgeViewing(ForgeViewingParams { pr: Some(pr()) }),
        ),
        (
            "forge.comment",
            Request::ForgeComment(ForgeCommentParams {
                at: RepoRef {
                    project_id: Ulid::from_parts(1, 2),
                    repo: String::new(),
                },
                pr: pr(),
                head: "abc".into(),
                body: "x".into(),
                anchor: None,
            }),
        ),
        (
            "forge.merge",
            Request::ForgeMerge(ForgeMergeParams {
                pr: pr(),
                head: "abc".into(),
                method: MergeMethod::Squash,
                delete_branch: true,
            }),
        ),
    ];
    for (name, request) in all {
        assert!(request.is_forge(), "{name}");
        assert_eq!(wire(request)["method"], name);
    }
    assert!(!Request::DaemonStatus.is_forge());
}

#[test]
fn the_token_never_shows_in_debug() {
    let request = Request::ForgeConnect(ForgeConnectParams {
        kind: ForgeKind::Gitlab,
        base_url: "https://git.example.com".into(),
        token: Some(Secret("glpat-abc".into())),
        gh_login: None,
    });
    assert!(!format!("{request:?}").contains("glpat-abc"));
}

#[test]
fn a_line_knows_its_side() {
    let removed = LineRef {
        old: Some(4),
        new: None,
    };
    let same = LineRef {
        old: Some(4),
        new: Some(6),
    };
    assert_eq!(removed.side(), DiffSide::Old);
    assert_eq!(same.side(), DiffSide::New);
    assert_eq!((removed.number(), same.number()), (4, 6));
}

#[test]
fn a_change_event_round_trips() {
    let event = Event::ForgeChanged(ForgeChangedEvent {
        account_id: pr().account_id,
        pr: Some(pr()),
    });
    assert!(event.is_forge());
    let value = serde_json::to_value(Message::Event(event.clone())).unwrap();
    assert_eq!(value["event"], "forge.changed");
    assert_eq!(
        serde_json::from_value::<Message>(value).unwrap(),
        Message::Event(event)
    );
}
