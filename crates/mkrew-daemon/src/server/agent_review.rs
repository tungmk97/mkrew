//! `agent_review.*` handlers (spec 2026-12-26). They read files and many rows, so all of them
//! are jobs beside the connection's read loop. No transcript text reaches a log or an event.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use chrono::{Datelike, Local, TimeZone};
use mkrew_core::agent_review::compare::{BEFORE_MS, compare};
use mkrew_core::agent_review::facts::slashes;
use mkrew_core::agent_review::rules::{Context, Session, findings, not_measured};
use mkrew_core::agent_review::suggest::{self, Target};
use mkrew_core::{Paths, PromptMode, UsageFormat};
use mkrew_protocol::agent_review::{
    Action, ApplyParams, AssessParams, ChangedEvent, Excerpt, Finding, GetParams, Group, Item,
    NotMeasured, Overview, PERIODS, Preview, PreviewParams, Progress, ProjectInfo, ScanInfo,
    ScanParams, Scope, SessionInfo, SetProjectParams, SetStateParams, State,
};
use mkrew_protocol::{ErrorCode, Event, Outcome, Request, SessionSpawnResult};
use mkrew_store::{ReviewFile, ReviewProject, SavedFinding, StoreError};

use super::db::Job;
use super::{Daemon, ai, now_ms, ok, store_outcome};
use crate::agent_review::{self as scan, Projects};
use crate::launch;
use crate::session::Hub;

const DAY_MS: i64 = 86_400_000;
/// Facts are kept this long after a session's last activity.
const KEEP_MS: i64 = 90 * DAY_MS;
const ASSESS_TIMEOUT: Duration = Duration::from_secs(300);
/// Longest prompt `assess` accepts: the excerpts, one file and the frame around them.
const PROMPT_MAX: usize = suggest::EXCERPT_BYTES + suggest::FILE_BYTES + 32 * 1024;

type Key = (Group, Scope);

/// An assessment that runs, or why the last one failed.
#[derive(Clone)]
enum Assessment {
    /// Which run: after "Clear all data" an older one may still answer.
    Running(ulid::Ulid),
    Failed(String),
}

pub(super) struct Reviews {
    hub: Arc<Hub>,
    paths: Paths,
    /// The running scan: its progress and how to stop it.
    scan: Mutex<Option<(Progress, Arc<AtomicBool>)>>,
    assessments: Mutex<BTreeMap<Key, Assessment>>,
}

/// Everything the store knows, read under one lock.
struct Stored {
    files: Vec<ReviewFile>,
    scan: Option<ScanInfo>,
    findings: Vec<SavedFinding>,
    settings: Vec<ReviewProject>,
    workspaces: Vec<mkrew_protocol::Project>,
    /// The agent's own session id and the Mkrew session.
    native: Vec<(String, ulid::Ulid)>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn refuse(message: impl Into<String>) -> Outcome {
    Outcome::error(ErrorCode::InvalidState, message.into())
}

fn invalid(message: impl Into<String>) -> Outcome {
    Outcome::error(ErrorCode::InvalidRequest, message.into())
}

fn failed(error: StoreError) -> Outcome {
    store_outcome::<()>(Err(error))
}

impl Reviews {
    pub(super) fn new(hub: Arc<Hub>, paths: Paths) -> Self {
        Self {
            hub,
            paths,
            scan: Mutex::default(),
            assessments: Mutex::default(),
        }
    }

    fn tell(&self, running: Option<Progress>, error: Option<String>) {
        let event = ChangedEvent { running, error };
        let _ = self.hub.events.send(Event::AgentReviewChanged(event));
    }

    /// An item changed; a running scan goes on.
    fn tell_item(&self) {
        // Sent under the lock: "no scan" must not arrive after the first progress of a new one.
        let scan = lock(&self.scan);
        self.tell(scan.as_ref().map(|(progress, _)| *progress), None);
    }

    fn stored(&self) -> Result<Stored, StoreError> {
        let store = self.hub.store();
        Ok(Stored {
            files: store.review_files()?,
            scan: store.review_scan()?,
            findings: store.review_findings()?,
            settings: store.review_projects()?,
            workspaces: store.list_projects()?,
            native: store
                .list_sessions(None)?
                .into_iter()
                .filter_map(|session| Some((session.native_session_id?, session.id)))
                .collect(),
        })
    }

    // ---- scanning ----

    fn start_scan(self: Arc<Self>, params: ScanParams) -> Outcome {
        if !PERIODS.contains(&params.days) {
            return invalid("The period must be 7, 14 or 30 days.");
        }
        let cancel = Arc::new(AtomicBool::new(false));
        {
            let mut running = lock(&self.scan);
            if running.is_some() {
                return refuse("A scan is already running.");
            }
            *running = Some((Progress { done: 0, total: 0 }, Arc::clone(&cancel)));
        }
        self.tell(Some(Progress { done: 0, total: 0 }), None);
        tokio::spawn(async move {
            let reviews = Arc::clone(&self);
            let scan = tokio::task::spawn_blocking(move || reviews.scan_now(params.days, &cancel));
            // A scan that panicked must not block the next one.
            let error = match scan.await {
                Ok(Ok(())) => None,
                Ok(Err(e)) => Some(e.to_string()),
                Err(e) => Some(e.to_string()),
            };
            if let Some(error) = &error {
                tracing::warn!("an agent review scan failed: {error}");
            }
            *lock(&self.scan) = None;
            self.tell(None, error);
        });
        ok(&())
    }

    fn scan_now(&self, days: u32, cancel: &AtomicBool) -> Result<(), StoreError> {
        let stored = self.stored()?;
        let now = now_ms();
        // Comparisons need the time before the change as well.
        let since = stored
            .findings
            .iter()
            .filter_map(|finding| finding.applied_at)
            .map(|at| at - BEFORE_MS)
            .chain([now - i64::from(days) * DAY_MS])
            .min()
            .unwrap_or(now);
        // Facts older than this are forgotten: do not read them on every scan.
        let since = since.max(now - KEEP_MS);
        let projects = Projects::new(&self.paths, &stored.workspaces, &stored.settings);
        let found = scan::find(&scan::folders(), since, cancel);
        let progress = scan::throttled(|progress| {
            if let Some((running, _)) = lock(&self.scan).as_mut() {
                *running = progress;
            }
            self.tell(Some(progress), None);
        });
        let Some(read) = scan::read(&found, &stored.files, &projects, cancel, progress) else {
            return Ok(());
        };
        let count = |n: usize| u32::try_from(n).unwrap_or(u32::MAX);
        let info = ScanInfo {
            at: now,
            days,
            files: count(found.len()),
            read: count(read.files.len()),
            unreadable: read.unreadable,
        };
        let mut store = self.hub.store();
        store.save_review_scan(&read.files, &info, now - KEEP_MS)
    }

    pub(super) fn cancel_scan(&self) {
        if let Some((_, cancel)) = lock(&self.scan).as_ref() {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    // ---- reading ----

    fn overview(&self, params: &GetParams) -> Result<Overview, StoreError> {
        // Together, as `save_answer` changes them: else an answer saved in between is neither
        // running nor there.
        let (stored, assessments) = {
            let assessments = lock(&self.assessments);
            (self.stored()?, assessments.clone())
        };
        let projects = Projects::new(&self.paths, &stored.workspaces, &stored.settings);
        let all = scan::sessions(&stored.files, &projects);
        let sessions = in_period(&all, &stored, params.project.as_deref());
        let mut found: BTreeMap<Key, Finding> = find(&sessions)
            .into_iter()
            .map(|finding| ((finding.group, finding.scope.clone()), finding))
            .collect();

        let mut items = Vec::new();
        {
            let mut item = |key: Key, finding: Option<Finding>, saved: Option<&SavedFinding>| {
                let applied_at = saved.and_then(|s| s.applied_at);
                let file = saved.and_then(|s| s.file.as_deref());
                let assessment = assessments.get(&key);
                items.push(Item {
                    group: key.0,
                    finding,
                    state: state(saved),
                    applied_at,
                    answer: saved.and_then(|s| s.answer.clone()),
                    assessing: matches!(assessment, Some(Assessment::Running(_))),
                    error: match assessment {
                        Some(Assessment::Failed(error)) => Some(error.clone()),
                        _ => None,
                    },
                    comparison: applied_at.map(|at| compare(&all, key.0, &key.1, at, file)),
                    scope: key.1,
                });
            };
            for saved in &stored.findings {
                let key = (saved.group, saved.scope.clone());
                let wanted = match (&params.project, &saved.scope) {
                    (Some(wanted), Scope::Project(project)) => wanted == project,
                    (Some(_), Scope::All) => false,
                    (None, _) => true,
                };
                let finding = found.remove(&key);
                // An open finding that is gone from the period says nothing any more. With an
                // answer it stays: the user may have made the change and not marked it yet.
                let used = saved.state != State::Open || saved.answer.is_some();
                if wanted && (finding.is_some() || used) {
                    item(key, finding, Some(saved));
                }
            }
            for (key, finding) in found {
                item(key, Some(finding), None);
            }
        }
        items.sort_by(|a, b| (a.group, &a.scope).cmp(&(b.group, &b.scope)));

        let named: BTreeSet<&str> = items
            .iter()
            .filter_map(|item| item.finding.as_ref())
            .flat_map(|finding| finding.evidence.iter().map(|e| e.session.as_str()))
            .collect();
        Ok(Overview {
            scan: stored.scan,
            running: lock(&self.scan).as_ref().map(|(progress, _)| *progress),
            folders: scan::folders()
                .iter()
                .map(|(_, folder)| slashes(&folder.to_string_lossy()))
                .collect(),
            sessions_read: sessions.len(),
            sessions: sessions
                .iter()
                .filter(|session| named.contains(session.id.as_str()))
                .map(|session| session_info(session, &stored.native))
                .collect(),
            not_measured: not_measured_in(&sessions),
            projects: project_infos(&all, &sessions, &stored),
            items,
        })
    }

    /// The finding as the pane shows it: over every project, in the last scan's period.
    fn current(&self, group: Group, scope: &Scope) -> Result<(Stored, Finding), Outcome> {
        let stored = self.stored().map_err(failed)?;
        let projects = Projects::new(&self.paths, &stored.workspaces, &stored.settings);
        let all = scan::sessions(&stored.files, &projects);
        let sessions = in_period(&all, &stored, None);
        let finding = find(&sessions)
            .into_iter()
            .find(|finding| finding.group == group && finding.scope == *scope)
            .ok_or_else(|| {
                Outcome::error(ErrorCode::NotFound, "This finding is no longer there.")
            })?;
        Ok((stored, finding))
    }

    fn preview(&self, params: &PreviewParams) -> Result<Preview, Outcome> {
        let (stored, finding) = self.current(params.group, &params.scope)?;
        let projects = Projects::new(&self.paths, &stored.workspaces, &stored.settings);
        let owner: HashMap<String, String> = scan::sessions(&stored.files, &projects)
            .into_iter()
            .map(|session| (session.id, session.project))
            .collect();
        let allowed: BTreeSet<&str> = stored
            .settings
            .iter()
            .filter(|project| project.excerpts)
            .map(|project| project.folder.as_str())
            .collect();
        let mut withheld = false;
        let mut evidence = finding.evidence.clone();
        // Those that look failed first: the limit may leave the others out.
        evidence.sort_by_key(|e| std::cmp::Reverse(e.suspects));
        let mut excerpts = Vec::new();
        for e in &evidence {
            let project = owner.get(&e.session).map(String::as_str);
            if !project.is_some_and(|project| allowed.contains(project)) {
                withheld = true;
                continue;
            }
            // Read no more transcripts than the prompt can hold.
            if excerpts.len() >= suggest::EXCERPTS_MAX {
                break;
            }
            let file = stored
                .files
                .iter()
                .find(|file| file.session == e.session && file.agent == e.agent);
            let hits = if e.suspects > 0 {
                &e.hits[..e.suspects.min(e.hits.len())]
            } else {
                &e.hits[..]
            };
            let pieces = file.map(|file| scan::excerpts(file, params.group, hits));
            for (n, piece) in pieces.into_iter().flatten().enumerate() {
                let agent = e.agent.as_deref().unwrap_or("main");
                excerpts.push(Excerpt {
                    id: format!("{}/{agent}/{n}", e.session),
                    text: piece.text,
                });
            }
        }
        let excerpts = suggest::fitting(&excerpts).to_vec();
        let kept: Vec<Excerpt> = excerpts
            .iter()
            .filter(|excerpt| !params.skip.contains(&excerpt.id))
            .cloned()
            .collect();
        let target = target(&finding);
        Ok(Preview {
            prompt: suggest::prompt(&finding, &kept, target.as_ref()),
            excerpts,
            withheld,
        })
    }

    // ---- changing ----

    /// Changes the saved part of a finding.
    fn update(
        &self,
        group: Group,
        scope: &Scope,
        change: impl FnOnce(&mut SavedFinding),
    ) -> Result<(), StoreError> {
        let store = self.hub.store();
        let saved = store.review_findings()?;
        let mut finding = saved
            .into_iter()
            .find(|f| f.group == group && f.scope == *scope)
            .unwrap_or_else(|| SavedFinding {
                group,
                scope: scope.clone(),
                state: State::Open,
                applied_at: None,
                file: None,
                answer: None,
            });
        change(&mut finding);
        store.save_review_finding(&finding)
    }

    fn set_state(&self, params: &SetStateParams) -> Outcome {
        let file = match params.action {
            Action::Applied => self.heavy_file(params.group, &params.scope),
            _ => None,
        };
        let mut unknown = false;
        let changed = self.update(params.group, &params.scope, |finding| match params.action {
            Action::Applied => {
                let saved = finding.file.take();
                // The document the answer is about, else the heavy one of today.
                finding.file = if finding.answer.is_some() {
                    saved.or(file)
                } else {
                    file.or(saved)
                };
                if params.group == Group::HeavyFiles && finding.file.is_none() {
                    unknown = true;
                    return;
                }
                finding.state = State::Applied;
                finding.applied_at = Some(now_ms());
            }
            Action::Dismiss => finding.state = State::Dismissed,
            Action::Reopen => {
                finding.state = State::Open;
                // The document stays: it may be too small to be found again.
                finding.applied_at = None;
            }
            Action::DeleteAnswer => finding.answer = None,
        });
        if unknown {
            return refuse("There is no document to compare any more.");
        }
        if changed.is_ok() {
            self.tell_item();
        }
        store_outcome(changed)
    }

    fn set_project(&self, params: SetProjectParams) -> Outcome {
        // Its facts would be saved with the old commands after this.
        if lock(&self.scan).is_some() {
            return refuse("Stop the scan first.");
        }
        let project = ReviewProject {
            folder: slashes(params.folder.trim()),
            excerpts: params.excerpts,
            verify: params
                .verify
                .iter()
                .map(|command| command.trim().to_owned())
                .filter(|command| !command.is_empty())
                .collect(),
        };
        if project.folder.is_empty() {
            return invalid("A project folder is required.");
        }
        let saved = self.stored().and_then(|stored| {
            let old = stored.settings.iter().find(|p| p.folder == project.folder);
            let same = old.map(|p| p.verify.as_slice()).unwrap_or_default() == project.verify;
            // With the new settings: a folder may become a project only now.
            let mut settings = stored.settings.clone();
            settings.retain(|p| p.folder != project.folder);
            settings.push(project.clone());
            let projects = Projects::new(&self.paths, &stored.workspaces, &settings);
            let stale: Vec<String> = if same {
                Vec::new()
            } else {
                stale(&stored.files, &projects, &project.folder)
            };
            self.hub.store().save_review_project(&project, &stale)
        });
        if saved.is_ok() {
            self.tell_item();
        }
        store_outcome(saved)
    }

    fn clear(&self) -> Outcome {
        if lock(&self.scan).is_some() {
            return refuse("Stop the scan first.");
        }
        let cleared = {
            let mut assessments = lock(&self.assessments);
            let cleared = self.hub.store().clear_review();
            if cleared.is_ok() {
                assessments.clear();
            }
            cleared
        };
        if cleared.is_ok() {
            self.tell_item();
        }
        store_outcome(cleared)
    }

    /// The document a heavy file finding is about. Kept with the answer and the date: after the
    /// change the file may be too small to be found again.
    fn heavy_file(&self, group: Group, scope: &Scope) -> Option<String> {
        if group != Group::HeavyFiles {
            return None;
        }
        let (_, finding) = self.current(group, scope).ok()?;
        Some(finding.files.first()?.path.clone())
    }

    fn save_answer(&self, key: &Key, run: ulid::Ulid, output: Result<String, String>) {
        let answer = output
            .and_then(|output| suggest::parse(key.0, &output))
            .and_then(|mut answer| {
                if let Some(target) = &answer.target {
                    let allowed = suggest::allowed_target(&key.1, target, &rules_files())
                        .filter(|path| stays_inside(&key.1, path));
                    answer.target = Some(allowed.ok_or(
                        "the agent wants to change a file outside the project; nothing was saved",
                    )?);
                }
                Ok(answer)
            });
        let file = self.heavy_file(key.0, &key.1);
        {
            // Held while saving, so "Clear all data" comes before or after it as a whole.
            let mut assessments = lock(&self.assessments);
            // Cleared during the run: the answer belongs to nothing.
            if !matches!(assessments.get(key), Some(Assessment::Running(id)) if *id == run) {
                return;
            }
            assessments.remove(key);
            let saved = answer.and_then(|answer| {
                self.update(key.0, &key.1, |finding| {
                    finding.answer = Some(answer);
                    finding.file = file.or(finding.file.take());
                })
                .map_err(|e| e.to_string())
            });
            if let Err(error) = saved {
                tracing::info!("an agent review assessment failed");
                assessments.insert(key.clone(), Assessment::Failed(error));
            }
        }
        self.tell_item();
    }
}

/// `Open` with an answer is `Suggested`.
fn state(saved: Option<&SavedFinding>) -> State {
    match saved {
        Some(saved) if saved.state == State::Open && saved.answer.is_some() => State::Suggested,
        Some(saved) => saved.state,
        None => State::Open,
    }
}

/// The sessions of the last scan's period, of one project or of all.
fn in_period(all: &[Session], stored: &Stored, project: Option<&str>) -> Vec<Session> {
    let days = stored.scan.map_or(PERIODS[1], |scan| scan.days);
    // From the scan, not from now: the same scan shows the same findings tomorrow.
    let until = stored.scan.map_or_else(now_ms, |scan| scan.at);
    let since = until - i64::from(days) * DAY_MS;
    all.iter()
        .filter(|session| session.end().is_some_and(|end| end >= since))
        .filter(|session| project.is_none_or(|project| session.project == project))
        .cloned()
        .collect()
}

fn find(sessions: &[Session]) -> Vec<Finding> {
    let day = |at| match Local.timestamp_millis_opt(at) {
        chrono::LocalResult::Single(time) => i64::from(time.num_days_from_ce()),
        _ => at / DAY_MS,
    };
    let bytes =
        |project: &str, path: &str| Some(Path::new(project).join(path).metadata().ok()?.len());
    findings(
        sessions,
        &Context {
            day: &day,
            bytes: &bytes,
        },
    )
}

fn session_info(session: &Session, native: &[(String, ulid::Ulid)]) -> SessionInfo {
    // Claude: the file is named by the id; omp and Codex put a time before it.
    let known = native
        .iter()
        .find(|(id, _)| !id.is_empty() && session.id.ends_with(id.as_str()));
    SessionInfo {
        id: session.id.clone(),
        project: session.project.clone(),
        start: session.main.start,
        end: session.end(),
        session_id: known.map(|(_, id)| *id),
    }
}

fn not_measured_in(sessions: &[Session]) -> Vec<NotMeasured> {
    let mut formats: Vec<&UsageFormat> = Vec::new();
    for session in sessions {
        if !formats.contains(&&session.format) {
            formats.push(&session.format);
        }
    }
    Group::ALL
        .iter()
        .flat_map(|&group| {
            let reasons = formats.iter().filter_map(move |f| not_measured(group, f));
            reasons.map(move |reason| NotMeasured {
                group,
                reason: reason.to_owned(),
            })
        })
        .collect()
}

/// Every project with a session or with settings.
fn project_infos(all: &[Session], sessions: &[Session], stored: &Stored) -> Vec<ProjectInfo> {
    let folders: BTreeSet<&str> = all
        .iter()
        .map(|session| session.project.as_str())
        .chain(stored.settings.iter().map(|p| p.folder.as_str()))
        .filter(|folder| !folder.is_empty())
        .collect();
    folders
        .into_iter()
        .map(|folder| {
            let workspace = stored
                .workspaces
                .iter()
                .find(|workspace| slashes(&workspace.path) == folder);
            let settings = stored.settings.iter().find(|p| p.folder == folder);
            ProjectInfo {
                folder: folder.to_owned(),
                name: workspace.map_or_else(
                    || folder.rsplit('/').next().unwrap_or(folder).to_owned(),
                    |workspace| workspace.name.clone(),
                ),
                project_id: workspace.map(|workspace| workspace.id),
                excerpts: settings.is_some_and(|p| p.excerpts),
                verify: settings.map(|p| p.verify.clone()).unwrap_or_default(),
                narrow: sessions
                    .iter()
                    .filter(|session| session.project == folder)
                    .map(|session| session.unverified_commits().1)
                    .sum(),
            }
        })
        .collect()
}

/// The transcripts of `folder`'s project, subagents included.
fn stale(files: &[ReviewFile], projects: &Projects, folder: &str) -> Vec<String> {
    let sessions: BTreeSet<String> = scan::sessions(files, projects)
        .into_iter()
        .filter(|session| session.project == folder)
        .map(|session| session.id)
        .collect();
    files
        .iter()
        .filter(|file| sessions.contains(&file.session))
        .map(|file| file.path.clone())
        .collect()
}

/// The user's own rules files, the shared one first.
fn rules_files() -> Vec<String> {
    let Some(home) = std::env::home_dir() else {
        return Vec::new();
    };
    [
        ".agents/AGENTS.md",
        ".claude/CLAUDE.md",
        ".codex/AGENTS.md",
        ".omp/agent/AGENTS.md",
    ]
    .iter()
    .map(|file| slashes(&home.join(file).to_string_lossy()))
    .collect()
}

/// The target is a file, and no link or short name (`GIT~1`) leads it out of the project or
/// into `.git`. Checked on the nearest part that exists, because the file may be new.
fn stays_inside(scope: &Scope, path: &str) -> bool {
    let Scope::Project(project) = scope else {
        return true;
    };
    let Ok(root) = dunce::canonicalize(project) else {
        return false;
    };
    let path = Path::new(project).join(path);
    if path.is_dir() {
        return false;
    }
    path.ancestors()
        // A link to nothing exists too, and cannot be resolved.
        .find(|path| path.symlink_metadata().is_ok())
        .and_then(|path| dunce::canonicalize(path).ok())
        .is_some_and(|real| {
            real.strip_prefix(&root).is_ok_and(|inside| {
                let mut parts = inside.components();
                parts.all(|part| !part.as_os_str().eq_ignore_ascii_case(".git"))
            })
        })
}

/// The file the prompt shows: the heaviest document, or the rules the agent reads.
fn target(finding: &Finding) -> Option<Target> {
    if finding.group.is_habit() {
        return None;
    }
    let read = |path: &Path| {
        let bytes = std::fs::read(path).ok()?;
        let mut text = String::from_utf8_lossy(&bytes).into_owned();
        if text.len() > suggest::FILE_BYTES {
            let end = (0..=suggest::FILE_BYTES)
                .rev()
                .find(|&at| text.is_char_boundary(at))
                .unwrap_or(0);
            text.truncate(end);
            text.push_str("\n[file cut]\n");
        }
        Some(text)
    };
    if finding.group == Group::HeavyFiles {
        let file = finding.files.first()?;
        let inside = Scope::Project(file.project.clone());
        if !stays_inside(&inside, &file.path) {
            return None;
        }
        return Some(Target {
            text: read(&Path::new(&file.project).join(&file.path)),
            path: file.path.clone(),
        });
    }
    let candidates: Vec<(String, PathBuf)> = match &finding.scope {
        Scope::All => rules_files()
            .into_iter()
            .map(|file| (file.clone(), PathBuf::from(file)))
            .collect(),
        Scope::Project(project) => ["AGENTS.md", "CLAUDE.md"]
            .into_iter()
            .map(|file| (file.to_owned(), Path::new(project).join(file)))
            .collect(),
    };
    let found = candidates
        .iter()
        .find_map(|(name, path)| Some((name.clone(), read(path)?)));
    match found {
        Some((path, text)) => Some(Target {
            path,
            text: Some(text),
        }),
        None => candidates
            .into_iter()
            .next()
            .map(|(path, _)| Target { path, text: None }),
    }
}

impl Daemon {
    /// The job for an `agent_review.*` request, else the request back.
    // ponytail: the `Err` is the request handed back untouched; boxing it only adds noise.
    #[allow(clippy::result_large_err)]
    pub(super) fn agent_review_job(&self, request: Request) -> Result<Job, Request> {
        let reviews = Arc::clone(&self.reviews);
        let work: Box<dyn FnOnce() -> Outcome + Send> = match request {
            Request::AgentReviewScan(params) => {
                return Ok(Box::pin(async move { reviews.start_scan(params) }));
            }
            Request::AgentReviewAssess(params) => {
                let outcome = self.agent_review_assess(params);
                return Ok(Box::pin(async move { outcome }));
            }
            Request::AgentReviewCancel => Box::new(move || {
                reviews.cancel_scan();
                ok(&())
            }),
            Request::AgentReviewGet(params) => {
                Box::new(move || store_outcome(reviews.overview(&params)))
            }
            Request::AgentReviewPreview(params) => {
                Box::new(move || match reviews.preview(&params) {
                    Ok(preview) => ok(&preview),
                    Err(outcome) => outcome,
                })
            }
            Request::AgentReviewSetState(params) => Box::new(move || reviews.set_state(&params)),
            Request::AgentReviewSetProject(params) => Box::new(move || reviews.set_project(params)),
            Request::AgentReviewClear => Box::new(move || reviews.clear()),
            other => return Err(other),
        };
        Ok(Box::pin(async move {
            tokio::task::spawn_blocking(work).await.unwrap_or_else(|e| {
                Outcome::error(ErrorCode::Internal, format!("request failed: {e}"))
            })
        }))
    }

    /// Runs the agent in the scratch folder with the prompt the user accepted: its `ask` command,
    /// which has no tools when the profile can say so, else its `oneshot`.
    fn agent_review_assess(&self, params: AssessParams) -> Outcome {
        if params.prompt.trim().is_empty() || params.prompt.len() > PROMPT_MAX {
            return invalid("The prompt is empty or too long.");
        }
        let profile = match self.load_profile(&params.agent_profile) {
            Ok(profile) => profile,
            Err(outcome) => return outcome,
        };
        let Some(runs) = profile.ask_command(false) else {
            return refuse(format!(
                "agent profile {} has no `ask` or `oneshot` command",
                profile.id
            ));
        };
        let dir = self.paths.scratch_dir();
        if let Err(e) = std::fs::create_dir_all(&dir) {
            return refuse(format!("cannot create {}: {e}", dir.display()));
        }
        let command = match launch::command(&runs) {
            Ok(builder) => ai::child_command(&builder, &dir),
            Err(e) => return refuse(e.to_string()),
        };
        let Some(command) = command else {
            return refuse(format!("agent profile {} has an empty command", profile.id));
        };
        let key = (params.group, params.scope);
        let run = ulid::Ulid::new();
        {
            let mut assessments = lock(&self.reviews.assessments);
            if matches!(assessments.get(&key), Some(Assessment::Running(_))) {
                return refuse("The agent is already reading this finding.");
            }
            assessments.insert(key.clone(), Assessment::Running(run));
        }
        self.reviews.tell_item();
        let reviews = Arc::clone(&self.reviews);
        tokio::spawn(async move {
            let output = ai::run(command, &params.prompt, ASSESS_TIMEOUT).await;
            let saved = tokio::task::spawn_blocking(move || reviews.save_answer(&key, run, output));
            if let Err(e) = saved.await {
                tracing::error!("saving an agent review answer failed: {e}");
            }
        });
        ok(&())
    }

    /// Opens a normal agent session with the suggestion as its first message, in a tab of its
    /// own. The user watches it; Mkrew changes no file.
    pub(super) fn agent_review_apply(&self, params: ApplyParams) -> Outcome {
        let saved = match self.store().review_findings() {
            Ok(saved) => saved,
            Err(e) => return failed(e),
        };
        let answer = saved
            .into_iter()
            .find(|f| f.group == params.group && f.scope == params.scope)
            .and_then(|finding| finding.answer);
        let Some(answer) = answer.filter(|_| !params.group.is_habit()) else {
            return refuse("There is no suggestion to apply.");
        };
        let project = match self.store().get_project(params.project_id) {
            Ok(project) => project,
            Err(e) => return failed(e),
        };
        if let Scope::Project(folder) = &params.scope
            && slashes(&project.path) != *folder
        {
            return invalid("This suggestion belongs to another workspace.");
        }
        let Some(id) = params
            .agent_profile
            .or_else(|| project.default_agent.clone())
        else {
            return refuse(format!("set a default agent for {} first", project.name));
        };
        if let Err(outcome) = self.check_profile_kind(&id, mkrew_core::ProfileKind::Agent) {
            return outcome;
        }
        let mut profile = match self.load_profile(&id) {
            Ok(profile) => profile,
            Err(outcome) => return outcome,
        };
        if profile.prompt_mode == PromptMode::None {
            return refuse(format!("agent profile {id} takes no prompt"));
        }
        let why = match self.reviews.current(params.group, &params.scope) {
            Ok((_, finding)) => suggest::describe(&finding),
            // Gone from the period since the answer: its reason still says why.
            Err(_) => String::new(),
        };
        let typed = super::deliver_prompt(&mut profile, &suggest::apply_prompt(&why, &answer));
        let session = match self.start_session(super::Start {
            project,
            profile,
            task_id: None,
            title: Some("Agent Review".into()),
            color: None,
            pinned: false,
            position: 0.0,
            cols: 120,
            rows: 30,
            typed,
            native_session_id: None,
            dir: None,
            banner: None,
            env: Vec::new(),
            plan_path: None,
        }) {
            Ok(session) => session,
            Err(outcome) => return outcome,
        };
        // The session runs from here on: a tab error must not turn it into a failure.
        let tab = {
            let store = self.store();
            store
                .create_tab(params.project_id, "Agent Review", None)
                .and_then(|tab| {
                    let leaf = serde_json::json!({ "session": session.to_string() });
                    store.set_tab_layout(tab.id, &leaf)
                })
        };
        match tab {
            Ok(tab) => {
                let _ = self.hub.events.send(Event::TabUpdated(tab));
            }
            Err(e) => tracing::warn!(%session, "no tab for an agent review session: {e}"),
        }
        let started = self.reviews.update(params.group, &params.scope, |finding| {
            finding.state = State::InProgress;
        });
        if let Err(e) = started {
            tracing::warn!("the state of an agent review finding was not saved: {e}");
        }
        self.reviews.tell_item();
        ok(&SessionSpawnResult {
            session_id: session,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_is_a_file_inside_the_project_and_not_in_git() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("repo");
        std::fs::create_dir_all(root.join(".git/hooks")).unwrap();
        std::fs::create_dir_all(root.join("docs")).unwrap();
        std::fs::write(root.join("docs/A.md"), "x").unwrap();
        let scope = Scope::Project(slashes(&root.to_string_lossy()));
        for inside in ["docs/A.md", "docs/new.md", "new/folder/A.md"] {
            assert!(stays_inside(&scope, inside), "{inside}");
        }
        // Reached as `GIT~1` or through a link, the text of the path does not show it.
        for refused in ["docs", ".git/hooks/pre-commit", "../other.md"] {
            assert!(!stays_inside(&scope, refused), "{refused}");
        }
    }
}
