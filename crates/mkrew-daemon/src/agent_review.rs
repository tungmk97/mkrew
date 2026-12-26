//! Agent Review: finds the transcripts, reads the ones that changed, and builds sessions from
//! the stored facts (spec 2026-12-26 sections 5 and 10). Everything here blocks.

use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use mkrew_core::agent_review::RULES_VERSION;
use mkrew_core::agent_review::excerpts::{ExcerptReader, Piece};
use mkrew_core::agent_review::facts::{FactsReader, FileFacts, inside, slashes};
use mkrew_core::agent_review::rules::Session;
use mkrew_core::{Paths, UsageFormat};
use mkrew_protocol::Project;
use mkrew_protocol::agent_review::{Group, Hit, Progress};
use mkrew_store::{ReviewFile, ReviewProject};

use crate::usage;

const FORMATS: [UsageFormat; 3] = [
    UsageFormat::OmpJsonl,
    UsageFormat::ClaudeJsonl,
    UsageFormat::CodexJsonl,
];

/// Which folder belongs to which project.
pub struct Projects {
    /// A folder and the project it belongs to: workspaces, their task worktrees, and folders
    /// with settings that are no workspace.
    roots: Vec<(String, String)>,
    /// [`Self::roots`] with the verify commands of their project.
    verify: Vec<(String, Vec<String>)>,
    /// Where Mkrew runs its own questions: not the user's work.
    scratch: String,
}

impl Projects {
    pub fn new(paths: &Paths, workspaces: &[Project], settings: &[ReviewProject]) -> Self {
        let mut roots = Vec::new();
        for workspace in workspaces {
            let folder = slashes(&workspace.path);
            let worktrees = paths.worktrees_dir().join(workspace.id.to_string());
            roots.push((slashes(&worktrees.to_string_lossy()), folder.clone()));
            roots.push((folder.clone(), folder));
        }
        for project in settings {
            if !roots.iter().any(|(root, _)| *root == project.folder) {
                roots.push((project.folder.clone(), project.folder.clone()));
            }
        }
        let commands = |project: &str| {
            let found = settings.iter().find(|p| p.folder == project);
            found.map(|p| p.verify.clone()).unwrap_or_default()
        };
        Self {
            verify: roots
                .iter()
                .map(|(root, project)| (root.clone(), commands(project)))
                .collect(),
            roots,
            scratch: slashes(&paths.scratch_dir().to_string_lossy()),
        }
    }

    /// The project of a working folder; an unknown folder is its own project.
    pub fn of(&self, folder: &str) -> String {
        self.roots
            .iter()
            .filter(|(root, _)| inside(folder, root).is_some())
            .max_by_key(|(root, _)| root.len())
            .map_or_else(|| folder.to_owned(), |(_, project)| project.clone())
    }

    fn is_own(&self, folder: &str) -> bool {
        inside(folder, &self.scratch).is_some()
    }
}

/// A transcript on the disk.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub path: PathBuf,
    pub format: UsageFormat,
    pub session: String,
    pub agent: Option<String>,
    pub bytes: i64,
    /// Unix ms.
    pub modified: i64,
}

/// The transcript folders of the three agents.
pub fn folders() -> Vec<(UsageFormat, PathBuf)> {
    FORMATS
        .into_iter()
        .filter_map(|format| {
            let sub = match format {
                UsageFormat::ClaudeJsonl => "projects",
                _ => "sessions",
            };
            let folder = usage::root(&format)?.join(sub);
            Some((format, folder))
        })
        .collect()
}

/// The transcripts of every session with activity since `since` (unix ms), with all the
/// subagents of such a session.
pub fn find(folders: &[(UsageFormat, PathBuf)], since: i64, cancel: &AtomicBool) -> Vec<Found> {
    let mut sessions: BTreeMap<(usize, String), Vec<Found>> = BTreeMap::new();
    for (at, (format, folder)) in folders.iter().enumerate() {
        let mut stack = vec![folder.clone()];
        while let Some(dir) = stack.pop() {
            if cancel.load(Ordering::Relaxed) {
                return Vec::new();
            }
            // A missing folder: that agent is not used here.
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let Ok(kind) = entry.file_type() else {
                    continue;
                };
                let path = entry.path();
                if kind.is_dir() {
                    stack.push(path);
                } else if let Some(found) = found(format, folder, path) {
                    let key = (at, found.session.clone());
                    sessions.entry(key).or_default().push(found);
                }
            }
        }
    }
    sessions.retain(|_, files| files.iter().any(|file| file.modified >= since));
    sessions.into_values().flatten().collect()
}

fn found(format: &UsageFormat, folder: &Path, path: PathBuf) -> Option<Found> {
    if path.extension()? != "jsonl" {
        return None;
    }
    let meta = path.metadata().ok()?;
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    // omp and Claude Code: `<project>/<session>.jsonl` is a main transcript and everything
    // under `<project>/<session>/` its subagents. Codex: `<year>/<month>/<day>/<session>.jsonl`.
    let parts: Vec<_> = path.strip_prefix(folder).ok()?.components().collect();
    let (session, agent) = if *format != UsageFormat::CodexJsonl && parts.len() > 2 {
        let session = parts[1].as_os_str().to_string_lossy().into_owned();
        (session, Some(stem))
    } else {
        (stem, None)
    };
    Some(Found {
        format: format.clone(),
        session,
        agent,
        bytes: i64::try_from(meta.len()).unwrap_or(i64::MAX),
        modified: meta.modified().map(unix_ms).unwrap_or(0),
        path,
    })
}

fn unix_ms(time: SystemTime) -> i64 {
    time.duration_since(UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
}

/// What a scan read.
#[derive(Debug, Default, PartialEq)]
pub struct Read {
    /// The new facts; an unchanged file is not in here.
    pub files: Vec<ReviewFile>,
    pub unreadable: u32,
}

/// Reads the transcripts whose facts in `known` are missing or old. `None` when `cancel` was
/// set.
pub fn read(
    found: &[Found],
    known: &[ReviewFile],
    projects: &Projects,
    cancel: &AtomicBool,
    mut progress: impl FnMut(Progress),
) -> Option<Read> {
    let known: HashMap<&str, &ReviewFile> = known.iter().map(|f| (f.path.as_str(), f)).collect();
    let total = u32::try_from(found.len()).unwrap_or(u32::MAX);
    let mut out = Read::default();
    for (done, file) in (0..).zip(found) {
        progress(Progress { done, total });
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        let path = file.path.to_string_lossy().into_owned();
        let same = known.get(path.as_str()).is_some_and(|old| {
            (old.bytes, old.modified, old.rules) == (file.bytes, file.modified, RULES_VERSION)
        });
        if same {
            continue;
        }
        match facts(file, projects, cancel) {
            Ok(Some(facts)) => out.files.push(ReviewFile {
                path,
                bytes: file.bytes,
                modified: file.modified,
                rules: RULES_VERSION,
                format: file.format.name().to_owned(),
                session: file.session.clone(),
                agent: file.agent.clone(),
                end_at: facts.end.unwrap_or(file.modified),
                facts: serde_json::to_string(&facts).unwrap_or_default(),
            }),
            Ok(None) => return None,
            Err(e) => {
                tracing::debug!(kind = ?e.kind(), "a transcript could not be read");
                out.unreadable += 1;
            }
        }
    }
    // Also when it was set before the first file.
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    progress(Progress { done: total, total });
    Some(out)
}

/// `Ok(None)` when `cancel` was set.
fn facts(
    file: &Found,
    projects: &Projects,
    cancel: &AtomicBool,
) -> std::io::Result<Option<FileFacts>> {
    let Some(mut reader) = FactsReader::new(&file.format, file.agent.is_some(), &projects.verify)
    else {
        return Ok(Some(FileFacts::default()));
    };
    let done = lines(&file.path, |line| {
        reader.line(line);
        !cancel.load(Ordering::Relaxed)
    })?;
    Ok(done.then(|| reader.finish()))
}

/// Gives each line of a file to `each` until it returns false; true when all were read. One
/// line is in memory at a time.
fn lines(path: &Path, mut each: impl FnMut(&[u8]) -> bool) -> std::io::Result<bool> {
    let mut file = BufReader::new(File::open(path)?);
    let mut line = Vec::new();
    loop {
        line.clear();
        if file.read_until(b'\n', &mut line)? == 0 {
            return Ok(true);
        }
        if !each(&line) {
            return Ok(false);
        }
    }
}

/// The sessions in the stored facts. Left out: Mkrew's own questions and other runs without a
/// user, and subagents whose main transcript is not known.
pub fn sessions(files: &[ReviewFile], projects: &Projects) -> Vec<Session> {
    let mut found: BTreeMap<(&str, &str), Session> = BTreeMap::new();
    let mut subagents = Vec::new();
    for file in files {
        let Ok(facts) = serde_json::from_str::<FileFacts>(&file.facts) else {
            continue;
        };
        let key = (file.format.as_str(), file.session.as_str());
        if let Some(agent) = &file.agent {
            subagents.push((key, agent.clone(), facts));
            continue;
        }
        let folder = facts.folder.clone().unwrap_or_default();
        if facts.one_shot || projects.is_own(&folder) {
            continue;
        }
        let session = Session {
            id: file.session.clone(),
            format: UsageFormat::parse(&file.format),
            project: projects.of(&folder),
            main: facts,
            subagents: Vec::new(),
        };
        found.insert(key, session);
    }
    for (key, agent, facts) in subagents {
        if let Some(session) = found.get_mut(&key) {
            session.subagents.push((agent, facts));
        }
    }
    found.into_values().collect()
}

/// The masked pieces of a stored transcript behind `hits`; none when it is gone.
pub fn excerpts(file: &ReviewFile, group: Group, hits: &[Hit]) -> Vec<Piece> {
    let format = UsageFormat::parse(&file.format);
    let Some(mut reader) = ExcerptReader::new(&format, group, hits) else {
        return Vec::new();
    };
    let read = lines(Path::new(&file.path), |line| {
        reader.line(line);
        true
    });
    match read {
        Ok(_) => reader.finish(),
        Err(_) => Vec::new(),
    }
}

/// Passes at most one progress every 250 ms, and always the first one.
pub fn throttled(mut send: impl FnMut(Progress)) -> impl FnMut(Progress) {
    const GAP: Duration = Duration::from_millis(250);
    let mut last: Option<std::time::Instant> = None;
    move |progress| {
        if last.is_none_or(|at| at.elapsed() >= GAP) {
            last = Some(std::time::Instant::now());
            send(progress);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OMP: &str = include_str!("../../mkrew-core/tests/fixtures/agent_review/omp.jsonl");

    fn projects() -> Projects {
        Projects {
            roots: vec![
                ("C:/repo".into(), "C:/repo".into()),
                ("C:/data/worktrees/1".into(), "C:/repo".into()),
            ],
            verify: vec![("C:/repo".into(), vec!["sh scripts/verify.sh".into()])],
            scratch: "C:/data/scratch".into(),
        }
    }

    /// An omp folder with one session and its subagent.
    fn transcripts() -> (tempfile::TempDir, Vec<(UsageFormat, PathBuf)>) {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().join("sessions/-repo");
        std::fs::create_dir_all(project.join("one")).unwrap();
        std::fs::write(project.join("one.jsonl"), OMP).unwrap();
        std::fs::write(project.join("one/Impl.jsonl"), OMP).unwrap();
        std::fs::write(project.join("one/notes.md"), "x").unwrap();
        let folders = vec![(UsageFormat::OmpJsonl, dir.path().join("sessions"))];
        (dir, folders)
    }

    fn scan(folders: &[(UsageFormat, PathBuf)], known: &[ReviewFile]) -> Read {
        let found = find(folders, 0, &AtomicBool::new(false));
        read(&found, known, &projects(), &AtomicBool::new(false), |_| {}).unwrap()
    }

    #[test]
    fn a_session_is_its_main_transcript_with_its_subagents() {
        let (_dir, folders) = transcripts();
        let sessions = sessions(&scan(&folders, &[]).files, &projects());
        let [session] = sessions.as_slice() else {
            panic!("{sessions:?}");
        };
        assert_eq!(
            (session.id.as_str(), session.project.as_str()),
            ("one", "C:/repo")
        );
        assert_eq!(session.main.prompts.len(), 2);
        assert_eq!(session.subagents[0].0, "Impl");
        assert!(session.subagents[0].1.prompts.is_empty());
    }

    #[test]
    fn only_changed_files_and_old_rules_are_read_again() {
        let (dir, folders) = transcripts();
        let first = scan(&folders, &[]).files;
        assert_eq!(first.len(), 2);
        assert_eq!(scan(&folders, &first), Read::default());

        let main = dir.path().join("sessions/-repo/one.jsonl");
        std::fs::write(&main, format!("{OMP}\n")).unwrap();
        let again = scan(&folders, &first).files;
        assert_eq!(again.len(), 1);
        assert_eq!(again[0].agent, None);

        let mut old = first;
        old[0].rules = 0;
        old[1].rules = 0;
        assert_eq!(scan(&folders, &old).files.len(), 2);
    }

    #[test]
    fn an_old_subagent_of_a_recent_session_is_found() {
        let (dir, folders) = transcripts();
        let sub = dir.path().join("sessions/-repo/one/Impl.jsonl");
        let old = SystemTime::now() - Duration::from_secs(90 * 86_400);
        File::options()
            .write(true)
            .open(sub)
            .unwrap()
            .set_modified(old)
            .unwrap();
        let since = unix_ms(SystemTime::now()) - 86_400_000;
        assert_eq!(find(&folders, since, &AtomicBool::new(false)).len(), 2);
        assert!(find(&folders, since + 2 * 86_400_000, &AtomicBool::new(false)).is_empty());
        let nowhere = [(UsageFormat::CodexJsonl, dir.path().join("none"))];
        assert!(find(&nowhere, 0, &AtomicBool::new(false)).is_empty());
    }

    #[test]
    fn a_cancelled_scan_gives_nothing() {
        let (_dir, folders) = transcripts();
        let found = find(&folders, 0, &AtomicBool::new(false));
        let cancel = AtomicBool::new(false);
        // Set after the first file, as a click would.
        let read = read(&found, &[], &projects(), &cancel, |progress| {
            cancel.store(progress.done == 1, Ordering::Relaxed);
        });
        assert_eq!(read, None);
    }

    #[test]
    fn a_file_that_is_gone_is_counted() {
        let (dir, folders) = transcripts();
        let found = find(&folders, 0, &AtomicBool::new(false));
        std::fs::remove_file(dir.path().join("sessions/-repo/one.jsonl")).unwrap();
        let read = read(&found, &[], &projects(), &AtomicBool::new(false), |_| {}).unwrap();
        assert_eq!((read.files.len(), read.unreadable), (1, 1));
    }

    #[test]
    fn runs_without_a_user_are_left_out() {
        let (_dir, folders) = transcripts();
        let files = scan(&folders, &[]).files;
        let with = |change: fn(&mut FileFacts)| {
            let mut files = files.clone();
            let main = files.iter_mut().find(|f| f.agent.is_none()).unwrap();
            let mut facts: FileFacts = serde_json::from_str(&main.facts).unwrap();
            change(&mut facts);
            main.facts = serde_json::to_string(&facts).unwrap();
            sessions(&files, &projects()).len()
        };
        assert_eq!(with(|_| {}), 1);
        assert_eq!(with(|facts| facts.one_shot = true), 0);
        assert_eq!(
            with(|facts| facts.folder = Some("C:/data/scratch".into())),
            0
        );
    }

    #[test]
    fn a_folder_belongs_to_the_nearest_project() {
        let projects = projects();
        assert_eq!(projects.of("C:/repo/crates"), "C:/repo");
        assert_eq!(projects.of("C:/data/worktrees/1/2"), "C:/repo");
        assert_eq!(projects.of("C:/other"), "C:/other");
    }
}
