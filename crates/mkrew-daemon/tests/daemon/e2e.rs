//! `e2e.*` with a fake kit: a `lib/cli.ts` that writes a report, refuses, or waits.

use super::*;
use mkrew_protocol::{
    E2eEnvironment, E2eFileParams, E2eRun, E2eRunParams, E2eRuns, E2eRunsParams, E2eStartParams,
    E2eStarted, E2eTarget, WatchReleaseParams,
};

const CLI: &str = r#"
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
const args = process.argv.slice(3);
const at = args.indexOf('--name');
const [scope, name] = [args.slice(0, at), args[at + 1]];
// A program in a session outlives `daemon.stop` on Windows: a fake run that waits ends once
// its test removed this file.
function linger() {
  setInterval(() => existsSync('lib/cli.ts') || process.exit(0), 100);
}
function report(status) {
  const run = `2026-12-26-140210-${name}`;
  mkdirSync(`reports/${run}/shots/A-001/v`, { recursive: true });
  writeFileSync(`reports/${run}/shots/A-001/v/01-x.png`, 'png');
  writeFileSync(`reports/${run}/results.json`, JSON.stringify({
    run, status, scope: { tokens: scope },
    cases: [{ id: 'A-001', feature: 'a', result: 'FAIL', expected: ['x'], viewports: { v: 'FAIL' },
              shots: ['shots/A-001/v/01-x.png'] }],
  }));
  mkdirSync('reports/latest', { recursive: true });
}
if (scope[0] === 'refuse') {
  console.log('add to e2e/.env: ADMIN_PASSWORD');
  process.exit(1);
}
if (scope[0] === 'hang') {
  // Like the kit: the first Ctrl+C writes the report, a second one loses it. The marks are
  // in `lib/`, which no watch looks into.
  let stopping = false;
  process.on('SIGINT', () => {
    if (stopping) process.exit(130);
    stopping = true;
    writeFileSync('lib/stopping', '');
    setTimeout(() => {
      report('interrupted');
      // The real kit still writes summary.md and more after results.json.
      setTimeout(() => {
        writeFileSync('lib/finished', '');
        process.exit(130);
      }, 700);
    }, 1500);
  });
  writeFileSync('lib/running', '');
  linger();
} else if (scope[0] === 'mute') {
  // Runs until killed and never writes anything.
  linger();
} else {
  report('failed');
}
"#;

/// The kit runs on Node's own type stripping (22.18 or newer).
fn node() -> bool {
    let out = Command::new("node").arg("--version").output();
    let version = out.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned());
    let new = version.as_deref().is_ok_and(|v| {
        let mut parts = v
            .trim_start_matches('v')
            .split('.')
            .map(|n| n.parse().unwrap_or(0));
        (parts.next().unwrap_or(0), parts.next().unwrap_or(0)) >= (22, 18)
    });
    if !new {
        eprintln!("skipped: needs Node 22.18 or newer, found {version:?}");
    }
    new
}

fn kit(repo: &Path) {
    for dir in ["lib", "cases", "node_modules"] {
        std::fs::create_dir_all(repo.join("e2e").join(dir)).unwrap();
    }
    std::fs::write(repo.join("e2e/e2e.config.ts"), "").unwrap();
    std::fs::write(repo.join("e2e/package.json"), r#"{"type":"module"}"#).unwrap();
    std::fs::write(repo.join("e2e/lib/cli.ts"), CLI).unwrap();
    std::fs::write(repo.join("e2e/cases/a.yaml"), "").unwrap();
}

fn target(project: &Project) -> E2eTarget {
    E2eTarget {
        project_id: project.id,
        worktree_task_id: None,
    }
}

fn runs(client: &mut Client, target: E2eTarget) -> E2eRuns {
    (client.call(Request::E2eRuns(E2eRunsParams {
        target,
        brief: false,
    })))
    .into_result()
    .unwrap()
}

fn start(target: E2eTarget, scope: &str) -> Request {
    Request::E2eStart(E2eStartParams {
        target,
        scope: vec![scope.into()],
        keep_data: false,
        all_viewports: false,
        cols: 120,
        rows: 30,
    })
}

fn wait_file(path: &Path) {
    let deadline = Instant::now() + TIMEOUT;
    while !path.exists() {
        assert!(Instant::now() < deadline, "no {}", path.display());
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A directory link: a junction on Windows, which needs no extra rights.
fn link_dir(link: &Path, to: &Path) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        let line = format!(r#"/c mklink /J "{}" "{}""#, link.display(), to.display());
        let done = Command::new("cmd").raw_arg(line).output().unwrap();
        assert!(done.status.success(), "{done:?}");
    }
    #[cfg(unix)]
    std::os::unix::fs::symlink(to, link).unwrap();
}

/// Polls `e2e.runs` until `wanted` holds.
fn wait_runs(client: &mut Client, target: E2eTarget, wanted: impl Fn(&E2eRuns) -> bool) -> E2eRuns {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let got = runs(client, target);
        if wanted(&got) {
            return got;
        }
        assert!(Instant::now() < deadline, "{got:?}");
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[test]
fn a_workspace_without_a_harness_says_so() {
    let env = Env::new();
    let repo = env.repo();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&repo);
    assert_eq!(runs(&mut client, target(&project)), E2eRuns::default());
    let refused = client.call(start(target(&project), "smoke"));
    assert_eq!(error_code(refused), ErrorCode::NotFound);
    client.stop();
}

#[test]
fn a_report_made_elsewhere_is_announced() {
    let env = Env::new();
    let repo = env.repo();
    kit(&repo);
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&repo);
    let target = target(&project);
    let first = runs(&mut client, target);
    assert!(first.harness && first.installed && first.runs.is_empty());
    assert_eq!(first.features, ["a"]);

    let changed = |e: &Event| matches!(e, Event::E2eChanged(t) if *t == target);
    // `reports/` did not exist: its creation is announced too.
    std::fs::create_dir_all(repo.join("e2e/reports")).unwrap();
    client.wait_event_where(changed);
    client.events.clear();
    runs(&mut client, target);
    let run = repo.join("e2e/reports/2026-12-26-140210-smoke");
    std::fs::create_dir(&run).unwrap();
    std::fs::write(
        run.join("results.json"),
        r#"{"run":"2026-12-26-140210-smoke","status":"passed"}"#,
    )
    .unwrap();
    client.wait_event_where(changed);
    let got = wait_runs(&mut client, target, |got| got.runs.len() == 1);
    assert_eq!(got.runs[0].status, "passed");
    client.stop();
}

#[test]
fn a_started_run_ends_with_its_report() {
    if !node() {
        return;
    }
    let env = Env::new();
    let repo = env.repo();
    kit(&repo);
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&repo);
    let target = target(&project);
    runs(&mut client, target);
    let started: E2eStarted = client.call(start(target, "A-001")).into_result().unwrap();
    let session = client.session(started.session_id);
    assert_eq!(session.title.as_deref(), Some("e2e:A-001"));
    // Not a run command: the Run tab is not made.
    assert!(
        list_tabs(&mut client, &project)
            .iter()
            .all(|tab| tab.title != "Run")
    );

    let got = wait_runs(&mut client, target, |got| {
        got.runs.len() == 1 && got.active.is_none()
    });
    assert_eq!(got.runs[0].scope, ["A-001"]);
    assert!(got.runs[0].run.contains("-mkrew-"));
    let run = got.runs[0].run.clone();
    let read: E2eRun = (client.call(Request::E2eRun(E2eRunParams {
        target,
        run: run.clone(),
    })))
    .into_result()
    .unwrap();
    let path = read.cases[0].shots[0].path.clone();
    let file = |path: &str| {
        Request::E2eFile(E2eFileParams {
            target,
            run: run.clone(),
            path: path.into(),
            offset: 0,
            len: 100,
        })
    };
    let bytes: FsBytes = client.call(file(&path)).into_result().unwrap();
    assert_eq!(bytes.data, b"png");
    assert_eq!(
        error_code(client.call(file("results.json"))),
        ErrorCode::NotFound
    );
    client.stop();
}

#[test]
fn a_refused_run_shows_its_last_lines() {
    if !node() {
        return;
    }
    let env = Env::new();
    let repo = env.repo();
    kit(&repo);
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&repo);
    let target = target(&project);
    (client.call(start(target, "refuse")))
        .into_result::<E2eStarted>()
        .unwrap();
    let got = wait_runs(&mut client, target, |got| {
        got.active
            .as_ref()
            .is_some_and(|active| active.ended.is_some())
    });
    let lines = got.active.unwrap().ended.unwrap();
    assert!(lines.len() <= 20);
    let text = lines.join("\n");
    assert!(
        text.contains("ADMIN_PASSWORD") && !text.contains('\u{1b}'),
        "{text}"
    );
    client.stop();
}

#[test]
fn one_run_at_a_time_and_stop_ends_it() {
    if !node() {
        return;
    }
    let env = Env::new();
    let repo = env.repo();
    kit(&repo);
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&repo);
    let target = target(&project);
    let bad = client.call(start(target, "a;b"));
    assert_eq!(error_code(bad), ErrorCode::InvalidRequest);
    // Nothing runs: still ok.
    client
        .call(Request::E2eStop(target))
        .into_result::<()>()
        .unwrap();

    let started: E2eStarted = client.call(start(target, "hang")).into_result().unwrap();
    let again = client.call(start(target, "smoke"));
    assert_eq!(error_code(again), ErrorCode::InvalidState);
    wait_file(&repo.join("e2e/lib/running"));
    let stop = |client: &mut Client| {
        let done = client.call(Request::E2eStop(target));
        done.into_result::<()>().unwrap();
    };
    stop(&mut client);
    // The kit is writing its report: a second Stop must not interrupt it again.
    wait_file(&repo.join("e2e/lib/stopping"));
    stop(&mut client);
    client.wait_state(started.session_id, SessionState::Exited);
    let finished = repo.join("e2e/lib/finished").exists();
    assert!(finished, "killed while the kit still wrote");
    // Only the Ctrl+C makes the fake kit write a report.
    let got = wait_runs(&mut client, target, |got| got.active.is_none());
    assert_eq!(got.runs.len(), 1, "{got:?}");
    assert_eq!(got.runs[0].status, "interrupted");
    client.stop();
}

#[test]
fn the_run_options_reach_the_kit() {
    if !node() {
        return;
    }
    let env = Env::new();
    let repo = env.repo();
    kit(&repo);
    let (_daemon, mut client) = env.start();
    let target = target(&client.add_project(&repo));
    let Request::E2eStart(params) = start(target, "A-001") else {
        unreachable!()
    };
    let request = Request::E2eStart(E2eStartParams {
        keep_data: true,
        all_viewports: true,
        ..params
    });
    let _: E2eStarted = client.call(request).into_result().unwrap();
    let got = wait_runs(&mut client, target, |got| got.runs.len() == 1);
    // The fake kit reports every argument before `--name` as its scope.
    assert_eq!(
        got.runs[0].scope,
        ["A-001", "--no-reset", "--all-viewports"]
    );
    client.stop();
}

#[test]
fn the_environment_names_the_code_and_keeps_secrets() {
    if !node() {
        return;
    }
    let env = Env::new();
    let repo = env.repo();
    kit(&repo);
    let (_daemon, mut client) = env.start();
    let target = target(&client.add_project(&repo));
    let ask = |client: &mut Client| client.call(Request::E2eEnv(target));
    std::fs::write(
        repo.join("e2e/e2e.config.ts"),
        r#"
type Url = string;
console.log('loading');
const base: Url = 'http://ann:hunter2@localhost:4173/app/?key=hunter2';
export default {
  baseURL: base,
  repos: { web: '..' },
  stack: {
    services: [{ name: 'web', cwd: '..', command: 'serve hunter2', env: { KEY: 'hunter2' }, ready: base }],
    reset: 'reset hunter2',
  },
  personas: { ann: { user: 'hunter2', passwordEnv: 'P' } },
  browser: { channel: 'chrome', viewports: ['1440x900'] },
};
"#,
    )
    .unwrap();
    let answer = ask(&mut client);
    assert!(!format!("{answer:?}").contains("hunter2"), "{answer:?}");
    let got: E2eEnvironment = answer.into_result().unwrap();
    assert_eq!(got.base_url, "http://localhost:4173/app/");
    assert!(got.reset);
    assert_eq!(got.viewports, ["1440x900"]);
    assert_eq!(got.services[0].ready, "http://localhost:4173/app/");
    assert_eq!(
        dunce::canonicalize(&got.repos[0].path).unwrap(),
        dunce::canonicalize(&repo).unwrap()
    );
    let head = runs(&mut client, target).head;
    assert_eq!(got.repos[0].sha, head);

    std::fs::write(
        repo.join("e2e/e2e.config.ts"),
        "throw new Error('BE_DIR is wrong');",
    )
    .unwrap();
    match ask(&mut client).into_result::<E2eEnvironment>() {
        Err(ResponseError::Daemon(body)) => assert_eq!(body.message, "BE_DIR is wrong"),
        other => panic!("{other:?}"),
    }
    client.stop();
}

#[test]
fn a_start_without_node_modules_is_refused() {
    let env = Env::new();
    let repo = env.repo();
    kit(&repo);
    std::fs::remove_dir(repo.join("e2e/node_modules")).unwrap();
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&repo);
    let target = target(&project);
    let refused = client.call(start(target, "smoke"));
    assert_eq!(error_code(refused), ErrorCode::InvalidState);
    // An empty scope is refused before anything else is looked at.
    let empty = Request::E2eStart(E2eStartParams {
        target,
        scope: Vec::new(),
        keep_data: false,
        all_viewports: false,
        cols: 120,
        rows: 30,
    });
    assert_eq!(error_code(client.call(empty)), ErrorCode::InvalidRequest);
    client.stop();
}

#[test]
fn a_replaced_latest_link_is_announced() {
    let env = Env::new();
    let repo = env.repo();
    kit(&repo);
    let reports = repo.join("e2e/reports");
    for run in ["one", "two"] {
        std::fs::create_dir_all(reports.join(run)).unwrap();
    }
    let latest = reports.join("latest");
    link_dir(&latest, &reports.join("one"));
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&repo);
    let target = target(&project);
    runs(&mut client, target);
    client.events.clear();
    // A junction is removed like a folder, a symlink like a file.
    #[cfg(windows)]
    std::fs::remove_dir(&latest).unwrap();
    #[cfg(unix)]
    std::fs::remove_file(&latest).unwrap();
    link_dir(&latest, &reports.join("two"));
    client.wait_event(&Event::E2eChanged(target));
    client.stop();
}

#[test]
fn an_oversized_scope_is_refused() {
    let env = Env::new();
    let repo = env.repo();
    kit(&repo);
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&repo);
    let target = target(&project);
    // Too many names, then few enough names that still make too long a line.
    for scope in [vec!["a".to_owned(); 201], vec!["a".repeat(60); 100]] {
        let refused = client.call(Request::E2eStart(E2eStartParams {
            target,
            scope,
            keep_data: false,
            all_viewports: false,
            cols: 120,
            rows: 30,
        }));
        assert_eq!(error_code(refused), ErrorCode::InvalidRequest);
    }
    client.stop();
}

#[test]
fn a_run_is_not_resumed_after_a_restart() {
    if !node() {
        return;
    }
    let env = Env::new();
    let repo = env.repo();
    kit(&repo);
    let (mut daemon, mut client) = env.start();
    let project = client.add_project(&repo);
    let target = target(&project);
    let started: E2eStarted = client.call(start(target, "mute")).into_result().unwrap();
    client.stop();
    daemon.wait_exit();

    let (_daemon, mut client) = env.start();
    let sessions: Vec<Session> = client
        .call(Request::SessionList(SessionListParams::default()))
        .into_result()
        .unwrap();
    assert!(
        sessions.iter().all(|s| s.state == SessionState::Exited
            && (s.id == started.session_id || s.title.as_deref() != Some("e2e:mute"))),
        "{sessions:?}"
    );
    assert_eq!(runs(&mut client, target).active, None);
    client.stop();
    std::fs::remove_file(repo.join("e2e/lib/cli.ts")).unwrap();
}

#[test]
fn every_target_of_a_shared_reports_folder_is_told() {
    let env = Env::new();
    let scenario = env.dir.path().join("ask.toml");
    std::fs::write(&scenario, "[[step]]\naction = \"ask\"\n").unwrap();
    env.write_fake_profile_as("wt", &format!("['--scenario', '{}']", scenario.display()));
    let repo = env.repo();
    kit(&repo);
    init_repo(&repo);

    let (_daemon, mut client) = env.start();
    let project = client.add_project(&repo);
    let task: Task = client
        .call(Request::TaskCreate(TaskCreateParams {
            project_id: project.id,
            title: "Look".into(),
            prompt: String::new(),
            agent_profile: Some("wt".into()),
            position: None,
            worktree: true,
        }))
        .into_result()
        .unwrap();
    let agent: SessionSpawnResult = client.call(run_task(task.id)).into_result().unwrap();
    client.wait_state(agent.session_id, SessionState::NeedsInput);
    let task = wait_task(&mut client, task.id, |t| t.worktree_path.is_some());
    let kill = Request::SessionKill(SessionKillParams {
        session_id: agent.session_id,
        force: true,
    });
    client.call(kill).into_result::<()>().unwrap();
    client.wait_state(agent.session_id, SessionState::Exited);
    let root = PathBuf::from(task.worktree_path.unwrap());
    std::fs::create_dir(root.join("e2e/node_modules")).unwrap();

    let main = target(&project);
    let tree = E2eTarget {
        project_id: project.id,
        worktree_task_id: Some(task.id),
    };
    assert!(runs(&mut client, main).harness && runs(&mut client, tree).harness);
    let both = |client: &mut Client| {
        for target in [main, tree] {
            client.wait_event(&Event::E2eChanged(target));
        }
    };
    // Nothing is written under `e2e/`, so only the daemon's own announcements arrive.
    client.events.clear();
    let started: E2eStarted = client.call(start(main, "mute")).into_result().unwrap();
    both(&mut client);
    client.events.clear();
    let stop = Request::E2eStop(main);
    client.call(stop.clone()).into_result::<()>().unwrap();
    client.wait_state(started.session_id, SessionState::Exited);
    both(&mut client);

    // A removed worktree's watch goes with it.
    let remove = Request::TaskRemoveWorktree(TaskConfirmParams {
        task_id: task.id,
        confirm: true,
    });
    let _: RemoveWorktreeResult = client.call(remove).into_result().unwrap();
    client.events.clear();
    let started = client.call(start(main, "mute"));
    started.into_result::<E2eStarted>().unwrap();
    // The asking target is told last: the others have arrived by then.
    client.wait_event(&Event::E2eChanged(main));
    let stale = client.events.contains(&Event::E2eChanged(tree));
    assert!(!stale, "{:?}", client.events);
    client.call(stop).into_result::<()>().unwrap();
    wait_runs(&mut client, main, |got| got.active.is_none());
    client.stop();
}

#[test]
fn a_pane_keeps_its_folder_watched_until_released() {
    let env = Env::new();
    let repo = env.repo();
    kit(&repo);
    let (_daemon, mut client) = env.start();
    let project = client.add_project(&repo);
    let target = target(&project);
    runs(&mut client, target);
    let changed = |files| {
        Event::GitChanged(GitChangedEvent {
            project_id: project.id,
            worktree_task_id: None,
            files,
        })
    };
    // No session and no other view: the pane alone holds the watch.
    client.events.clear();
    std::fs::write(repo.join("fixed.rs"), "").unwrap();
    client.wait_event(&changed(true));
    // Leaving the Files and Git views does not end it.
    let release = Request::WatchRelease(WatchReleaseParams {
        project_id: project.id,
        worktree_task_id: None,
    });
    client.call(release).into_result::<()>().unwrap();
    client.events.clear();
    std::fs::write(repo.join("again.rs"), "").unwrap();
    client.wait_event(&changed(true));

    let release = Request::E2eRelease(target);
    client.call(release).into_result::<()>().unwrap();
    std::thread::sleep(Duration::from_millis(500));
    client.call(Request::DaemonStatus);
    client.events.clear();
    std::fs::write(repo.join("unseen.rs"), "").unwrap();
    std::thread::sleep(Duration::from_secs(3));
    client.call(Request::DaemonStatus);
    let seen = client.events.contains(&changed(true));
    assert!(!seen, "{:?}", client.events);
    client.stop();
}
