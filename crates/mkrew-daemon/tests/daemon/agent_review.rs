//! Agent Review over the socket (spec 2026-12-26), with made-up omp transcripts.

use mkrew_protocol::agent_review::{
    Action, Answer, ApplyParams, AssessParams, ChangedEvent, GetParams, Group, Item, Overview,
    Preview, PreviewParams, ScanParams, Scope, SetProjectParams, SetStateParams, State, Verdict,
};

use super::*;

/// A word of the transcripts that must stay in them.
const MARKER: &str = "ZEBRA-MARKER";

/// The project folder as Agent Review names it.
fn folder(project: &Project) -> String {
    project.path.replace('\\', "/")
}

fn stamp(minutes_ago: i64) -> String {
    let at = chrono::Utc::now() - chrono::Duration::minutes(minutes_ago);
    at.format("%Y-%m-%dT%H:%M:%S.000Z").to_string()
}

/// Writes an omp session that asks for three reviews, reads `AGENTS.md`, and commits after a
/// test failure that `tail` hid.
fn write_session(env: &Env, project: &Project, name: &str) -> PathBuf {
    let dir = env.dir.path().join("omp/sessions/-repo");
    std::fs::create_dir_all(&dir).unwrap();
    let mut minutes = 60;
    let mut message = |message: Value| {
        minutes -= 1;
        json!({"type": "message", "timestamp": stamp(minutes), "message": message}).to_string()
    };
    let mut lines =
        vec![json!({"type": "session", "cwd": project.path, "timestamp": stamp(60)}).to_string()];
    for n in 0..3 {
        lines.push(message(
            json!({"role": "user", "attribution": "user", "content":
            [{"type": "text", "text": format!("review again {n} {MARKER} me@client.example")}]}),
        ));
    }
    let calls = [
        ("read", json!({"path": "AGENTS.md"}), "rules".to_owned()),
        (
            "write",
            json!({"path": "src/a.rs", "content": MARKER}),
            "ok".to_owned(),
        ),
        (
            "bash",
            json!({"command": format!("cargo test {MARKER} | tail")}),
            format!("{MARKER}\ntest result: FAILED"),
        ),
        (
            "bash",
            json!({"command": "git commit -m x"}),
            "ok".to_owned(),
        ),
    ];
    for (n, (tool, arguments, output)) in calls.into_iter().enumerate() {
        let id = format!("{name}-{n}");
        lines.push(message(json!({"role": "assistant", "content":
            [{"type": "toolCall", "id": id, "name": tool, "arguments": arguments}]})));
        lines.push(message(
            json!({"role": "toolResult", "toolCallId": id, "isError": false,
            "content": [{"type": "text", "text": output}]}),
        ));
    }
    let path = dir.join(format!("{name}.jsonl"));
    std::fs::write(&path, lines.join("\n") + "\n").unwrap();
    path
}

fn get(client: &mut Client) -> Overview {
    client
        .call(Request::AgentReviewGet(GetParams::default()))
        .into_result()
        .unwrap()
}

/// Scans and waits for the end.
fn scan(client: &mut Client) -> Overview {
    client
        .call(Request::AgentReviewScan(ScanParams { days: 14 }))
        .into_result::<()>()
        .unwrap();
    let done = wait_scan(client);
    let failed = client
        .events
        .iter()
        .find(|e| matches!(e, Event::AgentReviewChanged(changed) if changed.error.is_some()));
    assert_eq!(failed, None);
    done
}

/// Waits until no scan runs. Asks instead of waiting for an event: one from an earlier request
/// can still come in.
fn wait_scan(client: &mut Client) -> Overview {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let overview = get(client);
        if overview.running.is_none() {
            return overview;
        }
        assert!(Instant::now() < deadline, "the scan did not end");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn item(overview: &Overview, group: Group) -> Item {
    let found = overview.items.iter().find(|item| item.group == group);
    found
        .unwrap_or_else(|| panic!("no {group:?} in {:?}", overview.items))
        .clone()
}

fn judges_commits(overview: &Overview) -> bool {
    let mut items = overview.items.iter();
    items.any(|item| item.group == Group::CommitWithoutVerify)
}

fn set_project(client: &mut Client, folder: &str, excerpts: bool, verify: &[&str]) {
    client
        .call(Request::AgentReviewSetProject(SetProjectParams {
            folder: folder.into(),
            excerpts,
            verify: verify.iter().map(|v| (*v).to_owned()).collect(),
        }))
        .into_result::<()>()
        .unwrap();
}

fn set_state(client: &mut Client, group: Group, scope: &Scope, action: Action) {
    client
        .call(Request::AgentReviewSetState(SetStateParams {
            group,
            scope: scope.clone(),
            action,
        }))
        .into_result::<()>()
        .unwrap();
}

fn preview(client: &mut Client, group: Group, scope: &Scope, skip: &[String]) -> Preview {
    client
        .call(Request::AgentReviewPreview(PreviewParams {
            group,
            scope: scope.clone(),
            skip: skip.to_vec(),
        }))
        .into_result()
        .unwrap()
}

/// `<id>.toml`: an agent that answers `lines` to every question.
fn write_answering_agent(env: &Env, id: &str, lines: &[&str]) {
    let scenario = env.dir.path().join(format!("{id}-scenario.toml"));
    let steps: Vec<String> = lines
        .iter()
        .map(|line| format!("[[step]]\naction = \"print\"\ntext = '{line}'\n"))
        .collect();
    std::fs::write(&scenario, steps.join("\n")).unwrap();
    env.write_oneshot_profile(id, &scenario);
}

/// Asks `agent` and waits for the end.
fn assess(client: &mut Client, agent: &str, group: Group, scope: &Scope) -> Item {
    let prompt = preview(client, group, scope, &[]).prompt;
    client
        .call(Request::AgentReviewAssess(AssessParams {
            group,
            scope: scope.clone(),
            agent_profile: agent.into(),
            prompt,
        }))
        .into_result::<()>()
        .unwrap();
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let found = item(&get(client), group);
        if !found.assessing {
            return found;
        }
        assert!(Instant::now() < deadline, "the assessment did not end");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_scan_finds_reads_only_changes_and_stores_no_text() {
    let env = Env::new();
    let (mut daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let never = get(&mut client);
    assert_eq!((never.scan, never.items.len()), (None, 0));
    assert_eq!(never.folders.len(), 3);

    let path = write_session(&env, &project, "one");
    let first = scan(&mut client);
    client.wait_event(&Event::AgentReviewChanged(ChangedEvent::default()));
    let info = first.scan.unwrap();
    assert_eq!((info.files, info.read, info.unreadable), (1, 1, 0));
    assert_eq!(first.sessions_read, 1);
    let hidden = item(&first, Group::HiddenFailures);
    assert_eq!(hidden.scope, Scope::Project(folder(&project)));
    let finding = hidden.finding.unwrap();
    assert_eq!((finding.count, finding.suspects), (1, 1));
    assert_eq!(finding.evidence[0].session, "one");
    assert_eq!(
        item(&first, Group::RepeatedReview).finding.unwrap().count,
        3
    );
    assert_eq!(first.projects[0].project_id, Some(project.id));
    // No verify command is set: commits are not judged.
    assert!(!judges_commits(&first));

    assert_eq!(scan(&mut client).scan.unwrap().read, 0);
    let mut text = std::fs::read_to_string(&path).unwrap();
    text.push_str("{}\n");
    std::fs::write(&path, text).unwrap();
    assert_eq!(scan(&mut client).scan.unwrap().read, 1);

    stop(&mut daemon, &mut client);
    assert_no_text(&env, &client);
}

/// Stops the daemon and waits for its end: killed earlier, it leaves its agents running.
fn stop(daemon: &mut Daemon, client: &mut Client) {
    client.stop();
    let deadline = Instant::now() + TIMEOUT;
    while daemon.0.try_wait().unwrap().is_none() {
        assert!(Instant::now() < deadline, "the daemon did not stop");
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// No transcript text is in the database, the logs or an event. The daemon must be stopped.
fn assert_no_text(env: &Env, client: &Client) {
    let marker = MARKER.as_bytes();
    let files = walk(&env.data_dir());
    assert!(!files.is_empty());
    for file in files {
        let bytes = std::fs::read(&file).unwrap_or_default();
        assert!(
            !bytes.windows(marker.len()).any(|part| part == marker),
            "transcript text in {}",
            file.display()
        );
    }
    assert!(!format!("{:?}", client.events).contains(MARKER));
}

/// Every file under `dir`.
fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(walk(&path));
        } else {
            found.push(path);
        }
    }
    found
}

#[test]
fn other_verify_commands_read_the_transcripts_again() {
    let env = Env::new();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    write_session(&env, &project, "one");
    assert!(!judges_commits(&scan(&mut client)));
    // The file is the same, but its facts were made without the command.
    set_project(&mut client, &folder(&project), false, &["sh verify.sh"]);
    let judged = scan(&mut client);
    assert_eq!(judged.scan.unwrap().read, 1);
    assert!(judges_commits(&judged));
    assert_eq!(judged.projects[0].verify, ["sh verify.sh"]);
    set_project(&mut client, &folder(&project), true, &["sh verify.sh"]);
    assert_eq!(scan(&mut client).scan.unwrap().read, 0);
    client.stop();
}

#[test]
fn states_are_kept_until_everything_is_cleared() {
    let env = Env::new();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    write_session(&env, &project, "one");
    scan(&mut client);
    let scope = Scope::Project(folder(&project));
    let group = Group::RepeatedReview;

    set_state(&mut client, group, &scope, Action::Applied);
    let applied = item(&get(&mut client), group);
    assert_eq!(applied.state, State::Applied);
    assert!(applied.applied_at.is_some());
    let comparison = applied.comparison.unwrap();
    assert_eq!((comparison.before_sessions, comparison.before), (1, 3.0));
    set_state(&mut client, group, &scope, Action::Reopen);
    let reopened = item(&get(&mut client), group);
    assert_eq!((reopened.state, reopened.applied_at), (State::Open, None));
    set_state(&mut client, group, &scope, Action::Dismiss);
    assert_eq!(item(&scan(&mut client), group).state, State::Dismissed);

    client
        .call(Request::AgentReviewClear)
        .into_result::<()>()
        .unwrap();
    let cleared = get(&mut client);
    assert_eq!((cleared.scan, cleared.items.len()), (None, 0));
    client.stop();
}

#[test]
fn excerpts_are_sent_only_when_allowed_and_not_left_out() {
    let env = Env::new();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    write_session(&env, &project, "one");
    scan(&mut client);
    let scope = Scope::Project(folder(&project));

    let closed = preview(&mut client, Group::RepeatedReview, &scope, &[]);
    assert!(closed.withheld && closed.excerpts.is_empty());
    assert!(!closed.prompt.contains(MARKER));

    set_project(&mut client, &folder(&project), true, &[]);
    let open = preview(&mut client, Group::RepeatedReview, &scope, &[]);
    assert_eq!((open.withheld, open.excerpts.len()), (false, 3));
    assert!(open.prompt.contains("review again 1 ZEBRA-MARKER <email>"));

    let skip = vec![open.excerpts[1].id.clone()];
    let less = preview(&mut client, Group::RepeatedReview, &scope, &skip);
    assert_eq!(less.excerpts.len(), 3, "the user can take it back");
    assert!(!less.prompt.contains("review again 1"));
    assert!(less.prompt.contains("review again 2"));

    let hidden = preview(&mut client, Group::HiddenFailures, &scope, &[]);
    assert_eq!(hidden.excerpts.len(), 1);
    assert!(hidden.prompt.contains("test result: FAILED"));
    let gone = client.call(Request::AgentReviewPreview(PreviewParams {
        group: Group::HeavyFiles,
        scope,
        skip: Vec::new(),
    }));
    assert_eq!(error_code(gone), ErrorCode::NotFound);
    client.stop();
}

#[test]
fn an_answer_is_saved_applied_and_deleted() {
    let env = Env::new();
    env.write_fake_profile_with_prompt("typist", "type");
    let good = r#"{"verdict":"real","reason":"why","target":"AGENTS.md","change":"+rule"}"#;
    write_answering_agent(&env, "good", &["Here it is:", good]);
    write_answering_agent(&env, "broken", &["no idea"]);
    let outside = r#"{"verdict":"real","reason":"why","target":"../x.md","change":"+rule"}"#;
    write_answering_agent(&env, "outside", &[outside]);
    let (mut daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    write_session(&env, &project, "one");
    scan(&mut client);
    let scope = Scope::Project(folder(&project));
    let group = Group::HiddenFailures;

    // A bad answer changes nothing and says why.
    for agent in ["broken", "outside"] {
        let after = assess(&mut client, agent, group, &scope);
        assert_eq!((after.state, after.answer), (State::Open, None), "{agent}");
        assert!(after.error.is_some(), "{agent}");
    }
    let apply = |client: &mut Client, project_id| {
        client.call(Request::AgentReviewApply(ApplyParams {
            group,
            scope: scope.clone(),
            project_id,
            agent_profile: Some("typist".into()),
        }))
    };
    assert_eq!(
        error_code(apply(&mut client, project.id)),
        ErrorCode::InvalidState
    );

    set_project(&mut client, &folder(&project), true, &[]);
    let good = assess(&mut client, "good", group, &scope);
    assert_eq!((good.state, good.error), (State::Suggested, None));
    assert_eq!(
        good.answer,
        Some(Answer {
            verdict: Verdict::Real,
            reason: "why".into(),
            target: Some("AGENTS.md".into()),
            change: "+rule".into(),
        })
    );

    let other_folder = env.dir.path().join("other");
    std::fs::create_dir_all(&other_folder).unwrap();
    let other = client.add_project(&other_folder);
    assert_eq!(
        error_code(apply(&mut client, other.id)),
        ErrorCode::InvalidRequest
    );
    let tabs = list_tabs(&mut client, &project);
    let spawned: SessionSpawnResult = apply(&mut client, project.id).into_result().unwrap();
    // The app places the pane; a tab from here would show the session twice.
    assert_eq!(list_tabs(&mut client, &project), tabs);
    assert_eq!(client.session(spawned.session_id).project_id, project.id);
    let state = |client: &mut Client| item(&get(client), group).state;
    assert_eq!(state(&mut client), State::InProgress);

    set_state(&mut client, group, &scope, Action::DeleteAnswer);
    assert_eq!(item(&get(&mut client), group).answer, None);
    stop(&mut daemon, &mut client);
    assert_no_text(&env, &client);
}

#[test]
fn wrong_requests_are_refused() {
    let env = Env::new();
    let (_daemon, mut client) = env.start();
    let refused = client.call(Request::AgentReviewScan(ScanParams { days: 5 }));
    assert_eq!(error_code(refused), ErrorCode::InvalidRequest);
    client
        .call(Request::AgentReviewCancel)
        .into_result::<()>()
        .unwrap();
    let empty = client.call(Request::AgentReviewSetProject(SetProjectParams {
        folder: " ".into(),
        excerpts: true,
        verify: Vec::new(),
    }));
    assert_eq!(error_code(empty), ErrorCode::InvalidRequest);
    client.stop();
}

#[test]
fn a_running_scan_refuses_another_and_can_be_cancelled() {
    let env = Env::new();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let path = write_session(&env, &project, "one");
    let before = scan(&mut client);

    // Long enough that the scan still runs when the next requests come.
    let mut text = std::fs::read_to_string(&path).unwrap();
    text.push_str(&"{\"type\":\"message\",\"message\":{}}\n".repeat(1_000_000));
    std::fs::write(&path, text).unwrap();
    client
        .call(Request::AgentReviewScan(ScanParams { days: 7 }))
        .into_result::<()>()
        .unwrap();
    let again = client.call(Request::AgentReviewScan(ScanParams { days: 7 }));
    assert_eq!(error_code(again), ErrorCode::InvalidState);
    let clear = client.call(Request::AgentReviewClear);
    assert_eq!(error_code(clear), ErrorCode::InvalidState);
    client
        .call(Request::AgentReviewCancel)
        .into_result::<()>()
        .unwrap();
    let after = wait_scan(&mut client);
    assert_eq!((after.scan, after.items), (before.scan, before.items));
    client.stop();
}

#[test]
fn a_document_made_smaller_is_still_compared() {
    let env = Env::new();
    let answer = r#"{"verdict":"real","reason":"why","target":"AGENTS.md","change":"+rule"}"#;
    write_answering_agent(&env, "good", &[answer]);
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let document = env.repo().join("AGENTS.md");
    std::fs::write(&document, "x".repeat(20 * 1024)).unwrap();
    for n in 0..5 {
        write_session(&env, &project, &format!("s{n}"));
    }
    let found = item(&scan(&mut client), Group::HeavyFiles);
    assess(&mut client, "good", Group::HeavyFiles, &found.scope);

    std::fs::write(&document, "short").unwrap();
    set_state(
        &mut client,
        Group::HeavyFiles,
        &found.scope,
        Action::Applied,
    );
    let applied = item(&get(&mut client), Group::HeavyFiles);
    assert_eq!(applied.finding, None);
    let comparison = applied.comparison.unwrap();
    // "rules" was read once in each session.
    assert_eq!((comparison.before_sessions, comparison.before), (5, 5.0));
    client.stop();
}

/// An agent that answers `reason` after `ms`.
fn write_slow_agent(env: &Env, id: &str, ms: u32, reason: &str) {
    let scenario = env.dir.path().join(format!("{id}-scenario.toml"));
    let answer =
        json!({"verdict": "real", "reason": reason, "target": "AGENTS.md", "change": "+rule"});
    let steps = format!(
        "[[step]]\naction = \"sleep\"\nms = {ms}\n\n[[step]]\naction = \"print\"\ntext = '{answer}'\n"
    );
    std::fs::write(&scenario, steps).unwrap();
    env.write_oneshot_profile(id, &scenario);
}

#[test]
fn an_answer_that_comes_after_clear_is_dropped() {
    let env = Env::new();
    write_slow_agent(&env, "first", 1_500, "first");
    write_slow_agent(&env, "second", 4_000, "second");
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    write_session(&env, &project, "one");
    scan(&mut client);
    let group = Group::HiddenFailures;
    let scope = Scope::Project(folder(&project));
    client
        .call(Request::AgentReviewAssess(AssessParams {
            group,
            scope: scope.clone(),
            agent_profile: "first".into(),
            prompt: "x".into(),
        }))
        .into_result::<()>()
        .unwrap();
    client
        .call(Request::AgentReviewClear)
        .into_result::<()>()
        .unwrap();
    let cleared = item(&scan(&mut client), group);
    assert_eq!((cleared.state, cleared.answer), (State::Open, None));
    // The first agent answers while the second one works on the same finding.
    let answered = assess(&mut client, "second", group, &scope);
    assert_eq!(answered.answer.unwrap().reason, "second");
    client.stop();
}

/// A finding is either being read or shows the result; many sessions make `get` slow enough for
/// an answer to come in the middle of it.
#[test]
fn an_answer_is_there_as_soon_as_the_agent_is_done() {
    let env = Env::new();
    let answer = r#"{"verdict":"real","reason":"why","target":"AGENTS.md","change":"+rule"}"#;
    write_answering_agent(&env, "good", &[answer]);
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    for n in 0..300 {
        write_session(&env, &project, &format!("s{n}"));
    }
    scan(&mut client);
    let group = Group::HiddenFailures;
    let scope = Scope::Project(folder(&project));
    for round in 0..20 {
        client
            .call(Request::AgentReviewAssess(AssessParams {
                group,
                scope: scope.clone(),
                agent_profile: "good".into(),
                prompt: "x".into(),
            }))
            .into_result::<()>()
            .unwrap();
        let deadline = Instant::now() + TIMEOUT;
        let done = loop {
            let found = item(&get(&mut client), group);
            if !found.assessing {
                break found;
            }
            assert!(Instant::now() < deadline, "the assessment did not end");
        };
        assert!(done.answer.is_some(), "round {round}: {:?}", done.error);
        set_state(&mut client, group, &scope, Action::DeleteAnswer);
    }
    client.stop();
}

#[test]
fn an_answered_document_stays_until_the_user_is_done() {
    let env = Env::new();
    let answer = r#"{"verdict":"real","reason":"why","target":"AGENTS.md","change":"+rule"}"#;
    write_answering_agent(&env, "good", &[answer]);
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let group = Group::HeavyFiles;
    let scope = Scope::Project(folder(&project));
    for n in 0..5 {
        write_session(&env, &project, &format!("s{n}"));
    }
    scan(&mut client);
    // No document is known: there would be nothing to compare.
    let nothing = client.call(Request::AgentReviewSetState(SetStateParams {
        group,
        scope: scope.clone(),
        action: Action::Applied,
    }));
    assert_eq!(error_code(nothing), ErrorCode::InvalidState);

    let first = env.repo().join("AGENTS.md");
    std::fs::write(&first, "x".repeat(20 * 1024)).unwrap();
    assess(&mut client, "good", group, &scope);
    // The user makes the change by hand.
    std::fs::write(&first, "short").unwrap();
    let kept = item(&get(&mut client), group);
    assert_eq!((kept.state, kept.finding), (State::Suggested, None));
    let applied = |client: &mut Client| {
        set_state(client, group, &scope, Action::Applied);
        item(&get(client), group).comparison.unwrap().before
    };
    // "rules" was read once in each session.
    assert_eq!(applied(&mut client), 5.0);
    set_state(&mut client, group, &scope, Action::Reopen);
    assert_eq!(item(&get(&mut client), group).state, State::Suggested);
    assert_eq!(applied(&mut client), 5.0);
    set_state(&mut client, group, &scope, Action::Reopen);

    // Now another document is the heavy one, and the new answer is about it.
    std::fs::write(env.repo().join("B.md"), "x".repeat(20 * 1024)).unwrap();
    for n in 0..5 {
        let path = write_session(&env, &project, &format!("t{n}"));
        let text = std::fs::read_to_string(&path).unwrap();
        let text = text
            .replace("AGENTS.md", "B.md")
            .replace("\"rules\"", "\"longer rules\"");
        std::fs::write(&path, text).unwrap();
    }
    scan(&mut client);
    assess(&mut client, "good", group, &scope);
    // 12 characters in 5 of 10 sessions.
    assert_eq!(applied(&mut client), 6.0);
    client.stop();
}

#[test]
fn stopping_the_daemon_stops_the_scan() {
    let env = Env::new();
    let (mut daemon, mut client) = env.start();
    let project = client.add_project(&env.repo());
    let path = write_session(&env, &project, "one");
    let mut text = std::fs::read_to_string(&path).unwrap();
    text.push_str(&"{\"type\":\"message\",\"message\":{}}\n".repeat(1_000_000));
    std::fs::write(&path, text).unwrap();
    client
        .call(Request::AgentReviewScan(ScanParams { days: 14 }))
        .into_result::<()>()
        .unwrap();
    stop(&mut daemon, &mut client);
    // A scan that ran to its end would have been saved.
    let (_daemon, mut client) = env.start();
    assert_eq!(get(&mut client).scan, None);
    client.stop();
}
