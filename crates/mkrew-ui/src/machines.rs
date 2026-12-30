//! The machines a window can open (spec 2026-10-29 §4): `<config>/mkrew/machines.toml`,
//! read and written by the UI only, the ssh command for one machine, advice for ssh's usual
//! failures, and the state lines a machine window sends to the window that started it.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::menu::Dot;

pub const MACHINES_FILE: &str = "machines.toml";
/// The name of this computer's window; no machine may take it.
pub const THIS_COMPUTER: &str = "This computer";
pub const MAX_NAME: usize = 40;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Machine {
    pub name: String,
    pub host: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mk: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Machines {
    pub list: Vec<Machine>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Name,
    Host,
    Mk,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invalid {
    pub field: Field,
    pub message: String,
}

#[derive(Default, Serialize, Deserialize)]
struct File {
    #[serde(default, rename = "machine")]
    machine: Vec<Machine>,
}

impl Machines {
    /// `Ok(empty)` when the file is missing; `Err(text with file and line)` when broken.
    pub fn load(config_dir: &Path) -> Result<Self, String> {
        let path = config_dir.join(MACHINES_FILE);
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(format!("{}: {e}", path.display())),
        };
        // `toml`'s error names the line and column.
        let file: File = toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut machines = Self::default();
        for machine in file.machine {
            let name = machine.name.clone();
            machines
                .add(machine)
                .map_err(|e| format!("{}: machine {name:?}: {}", path.display(), e.message))?;
        }
        Ok(machines)
    }

    pub fn save(&self, config_dir: &Path) -> std::io::Result<()> {
        std::fs::create_dir_all(config_dir)?;
        let text = toml::to_string(&File {
            machine: self.list.clone(),
        })
        .map_err(std::io::Error::other)?;
        std::fs::write(config_dir.join(MACHINES_FILE), text)
    }

    /// Trims, validates against the others, appends.
    pub fn add(&mut self, machine: Machine) -> Result<(), Invalid> {
        let name = machine.name.trim().to_owned();
        let host = machine.host.trim().to_owned();
        let mk = machine
            .mk
            .map(|mk| mk.trim().to_owned())
            .filter(|mk| !mk.is_empty());
        let invalid = |field, message: &str| {
            Err(Invalid {
                field,
                message: message.into(),
            })
        };
        if name.is_empty() {
            return invalid(Field::Name, "Enter a name.");
        }
        if name.chars().count() > MAX_NAME {
            return invalid(Field::Name, "Use at most 40 characters.");
        }
        if same_name(&name, THIS_COMPUTER) || self.get(&name).is_some() {
            return invalid(Field::Name, "That name is already used.");
        }
        if host.is_empty() {
            return invalid(
                Field::Host,
                "Enter the SSH host (name, user@host or a ~/.ssh/config alias).",
            );
        }
        if host.starts_with('-') || host.chars().any(char::is_whitespace) {
            return invalid(
                Field::Host,
                "A host has no spaces and does not start with \"-\".",
            );
        }
        if mk.as_deref().is_some_and(|mk| mk.starts_with('-')) {
            return invalid(Field::Mk, "A path does not start with \"-\".");
        }
        // ssh joins the remote command into one line for the remote shell: a space would split
        // the path there.
        if mk
            .as_deref()
            .is_some_and(|mk| mk.chars().any(char::is_whitespace))
        {
            return invalid(
                Field::Mk,
                "Use a path without spaces, or put mk on the PATH there.",
            );
        }
        self.list.push(Machine { name, host, mk });
        Ok(())
    }

    /// Replaces the machine `name` in its place, validated like [`Machines::add`]; nothing
    /// changes when it is refused.
    pub fn update(&mut self, name: &str, machine: Machine) -> Result<(), Invalid> {
        let Some(at) = self.list.iter().position(|m| same_name(&m.name, name)) else {
            return Err(Invalid {
                field: Field::Name,
                message: format!("{name} is no longer in the machine list."),
            });
        };
        let mut others = self.clone();
        others.list.remove(at);
        others.add(machine)?;
        if let Some(machine) = others.list.pop() {
            self.list[at] = machine;
        }
        Ok(())
    }

    /// Removes `name` (trimmed, compared like [`same_name`]); `false` when there is none.
    pub fn remove(&mut self, name: &str) -> bool {
        let name = name.trim();
        let before = self.list.len();
        self.list.retain(|m| !same_name(&m.name, name));
        self.list.len() != before
    }

    pub fn get(&self, name: &str) -> Option<&Machine> {
        self.list.iter().find(|m| same_name(&m.name, name))
    }
}

/// Whether two machine names are the same: Unicode lower case, like the instance id of the
/// machine's window ([`crate::launch::instance_id`]).
pub fn same_name(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

/// What a window shows, for its OS title.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TitleOf<'a> {
    /// The one window with every workspace, or a window with nothing to name yet.
    App,
    /// A window per workspace (ADR 0115).
    Workspace(&'a str),
    /// The active tab of a detached window.
    Tab(&'a str),
}

/// The OS title (taskbar, Alt+Tab): it always names the computer, `None` = this one.
pub fn window_title(of: TitleOf<'_>, machine: Option<&str>) -> String {
    let computer = machine.unwrap_or(THIS_COMPUTER);
    match of {
        TitleOf::App => format!("Mkrew - {computer}"),
        TitleOf::Workspace(name) => format!("{name} - {computer} - Mkrew"),
        TitleOf::Tab(title) => format!("{title} - {computer}"),
    }
}

/// The computers the workspace switcher lists: `None` in another computer's window, which does
/// not manage them; none while the file is broken.
pub fn switcher_list(
    machines: &Result<Machines, String>,
    machine_window: bool,
) -> Option<&[Machine]> {
    (!machine_window).then(|| machines.as_ref().map_or(&[][..], |m| m.list.as_slice()))
}

/// The dot of a computer in a menu; a window that never ran counts as closed.
pub fn menu_dot(state: Option<&MachineState>) -> Dot {
    match state {
        Some(MachineState::Connected) => Dot::Running,
        Some(MachineState::Connecting | MachineState::Reconnecting) => Dot::Waiting,
        Some(MachineState::Unreachable(_) | MachineState::Version(_)) => Dot::Exited,
        Some(MachineState::Closed) | None => Dot::Stopped,
    }
}

/// `ssh` and its arguments for `machine` (spec §4.3).
pub fn ssh_command(machine: &Machine) -> (String, Vec<String>) {
    let mut args: Vec<String> = [
        "-T",
        "-o",
        "ConnectTimeout=10",
        "-o",
        "BatchMode=yes",
        "-o",
        "StrictHostKeyChecking=accept-new",
        "-o",
        "ServerAliveInterval=15",
        "-o",
        "ServerAliveCountMax=3",
        "--",
    ]
    .map(String::from)
    .into();
    args.push(machine.host.clone());
    args.push(machine.mk.clone().unwrap_or_else(|| "mk".into()));
    args.push("proxy".into());
    ("ssh".into(), args)
}

/// Whether ssh reached the computer but found no `mk` there (`stderr` in full; a refused login
/// or host key is another cause, whatever else it says).
pub fn mk_missing(stderr: &str) -> bool {
    let text = stderr.to_lowercase();
    !text.contains("permission denied")
        && !text.contains("host key verification failed")
        && text.contains("mk")
        && ["not found", "not recognized", "no such file"]
            .iter()
            .any(|sign| text.contains(sign))
}

/// One line of advice for ssh's stderr, if a known failure.
pub fn hint(stderr: &str, machine: &Machine) -> Option<String> {
    let text = stderr.to_lowercase();
    let has = |needle: &str| text.contains(needle);
    let name = &machine.name;
    if has("permission denied") {
        Some(format!(
            "Add this computer's SSH key to {name} (ssh-copy-id, or its authorized_keys)."
        ))
    } else if has("host key verification failed") || has("remote host identification has changed") {
        // `user@` is only for ssh's login; the key of the host is stored without it.
        let host = machine
            .host
            .rsplit_once('@')
            .map_or(machine.host.as_str(), |(_, host)| host);
        Some(format!(
            "{name}'s host key changed. If that is expected, remove the old key with `ssh-keygen -R {host}`."
        ))
    } else if mk_missing(stderr) {
        Some(format!(
            "Mkrew's `mk` is not on {name}'s PATH for SSH. Set the mk path for this machine."
        ))
    } else if has("connection refused") {
        Some(format!(
            "{name} answers but runs no SSH server. Start it there (OpenSSH Server, Remote Login, openssh-server)."
        ))
    } else if has("could not resolve hostname") || has("timed out") || has("no route to host") {
        Some(format!(
            "{name} is offline or not reachable from here (Tailscale up? Same network?)."
        ))
    } else {
        None
    }
}

/// What a machine window tells the launcher on its stdout, one per line (spec §4.5).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MachineState {
    Connecting,
    Connected,
    Reconnecting,
    Unreachable(String),
    Version(String),
    /// Set by the launcher only, when the child exited.
    Closed,
}

impl MachineState {
    pub fn line(&self) -> String {
        let one_line = |text: &str| text.replace(['\r', '\n'], " ");
        match self {
            Self::Connecting => "connecting".into(),
            Self::Connected => "connected".into(),
            Self::Reconnecting => "reconnecting".into(),
            Self::Unreachable(text) => format!("unreachable {}", one_line(text)),
            Self::Version(text) => format!("version {}", one_line(text)),
            Self::Closed => "closed".into(),
        }
    }

    pub fn parse(line: &str) -> Option<Self> {
        let line = line.trim_end_matches(['\r', '\n']);
        match line {
            "connecting" => return Some(Self::Connecting),
            "connected" => return Some(Self::Connected),
            "reconnecting" => return Some(Self::Reconnecting),
            "closed" => return Some(Self::Closed),
            _ => {}
        }
        if let Some(text) = line.strip_prefix("unreachable ") {
            Some(Self::Unreachable(text.into()))
        } else {
            line.strip_prefix("version ")
                .map(|text| Self::Version(text.into()))
        }
    }

    /// What a machine window reports when it starts an attempt after `attempts` failed or lost
    /// ones: "connecting" for the first; "reconnecting" for a retry only when the machine was
    /// connected before, else `None` (the last "unreachable" stays, no flicker).
    pub fn when_connecting(attempts: u32, was_connected: bool) -> Option<Self> {
        match (attempts, was_connected) {
            (0, _) => Some(Self::Connecting),
            (_, true) => Some(Self::Reconnecting),
            (_, false) => None,
        }
    }

    /// "Connected", "Not reachable: …", … for the Machines page and the tray.
    pub fn label(&self) -> String {
        match self {
            Self::Connecting => "Connecting…".into(),
            Self::Connected => "Connected".into(),
            Self::Reconnecting => "Reconnecting…".into(),
            Self::Unreachable(text) => format!("Not reachable: {text}"),
            Self::Version(text) => format!("Version differs: {text}"),
            Self::Closed => "Window closed".into(),
        }
    }

    /// [`Self::label`] without the reason: one short line for the tray menu.
    pub fn short_label(&self) -> &'static str {
        match self {
            Self::Connecting => "Connecting…",
            Self::Connected => "Connected",
            Self::Reconnecting => "Reconnecting…",
            Self::Unreachable(_) => "Not reachable",
            Self::Version(_) => "Version differs",
            Self::Closed => "Window closed",
        }
    }
}

/// The toast of an entry that opens files on this computer (Zed, Explorer, Reveal, Follow,
/// Open transcript) in the window of `machine` (spec §6.4).
pub fn opens_local_files_only(machine: &str) -> String {
    format!("Opens files on this computer only; {machine} is another computer.")
}

/// The toast of files dropped on a pane, or pasted as a file list, in the window of `machine`.
pub fn local_files_refused(machine: &str) -> String {
    format!("These files are on this computer; {machine} cannot read them.")
}

/// The line at the top of the Settings pages in the window of `machine`: the dialog edits this
/// computer's `settings.toml`; the daemon behind the window reads its own, but the toasts of
/// this window follow this computer's `[notify]`.
pub fn daemon_settings_note(machine: &str) -> String {
    format!(
        "Retention, features and other daemon settings are {machine}'s own; change them on {machine}. Notifications from this window follow this computer's settings."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switcher_lists_computers_in_this_computers_window_only() {
        let mut two = Machines::default();
        two.add(machine("Home PC", "home")).unwrap();
        two.add(machine("Work", "work")).unwrap();
        let two = Ok(two);
        assert_eq!(switcher_list(&two, false).unwrap().len(), 2);
        assert_eq!(switcher_list(&two, true), None);
        let empty = Ok(Machines::default());
        assert_eq!(switcher_list(&empty, false), Some(&[][..]));
        let broken = Err("machines.toml: bad".to_owned());
        assert_eq!(
            switcher_list(&broken, false),
            Some(&[][..]),
            "Connect still shows"
        );

        assert_eq!(menu_dot(None), Dot::Stopped);
        assert_eq!(menu_dot(Some(&MachineState::Connected)), Dot::Running);
        assert_eq!(menu_dot(Some(&MachineState::Reconnecting)), Dot::Waiting);
        assert_eq!(
            menu_dot(Some(&MachineState::Unreachable("x".into()))),
            Dot::Exited
        );
    }

    #[test]
    fn an_update_keeps_the_order_and_checks_like_add() {
        let mut machines = Machines::default();
        machines.add(machine("Home PC", "home")).unwrap();
        machines.add(machine("Work", "work")).unwrap();
        machines
            .update("Home PC", machine("Home PC", " me@home "))
            .unwrap();
        assert_eq!(machines.list[0].host, "me@home");
        assert_eq!(machines.list[1].name, "Work");

        let before = machines.clone();
        let refused = machines.update("Home PC", machine("Home PC", "-oProxy"));
        assert_eq!(refused.unwrap_err().field, Field::Host);
        assert_eq!(machines, before, "a refused update changes nothing");
        let gone = machines.update("Laptop", machine("Laptop", "l"));
        assert_eq!(gone.unwrap_err().field, Field::Name);
    }

    #[test]
    fn a_missing_mk_is_told_apart() {
        assert!(mk_missing("bash: mk: command not found"));
        assert!(mk_missing("'mk' is not recognized as an internal command"));
        assert!(!mk_missing("Permission denied (publickey)."));
        assert!(!mk_missing("Could not resolve hostname home"));
        // Another cause wins, as in the hint: the path of a key names a user "mk" here.
        assert!(!mk_missing(
            "Warning: Identity file /home/mk/.ssh/id not accessible: No such file or directory.\n\
             me@home: Permission denied (publickey)."
        ));
    }

    #[test]
    fn every_window_title_names_its_computer() {
        let cases = [
            (TitleOf::App, None, "Mkrew - This computer"),
            (TitleOf::App, Some("Home PC"), "Mkrew - Home PC"),
            (
                TitleOf::Workspace("shop"),
                None,
                "shop - This computer - Mkrew",
            ),
            (
                TitleOf::Workspace("shop"),
                Some("Home PC"),
                "shop - Home PC - Mkrew",
            ),
            (TitleOf::Tab("Fix login"), None, "Fix login - This computer"),
            (
                TitleOf::Tab("Fix login"),
                Some("Home PC"),
                "Fix login - Home PC",
            ),
        ];
        for (of, machine, title) in cases {
            assert_eq!(window_title(of, machine), title);
        }
    }

    #[test]
    fn the_short_label_drops_the_reason_and_the_long_one_keeps_it() {
        let cases = [
            (MachineState::Connecting, "Connecting…", "Connecting…"),
            (MachineState::Connected, "Connected", "Connected"),
            (MachineState::Reconnecting, "Reconnecting…", "Reconnecting…"),
            (
                MachineState::Unreachable("Permission denied".into()),
                "Not reachable",
                "Not reachable: Permission denied",
            ),
            (
                MachineState::Version("protocol 49".into()),
                "Version differs",
                "Version differs: protocol 49",
            ),
            (MachineState::Closed, "Window closed", "Window closed"),
        ];
        for (state, short, long) in cases {
            assert_eq!(state.short_label(), short);
            assert_eq!(state.label(), long);
        }
    }

    fn machine(name: &str, host: &str) -> Machine {
        Machine {
            name: name.into(),
            host: host.into(),
            mk: None,
        }
    }

    #[test]
    fn validation_refuses_options_spaces_duplicates_and_the_reserved_name() {
        let mut machines = Machines::default();
        machines.add(machine(" Home PC ", " home-pc ")).unwrap();
        assert_eq!(machines.list[0], machine("Home PC", "home-pc"), "trimmed");
        let refused = |m: Machine| machines.clone().add(m).unwrap_err().field;
        assert_eq!(refused(machine("", "x")), Field::Name);
        assert_eq!(refused(machine(&"n".repeat(41), "x")), Field::Name);
        assert_eq!(
            refused(machine("home pc", "other")),
            Field::Name,
            "case-insensitive duplicate"
        );
        assert_eq!(refused(machine("This computer", "x")), Field::Name);
        assert_eq!(refused(machine("A", "")), Field::Host);
        assert_eq!(refused(machine("A", "-oProxyCommand=calc")), Field::Host);
        assert_eq!(refused(machine("A", "user@host evil")), Field::Host);
        let mut bad_mk = machine("A", "h");
        bad_mk.mk = Some("-x".into());
        assert_eq!(refused(bad_mk), Field::Mk);
        let mut blank_mk = machine("A", "h");
        blank_mk.mk = Some("  ".into());
        machines.add(blank_mk).unwrap();
        assert_eq!(machines.get("a").unwrap().mk, None, "blank mk = default");
    }

    #[test]
    fn save_writes_load_reads_and_a_missing_file_is_empty() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Machines::load(dir.path()).unwrap(), Machines::default());
        let mut machines = Machines::default();
        machines.add(machine("Home PC", "home-pc")).unwrap();
        let mut ubuntu = machine("Ubuntu", "me@box");
        ubuntu.mk = Some("~/.local/opt/mkrew/bin/mk".into());
        machines.add(ubuntu).unwrap();
        machines.save(dir.path()).unwrap();
        assert_eq!(Machines::load(dir.path()).unwrap(), machines);
        assert!(machines.remove("home pc"));
        assert!(!machines.remove("nope"));
    }

    #[test]
    fn a_broken_file_names_the_file_and_line_and_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join(MACHINES_FILE);
        for broken in [
            "[[machine]]\nname = \"A\"\nhost = \n",
            "[[machine]]\nname = \"A\"\nhost = \"-oX\"\n",
            "[[machine]]\nname = \"A\"\nhost = \"h\"\n[[machine]]\nname = \"a\"\nhost = \"h2\"\n",
        ] {
            std::fs::write(&file, broken).unwrap();
            let error = Machines::load(dir.path()).unwrap_err();
            assert!(error.contains(MACHINES_FILE), "{error}");
            assert_eq!(std::fs::read_to_string(&file).unwrap(), broken);
        }
    }

    #[test]
    fn ssh_args_put_the_double_dash_before_the_host() {
        let (program, args) = ssh_command(&machine("Home PC", "me@home-pc"));
        assert_eq!(program, "ssh");
        assert_eq!(
            args,
            [
                "-T",
                "-o",
                "ConnectTimeout=10",
                "-o",
                "BatchMode=yes",
                "-o",
                "StrictHostKeyChecking=accept-new",
                "-o",
                "ServerAliveInterval=15",
                "-o",
                "ServerAliveCountMax=3",
                "--",
                "me@home-pc",
                "mk",
                "proxy",
            ]
        );
        let mut custom = machine("U", "box");
        custom.mk = Some("/opt/mkrew/bin/mk".into());
        let (_, args) = ssh_command(&custom);
        assert_eq!(args[args.len() - 2..], ["/opt/mkrew/bin/mk", "proxy"]);
    }

    #[test]
    fn names_fold_unicode_case_and_remove_trims() {
        let mut machines = Machines::default();
        machines.add(machine("Büro", "h")).unwrap();
        assert_eq!(
            machines
                .clone()
                .add(machine("BÜRO", "h2"))
                .unwrap_err()
                .field,
            Field::Name
        );
        assert!(machines.get("büro").is_some());
        assert!(machines.remove("  BÜRO "));
        assert!(machines.list.is_empty());
    }

    #[test]
    fn an_mk_path_with_a_space_is_refused() {
        let mut spaced = machine("A", "h");
        spaced.mk = Some("/opt/my tools/mk".into());
        let error = Machines::default().add(spaced).unwrap_err();
        assert_eq!(error.field, Field::Mk);
        assert_eq!(
            error.message,
            "Use a path without spaces, or put mk on the PATH there."
        );
    }

    #[test]
    fn hints_match_the_usual_ssh_failures() {
        let m = machine("Home PC", "home-pc");
        let hint = |text: &str| hint(text, &m).unwrap_or_default();
        assert!(hint("me@home-pc: Permission denied (publickey).").contains("SSH key"));
        assert!(hint("Host key verification failed.").contains("ssh-keygen -R home-pc`"));
        assert!(
            hint("@@@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @@@")
                .contains("ssh-keygen -R")
        );
        // The login name is not part of the key's host; an alias or host:port stays as is.
        let key_of = |host: &str| {
            super::hint("Host key verification failed.", &machine("Box", host)).unwrap_or_default()
        };
        assert!(key_of("me@box").contains("ssh-keygen -R box`"));
        assert!(key_of("box:2222").contains("ssh-keygen -R box:2222`"));
        assert!(key_of("alias").contains("ssh-keygen -R alias`"));
        assert!(hint("bash: line 1: mk: command not found").contains("mk path"));
        assert!(
            hint("'mk' is not recognized as an internal or external command").contains("mk path")
        );
        assert!(
            hint("ssh: Could not resolve hostname home-pc: Name or service not known")
                .contains("offline")
        );
        assert!(
            hint("ssh: connect to host home-pc port 22: Connection timed out").contains("offline")
        );
        assert!(
            hint("ssh: connect to host home-pc port 22: Connection refused").contains("SSH server")
        );
        assert_eq!(hint("something else"), "");
    }

    #[test]
    fn state_lines_round_trip() {
        for state in [
            MachineState::Connecting,
            MachineState::Connected,
            MachineState::Reconnecting,
            MachineState::Unreachable("Permission denied (publickey).".into()),
            MachineState::Version("Home PC speaks protocol 51, this computer 50.".into()),
            MachineState::Closed,
        ] {
            let line = state.line();
            assert!(!line.contains('\n'), "{line}");
            assert_eq!(MachineState::parse(&line), Some(state));
        }
        assert_eq!(
            MachineState::Unreachable("a\nb".into()).line(),
            MachineState::Unreachable("a b".into()).line(),
            "newlines folded"
        );
        assert_eq!(MachineState::parse("garbage"), None);
    }

    #[test]
    fn only_a_machine_that_was_connected_reports_reconnecting() {
        assert_eq!(
            MachineState::when_connecting(0, false),
            Some(MachineState::Connecting)
        );
        assert_eq!(MachineState::when_connecting(3, false), None);
        assert_eq!(
            MachineState::when_connecting(1, true),
            Some(MachineState::Reconnecting)
        );
    }
    #[test]
    fn refusals_and_the_settings_note_name_the_machine() {
        assert_eq!(
            opens_local_files_only("Home PC"),
            "Opens files on this computer only; Home PC is another computer."
        );
        assert_eq!(
            local_files_refused("Home PC"),
            "These files are on this computer; Home PC cannot read them."
        );
        assert_eq!(
            daemon_settings_note("Home PC"),
            "Retention, features and other daemon settings are Home PC's own; change them on Home PC. Notifications from this window follow this computer's settings."
        );
    }
}
