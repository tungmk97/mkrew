//! Connect to the daemon, starting it first if nothing is listening (SPEC §3, §8).
//!
//! The decision logic ([`connect_or_spawn`]) is written against the [`Launcher`] trait so it is
//! tested without processes; [`DaemonLauncher`] is the real implementation.

use std::io::ErrorKind;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use anyhow::{Context, bail};
use mkrew_core::Paths;
use mkrew_core::paths::{ENV_CONFIG_DIR, ENV_DATA_DIR, ENV_SOCKET};
use mkrew_daemon::{EXIT_ALREADY_RUNNING, InstanceLock, LockError};
use mkrew_protocol::{PROTOCOL_VERSION, Project};
use ulid::Ulid;

use crate::client::{Connection, Endpoint, OpenError};
use crate::machines::Machine;

/// How long to wait for a freshly started daemon to answer `hello`.
pub const TIMEOUT: Duration = Duration::from_secs(10);
pub const POLL: Duration = Duration::from_millis(50);

/// What [`connect_or_spawn`] needs from the outside world.
pub trait Launcher {
    type Conn;
    /// `Ok(None)` = no daemon is listening.
    fn connect(&mut self) -> anyhow::Result<Option<Self::Conn>>;
    /// Starts a detached daemon.
    fn spawn(&mut self) -> anyhow::Result<()>;
    /// `Some(code)` once the spawned daemon exited (`code` is `None` when killed by a signal).
    fn exited(&mut self) -> anyhow::Result<Option<Option<i32>>>;
}

/// Connects to a running daemon, or spawns one and waits until it answers.
///
/// A spawned daemon that exits with [`EXIT_ALREADY_RUNNING`] lost the start race to another
/// client's daemon: keep waiting for that one. Any other early exit is an error.
pub fn connect_or_spawn<L: Launcher>(
    launcher: &mut L,
    timeout: Duration,
    poll: Duration,
) -> anyhow::Result<L::Conn> {
    if let Some(conn) = launcher.connect()? {
        return Ok(conn);
    }
    launcher.spawn()?;
    let deadline = Instant::now() + timeout;
    let mut lost_race = false;
    loop {
        if let Some(conn) = launcher.connect()? {
            return Ok(conn);
        }
        if !lost_race && let Some(code) = launcher.exited()? {
            if code == Some(i32::from(EXIT_ALREADY_RUNNING)) {
                lost_race = true;
            } else {
                let code = code.map_or_else(|| "a signal".to_owned(), |c| format!("code {c}"));
                bail!("the daemon exited during startup ({code})");
            }
        }
        if Instant::now() >= deadline {
            bail!("the daemon did not answer within {}s", timeout.as_secs());
        }
        std::thread::sleep(poll);
    }
}

/// Spawns `exe` detached with `paths` passed through the environment, so the daemon serves
/// exactly the endpoint and data dir this client resolved.
pub struct DaemonLauncher {
    paths: Paths,
    exe: PathBuf,
    child: Option<Child>,
    notifications: bool,
}

impl DaemonLauncher {
    pub fn new(paths: Paths, exe: PathBuf) -> Self {
        Self {
            paths,
            exe,
            child: None,
            notifications: true,
        }
    }

    /// A spawned daemon shows no OS notifications (tests).
    pub fn without_notifications(mut self) -> Self {
        self.notifications = false;
        self
    }
}

impl Launcher for DaemonLauncher {
    type Conn = Connection;

    fn connect(&mut self) -> anyhow::Result<Option<Connection>> {
        match Connection::open(&Endpoint::Socket(self.paths.socket.clone())) {
            Ok(handshake) => Ok(Some(handshake?)),
            Err(e) if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused) => {
                Ok(None)
            }
            Err(e) => Err(e).with_context(|| format!("connect to {}", self.paths.socket)),
        }
    }

    fn spawn(&mut self) -> anyhow::Result<()> {
        let mut command = Command::new(&self.exe);
        command
            .env(ENV_DATA_DIR, &self.paths.data_dir)
            .env(ENV_CONFIG_DIR, &self.paths.config_dir)
            .env(ENV_SOCKET, &self.paths.socket)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if !self.notifications {
            command.env(mkrew_daemon::ENV_NOTIFY, "off");
        }
        mkrew_daemon::spawn::detach(&mut command);
        crate::browser::strip_own_env(&mut command);
        let child = command
            .spawn()
            .with_context(|| format!("start {}", self.exe.display()))?;
        self.child = Some(child);
        Ok(())
    }

    fn exited(&mut self) -> anyhow::Result<Option<Option<i32>>> {
        let Some(child) = &mut self.child else {
            return Ok(None);
        };
        let status = child.try_wait().context("check the daemon process")?;
        Ok(status.map(|status| status.code()))
    }
}

/// The app's startup path: the daemon next to `mkrew` (or on `PATH`), default timeouts.
pub fn connect(paths: &Paths) -> anyhow::Result<Connection> {
    let exe = mkrew_daemon::spawn::daemon_exe()?;
    connect_with(DaemonLauncher::new(paths.clone(), exe), paths)
}

/// [`connect`] with `launcher`. A daemon older than this UI (left running by an update, or by a
/// new app put over a running one) refuses its `hello` and nothing else would ever replace it:
/// it is stopped and `launcher`'s started; its agents resume there (SPEC §8). A newer daemon is
/// left alone (this app is the old one).
pub fn connect_with(mut launcher: DaemonLauncher, paths: &Paths) -> anyhow::Result<Connection> {
    let mut connected = connect_or_spawn(&mut launcher, TIMEOUT, POLL);
    if let Some(older) = connected.as_ref().err().and_then(older_daemon) {
        tracing::info!(protocol = older, "an older daemon is running: stopping it");
        connected =
            stop(paths, older).and_then(|()| connect_or_spawn(&mut launcher, TIMEOUT, POLL));
    }
    let connected = connected.with_context(|| {
        format!(
            "connect to the Mkrew daemon; see the logs in {}",
            paths.logs_dir().display()
        )
    });
    // The UI is long-lived: reap a daemon it started once that exits (no zombie on Unix).
    if let Some(mut child) = launcher.child.take() {
        std::thread::spawn(move || {
            let _ = child.wait();
        });
    }
    connected
}

/// The protocol of a daemon that refused `hello` for being older than this UI.
fn older_daemon(error: &anyhow::Error) -> Option<u32> {
    let Some(OpenError::Version { message }) = error.downcast_ref::<OpenError>() else {
        return None;
    };
    // The daemon's words since protocol 1: "client speaks protocol A, daemon speaks B; ...".
    let (_, after) = message.split_once("daemon speaks ")?;
    let digits = after.split(|c: char| !c.is_ascii_digit()).next()?;
    let speaks: u32 = digits.parse().ok()?;
    (speaks < PROTOCOL_VERSION).then_some(speaks)
}

/// How long a stopping daemon gets to stop its sessions (`KILL_GRACE` and then some) and
/// release its lock.
const STOP_TIMEOUT: Duration = Duration::from_secs(15);

/// Stops the daemon that speaks `protocol` and returns once it released its instance lock,
/// so the next start never races the exiting daemon (like `mk daemon stop`). `Ok` when none
/// runs.
pub fn stop(paths: &Paths, protocol: u32) -> anyhow::Result<()> {
    if let Err(error) = crate::client::stop_daemon(&paths.socket, protocol) {
        // Nothing listens: no daemon, or one that is already on its way out.
        let absent = error.downcast_ref::<std::io::Error>().is_some_and(|e| {
            matches!(e.kind(), ErrorKind::NotFound | ErrorKind::ConnectionRefused)
        });
        if !absent {
            return Err(error.context("stop the daemon"));
        }
    }
    let deadline = Instant::now() + STOP_TIMEOUT;
    while let Err(error) = InstanceLock::acquire(&paths.lock_file()) {
        if !matches!(error, LockError::AlreadyRunning(_)) {
            return Err(error.into());
        }
        if Instant::now() >= deadline {
            bail!("the daemon did not stop");
        }
        std::thread::sleep(POLL);
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MachineError {
    /// Show the reason (ssh's last stderr lines or the spawn error) and the hint; retry later.
    Unreachable {
        reason: String,
        hint: Option<String>,
        /// The computer answered, but has no `mk` where ssh looks for it.
        mk_missing: bool,
    },
    /// Show the message; do not retry by itself.
    Version(String),
}

/// Connects to `machine`'s daemon through `ssh … mk proxy`; never spawns anything else.
pub fn connect_machine(machine: &Machine) -> Result<Connection, MachineError> {
    let (program, args) = crate::machines::ssh_command(machine);
    // The login shell's `PATH` (macOS), so a `ProxyCommand` naming a Homebrew tool works.
    let env = mkrew_core::login_path::path()
        .and_then(|path| path.to_str())
        .map(|path| vec![("PATH".to_owned(), path.to_owned())])
        .unwrap_or_default();
    let endpoint = Endpoint::Program { program, args, env };
    let error = match Connection::open(&endpoint) {
        Ok(Ok(connection)) => return Ok(connection),
        Ok(Err(error)) => error,
        Err(error) => anyhow::Error::new(error),
    };
    Err(match error.downcast_ref::<OpenError>() {
        Some(OpenError::Version { message }) => MachineError::Version(message.clone()),
        Some(OpenError::Ended { stderr }) => ended(stderr, machine),
        Some(OpenError::Spawn { source, .. }) => MachineError::Unreachable {
            reason: format!("Cannot run ssh: {source}."),
            hint: Some(
                "Install the OpenSSH client (Windows: Settings → System → Optional features)."
                    .into(),
            ),
            mk_missing: false,
        },
        None => MachineError::Unreachable {
            reason: format!("{error:#}"),
            hint: None,
            mk_missing: false,
        },
    })
}

/// ssh ended with `stderr`: its last lines are shown, but the cause is looked for in all of it.
fn ended(stderr: &str, machine: &Machine) -> MachineError {
    MachineError::Unreachable {
        reason: last_lines(stderr, 3)
            .unwrap_or_else(|| "The connection ended before it was ready.".into()),
        hint: crate::machines::hint(stderr, machine),
        mk_missing: crate::machines::mk_missing(stderr),
    }
}

/// The last `count` non-empty lines joined with a space; `None` when there are none.
fn last_lines(text: &str, count: usize) -> Option<String> {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect();
    let from = lines.len().saturating_sub(count);
    (!lines.is_empty()).then(|| lines[from..].join(" "))
}

/// How long to wait before automatic retry number `attempt` (0-based) after a failed or lost
/// connection: 1 s, 2 s, 5 s, 10 s, then every 30 s.
pub fn backoff(attempt: u32) -> Duration {
    const STEPS: [u64; 4] = [1, 2, 5, 10];
    Duration::from_secs(STEPS.get(attempt as usize).copied().unwrap_or(30))
}

/// Closes a dialog kept over a lost connection whose workspace the daemon no longer lists.
pub fn close_gone<D>(
    dialog: &mut Option<D>,
    project: impl FnOnce(&D) -> Ulid,
    known: impl FnOnce(&Ulid) -> bool,
) {
    dialog.take_if(|dialog| !known(&project(dialog)));
}

/// The workspace to show after a lost connection came back: the one that was shown, if the
/// daemon still lists it. `None` = no choice made here (use the usual first choice).
pub fn reconnect_workspace(shown: Option<Ulid>, listed: &[Project]) -> Option<Ulid> {
    shown.filter(|id| listed.iter().any(|project| project.id == *id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn last_lines_keeps_the_last_non_empty_lines() {
        assert_eq!(last_lines("a\n\n b \nc\nd\n", 3).as_deref(), Some("b c d"));
        assert_eq!(last_lines(" \n", 3), None);
    }

    #[test]
    fn a_missing_mk_is_seen_in_the_whole_error_not_only_in_its_last_lines() {
        let machine = Machine {
            name: "Home PC".into(),
            host: "home".into(),
            mk: None,
        };
        // Windows PowerShell as the login shell: the cause is in the first line.
        let stderr = "mk : The term 'mk' is not recognized as the name of a cmdlet, function,\n\
                      script file, or operable program.\n\
                      At line:1 char:1\n\
                      + mk proxy\n\
                      + ~~\n\
                      + CategoryInfo : ObjectNotFound: (mk:String) [], CommandNotFoundException\n\
                      + FullyQualifiedErrorId : CommandNotFoundException\n";
        let MachineError::Unreachable {
            hint, mk_missing, ..
        } = ended(stderr, &machine)
        else {
            panic!("ssh ended: not reachable");
        };
        assert!(mk_missing);
        assert!(hint.is_some_and(|hint| hint.contains("mk path")));
    }

    #[test]
    fn a_dialog_closes_only_when_its_workspace_is_gone() {
        let (here, gone) = (Ulid::new(), Ulid::new());
        let known = |id: &Ulid| *id == here;
        let mut kept = Some(here);
        close_gone(&mut kept, |project| *project, known);
        assert_eq!(kept, Some(here));
        let mut dropped = Some(gone);
        close_gone(&mut dropped, |project| *project, known);
        assert_eq!(dropped, None);
    }

    #[test]
    fn backoff_grows_then_holds_at_30_seconds() {
        let secs: Vec<u64> = (0..7).map(|n| backoff(n).as_secs()).collect();
        assert_eq!(secs, [1, 2, 5, 10, 30, 30, 30]);
        assert_eq!(backoff(u32::MAX).as_secs(), 30);
    }

    fn refused(message: &str) -> anyhow::Error {
        OpenError::Version {
            message: message.to_owned(),
        }
        .into()
    }

    #[test]
    fn only_an_older_daemon_is_replaced() {
        let older = PROTOCOL_VERSION - 1;
        let words = |daemon: u32| {
            format!(
                "client speaks protocol {PROTOCOL_VERSION}, daemon speaks {daemon}; restart the daemon"
            )
        };
        assert_eq!(older_daemon(&refused(&words(older))), Some(older));
        assert_eq!(older_daemon(&refused(&words(PROTOCOL_VERSION + 1))), None);
        assert_eq!(older_daemon(&refused("something else")), None);
        // Through `connect`'s context, as `connect_or_spawn` returns it.
        let wrapped = Err::<(), _>(refused(&words(older))).context("connect");
        assert_eq!(older_daemon(&wrapped.unwrap_err()), Some(older));
        assert_eq!(older_daemon(&anyhow::anyhow!("daemon speaks 1")), None);
    }

    fn project(name: &str) -> Project {
        Project {
            id: Ulid::new(),
            name: name.to_owned(),
            path: format!("C:\\src\\{name}"),
            run_commands: Vec::new(),
            run_autostart: false,
            default_agent: None,
            default_shell: None,
            review_globs: None,
            created_at: 0,
            archived: false,
            base_ref: None,
            color: None,
            pinned: false,
            jira_keys: Vec::new(),
            position: 0,
        }
    }

    #[test]
    fn reconnect_keeps_the_shown_workspace() {
        let (a, b) = (project("a"), project("b"));
        assert_eq!(
            reconnect_workspace(Some(b.id), &[a.clone(), b.clone()]),
            Some(b.id)
        );
        // Removed meanwhile (on the other computer): fall back to the usual first choice.
        assert_eq!(
            reconnect_workspace(Some(Ulid::new()), std::slice::from_ref(&a)),
            None
        );
        assert_eq!(reconnect_workspace(None, &[a]), None);
    }

    /// Scripted outside world: `connect` fails until `up_after` polls after the spawn.
    #[derive(Default)]
    struct Fake {
        running: bool,
        up_after: Option<u32>,
        exit: Option<Option<i32>>,
        connects: u32,
        spawns: u32,
        handshake_error: bool,
    }

    impl Launcher for Fake {
        type Conn = u32;

        fn connect(&mut self) -> anyhow::Result<Option<u32>> {
            self.connects += 1;
            if self.handshake_error {
                bail!("version mismatch");
            }
            if let Some(left) = &mut self.up_after
                && self.spawns > 0
            {
                if *left == 0 {
                    self.running = true;
                } else {
                    *left -= 1;
                }
            }
            Ok(self.running.then_some(self.connects))
        }

        fn spawn(&mut self) -> anyhow::Result<()> {
            self.spawns += 1;
            Ok(())
        }

        fn exited(&mut self) -> anyhow::Result<Option<Option<i32>>> {
            Ok(self.exit)
        }
    }

    fn run(fake: &mut Fake) -> anyhow::Result<u32> {
        connect_or_spawn(fake, Duration::from_millis(200), Duration::ZERO)
    }

    #[test]
    fn running_daemon_is_used_without_spawning() {
        let mut fake = Fake {
            running: true,
            ..Fake::default()
        };
        assert_eq!(run(&mut fake).unwrap(), 1);
        assert_eq!(fake.spawns, 0);
    }

    #[test]
    fn missing_daemon_is_spawned_once_and_awaited() {
        let mut fake = Fake {
            up_after: Some(3),
            ..Fake::default()
        };
        run(&mut fake).unwrap();
        assert_eq!(fake.spawns, 1);
        assert_eq!(fake.connects, 5);
    }

    #[test]
    fn lost_start_race_waits_for_the_other_daemon() {
        let mut fake = Fake {
            up_after: Some(2),
            exit: Some(Some(i32::from(EXIT_ALREADY_RUNNING))),
            ..Fake::default()
        };
        run(&mut fake).unwrap();
        assert_eq!(fake.spawns, 1);
    }

    #[test]
    fn crashed_daemon_is_an_error() {
        let mut fake = Fake {
            exit: Some(Some(1)),
            ..Fake::default()
        };
        let error = run(&mut fake).unwrap_err().to_string();
        assert!(error.contains("exited during startup (code 1)"), "{error}");
    }

    #[test]
    fn silent_daemon_times_out() {
        let mut fake = Fake::default();
        let error = run(&mut fake).unwrap_err().to_string();
        assert!(error.contains("did not answer"), "{error}");
        assert_eq!(fake.spawns, 1);
    }

    #[test]
    fn handshake_error_is_not_retried() {
        let mut fake = Fake {
            handshake_error: true,
            ..Fake::default()
        };
        let error = run(&mut fake).unwrap_err().to_string();
        assert!(error.contains("version mismatch"), "{error}");
        assert_eq!((fake.connects, fake.spawns), (1, 0));
    }
}
