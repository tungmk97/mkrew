//! Runs the Agent Review rules over the real omp history and prints counts only.
//!
//! `cargo run --release -p mkrew-core --example agent_review -- 14 <folder> <verify command>`
//! Findings of `<folder>` print the session ids, turns and times (epoch ms) behind them; other projects print as
//! P1, P2, … without names. No transcript text is ever printed.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use mkrew_core::UsageFormat;
use mkrew_core::agent_review::facts::{FactsReader, FileFacts, inside, slashes};
use mkrew_core::agent_review::rules::{Context, Session, findings};
use mkrew_protocol::agent_review::Scope;

type Error = Box<dyn std::error::Error>;
/// A session's main transcript, if seen, and its subagents by name.
type Files = (Option<FileFacts>, Vec<(String, FileFacts)>);

fn main() -> Result<(), Error> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [days, folder, verify] = args.as_slice() else {
        return Err("usage: agent_review <days> <folder> <verify command>".into());
    };
    let since = SystemTime::now() - Duration::from_secs(days.parse::<u64>()? * 86_400);
    let named = slashes(folder);
    let projects = vec![(named.clone(), vec![verify.clone()])];
    let root = std::env::home_dir()
        .ok_or("no home folder")?
        .join(".omp/agent/sessions");

    let started = Instant::now();
    let mut files = Vec::new();
    walk(&root, since, &mut files)?;
    let (mut bytes, mut unread) = (0, 0);
    // `<project>/<session>.jsonl` is a main transcript, `<project>/<session>/…` its subagents.
    let mut sessions: BTreeMap<PathBuf, Files> = BTreeMap::new();
    for path in &files {
        let parts: Vec<_> = path.strip_prefix(&root)?.components().collect();
        let subagent = parts.len() > 2;
        let key: PathBuf = parts.iter().take(2).collect::<PathBuf>().with_extension("");
        match read(path, subagent, &projects) {
            Ok((facts, size)) => {
                bytes += size;
                let entry = sessions.entry(key).or_default();
                if subagent {
                    let name = path.file_stem().unwrap_or_default();
                    entry.1.push((name.to_string_lossy().into_owned(), facts));
                } else {
                    entry.0 = Some(facts);
                }
            }
            Err(_) => unread += 1,
        }
    }
    println!(
        "{} files, {} MB, {unread} unreadable, {:.1} s",
        files.len(),
        bytes / 1_000_000,
        started.elapsed().as_secs_f32()
    );

    let sessions: Vec<Session> = sessions
        .into_iter()
        .filter_map(|(key, (main, subagents))| {
            let main = main?;
            let cwd = main.folder.clone().unwrap_or_default();
            Some(Session {
                id: key.file_name()?.to_string_lossy().into_owned(),
                format: UsageFormat::OmpJsonl,
                project: if inside(&cwd, &named).is_some() {
                    named.clone()
                } else {
                    cwd
                },
                main,
                subagents,
            })
        })
        .collect();
    let mut messages: Vec<usize> = sessions.iter().map(Session::messages).collect();
    messages.sort_unstable();
    println!(
        "{} sessions; messages p50 {:?}, p90 {:?}, max {:?}",
        sessions.len(),
        messages.get(messages.len() / 2),
        messages.get(messages.len() * 9 / 10),
        messages.last()
    );

    let found = findings(
        &sessions,
        &Context {
            // UTC days: close enough to judge the rule.
            day: &|at| at.div_euclid(86_400_000),
            bytes: &|project, path| Some(Path::new(project).join(path).metadata().ok()?.len()),
        },
    );
    let mut names: Vec<&str> = Vec::new();
    for finding in &found {
        let scope = match &finding.scope {
            Scope::All => "ALL".to_owned(),
            Scope::Project(project) if *project == named => "named".to_owned(),
            Scope::Project(project) => {
                let at = names
                    .iter()
                    .position(|name| name == project)
                    .unwrap_or_else(|| {
                        names.push(project);
                        names.len() - 1
                    });
                format!("P{}", at + 1)
            }
        };
        println!(
            "{:?} [{scope}] count {} suspects {} narrow {} sessions {}",
            finding.group,
            finding.count,
            finding.suspects,
            finding.narrow,
            finding.sessions()
        );
        if scope == "named" {
            for evidence in &finding.evidence {
                // A subagent's hits are all in turn 0: only the time tells them apart.
                let turns: Vec<String> = evidence
                    .hits
                    .iter()
                    .map(|hit| format!("{}@{}", hit.turn, hit.at.unwrap_or_default()))
                    .collect();
                let agent = evidence.agent.as_deref().unwrap_or("main");
                println!("    {} {agent} turns {}", evidence.session, turns.join(" "));
            }
            for file in &finding.files {
                println!("    {file:?}");
            }
        }
    }
    Ok(())
}

fn walk(folder: &Path, since: SystemTime, files: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let path = entry.path();
        let meta = entry.metadata()?;
        if meta.is_dir() {
            walk(&path, since, files)?;
        } else if path.extension().is_some_and(|ext| ext == "jsonl") && meta.modified()? >= since {
            files.push(path);
        }
    }
    Ok(())
}

fn read(
    path: &Path,
    subagent: bool,
    projects: &[(String, Vec<String>)],
) -> Result<(FileFacts, usize), Error> {
    let mut reader = FactsReader::new(&UsageFormat::OmpJsonl, subagent, projects)
        .ok_or("unknown transcript format")?;
    let mut file = BufReader::new(File::open(path)?);
    let (mut line, mut bytes) = (Vec::new(), 0);
    loop {
        line.clear();
        let read = file.read_until(b'\n', &mut line)?;
        if read == 0 {
            return Ok((reader.finish(), bytes));
        }
        bytes += read;
        reader.line(&line);
    }
}
