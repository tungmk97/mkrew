//! Which window a start of `mkrew` opens (spec 2026-10-29 §4.5): this computer's, or the one
//! of a machine from `machines.toml`.

use mkrew_core::link::{PrLink, parse_pr_link, parse_session_link, pr_link, session_link};
use ulid::Ulid;

/// No link Mkrew writes is as long; a longer one is refused.
pub const MAX_LINK: usize = 4096;

/// What a `mkrew://` link asks the window to show. A link is untrusted input: it only opens a
/// view.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Jump {
    Session { session: Ulid, project: Ulid },
    Pr(PrLink),
}

impl Jump {
    /// The link that says this, without a machine.
    pub fn link(&self) -> String {
        match self {
            Jump::Session { session, project } => session_link(*session, *project, None),
            Jump::Pr(link) => pr_link(link),
        }
    }
}

/// The latest thing the user asked to see, by a serial: a link, a notice, a pull request, a
/// workspace, a session or a view. What waits for an answer keeps the serial it was made with,
/// so it never acts over something asked for later.
#[derive(Debug, Default)]
pub struct Intent(u64);

/// Whether something that waited may still be shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Due {
    Now,
    /// Its workspace was removed or archived meanwhile.
    Gone,
    /// The user asked for something else since.
    Old,
}

impl Intent {
    /// The user asked for something: everything older is void. Returns its serial.
    pub fn raise(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }

    /// `listed`: the workspace is still there.
    pub fn due(&self, made: u64, listed: bool) -> Due {
        match (made == self.0, listed) {
            (false, _) => Due::Old,
            (true, false) => Due::Gone,
            (true, true) => Due::Now,
        }
    }
}

/// The [`Jump`] of `link`, with the parsers of `mkrew_core::link`.
pub fn parse_link(link: &str) -> Option<Jump> {
    if link.len() > MAX_LINK {
        return None;
    }
    match parse_session_link(link) {
        Some(link) => Some(Jump::Session {
            session: link.session,
            project: link.project,
        }),
        None => parse_pr_link(link).map(Jump::Pr),
    }
}

/// Whether `arg` is meant as a pull request link, whatever follows.
fn says_pr(arg: &str) -> bool {
    let prefix = b"mkrew://pr";
    (arg.trim().as_bytes().get(..prefix.len()))
        .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launch {
    /// This computer's window, maybe jumping to a session or a pull request.
    Local { jump: Option<Jump> },
    /// The window of machine `name`.
    Machine { name: String, jump: Option<Jump> },
}

/// `args` without the program name: `[]`, `[<mkrew:// link>]`, `["--machine", name]`,
/// `["--machine", name, <link>]`; a session link with `machine=` means that machine, a pull
/// request link always means this computer. A broken pull request link names no workspace, so
/// the page says it cannot be opened. Anything else is ignored.
pub fn parse(args: &[String]) -> Launch {
    let mut machine = None;
    let mut link_machine = None;
    let mut jump = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg == "--machine" {
            machine = args.next().cloned();
        } else if jump.is_none() {
            jump = parse_link(arg).or_else(|| {
                says_pr(arg).then(|| {
                    Jump::Pr(PrLink {
                        project: Ulid::nil(),
                        pr: None,
                        thread: None,
                    })
                })
            });
            link_machine = parse_session_link(arg).and_then(|link| link.machine);
        }
    }
    if matches!(jump, Some(Jump::Pr(_))) {
        return Launch::Local { jump };
    }
    match machine.or(link_machine) {
        Some(name) => Launch::Machine { name, jump },
        None => Launch::Local { jump },
    }
}

/// The single-instance key input for a launch: `machine:<name>` (lower case, like machine
/// names are compared) or, for this computer, the daemon socket.
pub fn instance_id(launch: &Launch, socket: &str) -> String {
    match launch {
        Launch::Local { .. } => socket.to_owned(),
        Launch::Machine { name, .. } => format!("machine:{}", name.to_lowercase()),
    }
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::PrRef;

    use super::*;

    #[test]
    fn arguments_pick_the_window() {
        let s = |v: &[&str]| v.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        let (session, project) = (Ulid::new(), Ulid::new());
        assert_eq!(parse(&s(&[])), Launch::Local { jump: None });
        let local_link = mkrew_core::link::session_link(session, project, None);
        assert_eq!(
            parse(&s(&[&local_link])),
            Launch::Local {
                jump: Some(Jump::Session { session, project })
            }
        );
        assert_eq!(
            parse(&s(&["--machine", "Home PC"])),
            Launch::Machine {
                name: "Home PC".into(),
                jump: None
            }
        );
        let machine_link = mkrew_core::link::session_link(session, project, Some("Home PC"));
        assert_eq!(
            parse(&s(&[&machine_link])),
            Launch::Machine {
                name: "Home PC".into(),
                jump: Some(Jump::Session { session, project })
            }
        );
        assert_eq!(
            parse(&s(&["--machine", "Home PC", &local_link])),
            Launch::Machine {
                name: "Home PC".into(),
                jump: Some(Jump::Session { session, project })
            }
        );
        // Garbage is ignored as before (the old code ignored a non-link argument).
        assert_eq!(parse(&s(&["whatever"])), Launch::Local { jump: None });
        assert_eq!(parse(&s(&["--machine"])), Launch::Local { jump: None });
    }

    fn pr_ref(number: u64) -> PrRef {
        PrRef {
            account_id: Ulid::from_parts(1, 9),
            path: "acme/shop".into(),
            number,
        }
    }

    #[test]
    fn a_pr_link_opens_that_pr() {
        let link = PrLink {
            project: Ulid::from_parts(1, 1),
            pr: Some(pr_ref(12)),
            thread: Some("d1".into()),
        };
        let got = parse(&[pr_link(&link)]);
        assert_eq!(
            got,
            Launch::Local {
                jump: Some(Jump::Pr(link.clone()))
            }
        );
        // A pull request link is of this computer, also beside `--machine`.
        let args = ["--machine".to_owned(), "Home PC".into(), pr_link(&link)];
        assert_eq!(
            parse(&args),
            Launch::Local {
                jump: Some(Jump::Pr(link))
            }
        );
    }

    #[test]
    fn a_broken_or_over_long_pr_link_opens_the_page_and_says_so() {
        // No workspace has the nil id, so the page shows its one toast.
        let nowhere = Launch::Local {
            jump: Some(Jump::Pr(PrLink {
                project: Ulid::nil(),
                pr: None,
                thread: None,
            })),
        };
        assert_eq!(parse(&["mkrew://pr?project=x".to_owned()]), nowhere);
        let long = PrLink {
            project: Ulid::from_parts(1, 1),
            pr: Some(pr_ref(12)),
            thread: Some("x".repeat(MAX_LINK)),
        };
        assert_eq!(parse_link(&pr_link(&long)), None);
        assert_eq!(parse(&[pr_link(&long)]), nowhere);
    }

    #[test]
    fn only_the_latest_thing_asked_for_is_shown() {
        let mut intent = Intent::default();
        // A link that started the UI waits for the first listing.
        assert_eq!(intent.due(0, true), Due::Now);
        // Two jumps in a row, their answers in either order.
        let (first, second) = (intent.raise(), intent.raise());
        assert_eq!(intent.due(second, true), Due::Now);
        assert_eq!(intent.due(first, true), Due::Old);
        // The user clicked something while an answer was on its way.
        let jump = intent.raise();
        intent.raise();
        assert_eq!(intent.due(jump, true), Due::Old);
        // The workspace was removed or archived meanwhile; an old one says nothing about it.
        let jump = intent.raise();
        assert_eq!(intent.due(jump, false), Due::Gone);
        assert_eq!(intent.due(first, false), Due::Old);
    }

    #[test]
    fn instance_ids_differ_per_machine_and_keep_the_socket_for_this_computer() {
        let local = Launch::Local { jump: None };
        let home = Launch::Machine {
            name: "Home PC".into(),
            jump: None,
        };
        assert_eq!(
            instance_id(&local, r"\\.\pipe\mkrew-me"),
            r"\\.\pipe\mkrew-me"
        );
        assert_eq!(instance_id(&home, "x"), "machine:home pc");
    }
}
