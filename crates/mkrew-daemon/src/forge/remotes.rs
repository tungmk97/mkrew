//! Remotes of a folder, SSH aliases, and gh's sign-in. Blocking.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::io::{self, Read};
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver};
use std::time::{Duration, Instant};

use mkrew_core::forge::parse_remote;
use mkrew_protocol::{ForgeRemote, Secret};

use super::lock;
use crate::git::GitBackend;

/// `ssh -G` answers by alias, until the daemon stops.
#[derive(Default)]
pub struct Aliases(Mutex<HashMap<String, String>>);

impl Aliases {
    /// The lower-case host behind `alias`; `alias` itself when ssh does not say.
    fn resolve(&self, alias: &str) -> String {
        // `parse_remote` refuses a leading `-`, so the alias is never an option.
        self.resolve_with(alias, || output("ssh", &["-G", alias]))
    }

    /// [`Aliases::resolve`] with `ask` for what ssh says; `Err` = it did not answer in time,
    /// which is not remembered.
    fn resolve_with(
        &self,
        alias: &str,
        ask: impl FnOnce() -> Result<Option<String>, String>,
    ) -> String {
        if let Some(host) = lock(&self.0).get(alias) {
            return host.clone();
        }
        let said = match ask() {
            Ok(said) => said,
            Err(e) => {
                tracing::warn!("{e}");
                return alias.to_ascii_lowercase();
            }
        };
        let host = said
            .and_then(|text| hostname(&text))
            .unwrap_or_else(|| alias.to_ascii_lowercase());
        lock(&self.0).insert(alias.to_owned(), host.clone());
        host
    }
}

/// The `hostname` of an `ssh -G` answer, lower case.
fn hostname(text: &str) -> Option<String> {
    let line = text.lines().find_map(|l| l.strip_prefix("hostname "))?;
    Some(line.trim().to_ascii_lowercase())
}

/// The remotes of `dir` that name a repository on a host, each with whether it goes over SSH.
pub fn of(
    git: &dyn GitBackend,
    aliases: &Aliases,
    dir: &Path,
) -> io::Result<Vec<(ForgeRemote, bool)>> {
    let remotes = git.remotes(dir)?;
    Ok(remotes
        .into_iter()
        .filter_map(|(name, url)| {
            let url = parse_remote(&url)?;
            let host = if url.ssh {
                aliases.resolve(&url.host)
            } else {
                url.host
            };
            let remote = ForgeRemote {
                name,
                host,
                path: url.path,
                port: url.port,
                http: url.http,
            };
            Some((remote, url.ssh))
        })
        .collect())
}

/// Logins of gh on github.com; empty without gh or a sign-in.
pub fn gh_logins() -> Vec<String> {
    // gh exits with 1 when any account is broken, and then may write to stderr.
    let status = run("gh", &["auth", "status", "--hostname", "github.com"]);
    let status = status.inspect_err(|e| tracing::warn!("{e}"));
    status.ok().flatten().map_or_else(Vec::new, |out| {
        let text = [out.stdout, out.stderr].concat();
        logins(&String::from_utf8_lossy(&text))
    })
}

/// The logins in the text of `gh auth status`.
fn logins(status: &str) -> Vec<String> {
    status
        .lines()
        .filter_map(|l| l.split_once("Logged in to ")?.1.split_once("account "))
        .filter_map(|(_, rest)| rest.split_whitespace().next())
        .filter(|login| valid_login(login))
        .map(str::to_owned)
        .collect()
}

/// A login that can be an argument of `gh`: never an option.
pub fn valid_login(login: &str) -> bool {
    !login.is_empty()
        && !login.starts_with('-')
        && login
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

/// `None` when gh is not signed in as `login`; `Err` says that gh did not answer.
pub fn gh_token(login: &str) -> Result<Option<Secret>, String> {
    if !valid_login(login) {
        return Ok(None);
    }
    let args = ["auth", "token", "--hostname", "github.com", "--user", login];
    let token = output("gh", &args)?;
    Ok(token
        .as_deref()
        .map(str::trim)
        .filter(|token| !token.is_empty())
        .map(|token| Secret(token.to_owned())))
}

/// Stdout of a program that succeeds.
fn output(program: &str, args: &[&str]) -> Result<Option<String>, String> {
    Ok(run(program, args)?
        .filter(|output| output.status.success())
        .map(|output| String::from_utf8_lossy(&output.stdout).into_owned()))
}

/// What a program printed, whatever its exit code; it is never logged. `None` when it cannot
/// be run, `Err` when it did not end within [`LIMIT`].
fn run(program: &str, args: &[&str]) -> Result<Option<Output>, String> {
    // As for git: on macOS the daemon's own `PATH` lacks Homebrew.
    let login_path = mkrew_core::login_path::path();
    let found = login_path.and_then(|_| mkrew_core::lookup::find(OsStr::new(program)));
    let mut command = Command::new(found.unwrap_or_else(|| program.into()));
    if let Some(path) = login_path {
        command.env("PATH", path);
    }
    command.args(args).stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt as _;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    match within(&mut command, LIMIT) {
        Ok(output) => Ok(Some(output)),
        Err(e) if e.kind() == io::ErrorKind::TimedOut => Err(format!(
            "{program} did not answer within {} seconds.",
            LIMIT.as_secs()
        )),
        Err(_) => Ok(None),
    }
}

/// Past this a `gh` or `ssh` call is ended.
const LIMIT: Duration = Duration::from_secs(15);

/// What `command` printed, when it ends within `limit`; else the process is ended and the error
/// is `TimedOut`.
fn within(command: &mut Command, limit: Duration) -> io::Result<Output> {
    let deadline = Instant::now() + limit;
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    // Read while waiting: a full pipe must not look like a hang.
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let status = loop {
        if let Some(status) = child.try_wait()? {
            break status;
        }
        if Instant::now() >= deadline {
            // It may have exited since `try_wait`; there is nothing to do then.
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::ErrorKind::TimedOut.into());
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    // A process the program started may keep a pipe open.
    let read = |pipe: Receiver<Vec<u8>>| {
        pipe.recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .map_err(|_| io::Error::from(io::ErrorKind::TimedOut))
    };
    Ok(Output {
        status,
        stdout: read(stdout)?,
        stderr: read(stderr)?,
    })
}

/// Reads `pipe` to its end on a thread.
fn drain(pipe: Option<impl Read + Send + 'static>) -> Receiver<Vec<u8>> {
    let (sender, receiver) = mpsc::channel();
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = pipe {
            // A read error ends the text early; what was read so far is still what it said.
            let _ = pipe.read_to_end(&mut bytes);
        }
        // Nobody listens any more after the limit.
        let _ = sender.send(bytes);
    });
    receiver
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gh_status_gives_each_usable_login() {
        let text = "github.com\n\
          \x20 ✓ Logged in to github.com account minh-dev (keyring)\n\
          \x20 - Active account: true\n\
          \x20 - Token: gho_************************************\n\
          \n\
          \x20 ✓ Logged in to github.com account lan (keyring)\n\
          \x20 - Active account: false\n";
        assert_eq!(logins(text), ["minh-dev", "lan"]);
        assert_eq!(logins("You are not logged into any GitHub hosts."), [""; 0]);
        // One broken account beside a healthy one.
        let broken = "github.com\n\
          \x20 X Failed to log in to github.com account old (keyring)\n\
          \x20 - The token in keyring is invalid.\n\
          \x20 ✓ Logged in to github.com account name_company (keyring)\n";
        assert_eq!(logins(broken), ["name_company"]);
        for bad in ["", "-h", "a b", "a;b"] {
            assert!(!valid_login(bad), "{bad:?}");
        }
    }

    #[test]
    fn ssh_config_answers_with_the_real_host() {
        let text = "user git\nhostname Git.Example.com\nport 22\n";
        assert_eq!(hostname(text).as_deref(), Some("git.example.com"));
        assert_eq!(hostname("user git\n"), None);
    }

    /// A program that runs for `seconds`.
    fn sleeper(seconds: u32) -> Command {
        #[cfg(windows)]
        let (program, args) = (
            "ping",
            [
                "-n".into(),
                (seconds + 1).to_string(),
                "127.0.0.1".to_string(),
            ],
        );
        #[cfg(unix)]
        let (program, args) = ("sleep", [seconds.to_string()]);
        let mut command = Command::new(program);
        command.args(args).stdin(Stdio::null());
        command
    }

    #[test]
    fn a_program_that_does_not_answer_is_ended_at_the_limit() {
        let started = std::time::Instant::now();
        let error = within(&mut sleeper(20), Duration::from_millis(300)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        assert!(started.elapsed() < Duration::from_secs(10));
        let done = within(&mut sleeper(0), Duration::from_secs(10)).unwrap();
        assert!(done.status.success());
    }

    #[test]
    fn an_alias_ssh_did_not_answer_for_is_asked_again() {
        let aliases = Aliases::default();
        let late = aliases.resolve_with("Work", || Err("ssh did not answer".into()));
        assert_eq!(late, "work");
        let said = || Ok(Some("hostname git.example.com\n".into()));
        assert_eq!(aliases.resolve_with("Work", said), "git.example.com");
    }

    #[test]
    fn a_known_alias_is_answered_without_ssh() {
        let aliases = Aliases::default();
        // No ssh could answer this: the space would be a second argument.
        lock(&aliases.0).insert("Work Alias".into(), "git.example.com".into());
        assert_eq!(aliases.resolve("Work Alias"), "git.example.com");
    }
}
