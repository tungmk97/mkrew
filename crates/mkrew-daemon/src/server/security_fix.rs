//! `security.fix` (SPEC §20Q, ADR 0145): one task for all picked findings, and the scan that
//! says what became of them.

use std::collections::{BTreeSet, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use mkrew_core::PromptMode;
use mkrew_core::security::prompt;
use mkrew_protocol::security::{
    Finding, FixCheck, FixCheckParams, FixParams, FixStarted, Handling, ScanParams,
    SecurityChangedEvent, SecurityTarget,
};
use mkrew_protocol::{
    ErrorCode, Event, Outcome, Project, ResponseError, SessionSpawnResult, SessionState, Task,
    TaskCreateParams, TaskRunParams,
};
use tokio::sync::broadcast::{self, error::RecvError};
use ulid::Ulid;

use super::{Daemon, now_ms, ok, store_outcome};
use crate::git::GitBackend;
use crate::launch::{self, LaunchError};

/// One start at a time: two could both find a finding free.
static STARTS: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The size until a pane shows the session.
const COLS: u16 = 120;
const ROWS: u16 = 30;

fn invalid(message: impl Into<String>) -> Outcome {
    Outcome::error(ErrorCode::InvalidRequest, message.into())
}

fn refuse(message: impl Into<String>) -> Outcome {
    Outcome::error(ErrorCode::InvalidState, message.into())
}

/// The words of a refused step, without its code.
fn reason(e: ResponseError) -> String {
    match e {
        ResponseError::Daemon(body) => body.message,
        other => other.to_string(),
    }
}

/// Whether a worktree of `HEAD` would hold the code of `paths` as it is now. Blocking.
fn check(git: &dyn GitBackend, dir: &Path, paths: &BTreeSet<String>) -> io::Result<FixCheck> {
    let Some(repo) = git.repo(dir)? else {
        return Ok(FixCheck::default());
    };
    let status = git.status(dir, &repo)?;
    if status.head.is_none() {
        return Ok(FixCheck::default());
    }
    let changed: HashSet<&str> = (status.staged.iter())
        .chain(&status.unstaged)
        .chain(&status.untracked)
        .map(|f| f.path.as_str())
        .collect();
    // Files of a submodule or of a nested repo are not in this index, at any depth.
    let tracked: HashSet<String> = git.tracked_files(dir)?.into_iter().collect();
    let missing = (paths.iter())
        .filter(|path| !tracked.contains(path.as_str()) || changed.contains(path.as_str()))
        .cloned()
        .collect();
    Ok(FixCheck {
        worktree: true,
        missing,
    })
}

impl Daemon {
    pub(super) fn security_changed(&self, project_id: Ulid) {
        let event = Event::SecurityChanged(SecurityChangedEvent {
            project_id: Some(project_id),
        });
        let _ = self.hub.events.send(event);
    }

    /// The project and the open findings `ids`, each once.
    fn to_fix(&self, project_id: Ulid, ids: &[Ulid]) -> Result<(Project, Vec<Finding>), Outcome> {
        let store = self.store();
        let failed = |e| store_outcome::<()>(Err(e));
        let project = store.get_project(project_id).map_err(failed)?;
        let mut known = HashSet::new();
        let mut found = Vec::new();
        for id in ids.iter().filter(|id| known.insert(**id)) {
            let f = store.security_finding(*id).map_err(failed)?;
            if f.project_id != project_id {
                return Err(invalid("A finding belongs to another workspace."));
            }
            if f.handling != Handling::Open {
                return Err(refuse(format!("{} is not open any more.", f.place.path)));
            }
            found.push(f);
        }
        if found.is_empty() {
            return Err(invalid("Pick at least one finding."));
        }
        Ok((project, found))
    }

    async fn check_fix(&self, project: &Project, found: &[Finding]) -> Result<FixCheck, Outcome> {
        let git = Arc::clone(&self.git);
        let dir = PathBuf::from(&project.path);
        let paths: BTreeSet<String> = found.iter().map(|f| f.place.path.clone()).collect();
        match tokio::task::spawn_blocking(move || check(&*git, &dir, &paths)).await {
            Ok(Ok(check)) => Ok(check),
            Ok(Err(e)) => Err(refuse(format!("Git cannot read the workspace: {e}"))),
            Err(e) => Err(Outcome::error(ErrorCode::Internal, e.to_string())),
        }
    }

    pub(super) async fn security_fix_check(&self, p: FixCheckParams) -> Outcome {
        let checked = match self.to_fix(p.project_id, &p.finding_ids) {
            Ok((project, found)) => self.check_fix(&project, &found).await,
            Err(outcome) => Err(outcome),
        };
        match checked {
            Ok(check) => ok(&check),
            Err(outcome) => outcome,
        }
    }

    pub(super) async fn security_fix(&self, p: FixParams) -> Outcome {
        match self.start_fix(p).await {
            Ok(started) => ok(&started),
            Err(outcome) => outcome,
        }
    }

    async fn start_fix(&self, p: FixParams) -> Result<FixStarted, Outcome> {
        let _one_at_a_time = STARTS.lock().await;
        let (project, found) = self.to_fix(p.project_id, &p.finding_ids)?;
        let listed = self.store().security_findings(project.id, None);
        let listed = listed.map_err(|e| store_outcome::<()>(Err(e)))?;
        let secret = prompt::reads_secret(&found, &listed);
        if secret && !p.allow_secrets {
            return Err(invalid(
                "The agent would read a file that holds a secret. Allow it first.",
            ));
        }
        let agent = (p.agent_profile.clone())
            .or_else(|| project.default_agent.clone())
            .ok_or_else(|| invalid("Pick an agent: the workspace has no default one."))?;
        self.check_profile_kind(&agent, mkrew_core::ProfileKind::Agent)?;
        let mut profile = self.load_profile(&agent)?;
        if profile.prompt_mode == PromptMode::None {
            return Err(refuse(format!("The agent {agent} takes no prompt.")));
        }
        self.not_in_work(project.id, &found)?;
        if p.worktree {
            let check = self.check_fix(&project, &found).await?;
            if !check.worktree {
                return Err(refuse("The workspace is no Git repository with a commit."));
            }
            if !check.missing.is_empty() {
                let files = check.missing.join(", ");
                return Err(refuse(format!("A new worktree would not hold: {files}")));
            }
        }
        let text = prompt::fix(&found, p.worktree, secret);
        if text.len() > prompt::MAX_BYTES {
            return Err(invalid("Too many findings for one turn. Pick fewer."));
        }
        // Now: later the worktree is there, and a failed start would leave it behind.
        let _ = super::deliver_prompt(&mut profile, &text);
        if let Err(e) = launch::command(&profile) {
            return Err(refuse(match e {
                // Its own words hold the whole prompt.
                LaunchError::UnsafeCmdArg { program, .. } => {
                    format!("{program} is a batch file and cannot take this prompt.")
                }
                e => e.to_string(),
            }));
        }
        let task: Task = self
            .task_create(TaskCreateParams {
                project_id: project.id,
                title: prompt::title(&found),
                prompt: text,
                agent_profile: Some(agent),
                position: None,
                worktree: p.worktree,
            })
            .into_result()
            .map_err(|e| refuse(reason(e)))?;
        // Before the run: its first turn may end before this function goes on.
        let ids: Vec<Ulid> = found.iter().map(|f| f.id).collect();
        let linked = self.store().start_security_fix(task.id, &ids, now_ms());
        if let Err(e) = linked {
            self.task_delete(task.id);
            return Err(store_outcome::<()>(Err(e)));
        }
        let run = self
            .task_run(TaskRunParams {
                task_id: task.id,
                cols: COLS,
                rows: ROWS,
            })
            .await;
        let spawned: SessionSpawnResult = match run.into_result() {
            Ok(spawned) => spawned,
            Err(e) => {
                // Refused when the worktree exists already.
                let kept = match self.task_delete(task.id) {
                    Outcome::Error(_) => " Its task stays on the board.",
                    Outcome::Result(_) => "",
                };
                self.security_changed(project.id);
                let why = reason(e);
                let why = why.trim_end_matches('.');
                return Err(refuse(format!("The agent did not start: {why}.{kept}")));
            }
        };
        self.security_changed(project.id);
        Ok(FixStarted {
            task_id: task.id,
            session_id: spawned.session_id,
        })
    }

    /// Refuses findings that an agent works on now.
    fn not_in_work(&self, project: Ulid, found: &[Finding]) -> Result<(), Outcome> {
        let failed = |e| store_outcome::<()>(Err(e));
        let store = self.store();
        let busy: HashSet<Ulid> = (store.list_sessions(Some(project)).map_err(failed)?.iter())
            .filter(|s| {
                matches!(
                    s.state,
                    SessionState::Starting | SessionState::Working | SessionState::NeedsInput
                )
            })
            .filter_map(|s| s.task_id)
            .collect();
        let listed = store.security_findings(project, None).map_err(failed)?;
        let taken = listed.iter().find(|f| {
            f.fix
                .as_ref()
                .is_some_and(|fix| busy.contains(&fix.task_id))
                && found.iter().any(|wanted| wanted.id == f.id)
        });
        match taken {
            Some(f) => Err(refuse(format!(
                "An agent is fixing {} already.",
                f.place.path
            ))),
            None => Ok(()),
        }
    }

    /// Scans after every turn of a session that fixes findings. Runs until aborted.
    pub(super) async fn watch_fixes(self: Arc<Self>, mut events: broadcast::Receiver<Event>) {
        let mut working = HashSet::new();
        loop {
            let e = match events.recv().await {
                Ok(Event::SessionState(e)) => e,
                Ok(_) => continue,
                Err(RecvError::Lagged(n)) => {
                    // The user can still scan by hand; the state stays "not checked".
                    tracing::warn!(n, "the watcher of security fixes missed events");
                    continue;
                }
                Err(RecvError::Closed) => return,
            };
            match e.state {
                SessionState::Working => {
                    working.insert(e.session_id);
                }
                SessionState::Idle | SessionState::Done | SessionState::Exited
                    if working.remove(&e.session_id) =>
                {
                    let daemon = Arc::clone(&self);
                    // Not here: ending an older scan takes time, and events would be lost.
                    tokio::spawn(async move { daemon.scan_fix(e.session_id).await });
                }
                _ => {}
            }
        }
    }

    async fn scan_fix(&self, session: Ulid) {
        let task = {
            let store = self.store();
            let task = (store.get_session(session).ok())
                .and_then(|s| s.task_id)
                .and_then(|id| store.get_task(id).ok());
            task.filter(|t| store.is_security_fix(t.id).unwrap_or(false))
        };
        let Some(task) = task else { return };
        let target = SecurityTarget {
            project_id: task.project_id,
            task_id: task.worktree_path.is_some().then_some(task.id),
        };
        // One that runs has read files from before the end of the turn.
        self.security.stop(target).await;
        if let Err(e) = self.store().uncheck_security_fix(task.id) {
            tracing::warn!(task_id = %task.id, "the state of a security fix was not reset: {e}");
        }
        // Everything: the fix may bring a problem of another kind.
        let all = ScanParams {
            target,
            categories: Vec::new(),
        };
        if let Outcome::Error(e) = self.security_scan(all).await {
            tracing::warn!(task_id = %task.id, "no scan after a security fix: {}", e.message);
        }
    }
}
