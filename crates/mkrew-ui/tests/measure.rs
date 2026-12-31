//! SPEC §15 measurements that need the real window: UI startup (launch → first frame, and →
//! first frame connected to a running daemon), idle CPU and memory of the UI and the daemon with
//! six fake sessions on screen (agents excluded), and the idle CPU of an empty GPUI window
//! (`examples/idle_floor.rs`) as the framework's floor. Reports only; `scripts/measure.*` runs it
//! in release next to the flood stress test and the 10,000-file git status test, and the results
//! are recorded in `docs/decisions/0009-non-functional-measurements.md`.
//!
//! Opens a real window, so it is `#[ignore]`d (needs a desktop session):
//! `cargo build --release -p mkrew-ui --example idle_floor` then
//! `cargo test --release -p mkrew-ui --test measure -- --ignored --nocapture`.

// Helpers outside `#[test]` fns are not covered by `allow-unwrap-in-tests`.
#![allow(clippy::unwrap_used)]

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use futures_lite::future::block_on;
use mkrew_core::Paths;
use mkrew_core::paths::{ENV_CONFIG_DIR, ENV_DATA_DIR, ENV_SOCKET};
use mkrew_protocol::{
    DaemonStatusResult, Project, ProjectAddParams, Request, Session, SessionKind,
    SessionListParams, SessionSpawnResult, SessionState, TabCreateParams, TabSetLayoutParams,
    TerminalTab,
};
use mkrew_ui::client::Connection;
use mkrew_ui::connect::{DaemonLauncher, POLL, TIMEOUT, connect_or_spawn};
use mkrew_ui::lifecycle;
use serde_json::json;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};
use ulid::Ulid;

const PANES: usize = 6;
/// The window's startup is waited for this long at most.
const STARTUP_TIMEOUT: Duration = Duration::from_secs(30);
/// Time for the panes to attach and the fake agents to settle on their question.
const SETTLE: Duration = Duration::from_secs(5);
/// Idle CPU is averaged over this window.
const IDLE_WINDOW: Duration = Duration::from_secs(10);

fn sibling_exe(name: &str) -> PathBuf {
    let exe = Path::new(env!("CARGO_BIN_EXE_mkrew"))
        .with_file_name(format!("{name}{}", std::env::consts::EXE_SUFFIX));
    assert!(
        exe.is_file(),
        "{} is missing; run `scripts/measure.*` (or `cargo build --release --workspace`)",
        exe.display()
    );
    exe
}

fn paths(dir: &Path) -> Paths {
    let socket = if cfg!(windows) {
        format!(r"\\.\pipe\mkrew-test-{}", Ulid::new())
    } else {
        dir.join("mkrew.sock").to_string_lossy().into_owned()
    };
    Paths {
        data_dir: dir.join("data"),
        config_dir: dir.join("config"),
        socket,
    }
}

/// A profile `id` running the built fake agent with `args` (a TOML array) and `extra` keys.
fn write_fake_profile_as(paths: &Paths, id: &str, args: &str, extra: &str) {
    let fake = sibling_exe("mkrew-fakeagent");
    let shipped = include_str!("../../../agents/fake.toml");
    let profile = shipped
        .replace(
            "command = \"mkrew-fakeagent\"",
            &format!("command = '{}'", fake.display()),
        )
        .replace("args = []", &format!("args = {args}\n{extra}"));
    assert!(
        shipped.contains("args = []"),
        "fake.toml's `args = []` line moved"
    );
    let agents = paths.config_dir.join("agents");
    std::fs::create_dir_all(&agents).unwrap();
    std::fs::write(agents.join(format!("{id}.toml")), profile).unwrap();
}

/// Rows of the long omp transcript (ADR 0114).
const TSP_ROWS: usize = 2_000;

/// A TSP fixture for `mkrew-fakeagent --tsp`: an inline surface whose `main` gets `rows`
/// Markdown rows, 500 per frame.
fn long_tsp_fixture(rows: usize) -> String {
    let mut lines = vec![json!({"dir": "out", "verb": "o", "body": {
        "id": "s:1", "mode": "inline", "title": "omp", "role": "omp.session"
    }})];
    let mut ops = vec![
        json!(["add", "main", "s:1", null, {"id": "main", "k": "col"}]),
        json!(["add", "dock", "s:1", null, {"id": "dock", "k": "col"}]),
        json!(["add", "layer", "s:1", null, {"id": "layer", "k": "col"}]),
    ];
    let mut seq = 1;
    for i in 0..rows {
        let id = format!("r{i}");
        let text = format!(
            "### Turn {i}\n\nThe agent read `src/lib.rs` and **changed** three functions; \
             the tests pass.\n\n- first point\n- second point"
        );
        ops.push(json!(["add", id, "main", null, {"id": id, "k": "md", "p": {"text": text}}]));
        if ops.len() >= 500 || i + 1 == rows {
            lines.push(json!({"dir": "out", "verb": "f", "body": {
                "sf": "s:1", "s": seq, "ops": std::mem::take(&mut ops)
            }}));
            seq += 1;
        }
    }
    lines.iter().map(|line| format!("{line}\n")).collect()
}

/// [`long_tsp_fixture`] plus what a working omp keeps in its dock: a todo reminder it hides
/// (a `checklist` with an active item, `hidden`), as omp 19 does (ADR 0118).
fn working_tsp_fixture(rows: usize) -> String {
    let mut text = long_tsp_fixture(rows);
    let frames = text
        .lines()
        .filter(|line| line.contains("\"verb\":\"f\""))
        .count();
    let todo = json!({"dir": "out", "verb": "f", "body": {"sf": "s:1", "s": frames + 1, "ops": [
        ["add", "todo", "dock", null, {"id": "todo", "k": "checklist", "p": {
            "mode": "reminder", "hidden": true, "role": "omp.notice.todo",
            "phases": [{"id": "p0", "title": "", "items": [
                {"id": "p0.0", "text": "Present plan and get approval", "status": "active"}
            ]}]
        }}]
    ]}});
    text.push_str(&format!("{todo}\n"));
    text
}

/// Stops the spawned daemon and the window even when an assertion fails.
struct StopOnDrop(Paths, Option<Child>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        if let Some(window) = &mut self.1 {
            let _ = window.kill();
            let _ = window.wait();
        }
        let endpoint = mkrew_ui::client::Endpoint::Socket(self.0.socket.clone());
        if let Ok(Ok(connection)) = Connection::open(&endpoint) {
            let _ = block_on(connection.request(Request::DaemonStop));
        }
    }
}

/// Resident memory (Windows: working set) and CPU % of one core since the last sample.
struct Probe {
    system: System,
    pid: Pid,
}

impl Probe {
    fn new(pid: u32) -> Self {
        let mut probe = Self {
            system: System::new(),
            pid: Pid::from_u32(pid),
        };
        // The first refresh is the CPU baseline.
        probe.sample();
        probe
    }

    fn sample(&mut self) -> (u64, f32) {
        self.system.refresh_processes_specifics(
            ProcessesToUpdate::Some(&[self.pid]),
            ProcessRefreshKind::new().with_cpu().with_memory(),
        );
        self.system
            .process(self.pid)
            .map_or((0, 0.0), |process| (process.memory(), process.cpu_usage()))
    }
}

fn mib(bytes: u64) -> u64 {
    bytes / (1024 * 1024)
}

/// Three panes side by side.
fn three_pane_row(ids: &[Ulid]) -> serde_json::Value {
    let pane = |id: Ulid| json!({ "session": id.to_string() });
    json!({"split": "vertical", "ratio": 0.333, "children": [
        pane(ids[0]),
        {"split": "vertical", "ratio": 0.5, "children": [pane(ids[1]), pane(ids[2])]},
    ]})
}

/// Six panes in one tab: two rows of three.
fn six_pane_layout(sessions: &[Ulid]) -> serde_json::Value {
    json!({"split": "horizontal", "ratio": 0.5, "children": [
        three_pane_row(&sessions[..3]), three_pane_row(&sessions[3..]),
    ]})
}

/// Waits for a line containing `text` on the window's log.
fn wait_for(lines: &mpsc::Receiver<String>, text: &str, launched: Instant) -> Duration {
    loop {
        let left = STARTUP_TIMEOUT.saturating_sub(launched.elapsed());
        let line = lines
            .recv_timeout(left)
            .unwrap_or_else(|_| panic!("the window never logged {text:?}"));
        if line.contains(text) {
            return launched.elapsed();
        }
    }
}

/// Starts a window process with its stderr lines on a channel.
fn launch(command: &mut Command) -> (Child, mpsc::Receiver<String>) {
    let mut window = command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let stderr = window.stderr.take().unwrap();
    let (tx, lines) = mpsc::channel();
    std::thread::spawn(move || {
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    (window, lines)
}

/// Idle CPU % of an empty GPUI window: what the framework costs before Mkrew draws anything.
fn idle_floor_cpu() -> f32 {
    let exe = Path::new(env!("CARGO_BIN_EXE_mkrew")).with_file_name(format!(
        "examples/idle_floor{}",
        std::env::consts::EXE_SUFFIX
    ));
    assert!(
        exe.is_file(),
        "{} is missing; run `cargo build --release -p mkrew-ui --example idle_floor` (same \
         profile as this test)",
        exe.display()
    );
    let launched = Instant::now();
    let (window, lines) = launch(&mut Command::new(exe));
    let window = KillOnDrop(window);
    wait_for(&lines, "first frame", launched);
    std::thread::sleep(SETTLE);
    let mut probe = Probe::new(window.0.id());
    std::thread::sleep(IDLE_WINDOW);
    probe.sample().1
}

/// Closes the empty window even when an assertion fails.
struct KillOnDrop(Child);

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
#[ignore = "opens a real window; run by scripts/measure.*"]
fn startup_idle_cpu_and_memory_with_six_sessions() {
    let floor_cpu = idle_floor_cpu();

    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    write_fake_profile_as(&paths, "fake", "[]", "");
    let mut stop = StopOnDrop(paths.clone(), None);
    let project_dir = dir.path().join("proj");
    std::fs::create_dir(&project_dir).unwrap();

    let mut launcher =
        DaemonLauncher::new(paths.clone(), sibling_exe("mkrew-daemon")).without_notifications();
    let connection = connect_or_spawn(&mut launcher, TIMEOUT, POLL).unwrap();
    let status: DaemonStatusResult = block_on(connection.call(Request::DaemonStatus)).unwrap();
    let project: Project = block_on(connection.call(Request::ProjectAdd(ProjectAddParams {
        path: project_dir.to_string_lossy().into_owned(),
        name: None,
    })))
    .unwrap();
    let tab: TerminalTab = block_on(connection.call(Request::TabCreate(TabCreateParams {
        project_id: project.id,
        title: "Agents".into(),
        position: None,
    })))
    .unwrap();
    let mut sessions = Vec::new();
    for _ in 0..PANES {
        let mut params =
            lifecycle::spawn_params(project.id, Some(tab.id), SessionKind::Agent, None);
        params.agent_profile = Some("fake".into());
        let spawned: SessionSpawnResult =
            block_on(connection.call(Request::SessionSpawn(params))).unwrap();
        sessions.push(spawned.session_id);
    }
    block_on(
        connection.call::<serde_json::Value>(Request::TabSetLayout(TabSetLayoutParams {
            tab_id: tab.id,
            layout: six_pane_layout(&sessions),
        })),
    )
    .unwrap();

    // UI startup with the daemon running: launch → first frame / first connected frame.
    let launched = Instant::now();
    let (window, lines) = launch(
        Command::new(env!("CARGO_BIN_EXE_mkrew"))
            .env(ENV_DATA_DIR, &paths.data_dir)
            .env(ENV_CONFIG_DIR, &paths.config_dir)
            .env(ENV_SOCKET, &paths.socket)
            .env("MKREW_LOG", "info")
            .env("NO_COLOR", "1"),
    );
    let window_pid = window.id();
    stop.1 = Some(window);
    let first_frame = wait_for(&lines, "first frame", launched);
    let connected_frame = wait_for(&lines, "first connected frame", launched);

    // Idle: six attached panes, every fake agent waiting on its question, no output.
    std::thread::sleep(SETTLE);
    let mut ui = Probe::new(window_pid);
    let mut daemon = Probe::new(status.pid);
    std::thread::sleep(IDLE_WINDOW);
    let (ui_rss, ui_cpu) = ui.sample();
    let (daemon_rss, daemon_cpu) = daemon.sample();

    // §15 idle CPU is % of the machine (HUMAN_CHECKS T0.9: GPUI's Windows vsync floor alone is
    // over 1% of one core); `sysinfo` reports % of one core.
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let machine_cpu = (ui_cpu + daemon_cpu) / threads as f32;
    let verdict = |ok: bool| if ok { "ok" } else { "OVER BUDGET" };
    eprintln!(
        "measure: first frame {first_frame:?} ({}), first connected frame {connected_frame:?} \
         ({}); idle cpu over {IDLE_WINDOW:?} ui {ui_cpu:.2}% + daemon {daemon_cpu:.2}% of a \
         core, empty GPUI window {floor_cpu:.2}%, {machine_cpu:.2}% of {threads} threads ({}); \
         memory with {PANES} sessions ui {} MiB ({}), daemon {} MiB ({})",
        verdict(first_frame < Duration::from_millis(500)),
        verdict(connected_frame < Duration::from_millis(500)),
        verdict(machine_cpu < 1.0),
        mib(ui_rss),
        verdict(ui_rss < 150 * 1024 * 1024),
        mib(daemon_rss),
        verdict(daemon_rss < 50 * 1024 * 1024),
    );
    assert!(ui_rss > 0 && daemon_rss > 0, "a process was not found");
}

#[test]
#[ignore = "opens a real window; run by scripts/measure.*"]
fn ui_cpu_with_a_long_omp_transcript_beside_a_printing_pane() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    let fixture = dir.path().join("long.tsp.jsonl");
    std::fs::write(&fixture, long_tsp_fixture(TSP_ROWS)).unwrap();
    let scenario = dir.path().join("spin.toml");
    std::fs::write(
        &scenario,
        "[[step]]\naction = \"spinner\"\ntext = \"Working\"\nms = 600000\n",
    )
    .unwrap();
    let quoted = |path: &Path| format!("'{}'", path.display());
    write_fake_profile_as(
        &paths,
        "printing",
        &format!("['--scenario', {}]", quoted(&scenario)),
        "",
    );
    write_fake_profile_as(
        &paths,
        "longtsp",
        &format!("['--tsp', {}]", quoted(&fixture)),
        "tsp = true",
    );
    let mut stop = StopOnDrop(paths.clone(), None);
    let project_dir = dir.path().join("proj");
    std::fs::create_dir(&project_dir).unwrap();

    let mut launcher =
        DaemonLauncher::new(paths.clone(), sibling_exe("mkrew-daemon")).without_notifications();
    let connection = connect_or_spawn(&mut launcher, TIMEOUT, POLL).unwrap();
    let project: Project = block_on(connection.call(Request::ProjectAdd(ProjectAddParams {
        path: project_dir.to_string_lossy().into_owned(),
        name: None,
    })))
    .unwrap();
    let tab: TerminalTab = block_on(connection.call(Request::TabCreate(TabCreateParams {
        project_id: project.id,
        title: "Agents".into(),
        position: None,
    })))
    .unwrap();
    let mut sessions = Vec::new();
    for profile in ["printing", "longtsp"] {
        let mut params =
            lifecycle::spawn_params(project.id, Some(tab.id), SessionKind::Agent, None);
        params.agent_profile = Some(profile.into());
        let spawned: SessionSpawnResult =
            block_on(connection.call(Request::SessionSpawn(params))).unwrap();
        sessions.push(spawned.session_id);
    }
    let pane = |id: Ulid| json!({ "session": id.to_string() });
    block_on(
        connection.call::<serde_json::Value>(Request::TabSetLayout(TabSetLayoutParams {
            tab_id: tab.id,
            layout: json!({"split": "vertical", "ratio": 0.5, "children": [
                pane(sessions[0]), pane(sessions[1]),
            ]}),
        })),
    )
    .unwrap();

    let launched = Instant::now();
    let (window, lines) = launch(
        Command::new(env!("CARGO_BIN_EXE_mkrew"))
            .env(ENV_DATA_DIR, &paths.data_dir)
            .env(ENV_CONFIG_DIR, &paths.config_dir)
            .env(ENV_SOCKET, &paths.socket)
            .env("MKREW_LOG", "info")
            .env("NO_COLOR", "1"),
    );
    let window_pid = window.id();
    stop.1 = Some(window);
    wait_for(&lines, "first connected frame", launched);
    // The fake omp says hello, gets the reply and sends its frames; the spinner keeps printing.
    std::thread::sleep(SETTLE * 2);
    let mut ui = Probe::new(window_pid);
    std::thread::sleep(IDLE_WINDOW);
    let (_, ui_cpu) = ui.sample();
    let verdict = if ui_cpu < 15.0 { "ok" } else { "OVER BUDGET" };
    eprintln!(
        "measure: long omp transcript ({TSP_ROWS} rows) beside a printing pane: ui \
         {ui_cpu:.1}% of a core over {IDLE_WINDOW:?} ({verdict}, budget 15%, ADR 0114)"
    );
}

/// Six panes in two windows, one working agent (its spinner prints and its tab's arc turns),
/// the right panel open on a tree of 200 files (spec 2027-01-01 §6).
#[test]
#[ignore = "opens real windows; run by scripts/measure.*"]
fn ui_cpu_with_two_windows_a_working_agent_and_the_right_panel() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    let scenario = dir.path().join("spin.toml");
    std::fs::write(
        &scenario,
        "[[step]]\naction = \"spinner\"\ntext = \"Working\"\nms = 600000\n",
    )
    .unwrap();
    write_fake_profile_as(&paths, "fake", "[]", "");
    write_fake_profile_as(
        &paths,
        "working",
        &format!("['--scenario', '{}']", scenario.display()),
        "",
    );
    std::fs::write(
        paths.config_dir.join("settings.toml"),
        "[ui]\nright_panel = \"files\"\n",
    )
    .unwrap();
    let mut stop = StopOnDrop(paths.clone(), None);
    let project_dir = dir.path().join("proj");
    std::fs::create_dir(&project_dir).unwrap();
    for i in 0..200 {
        std::fs::write(
            project_dir.join(format!("file-{i:03}.rs")),
            "fn main() {}\n",
        )
        .unwrap();
    }

    let mut launcher =
        DaemonLauncher::new(paths.clone(), sibling_exe("mkrew-daemon")).without_notifications();
    let connection = connect_or_spawn(&mut launcher, TIMEOUT, POLL).unwrap();
    let project: Project = block_on(connection.call(Request::ProjectAdd(ProjectAddParams {
        path: project_dir.to_string_lossy().into_owned(),
        name: None,
    })))
    .unwrap();
    let mut tabs = Vec::new();
    for (title, profiles) in [
        ("Main", ["working", "fake", "fake"]),
        ("Side", ["fake", "fake", "fake"]),
    ] {
        let tab: TerminalTab = block_on(connection.call(Request::TabCreate(TabCreateParams {
            project_id: project.id,
            title: title.into(),
            position: None,
        })))
        .unwrap();
        let mut sessions = Vec::new();
        for profile in profiles {
            let mut params =
                lifecycle::spawn_params(project.id, Some(tab.id), SessionKind::Agent, None);
            params.agent_profile = Some(profile.into());
            let spawned: SessionSpawnResult =
                block_on(connection.call(Request::SessionSpawn(params))).unwrap();
            sessions.push(spawned.session_id);
        }
        block_on(
            connection.call::<serde_json::Value>(Request::TabSetLayout(TabSetLayoutParams {
                tab_id: tab.id,
                layout: three_pane_row(&sessions),
            })),
        )
        .unwrap();
        tabs.push(tab.id);
    }
    // The second tab is in a detached window, as the UI saves it (ADR 0096).
    let windows = json!({"version": 2, "windows": [{
        "bounds": {"x": 60.0, "y": 60.0, "width": 1000.0, "height": 700.0},
        "tabs": [{"terminal": {"project": project.id, "tab_id": tabs[1]}}],
        "active": 0,
    }]});
    std::fs::write(paths.data_dir.join("windows.json"), windows.to_string()).unwrap();

    let launched = Instant::now();
    let (window, lines) = launch(
        Command::new(env!("CARGO_BIN_EXE_mkrew"))
            .env(ENV_DATA_DIR, &paths.data_dir)
            .env(ENV_CONFIG_DIR, &paths.config_dir)
            .env(ENV_SOCKET, &paths.socket)
            .env("MKREW_LOG", "info")
            .env("NO_COLOR", "1"),
    );
    let window_pid = window.id();
    stop.1 = Some(window);
    wait_for(&lines, "first connected frame", launched);
    std::thread::sleep(SETTLE * 2);
    // In its first minute the working time reads differently every second, which redraws
    // everything and hides what a turning arc alone costs.
    wait_for_a_minute_of_work(&connection);
    let mut ui = Probe::new(window_pid);
    std::thread::sleep(IDLE_WINDOW);
    let (_, ui_cpu) = ui.sample();
    eprintln!(
        "measure: six panes in two windows, one working agent, right panel open: ui \
         {ui_cpu:.1}% of a core over {IDLE_WINDOW:?}"
    );
}

/// Waits until exactly one session works and has done so for over a minute.
fn wait_for_a_minute_of_work(connection: &Connection) {
    let started = Instant::now();
    loop {
        let sessions: Vec<Session> =
            block_on(connection.call(Request::SessionList(SessionListParams::default()))).unwrap();
        let working: Vec<_> = (sessions.iter())
            .filter(|s| s.state == SessionState::Working)
            .collect();
        let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis() as i64;
        if let [session] = working[..]
            && now - session.state_changed_at > 60_000
        {
            return;
        }
        assert!(
            started.elapsed() < Duration::from_secs(180),
            "the arc of one tab must turn for a minute"
        );
        std::thread::sleep(Duration::from_secs(1));
    }
}

/// Six omp panes as seen on 2026-11-25 (ADR 0118): one working omp sending 13 frames a second,
/// two sending 3 a second, three idle; each keeps a hidden todo reminder in its dock.
#[test]
#[ignore = "opens a real window; run by scripts/measure.*"]
fn ui_cpu_with_six_omp_panes_two_working() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    let fixture = dir.path().join("working.tsp.jsonl");
    std::fs::write(&fixture, working_tsp_fixture(300)).unwrap();
    let quoted = |path: &Path| format!("'{}'", path.display());
    for (profile, tick) in [
        ("ompfast", Some(75)),
        ("ompslow", Some(330)),
        ("ompidle", None),
    ] {
        let tick = tick.map_or(String::new(), |ms| format!(", '--tsp-tick-ms', '{ms}'"));
        let args = format!("['--tsp', {}{tick}]", quoted(&fixture));
        write_fake_profile_as(&paths, profile, &args, "tsp = true");
    }
    let mut stop = StopOnDrop(paths.clone(), None);
    let project_dir = dir.path().join("proj");
    std::fs::create_dir(&project_dir).unwrap();

    let mut launcher =
        DaemonLauncher::new(paths.clone(), sibling_exe("mkrew-daemon")).without_notifications();
    let connection = connect_or_spawn(&mut launcher, TIMEOUT, POLL).unwrap();
    let project: Project = block_on(connection.call(Request::ProjectAdd(ProjectAddParams {
        path: project_dir.to_string_lossy().into_owned(),
        name: None,
    })))
    .unwrap();
    let tab: TerminalTab = block_on(connection.call(Request::TabCreate(TabCreateParams {
        project_id: project.id,
        title: "Agents".into(),
        position: None,
    })))
    .unwrap();
    let mut sessions = Vec::new();
    for profile in [
        "ompfast", "ompslow", "ompslow", "ompidle", "ompidle", "ompidle",
    ] {
        let mut params =
            lifecycle::spawn_params(project.id, Some(tab.id), SessionKind::Agent, None);
        params.agent_profile = Some(profile.into());
        let spawned: SessionSpawnResult =
            block_on(connection.call(Request::SessionSpawn(params))).unwrap();
        sessions.push(spawned.session_id);
    }
    block_on(
        connection.call::<serde_json::Value>(Request::TabSetLayout(TabSetLayoutParams {
            tab_id: tab.id,
            layout: six_pane_layout(&sessions),
        })),
    )
    .unwrap();

    let launched = Instant::now();
    let (window, lines) = launch(
        Command::new(env!("CARGO_BIN_EXE_mkrew"))
            .env(ENV_DATA_DIR, &paths.data_dir)
            .env(ENV_CONFIG_DIR, &paths.config_dir)
            .env(ENV_SOCKET, &paths.socket)
            .env("MKREW_LOG", "info")
            .env("NO_COLOR", "1"),
    );
    let window_pid = window.id();
    stop.1 = Some(window);
    wait_for(&lines, "first connected frame", launched);
    std::thread::sleep(SETTLE * 2);
    let mut ui = Probe::new(window_pid);
    std::thread::sleep(IDLE_WINDOW);
    let (_, ui_cpu) = ui.sample();
    let verdict = if ui_cpu < 15.0 { "ok" } else { "OVER BUDGET" };
    eprintln!(
        "measure: six omp panes, one at 13 frames/s and two at 3/s: ui {ui_cpu:.1}% of a core \
         over {IDLE_WINDOW:?} ({verdict}, budget 15%, ADR 0118)"
    );
}
