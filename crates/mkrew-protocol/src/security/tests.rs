use serde_json::json;

use super::*;
use crate::{Event, Message, Request};

#[test]
fn requests_have_their_names_and_stay_off_the_phone_page() {
    let id = Ulid::from_parts(1_700_000_000_000, 7);
    let target = SecurityTarget {
        project_id: id,
        task_id: None,
    };
    let ignore = FindingIgnoreParams {
        id,
        task_id: Some(id),
        reason: "dev only".into(),
    };
    for (request, method) in [
        (Request::SecurityStatus, "security.status"),
        (Request::SecurityInstall, "security.install"),
        (Request::SecurityCancelInstall, "security.cancel_install"),
        (
            Request::SecurityScan(ScanParams {
                target,
                categories: vec![Category::Injection, Category::Secrets],
            }),
            "security.scan",
        ),
        (Request::SecurityCancel(target), "security.cancel"),
        (Request::SecurityList(target), "security.list"),
        (
            Request::SecurityGet(FindingRef { id, task_id: None }),
            "security.get",
        ),
        (Request::SecurityIgnore(ignore), "security.ignore"),
        (
            Request::SecurityReopen(FindingRef { id, task_id: None }),
            "security.reopen",
        ),
        (
            Request::SecurityFixCheck(FixCheckParams {
                project_id: id,
                finding_ids: vec![id],
            }),
            "security.fix_check",
        ),
        (
            Request::SecurityFix(FixParams {
                project_id: id,
                finding_ids: vec![id],
                agent_profile: None,
                worktree: true,
                allow_secrets: false,
            }),
            "security.fix",
        ),
    ] {
        assert!(request.is_security(), "{method}");
        let message = Message::Request { id: 1, request };
        let value = serde_json::to_value(&message).unwrap();
        assert_eq!(value["method"], method);
        assert_eq!(serde_json::from_value::<Message>(value).unwrap(), message);
    }
    assert!(!Request::DaemonStatus.is_security());
    let event = Event::SecurityChanged(SecurityChangedEvent {
        project_id: Some(id),
    });
    let value = serde_json::to_value(Message::Event(event)).unwrap();
    assert_eq!(value["event"], "security.changed");
}

#[test]
fn every_category_or_none_stands_for_all() {
    use Category::{Dependencies, Secrets, Xss};
    assert_eq!(
        Category::normal(vec![Secrets, Xss, Secrets]),
        [Xss, Secrets]
    );
    assert!(Category::normal(Category::ALL.to_vec()).is_empty());
    assert!(Category::ALL.iter().all(|c| c.is_in(&[])));
    assert!(!Xss.is_in(&[Secrets]));
    assert!(Scanner::Opengrep.is_for(&[]));
    assert!(Scanner::Opengrep.is_for(&[Dependencies, Xss]));
    assert!(!Scanner::Gitleaks.is_for(&[Dependencies, Xss]));
}

#[test]
fn a_finding_says_its_kind_in_the_detail() {
    let detail = Detail::Secret { rule: "aws".into() };
    let value = serde_json::to_value(&detail).unwrap();
    assert_eq!(value, json!({"kind": "secret", "rule": "aws"}));
}
