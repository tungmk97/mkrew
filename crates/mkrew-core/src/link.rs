//! `mkrew://` links (ADR 0079). A Windows toast opens `mkrew://session/<session>?project=<project>`;
//! `mkrew.exe` started with it shows that session's pane (in the running UI, or a new one).
//! A toast about pull requests opens `mkrew://pr?project=<project>` ([`pr_link`]).

use mkrew_protocol::PrRef;
use serde::Serialize;
use ulid::Ulid;

/// The URL scheme registered for Mkrew on Windows.
pub const SCHEME: &str = "mkrew";

/// A parsed [`session_link`]. `machine` names the machine the session runs on (None: this computer).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionLink {
    pub session: Ulid,
    pub project: Ulid,
    pub machine: Option<String>,
}

/// The link a toast of `session` (in workspace `project`, on `machine`) opens.
pub fn session_link(session: Ulid, project: Ulid, machine: Option<&str>) -> String {
    let mut link = format!("{SCHEME}://session/{session}?project={project}");
    if let Some(machine) = machine {
        link.push_str("&machine=");
        encode(&mut link, machine);
    }
    link
}

/// Appends `text`, percent-encoded.
fn encode(link: &mut String, text: &str) {
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            link.push(byte as char);
        } else {
            link.push_str(&format!("%{byte:02X}"));
        }
    }
}

/// A parsed [`pr_link`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PrLink {
    pub project: Ulid,
    /// `None` = the page of all pull requests.
    pub pr: Option<PrRef>,
    /// Only with a `pr`.
    pub thread: Option<String>,
}

/// The link a toast about pull requests opens.
pub fn pr_link(link: &PrLink) -> String {
    let mut out = format!("{SCHEME}://pr?project={}", link.project);
    if let Some(pr) = &link.pr {
        out.push_str(&format!("&account={}&path=", pr.account_id));
        encode(&mut out, &pr.path);
        out.push_str(&format!("&number={}", pr.number));
        if let Some(thread) = &link.thread {
            out.push_str("&thread=");
            encode(&mut out, thread);
        }
    }
    out
}

/// The [`PrLink`] in `link`; `None` for anything [`pr_link`] does not write, but for the case
/// of the scheme, one `/` after `pr` and surrounding whitespace.
pub fn parse_pr_link(link: &str) -> Option<PrLink> {
    let rest = after_scheme(link)?.strip_prefix("pr")?;
    let rest = rest.strip_prefix('/').unwrap_or(rest);
    let mut fields = rest.strip_prefix("?project=")?.split('&');
    let project = Ulid::from_string(fields.next()?).ok()?;
    let mut field = fields.next();
    let mut pr = None;
    if let Some(account) = field.and_then(|f| f.strip_prefix("account=")) {
        let account_id = Ulid::from_string(account).ok()?;
        let path = canonical(fields.next()?.strip_prefix("path=")?)?;
        if path.split('/').any(|part| matches!(part, "" | "." | "..")) {
            return None;
        }
        let digits = fields.next()?.strip_prefix("number=")?;
        let number: u64 = digits.parse().ok()?;
        if number == 0 || number.to_string() != digits {
            return None;
        }
        pr = Some(PrRef {
            account_id,
            path,
            number,
        });
        field = fields.next();
    }
    let thread = match field {
        Some(field) if pr.is_some() => Some(canonical(field.strip_prefix("thread=")?)?),
        Some(_) => return None,
        None => None,
    };
    fields.next().is_none().then_some(PrLink {
        project,
        pr,
        thread,
    })
}

/// [`decode`] of a text written by [`encode`] that holds no control character.
fn canonical(text: &str) -> Option<String> {
    let value = decode(text)?;
    let mut again = String::with_capacity(text.len());
    encode(&mut again, &value);
    (again == text && !value.contains(char::is_control)).then_some(value)
}

/// What follows `mkrew://` in `link`.
fn after_scheme(link: &str) -> Option<&str> {
    let (scheme, rest) = link.trim().split_once("://")?;
    scheme.eq_ignore_ascii_case(SCHEME).then_some(rest)
}

/// The [`SessionLink`] in `link`; `None` for anything else. The scheme is
/// case-insensitive and one `/` may follow the session id (Windows may pass either);
/// surrounding whitespace is ignored. Only `machine` may follow `project`.
pub fn parse_session_link(link: &str) -> Option<SessionLink> {
    let (session, query) = after_scheme(link)?
        .strip_prefix("session/")?
        .split_once('?')?;
    let session = session.strip_suffix('/').unwrap_or(session);
    let query = query.strip_prefix("project=")?;
    let (project, machine) = match query.split_once("&machine=") {
        Some((project, machine)) => (project, Some(decode(machine)?)),
        None => (query, None),
    };
    Some(SessionLink {
        session: Ulid::from_string(session).ok()?,
        project: Ulid::from_string(project).ok()?,
        machine,
    })
}

/// Strict percent-decoding: a raw `&`, a bad `%`, non-UTF-8 bytes or an empty result give `None`.
fn decode(text: &str) -> Option<String> {
    let mut bytes = Vec::with_capacity(text.len());
    let mut input = text.bytes();
    while let Some(byte) = input.next() {
        match byte {
            b'&' => return None,
            b'%' => {
                let hex = [input.next()?, input.next()?];
                bytes.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
            }
            _ => bytes.push(byte),
        }
    }
    String::from_utf8(bytes)
        .ok()
        .filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_link_round_trips() {
        let (session, project) = (Ulid::new(), Ulid::new());
        let link = session_link(session, project, None);
        assert_eq!(link, format!("mkrew://session/{session}?project={project}"));
        let parsed = parse_session_link(&link).unwrap();
        assert_eq!(
            (parsed.session, parsed.project, parsed.machine),
            (session, project, None)
        );
    }

    #[test]
    fn a_machine_link_round_trips_and_old_links_have_no_machine() {
        let (session, project) = (Ulid::new(), Ulid::new());
        let link = session_link(session, project, Some("Home PC & co"));
        assert_eq!(
            link,
            format!("mkrew://session/{session}?project={project}&machine=Home%20PC%20%26%20co")
        );
        let parsed = parse_session_link(&link).unwrap();
        assert_eq!((parsed.session, parsed.project), (session, project));
        assert_eq!(parsed.machine.as_deref(), Some("Home PC & co"));
        let old =
            parse_session_link(&format!("mkrew://session/{session}?project={project}")).unwrap();
        assert_eq!(old.machine, None);
        assert!(
            parse_session_link(&format!(
                "mkrew://session/{session}?project={project}&machine="
            ))
            .is_none()
        );
        assert!(
            parse_session_link(&format!(
                "mkrew://session/{session}?project={project}&machine=%zz"
            ))
            .is_none()
        );
    }

    #[test]
    fn the_forms_windows_may_pass_are_accepted() {
        let (session, project) = (Ulid::new(), Ulid::new());
        for link in [
            format!("MKREW://session/{session}?project={project}"),
            format!("mkrew://session/{session}/?project={project}"),
            format!("  mkrew://session/{session}?project={project} "),
        ] {
            let parsed = parse_session_link(&link).unwrap();
            assert_eq!(
                (parsed.session, parsed.project),
                (session, project),
                "{link}"
            );
            assert_eq!(parsed.machine, None, "{link}");
        }
    }

    #[test]
    fn a_pr_link_survives_odd_names() {
        let link = PrLink {
            project: Ulid::from_parts(1, 1),
            pr: Some(PrRef {
                account_id: Ulid::from_parts(1, 2),
                path: "nhóm/a&b/shop".into(),
                number: 12,
            }),
            thread: Some("d/1?x".into()),
        };
        assert_eq!(parse_pr_link(&pr_link(&link)), Some(link.clone()));
        let page = PrLink {
            pr: None,
            thread: None,
            ..link
        };
        assert_eq!(parse_pr_link(&pr_link(&page)), Some(page));
        assert_eq!(parse_pr_link("mkrew://session/x?project=y"), None);
        // The other parser does not take it for a session.
        assert_eq!(parse_session_link("mkrew://pr?project=x"), None);
    }

    #[test]
    fn a_broken_pr_link_is_rejected() {
        let id = Ulid::from_parts(1, 1);
        let start = format!("mkrew://pr?project={id}");
        let at = format!("{start}&account={id}");
        assert!(parse_pr_link(&format!("{at}&path=acme%2Fshop&number=1")).is_some());
        // Windows may pass the scheme in any case and add a `/`.
        assert!(parse_pr_link(&format!("MKREW://pr/?project={id}")).is_some());
        for link in [
            "mkrew://pr".to_owned(),
            "mkrew://pr?project=zz".into(),
            format!("{start}&x=1"),
            format!("{start}&thread=a"),
            at.clone(),
            format!("{at}&number=1&path=acme%2Fshop"),
            format!("{at}&path=acme%2Fshop"),
            format!("{at}&path=acme%2Fshop&number=0"),
            format!("{at}&path=acme%2Fshop&number=+1"),
            format!("{at}&path=acme%2Fshop&number=01"),
            format!("{at}&path=acme%2Fshop&number=x"),
            format!("{at}&path=&number=1"),
            // Not the way `pr_link` writes it.
            format!("{at}&path=acme/shop&number=1"),
            format!("{at}&path=acme%2fshop&number=1"),
            format!("{at}&path=%61cme%2Fshop&number=1"),
            // No repository has such a path.
            format!("{at}&path=acme%2F..%2Fshop&number=1"),
            format!("{at}&path=%2Fshop&number=1"),
            format!("{at}&path=acme%0A&number=1"),
            format!("{at}&path=acme%2Fshop&number=1&thread="),
            format!("{at}&path=acme%2Fshop&number=1&thread=a&x=1"),
        ] {
            assert_eq!(parse_pr_link(&link), None, "{link}");
        }
    }

    #[test]
    fn anything_else_is_rejected() {
        let (session, project) = (Ulid::new(), Ulid::new());
        for link in [
            String::new(),
            "mkrew://".into(),
            format!("http://session/{session}?project={project}"),
            format!("mkrew://task/{session}?project={project}"),
            format!("mkrew://session/{session}"),
            format!("mkrew://session/{session}?workspace={project}"),
            format!("mkrew://session/{session}/x?project={project}"),
            format!("mkrew://session/{session}?project={project}&x=1"),
            format!("mkrew://session/{session}?project={project}&machine=a&x=1"),
            format!("mkrew://session/not-a-ulid?project={project}"),
            format!("mkrew://session/{session}?project=zz"),
        ] {
            assert_eq!(parse_session_link(&link), None, "{link}");
        }
    }
}
