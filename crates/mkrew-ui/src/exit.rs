//! "Quit Mkrew" and "Restart Mkrew" (SPEC §20J, ADR 0134): what the confirmation says, and how
//! a new Mkrew waits for the one it replaces.

use std::process::{Command, Stdio};

use anyhow::Context;

/// How Mkrew ends together with its daemon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    Quit,
    Restart,
}

impl Way {
    /// The confirming button.
    pub fn verb(self) -> &'static str {
        match self {
            Self::Quit => "Quit",
            Self::Restart => "Restart",
        }
    }

    pub fn question(self) -> &'static str {
        match self {
            Self::Quit => "Quit Mkrew and stop everything?",
            Self::Restart => "Restart Mkrew?",
        }
    }

    /// Shown while the daemon stops.
    pub fn progress(self) -> &'static str {
        match self {
            Self::Quit => "Closing Mkrew…",
            Self::Restart => "Restarting Mkrew…",
        }
    }
}

fn counted(count: usize, noun: &str) -> String {
    format!("{count} {noun}{}", if count == 1 { "" } else { "s" })
}

/// The confirmation's detail line: `agents` (of which `working`) and `terminals` still run.
pub fn prompt_detail(agents: usize, working: usize, terminals: usize) -> String {
    let mut stops = Vec::new();
    if agents > 0 {
        let mut text = counted(agents, "agent");
        if working > 0 {
            text.push_str(&format!(" ({working} working)"));
        }
        stops.push(text);
    }
    if terminals > 0 {
        stops.push(counted(terminals, "terminal"));
    }
    let mut text = format!("This stops {}.", stops.join(" and "));
    if agents > 0 {
        text.push_str(
            " Agent panes that can resume continue their conversation at the next start.",
        );
    }
    if working > 0 {
        text.push_str(" A turn in progress is cut off.");
    }
    if terminals > 0 {
        text.push_str(" Shells and run commands without autostart do not come back.");
    }
    text
}

/// Makes a new Mkrew wait until the one that started it is gone.
const AFTER_EXIT: &str = "--after-exit";

/// Starts this exe again. The new process waits in [`wait_for_previous`] until this one ended:
/// while this one lives, its tray window would take the new one for a second launch.
pub fn relaunch() -> anyhow::Result<()> {
    let exe = std::env::current_exe().context("locate the running executable")?;
    let mut command = Command::new(&exe);
    command
        .arg(AFTER_EXIT)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    mkrew_daemon::spawn::detach(&mut command);
    crate::browser::strip_own_env(&mut command);
    let mut child = command
        .spawn()
        .with_context(|| format!("start {}", exe.display()))?;
    // Never closed here: the OS closes it when this process ends, however it ends.
    std::mem::forget(child.stdin.take());
    Ok(())
}

/// Called first in `main`: a Mkrew started by [`relaunch`] returns once the old one ended.
pub fn wait_for_previous() {
    if std::env::args().nth(1).as_deref() == Some(AFTER_EXIT) {
        let _ = std::io::copy(&mut std::io::stdin().lock(), &mut std::io::sink());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_confirmation_names_only_what_stops() {
        assert_eq!(
            prompt_detail(2, 1, 1),
            "This stops 2 agents (1 working) and 1 terminal. Agent panes that can resume continue \
             their conversation at the next start. A turn in progress is cut off. Shells and run \
             commands without autostart do not come back."
        );
        assert_eq!(
            prompt_detail(0, 0, 3),
            "This stops 3 terminals. Shells and run commands without autostart do not come back."
        );
        assert_eq!(
            prompt_detail(1, 0, 0),
            "This stops 1 agent. Agent panes that can resume continue their conversation at the \
             next start."
        );
    }
}
