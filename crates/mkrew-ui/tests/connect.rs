//! The UI's connect-or-spawn path against the real `mkrew-daemon` binary in a temp dir.
//!
//! Needs `target/<profile>/mkrew-daemon` built (`cargo test --workspace` does).

// Helpers outside `#[test]` fns are not covered by `allow-unwrap-in-tests`.
#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use futures_lite::future::block_on;
use interprocess::local_socket::tokio::{Stream, prelude::*};
use mkrew_core::Paths;
use mkrew_daemon::InstanceLock;
use mkrew_protocol::{
    DaemonStatusResult, ErrorCode, Event, Frame, FrameDecoder, HelloParams, HelloResult, Message,
    Outcome, PROTOCOL_VERSION, Project, ProjectAddParams, ProjectUpdateParams, Request, encode,
};
use mkrew_ui::client::{Connection, Incoming};
use mkrew_ui::connect::{DaemonLauncher, POLL, TIMEOUT, connect_or_spawn, connect_with, stop};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use ulid::Ulid;

fn daemon_exe() -> PathBuf {
    let exe = Path::new(env!("CARGO_BIN_EXE_mkrew"))
        .with_file_name(format!("mkrew-daemon{}", std::env::consts::EXE_SUFFIX));
    assert!(
        exe.is_file(),
        "{} is missing; run `cargo build -p mkrew-daemon`",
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

fn connect(paths: &Paths) -> Connection {
    let mut launcher = DaemonLauncher::new(paths.clone(), daemon_exe()).without_notifications();
    connect_or_spawn(&mut launcher, TIMEOUT, POLL).unwrap()
}

/// Stops the spawned daemon even when an assertion fails.
struct StopOnDrop(Paths);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        let endpoint = mkrew_ui::client::Endpoint::Socket(self.0.socket.clone());
        if let Ok(Ok(connection)) = Connection::open(&endpoint) {
            let _ = block_on(connection.request(Request::DaemonStop));
        }
    }
}

#[test]
fn spawns_the_daemon_once_then_reuses_it() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    let _stop = StopOnDrop(paths.clone());
    assert!(
        Connection::open(&mkrew_ui::client::Endpoint::Socket(paths.socket.clone())).is_err(),
        "nothing listens yet"
    );

    let first = connect(&paths);
    assert_eq!(
        first.hello().protocol_version,
        mkrew_protocol::PROTOCOL_VERSION
    );
    let status: DaemonStatusResult = block_on(first.call(Request::DaemonStatus)).unwrap();
    // The daemon got the paths through the environment.
    assert!(paths.lock_file().is_file());

    let second = connect(&paths);
    let again: DaemonStatusResult = block_on(second.call(Request::DaemonStatus)).unwrap();
    assert_eq!(again.pid, status.pid, "the running daemon is reused");

    // Requests can be in flight together; events reach every connection.
    let project = dir.path().join("proj");
    std::fs::create_dir(&project).unwrap();
    let added: Project = block_on(first.call(Request::ProjectAdd(ProjectAddParams {
        path: project.to_string_lossy().into_owned(),
        name: None,
    })))
    .unwrap();
    let renamed = first.call::<Project>(Request::ProjectUpdate(ProjectUpdateParams {
        project_id: added.id,
        jira_keys: None,
        position: None,
        name: Some("renamed".into()),
        default_agent: None,
        default_shell: None,
        run_commands: None,
        run_autostart: None,
        color: None,
        pinned: None,
    }));
    let listed = first.call::<Vec<Project>>(Request::ProjectList);
    assert_eq!(block_on(renamed).unwrap().name, "renamed");
    assert_eq!(block_on(listed).unwrap().len(), 1);
    let incoming = second.incoming();
    // The add is announced, then the rename.
    for name in ["proj", "renamed"] {
        let event = block_on(futures_lite::future::or(
            async { incoming.recv().await.ok() },
            async {
                sleep(Duration::from_secs(5)).await;
                None
            },
        ));
        match event {
            Some(Incoming::Event(Event::ProjectUpdated(project))) => {
                assert_eq!(project.name, name);
            }
            other => panic!("expected project.updated, got {other:?}"),
        }
    }

    // After `daemon.stop` the connection reports it is gone.
    block_on(first.request(Request::DaemonStop)).unwrap();
    let incoming = first.incoming();
    let closed = block_on(futures_lite::future::or(
        async {
            while incoming.recv().await.is_ok() {}
            true
        },
        async {
            sleep(Duration::from_secs(10)).await;
            false
        },
    ));
    assert!(closed, "the connection did not close after daemon.stop");
    assert!(block_on(first.request(Request::DaemonStatus)).is_err());
}

/// An update left the old daemon running (or started it again): the new UI stops it, the way
/// it understands, and starts its own.
#[test]
fn an_older_daemon_is_stopped_and_replaced() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    let older = older_daemon(&paths);
    let _stop = StopOnDrop(paths.clone());
    let launcher = DaemonLauncher::new(paths.clone(), daemon_exe()).without_notifications();
    let connection = connect_with(launcher, &paths).unwrap();
    assert!(older.join().unwrap(), "the older daemon was told to stop");
    assert_eq!(connection.hello().protocol_version, PROTOCOL_VERSION);
}

/// "Quit Mkrew" and "Restart Mkrew": `stop` returns once the lock is free, so the next start
/// gets a daemon of its own; without a daemon there is nothing to do.
#[test]
fn stop_waits_for_the_daemon_to_go_and_accepts_none() {
    let dir = tempfile::tempdir().unwrap();
    let paths = paths(dir.path());
    let _stop = StopOnDrop(paths.clone());
    let first = connect(&paths);
    stop(&paths, PROTOCOL_VERSION).unwrap();
    drop(InstanceLock::acquire(&paths.lock_file()).unwrap());
    stop(&paths, PROTOCOL_VERSION).unwrap();
    drop(first);
    assert_eq!(connect(&paths).hello().protocol_version, PROTOCOL_VERSION);
}

/// A daemon speaking protocol 1 on `paths`: it refuses any other `hello`; after `daemon.stop`
/// it closes its endpoint and, a moment later (its sessions stopping), its lock. The thread
/// returns whether it was told to stop.
fn older_daemon(paths: &Paths) -> std::thread::JoinHandle<bool> {
    std::fs::create_dir_all(&paths.data_dir).unwrap();
    let (ready_tx, ready_rx) = std::sync::mpsc::channel();
    let paths = paths.clone();
    let thread = std::thread::spawn(move || {
        let lock = InstanceLock::acquire(&paths.lock_file()).unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let stopped = runtime.block_on(async {
            let listener = mkrew_daemon::ipc::listen(&paths.socket).unwrap();
            ready_tx.send(()).unwrap();
            loop {
                if serve_as_older(listener.accept().await.unwrap()).await {
                    return true;
                }
            }
        });
        std::thread::sleep(Duration::from_millis(300));
        drop(lock);
        stopped
    });
    ready_rx.recv().unwrap();
    thread
}

/// One connection to [`older_daemon`]; `true` once it was told to stop.
async fn serve_as_older(stream: Stream) -> bool {
    let (mut rx, mut tx) = stream.split();
    let mut decoder = FrameDecoder::new();
    let mut buf = vec![0u8; 4096];
    loop {
        while let Some(frame) = decoder.next_frame().unwrap() {
            let Frame::Message(Message::Request { id, request }) = frame else {
                panic!("the older daemon got {frame:?}");
            };
            let (outcome, stop) = match request {
                Request::Hello(HelloParams {
                    protocol_version: 1,
                    ..
                }) => {
                    let hello = HelloResult {
                        daemon_version: "0.0.1".into(),
                        protocol_version: 1,
                    };
                    (Outcome::ok(&hello).unwrap(), None)
                }
                Request::Hello(params) => {
                    let message = format!(
                        "client speaks protocol {}, daemon speaks 1; restart the daemon",
                        params.protocol_version
                    );
                    (
                        Outcome::error(ErrorCode::VersionMismatch, message),
                        Some(false),
                    )
                }
                Request::DaemonStop => (Outcome::ok(&()).unwrap(), Some(true)),
                other => panic!("the older daemon got {other:?}"),
            };
            let reply = Frame::Message(Message::Response { id, outcome });
            tx.write_all(&encode(&reply).unwrap()).await.unwrap();
            if let Some(stop) = stop {
                return stop;
            }
        }
        let n = rx.read(&mut buf).await.unwrap();
        if n == 0 {
            return false;
        }
        decoder.push(&buf[..n]);
    }
}

/// A timer without a runtime: a thread that sleeps, then wakes the future.
async fn sleep(duration: Duration) {
    let (tx, rx) = async_channel::bounded::<()>(1);
    std::thread::spawn(move || {
        std::thread::sleep(duration);
        let _ = tx.send_blocking(());
    });
    let _ = rx.recv().await;
}
