//! Remotes of a folder, SSH aliases, and gh's sign-in. Blocking.

use std::collections::HashMap;
use std::ffi::OsStr;
use std::io;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::sync::Mutex;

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
        if let Some(host) = lock(&self.0).get(alias) {
            return host.clone();
        }
        // `parse_remote` refuses a leading `-`, so the alias is never an option.
        let host = output("ssh", &["-G", alias])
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
            };
            Some((remote, url.ssh))
        })
        .collect())
}

/// Logins of gh on github.com; empty without gh or a sign-in.
pub fn gh_logins() -> Vec<String> {
    // gh exits with 1 when any account is broken, and then may write to stderr.
    let status = run("gh", &["auth", "status", "--hostname", "github.com"]);
    status.map_or_else(Vec::new, |out| {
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

pub fn gh_token(login: &str) -> Option<Secret> {
    if !valid_login(login) {
        return None;
    }
    let args = ["auth", "token", "--hostname", "github.com", "--user", login];
    let token = output("gh", &args)?;
    let token = token.trim();
    (!token.is_empty()).then(|| Secret(token.to_owned()))
}

/// Stdout of a program that succeeds.
fn output(program: &str, args: &[&str]) -> Option<String> {
    let output = run(program, args)?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

/// What a program printed, whatever its exit code; it is never logged.
fn run(program: &str, args: &[&str]) -> Option<Output> {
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
    command.output().ok()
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

    #[test]
    fn a_known_alias_is_answered_without_ssh() {
        let aliases = Aliases::default();
        // No ssh could answer this: the space would be a second argument.
        lock(&aliases.0).insert("Work Alias".into(), "git.example.com".into());
        assert_eq!(aliases.resolve("Work Alias"), "git.example.com");
    }
}
