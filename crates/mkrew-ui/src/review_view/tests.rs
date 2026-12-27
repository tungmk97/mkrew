use mkrew_protocol::agent_review::{Answer, Evidence, Hit, NotMeasured, SessionInfo};

use super::*;

fn project(name: &str) -> Scope {
    Scope::Project(format!("C:/{name}"))
}

fn finding(group: Group, scope: Scope) -> Finding {
    Finding {
        group,
        scope,
        count: 7,
        suspects: 0,
        narrow: 0,
        evidence: Vec::new(),
        files: Vec::new(),
    }
}

fn item_of(group: Group, scope: Scope) -> Item {
    Item {
        group,
        scope: scope.clone(),
        finding: Some(finding(group, scope)),
        state: State::Open,
        applied_at: None,
        answer: None,
        assessing: false,
        error: None,
        comparison: None,
    }
}

fn answer(change: &str) -> Answer {
    Answer {
        verdict: Verdict::Real,
        reason: "why".into(),
        target: Some("AGENTS.md".into()),
        change: change.into(),
    }
}

fn info(name: &str) -> ProjectInfo {
    ProjectInfo {
        folder: format!("C:/{name}"),
        name: name.into(),
        project_id: Some(Ulid::nil()),
        excerpts: false,
        verify: vec!["sh verify.sh".into()],
        narrow: 0,
    }
}

fn overview(items: Vec<Item>) -> Overview {
    Overview {
        scan: Some(ScanInfo {
            at: 0,
            days: 30,
            files: 9,
            read: 9,
            unreadable: 0,
        }),
        sessions_read: 9,
        items,
        projects: vec![info("a"), info("b")],
        ..Overview::default()
    }
}

/// A pane that has read `items`.
fn review(items: Vec<Item>) -> Review {
    let mut review = Review::default();
    assert!(review.start_read());
    assert!(!review.loaded(Ok(overview(items))));
    review
}

fn preview(prompt: &str) -> Preview {
    Preview {
        prompt: prompt.into(),
        excerpts: Vec::new(),
        withheld: false,
    }
}

const HIDDEN: Group = Group::HiddenFailures;

#[test]
fn rows_group_the_items() {
    let review = review(vec![
        item_of(HIDDEN, project("a")),
        item_of(HIDDEN, Scope::All),
        item_of(Group::HeavyFiles, project("b")),
    ]);
    assert_eq!(
        review.rows(),
        [
            Row::Heading(HIDDEN),
            Row::Item((HIDDEN, project("a"))),
            Row::Item((HIDDEN, Scope::All)),
            Row::Heading(Group::HeavyFiles),
            Row::Item((Group::HeavyFiles, project("b"))),
        ]
    );
    assert_eq!(review.scope_name(&Scope::All), "All projects");
    assert_eq!(review.scope_name(&project("a")), "a");
    assert_eq!(
        review.scope_name(&Scope::Project("D:/x/gone".into())),
        "gone"
    );
}

#[test]
fn the_selection_follows_its_finding() {
    let (a, b) = (
        item_of(HIDDEN, project("a")),
        item_of(Group::HeavyFiles, project("b")),
    );
    let mut review = review(vec![a.clone(), b.clone()]);
    assert_eq!(review.item(), Some(&a), "the first one");
    review.step(true);
    assert_eq!(review.item(), Some(&b));
    review.step(true);
    assert_eq!(review.item(), Some(&b), "the end holds");

    // Another one comes before it.
    review.loaded(Ok(overview(vec![
        item_of(HIDDEN, Scope::All),
        a.clone(),
        b.clone(),
    ])));
    assert_eq!(review.item(), Some(&b));
    review.loaded(Ok(overview(vec![a.clone()])));
    assert_eq!(review.item(), Some(&a));
    review.loaded(Ok(overview(Vec::new())));
    assert_eq!(review.item(), None);
    review.step(true);
}

#[test]
fn the_filter_hides_other_projects() {
    let b = item_of(Group::HeavyFiles, project("b"));
    let mut review = review(vec![
        item_of(HIDDEN, project("a")),
        item_of(HIDDEN, Scope::All),
        b.clone(),
    ]);
    review.set_filter(Some("C:/b".into()));
    assert_eq!(review.rows().len(), 2);
    assert_eq!(review.item(), Some(&b));
    review.set_filter(Some("C:/none".into()));
    assert_eq!(
        review.shows(),
        Shows::Nothing("No findings in none.".into())
    );
    review.set_filter(None);
    assert_eq!(review.rows().len(), 5);
}

#[test]
fn an_old_preview_is_dropped() {
    let mut review = review(vec![
        item_of(HIDDEN, project("a")),
        item_of(Group::HeavyFiles, project("a")),
    ]);
    let (first, params) = review.open_assess().unwrap();
    assert_eq!((params.group, params.skip.len()), (HIDDEN, 0));
    assert_eq!(review.assess_params("fake"), None, "not read yet");
    let (second, params) = review.toggle_excerpt("one").unwrap();
    assert_eq!(params.skip, ["one"]);
    review.previewed(first, Ok(preview("old")));
    assert_eq!(review.assess_params("fake"), None);
    review.previewed(second, Ok(preview("new")));
    assert_eq!(review.assess_params("fake").unwrap().prompt, "new");
    let (third, params) = review.toggle_excerpt("one").unwrap();
    assert!(params.skip.is_empty(), "taken back");
    assert_eq!(review.assess_params("fake"), None, "asked again");
    review.previewed(third, Err("no".into()));
    assert_eq!(review.assess_params("fake"), None);

    // Another finding: the page closes and its answer finds nothing.
    let (fourth, _) = review.toggle_excerpt("one").unwrap();
    review.select((Group::HeavyFiles, project("a")));
    assert_eq!(review.page, Page::Finding);
    review.previewed(fourth, Ok(preview("late")));
    assert_eq!(review.assess_params("fake"), None);
}

#[test]
fn a_new_connection_forgets_the_prompt() {
    let mut review = review(vec![item_of(HIDDEN, project("a"))]);
    let (serial, _) = review.open_assess().unwrap();
    review.previewed(serial, Ok(preview("x")));
    review.changed(&ChangedEvent {
        running: Some(Progress { done: 1, total: 2 }),
        error: None,
    });
    review.reconnect();
    assert_eq!((review.page, review.running), (Page::Finding, None));
    assert_eq!(review.assess_params("fake"), None);
    assert!(
        review.item().is_some(),
        "the list stays until it is read again"
    );
    assert!(
        review.start_read(),
        "a read of the old connection does not count"
    );
}

#[test]
fn an_event_reads_again_when_an_item_or_the_scan_ended() {
    let mut review = review(Vec::new());
    let event = |done| ChangedEvent {
        running: Some(Progress { done, total: 9 }),
        error: None,
    };
    assert!(!review.changed(&event(1)));
    assert!(!review.changed(&event(2)));
    // The same progress again: an item changed while the scan goes on.
    assert!(review.changed(&event(2)));
    assert!(review.can().cancel && !review.can().scan);
    let failed = ChangedEvent {
        running: None,
        error: Some("disk".into()),
    };
    assert!(review.changed(&failed));
    assert_eq!(review.scan_error.as_deref(), Some("disk"));
    assert!(!review.changed(&event(0)));
    assert_eq!(review.scan_error, None);

    // Two changes during one read make one more read.
    assert!(review.start_read());
    assert!(!review.start_read());
    assert!(review.loaded(Ok(overview(Vec::new()))));
    assert!(!review.loaded(Ok(overview(Vec::new()))));
}

#[test]
fn actions_follow_the_state() {
    let can = |item: Item| review(vec![item]).can();
    let open = can(item_of(HIDDEN, project("a")));
    assert!(open.scan && open.assess && open.dismiss);
    assert!(!open.apply && !open.copy && !open.applied && !open.reopen && !open.delete);

    let mut reading = item_of(HIDDEN, project("a"));
    reading.assessing = true;
    assert!(!can(reading).assess);

    let mut suggested = item_of(HIDDEN, project("a"));
    suggested.state = State::Suggested;
    suggested.answer = Some(answer("+x"));
    let ready = can(suggested.clone());
    assert!(ready.apply && ready.copy && ready.applied && ready.delete && ready.assess);

    // A folder that is no workspace: no session can open there.
    let mut elsewhere = suggested.clone();
    elsewhere.scope = Scope::Project("D:/x".into());
    let elsewhere = can(elsewhere);
    assert!(!elsewhere.apply && elsewhere.copy && elsewhere.applied);

    let mut habit = suggested.clone();
    habit.group = Group::RepeatedReview;
    let habit = can(habit);
    assert!(!habit.apply && habit.copy);

    let mut empty = suggested.clone();
    empty.answer = Some(answer(" "));
    let empty = can(empty);
    assert!(!empty.apply && !empty.copy && empty.delete);

    let mut applied = suggested.clone();
    applied.state = State::Applied;
    let applied = can(applied);
    assert!(applied.reopen && applied.copy);
    assert!(!applied.apply && !applied.assess && !applied.applied && !applied.dismiss);

    let mut gone = suggested;
    gone.finding = None;
    let gone = can(gone);
    assert!(!gone.assess && gone.apply && gone.applied);
}

#[test]
fn copying_sets_the_date_only_while_the_finding_is_open() {
    let mut item = item_of(Group::RepeatedReview, project("a"));
    item.answer = Some(Answer {
        target: None,
        ..answer("- [ ] one")
    });
    item.state = State::Suggested;
    assert_eq!(
        review(vec![item.clone()]).copied(),
        Some(("- [ ] one".into(), true))
    );
    for state in [State::Applied, State::Dismissed] {
        item.state = state;
        assert_eq!(
            review(vec![item.clone()]).copied(),
            Some(("- [ ] one".into(), false))
        );
    }
    // A change of a file is not made by copying it.
    let mut item = item_of(HIDDEN, project("a"));
    item.answer = Some(answer("+x"));
    assert_eq!(
        review(vec![item]).copied(),
        Some(("File: AGENTS.md\n\n+x".into(), false))
    );
}

#[test]
fn evidence_names_turns_once() {
    let hit = |turn, at| Hit { turn, at: Some(at) };
    let mut item = item_of(HIDDEN, project("a"));
    item.finding.as_mut().unwrap().evidence = vec![
        Evidence {
            session: "old".into(),
            agent: Some("Scout".into()),
            suspects: 0,
            hits: vec![hit(0, 5), hit(0, 4)],
        },
        Evidence {
            session: "new".into(),
            agent: None,
            suspects: 1,
            hits: vec![hit(9, 9), hit(2, 3), hit(2, 2)],
        },
    ];
    let mut overview = overview(vec![item]);
    let session = |id: &str, end| SessionInfo {
        id: id.into(),
        project: "C:/a".into(),
        start: None,
        end: Some(end),
        session_id: (id == "new").then(Ulid::nil),
    };
    overview.sessions = vec![session("old", 1), session("new", 2)];
    let mut review = Review::default();
    review.loaded(Ok(overview));
    let rows = review.evidence();
    assert_eq!(rows.len(), 2);
    let new = &rows[0];
    assert_eq!(
        (new.session.as_str(), new.known),
        ("new", Some(Ulid::nil()))
    );
    let turn = |n, suspect, at| Turn {
        n,
        suspect,
        at: Some(at),
    };
    assert_eq!(new.turns, [turn(2, false, 2), turn(9, true, 9)]);
    assert_eq!(new.short_name(), "Session new");
    assert_eq!(new.reference(9), "session new, turn 9");
    let old = &rows[1];
    assert_eq!((old.turns.len(), old.agent.as_deref()), (1, Some("Scout")));
    assert_eq!(turn_label(0), "Start");
    assert_eq!(old.reference(0), "session old, agent Scout");
}

#[test]
fn every_state_has_its_sentence() {
    let mut review = Review::default();
    assert_eq!(review.shows(), Shows::Loading);
    review.loaded(Err("no daemon".into()));
    assert_eq!(review.shows(), Shows::Failed("no daemon".into()));
    review.loaded(Ok(Overview::default()));
    assert_eq!(review.shows(), Shows::NeverScanned);
    review.running = Some(Progress { done: 0, total: 0 });
    assert_eq!(review.shows(), Shows::FirstScan);
    assert_eq!(
        progress_text(Progress { done: 0, total: 0 }),
        "Looking for sessions…"
    );
    assert_eq!(
        progress_text(Progress { done: 3, total: 9 }),
        "Reading 3 of 9 files"
    );
    review.running = None;

    let mut none = overview(Vec::new());
    none.folders = vec!["C:/t".into()];
    review.loaded(Ok(none.clone()));
    assert_eq!(
        review.shows(),
        Shows::Nothing("No findings in 9 sessions.".into())
    );
    none.scan.as_mut().unwrap().files = 0;
    review.loaded(Ok(none));
    assert_eq!(review.shows(), Shows::NoTranscripts(vec!["C:/t".into()]));
    // A list that was read stays when a later read fails.
    review.loaded(Ok(overview(vec![item_of(HIDDEN, Scope::All)])));
    review.loaded(Err("away".into()));
    assert_eq!(review.shows(), Shows::List);
}

#[test]
fn the_comparison_says_no_cause() {
    let comparison = |trend, after| Comparison {
        before_sessions: 6,
        after_sessions: 2,
        before: 3.25,
        after,
        trend,
    };
    assert_eq!(
        comparison_text(&comparison(Trend::NotEnough, 1.0)),
        (
            "Not enough data yet",
            "Needs 5 sessions on each side: 6 before, 2 after.".to_owned()
        )
    );
    assert_eq!(
        comparison_text(&comparison(Trend::Lower, 1.0)),
        ("Lower", "3.2 before, 1.0 after.".to_owned())
    );
    let (word, text) = comparison_text(&comparison(Trend::Higher, 20_480.4));
    assert_eq!(
        (word, text.as_str()),
        ("Higher", "3.2 before, 20480 after.")
    );
}

#[test]
fn verify_commands_are_lines() {
    let mut review = review(Vec::new());
    review.edit_project("C:/a");
    assert_eq!(review.project_params(), None, "nothing changed");
    let draft = review.draft.as_mut().unwrap();
    assert_eq!(draft.verify.text(), "sh verify.sh");
    let text = "  cargo test \n\n sh verify.sh\n";
    draft.verify.input_mut().replace_all(text, text.len());
    draft.excerpts = true;
    let params = review.project_params().unwrap();
    assert_eq!(params.folder, "C:/a");
    assert!(params.excerpts);
    assert_eq!(params.verify, ["cargo test", "sh verify.sh"]);
    assert!(review.needs_scan(&params), "the old facts are gone");
    let only_excerpts = SetProjectParams {
        verify: vec!["sh verify.sh".into()],
        ..params
    };
    assert!(!review.needs_scan(&only_excerpts));
    review.edit_project("C:/unknown");
    assert_eq!(review.draft, None);
}

#[test]
fn the_projects_page_stays_while_the_findings_change() {
    let mut review = review(vec![item_of(HIDDEN, project("a"))]);
    review.open_projects();
    review.edit_project("C:/a");
    let draft = review.draft.clone();
    assert!(draft.is_some());
    // New verify commands take the project's findings away until the scan is done.
    review.loaded(Ok(overview(vec![item_of(HIDDEN, project("b"))])));
    assert_eq!((review.page, &review.draft), (Page::Projects, &draft));
    review.reconnect();
    assert_eq!((review.page, &review.draft), (Page::Projects, &draft));
    // A prompt is about its finding.
    review.close_page();
    review.open_assess();
    review.loaded(Ok(overview(vec![item_of(HIDDEN, project("a"))])));
    assert_eq!((review.page, &review.assess), (Page::Finding, &None));
}

#[test]
fn an_older_overview_does_not_turn_the_progress_back() {
    let progress = |done| Some(Progress { done, total: 9 });
    let event = |done| ChangedEvent {
        running: progress(done),
        error: None,
    };
    let mut review = Review::default();
    review.start_read();
    review.changed(&event(2));
    let mut old = overview(Vec::new());
    old.running = progress(1);
    review.loaded(Ok(old.clone()));
    assert_eq!(review.running, progress(2));
    assert!(review.changed(&event(2)), "an item changed: read again");
    // Without an event since the question, the answer is the newest.
    review.start_read();
    old.running = progress(5);
    review.loaded(Ok(old));
    assert_eq!(review.running, progress(5));
}

#[test]
fn back_returns_to_where_the_page_was_opened() {
    let mut review = review(vec![item_of(HIDDEN, project("a"))]);
    review.open_projects();
    assert!(review.detail);
    review.back();
    assert_eq!((review.page, review.detail), (Page::Finding, false));
    review.detail = true;
    review.open_assess();
    review.back();
    assert_eq!((review.page, review.detail), (Page::Finding, true));
    review.back();
    assert!(!review.detail);
}

#[test]
fn a_click_on_the_edited_project_keeps_what_is_typed() {
    let mut review = review(Vec::new());
    review.open_projects();
    review.edit_project("C:/a");
    review.draft.as_mut().unwrap().excerpts = true;
    review.edit_project("C:/a");
    assert!(review.draft.as_ref().unwrap().excerpts);
}

#[test]
fn a_group_that_was_not_measured_says_so() {
    let mut overview = overview(Vec::new());
    overview.not_measured = vec![NotMeasured {
        group: Group::HeavyFiles,
        reason: "Codex reads files through shell commands".into(),
    }];
    let mut review = Review::default();
    review.loaded(Ok(overview));
    assert_eq!(
        review.notes(),
        ["Heavy files: not measured. Codex reads files through shell commands."]
    );
}

#[test]
fn the_period_is_the_picked_one_else_that_of_the_scan() {
    let mut review = Review::default();
    assert_eq!(review.days(), 14);
    review.loaded(Ok(overview(Vec::new())));
    assert_eq!(review.days(), 30);
    review.picked_days = Some(7);
    review.loaded(Ok(overview(Vec::new())));
    assert_eq!(review.days(), 7);
}

#[test]
fn the_number_names_suspects_and_a_gone_finding() {
    let mut item = item_of(HIDDEN, Scope::All);
    assert_eq!(number(&item), "7 commands");
    item.finding.as_mut().unwrap().suspects = 2;
    assert_eq!(number(&item), "7 commands, 2 looked failed");
    item.finding = None;
    assert_eq!(number(&item), "Not found now");
}
