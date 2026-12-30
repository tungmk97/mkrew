//! `mk security …` (SPEC §9, §20Q, ADR 0137).

use std::io::Write as _;
use std::time::Duration;

use anyhow::bail;
use mkrew_protocol::Request;
use mkrew_protocol::security::*;
use ulid::Ulid;

use crate::client::Client;
use crate::session::current_project;

const POLL: Duration = Duration::from_millis(500);

/// Which findings: a workspace, or the worktree of one of its tasks.
#[derive(clap::Args, Debug, Clone)]
pub struct Where {
    /// Workspace id, name or folder; default = this session's, else the current folder's.
    project: Option<String>,
    /// The worktree of this task.
    #[arg(long)]
    task: Option<Ulid>,
}

#[derive(clap::Subcommand, Debug)]
pub enum SecurityCommand {
    /// Show the scanners and what Mkrew would download.
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Download the scanners that are missing.
    Install,
    /// Scan code, packages and secrets; prints the findings when it ends.
    Scan {
        #[command(flatten)]
        at: Where,
        /// Look only for these, separated by commas: injection, xss, files, ssrf,
        /// deserialization, crypto, auth, web-config, dependencies, secrets, other.
        /// Not with --task.
        #[arg(long, value_delimiter = ',', value_parser = category, conflicts_with = "task")]
        category: Vec<Category>,
        /// Only start it.
        #[arg(long)]
        no_wait: bool,
    },
    /// Stop a scan.
    Cancel {
        #[command(flatten)]
        at: Where,
    },
    /// List the open findings of the last scan.
    List {
        #[command(flatten)]
        at: Where,
        /// Fixed and ignored ones, too.
        #[arg(long)]
        all: bool,
        #[arg(long)]
        json: bool,
    },
    /// Show one finding as JSON.
    Show {
        id: Ulid,
        /// As the list of this task shows it.
        #[arg(long)]
        task: Option<Ulid>,
    },
    /// Ignore a finding.
    Ignore {
        id: Ulid,
        /// As the list of this task shows it.
        #[arg(long)]
        task: Option<Ulid>,
        #[arg(long)]
        reason: String,
    },
    /// Open an ignored or fixed finding again.
    Reopen {
        id: Ulid,
        /// As the list of this task shows it.
        #[arg(long)]
        task: Option<Ulid>,
    },
}

pub fn run(client: &mut Client, command: SecurityCommand) -> anyhow::Result<()> {
    match command {
        SecurityCommand::Status { json } => {
            let status: SecurityStatus = client.call(Request::SecurityStatus)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&status)?);
            } else {
                status
                    .scanners
                    .iter()
                    .for_each(|s| println!("{}", scanner_line(s)));
            }
            Ok(())
        }
        SecurityCommand::Install => install(client),
        SecurityCommand::Scan {
            at,
            category: categories,
            no_wait,
        } => {
            let target = target(client, at)?;
            let params = ScanParams { target, categories };
            let started: Scan = client.call(Request::SecurityScan(params))?;
            if no_wait {
                return Ok(());
            }
            loop {
                let list: SecurityList = client.call(Request::SecurityList(target))?;
                if list.active.is_none() {
                    print!("{}", result_of(started.id, list)?);
                    return Ok(());
                }
                std::thread::sleep(POLL);
            }
        }
        SecurityCommand::Cancel { at } => {
            let target = target(client, at)?;
            client.call(Request::SecurityCancel(target))
        }
        SecurityCommand::List { at, all, json } => {
            let target = target(client, at)?;
            let list: SecurityList = client.call(Request::SecurityList(target))?;
            if json {
                println!("{}", serde_json::to_string_pretty(&list)?);
            } else {
                print!("{}", report(&list, all));
            }
            Ok(())
        }
        SecurityCommand::Show { id, task: task_id } => {
            let f: Finding = client.call(Request::SecurityGet(FindingRef { id, task_id }))?;
            println!("{}", serde_json::to_string_pretty(&f)?);
            Ok(())
        }
        SecurityCommand::Ignore {
            id,
            task: task_id,
            reason,
        } => {
            let params = FindingIgnoreParams {
                id,
                task_id,
                reason,
            };
            let _: Finding = client.call(Request::SecurityIgnore(params))?;
            Ok(())
        }
        SecurityCommand::Reopen { id, task: task_id } => {
            let _: Finding = client.call(Request::SecurityReopen(FindingRef { id, task_id }))?;
            Ok(())
        }
    }
}

/// `web-config` or `web_config`.
fn category(name: &str) -> Result<Category, String> {
    let name = name.trim().replace('-', "_");
    serde_json::from_value(name.into()).map_err(|_| "no such category".to_owned())
}

fn target(client: &mut Client, at: Where) -> anyhow::Result<SecurityTarget> {
    Ok(SecurityTarget {
        project_id: current_project(client, at.project)?.id,
        task_id: at.task,
    })
}

fn install(client: &mut Client) -> anyhow::Result<()> {
    let () = client.call(Request::SecurityInstall)?;
    loop {
        let status: SecurityStatus = client.call(Request::SecurityStatus)?;
        let Some(now) = status.installing else {
            println!();
            if let Some(error) = status.install_error {
                bail!("{error}");
            }
            status
                .scanners
                .iter()
                .for_each(|s| println!("{}", scanner_line(s)));
            return Ok(());
        };
        let percent = now.done * 100 / now.total.max(1);
        print!("\r{:<12} {percent:>3}%", scanner_name(now.scanner));
        std::io::stdout().flush()?;
        std::thread::sleep(POLL);
    }
}

fn scanner_name(scanner: Scanner) -> &'static str {
    match scanner {
        Scanner::Opengrep => "Opengrep",
        Scanner::OsvScanner => "OSV-Scanner",
        Scanner::Gitleaks => "Gitleaks",
    }
}

fn scanner_line(s: &ScannerInfo) -> String {
    let what = match (&s.custom, &s.download) {
        (Some(path), _) => path.clone(),
        (None, Some(d)) => format!(
            "{}  {:.1} MB  {}  {}",
            d.version,
            // As the app counts them.
            d.size as f64 / (1024.0 * 1024.0),
            d.license,
            d.url
        ),
        (None, None) => "not available on this system".into(),
    };
    let state = if s.installed { "installed" } else { "missing" };
    format!("{:<12} {state:<10} {what}", scanner_name(s.scanner))
}

/// The report of the scan `id`, or of a newer one. An older one must not pass for its result.
/// Only what the scan looked for: `mk security list` has the rest.
fn result_of(id: Ulid, mut list: SecurityList) -> anyhow::Result<String> {
    let Some(last) = list.last.as_ref().filter(|last| last.id >= id) else {
        bail!("the scan was stopped, or its result could not be saved");
    };
    (list.findings).retain(|f| Category::of(&f.detail).is_in(&last.categories));
    Ok(report(&list, false))
}

/// What the scan could not check comes first: without it an empty list looks like clean code.
fn report(list: &SecurityList, all: bool) -> String {
    let mut out = String::new();
    let Some(scan) = &list.last else {
        return "not scanned yet; run `mk security scan`\n".into();
    };
    if !scan.categories.is_empty() {
        let names: Vec<&str> = scan.categories.iter().map(|c| c.label()).collect();
        out.push_str(&format!("- looked only for: {}\n", names.join(", ")));
    }
    let mut complete = true;
    for s in &scan.scanners {
        let state = match s.state {
            ScannerState::Partial => "did not read everything",
            ScannerState::Failed => "failed",
            ScannerState::Canceled => "was stopped",
            ScannerState::Done | ScannerState::NothingToCheck if !s.note.is_empty() => {
                out.push_str(&format!("- {}\n", s.note));
                continue;
            }
            ScannerState::Queued | ScannerState::Running | ScannerState::Done => continue,
            ScannerState::NothingToCheck => {
                let name = scanner_name(s.scanner);
                out.push_str(&format!("- {name} had nothing to check\n"));
                continue;
            }
        };
        complete = false;
        let name = scanner_name(s.scanner);
        out.push_str(&format!("! {name} {state}. {}\n", s.note));
        for path in &s.unread {
            out.push_str(&format!("!   not read: {path}\n"));
        }
    }
    if let Some(note) = &scan.base_note {
        out.push_str(&format!("! {note}\n"));
    }
    let shown = (list.findings.iter()).filter(|f| all || f.handling == Handling::Open);
    let mut rows: Vec<&Finding> = shown.collect();
    // New first, then the worst.
    rows.sort_by_key(|f| (f.new_in_branch != Some(true), std::cmp::Reverse(f.severity)));
    for f in &rows {
        out.push_str(&format!("{}\n", row(f)));
    }
    if rows.is_empty() {
        let absent = (scan.scanners.iter()).all(|s| s.state == ScannerState::NothingToCheck);
        out.push_str(match complete {
            true if absent => "nothing to check\n",
            true if !scan.categories.is_empty() => "nothing found in these categories\n",
            true => "no findings\n",
            false => "nothing found in what was checked\n",
        });
        out.push_str(&format!("{RULES_COVER}\n"));
    }
    out
}

fn row(f: &Finding) -> String {
    let severity = match f.severity {
        Severity::Critical => "Critical",
        Severity::High => "High",
        Severity::Medium => "Medium",
        Severity::Low => "Low",
    };
    let impact = match f.impact.impact {
        Impact::NotAssessed => "not assessed",
        Impact::None => "none",
        Impact::Low => "low",
        Impact::Medium => "medium",
        Impact::High => "high",
    };
    let title = match &f.detail {
        Detail::Source { message, .. } => {
            let first = message.trim().lines().next().unwrap_or_default();
            first.chars().take(80).collect()
        }
        Detail::Secret { rule } => format!("Secret: {rule}"),
        Detail::Dependency {
            name,
            versions,
            target,
            ..
        } => {
            let to = target.as_deref().unwrap_or("no fix yet");
            format!("{name} {} -> {to}", versions.join(", "))
        }
    };
    let new = if f.new_in_branch == Some(true) {
        "new"
    } else {
        ""
    };
    let rated = if f.rated { "" } else { "  [not rated]" };
    let handling = match f.handling {
        Handling::Open => "",
        Handling::Fixed => "  [fixed]",
        Handling::Ignored => "  [ignored]",
    };
    format!(
        "{new:<4}{severity:<9} impact {impact:<13} {}:{}  {title}{rated}{handling}  {}",
        f.place.path, f.place.start_line, f.id
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(state: ScannerState) -> SecurityList {
        let run = ScannerRun {
            scanner: Scanner::Opengrep,
            state,
            note: String::new(),
            unread: vec!["api/a.py".into()],
        };
        SecurityList {
            active: None,
            last: Some(Scan {
                id: Ulid::new(),
                project_id: Ulid::new(),
                task_id: None,
                started_at: 0,
                ended_at: Some(1),
                scanners: vec![run],
                categories: Vec::new(),
                base_note: None,
            }),
            findings: Vec::new(),
        }
    }

    #[test]
    fn a_stopped_scan_does_not_show_the_result_before_it() {
        let before = list(ScannerState::Done);
        let id = before.last.as_ref().unwrap().id;
        assert!((result_of(id, before.clone()).unwrap()).starts_with("no findings\n"));
        assert!(result_of(Ulid::from_parts(u64::MAX >> 16, 0), before.clone()).is_err());
        let never = SecurityList {
            last: None,
            ..before
        };
        assert!(result_of(id, never).is_err());
    }

    #[test]
    fn the_result_of_a_limited_scan_has_no_findings_of_other_categories() {
        let mut found = list(ScannerState::Done);
        let secret = serde_json::json!({
            "id": Ulid::new(), "project_id": Ulid::new(),
            "detail": {"kind": "secret", "rule": "aws"},
            "severity": "high", "rated": true, "impact": {"impact": "not_assessed"},
            "handling": "open", "confidence": "suspected",
            "place": {"path": "a.env", "start_line": 1, "end_line": 1},
            "first_seen": 0, "last_seen": 0,
        });
        found.findings = vec![serde_json::from_value(secret).unwrap()];
        let last = found.last.as_mut().unwrap();
        let id = last.id;
        last.categories = vec![Category::Xss];
        let text = result_of(id, found.clone()).unwrap();
        assert!(text.contains("nothing found in these categories"), "{text}");
        found.last.as_mut().unwrap().categories = vec![Category::Secrets];
        assert!(result_of(id, found).unwrap().contains("Secret: aws"));
    }

    /// "no findings" is a promise; a scan that missed something must not make it.
    #[test]
    fn only_a_complete_scan_says_no_findings() {
        let done = report(&list(ScannerState::Done), false);
        assert!(done.starts_with("no findings\n"), "{done}");
        // Without it a Django project reads as clean.
        assert!(done.contains("FastAPI"), "{done}");
        let nothing = report(&list(ScannerState::NothingToCheck), false);
        assert!(
            nothing.starts_with("- Opengrep had nothing to check\n"),
            "{nothing}"
        );
        let partial = report(&list(ScannerState::Partial), false);
        assert!(partial.contains("not read: api/a.py"), "{partial}");
        assert!(!partial.contains("no findings"), "{partial}");
        assert!(!report(&list(ScannerState::Failed), false).contains("no findings"));
        assert!(report(&SecurityList::default(), false).contains("not scanned yet"));
        let mut some = list(ScannerState::Done);
        some.last.as_mut().unwrap().categories = vec![Category::Xss];
        let some = report(&some, false);
        assert!(some.starts_with("- looked only for: XSS\n"), "{some}");
        assert!(!some.contains("no findings"), "{some}");
    }

    #[test]
    fn a_category_is_written_as_in_the_help() {
        assert_eq!(category("web-config"), Ok(Category::WebConfig));
        assert_eq!(category(" xss"), Ok(Category::Xss));
        assert!(category("sql").is_err());
    }
}
