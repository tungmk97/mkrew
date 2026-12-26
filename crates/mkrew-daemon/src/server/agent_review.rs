//! `agent_review.*` handlers (spec 2026-12-26). They read files and many rows, so all of them
//! are jobs beside the connection's read loop. No transcript text reaches a log or an event.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use chrono::{Datelike, Local, TimeZone};
use mkrew_core::agent_review::compare::{BEFORE_MS, compare};
use mkrew_core::agent_review::facts::slashes;
use mkrew_core::agent_review::rules::{Context, Session, findings, not_measured};
use mkrew_core::{Paths, UsageFormat};
use mkrew_protocol::agent_review::{
    ChangedEvent, Finding, GetParams, Group, Item, NotMeasured, Overview, PERIODS, Progress,
    ProjectInfo, ScanInfo, ScanParams, Scope, SessionInfo, State,
};
use mkrew_protocol::{ErrorCode, Event, Outcome, Request};
use mkrew_store::{ReviewFile, ReviewProject, SavedFinding, StoreError};

use super::db::Job;
use super::{Daemon, now_ms, ok, store_outcome};
use crate::agent_review::{self as scan, Projects};
use crate::session::Hub;

const DAY_MS: i64 = 86_400_000;
/// Facts are kept this long after a session's last activity.
const KEEP_MS: i64 = 90 * DAY_MS;

type Key = (Group, Scope);

pub(super) struct Reviews {
    hub: Arc<Hub>,
    paths: Paths,
    /// The running scan: its progress and how to stop it.
    scan: Mutex<Option<(Progress, Arc<AtomicBool>)>>,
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

impl Reviews {
    pub(super) fn new(hub: Arc<Hub>, paths: Paths) -> Self {
        Self {
            hub,
            paths,
            scan: Mutex::default(),
        }
    }

    fn tell(&self, running: Option<Progress>, error: Option<String>) {
        let event = ChangedEvent { running, error };
        let _ = self.hub.events.send(Event::AgentReviewChanged(event));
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
        let found = scan::find(&scan::folders(), since);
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

    fn cancel_scan(&self) -> Outcome {
        if let Some((_, cancel)) = lock(&self.scan).as_ref() {
            cancel.store(true, Ordering::Relaxed);
        }
        ok(&())
    }

    // ---- reading ----

    fn overview(&self, params: &GetParams) -> Result<Overview, StoreError> {
        let stored = self.stored()?;
        let projects = Projects::new(&self.paths, &stored.workspaces, &stored.settings);
        let all = scan::sessions(&stored.files, &projects);
        let sessions = in_period(&all, &stored, params);
        let mut found: BTreeMap<Key, Finding> = find(&sessions)
            .into_iter()
            .map(|finding| ((finding.group, finding.scope.clone()), finding))
            .collect();

        let mut items = Vec::new();
        {
            let mut item = |key: Key, finding: Option<Finding>, saved: Option<&SavedFinding>| {
                let applied_at = saved.and_then(|s| s.applied_at);
                let file = saved.and_then(|s| s.file.as_deref());
                items.push(Item {
                    group: key.0,
                    finding,
                    state: state(saved),
                    applied_at,
                    answer: saved.and_then(|s| s.answer.clone()),
                    assessing: false,
                    error: None,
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
                // An open finding that is gone from the period says nothing any more.
                if wanted && (finding.is_some() || saved.state != State::Open) {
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
}

/// `Open` with an answer is `Suggested`.
fn state(saved: Option<&SavedFinding>) -> State {
    match saved {
        Some(saved) if saved.state == State::Open && saved.answer.is_some() => State::Suggested,
        Some(saved) => saved.state,
        None => State::Open,
    }
}

fn in_period(all: &[Session], stored: &Stored, params: &GetParams) -> Vec<Session> {
    let days = params
        .days
        .or(stored.scan.map(|scan| scan.days))
        .unwrap_or(PERIODS[1]);
    // From the scan, not from now: the same scan shows the same findings tomorrow.
    let until = stored.scan.map_or_else(now_ms, |scan| scan.at);
    let since = until - i64::from(days) * DAY_MS;
    all.iter()
        .filter(|session| session.end().is_some_and(|end| end >= since))
        .filter(|session| (params.project.as_ref()).is_none_or(|p| session.project == *p))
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
            Request::AgentReviewCancel => Box::new(move || reviews.cancel_scan()),
            Request::AgentReviewGet(params) => {
                Box::new(move || store_outcome(reviews.overview(&params)))
            }
            other => return Err(other),
        };
        Ok(Box::pin(async move {
            tokio::task::spawn_blocking(work).await.unwrap_or_else(|e| {
                Outcome::error(ErrorCode::Internal, format!("request failed: {e}"))
            })
        }))
    }
}
