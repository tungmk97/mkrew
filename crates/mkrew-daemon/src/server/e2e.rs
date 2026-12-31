//! `e2e.*` (spec 2026-12-26): reports of the workspace's `e2e-kit` harness and its runs.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use mkrew_core::e2e as kit;
use mkrew_core::run;
use mkrew_protocol::{
    E2eActive, E2eRuns, E2eRunsParams, E2eStartParams, E2eStarted, E2eTarget, ErrorCode, Event,
    FS_READ_BYTES_MAX, Outcome, Project, Request,
};
use tokio::sync::broadcast::{self, error::RecvError};
use ulid::Ulid;

use super::db::Job;
use super::target::Target;
use super::{Daemon, Start, now_ms, ok};
use crate::e2e::{self, Active, E2eHub, Harness};
use crate::git::GitBackend;
use crate::session::{Command, Hub};
use crate::{files, session_log};

const STOP_WAIT: Duration = Duration::from_secs(10);
/// What a stopped run gets to exit by itself once its report is there.
const STOP_LINGER: Duration = Duration::from_secs(2);
const LAST_LINES: usize = 20;
/// The longest line typed for a run; shells cut or refuse much longer ones.
const TYPED_MAX: usize = 4_000;

pub(super) fn done(outcome: Outcome) -> Job {
    Box::pin(std::future::ready(outcome))
}

fn no_harness() -> Outcome {
    Outcome::error(
        ErrorCode::NotFound,
        "no e2e/e2e.config.ts in this workspace",
    )
}

/// Blocking work as a job beside the read loop.
fn blocking(work: impl FnOnce() -> Outcome + Send + 'static) -> Job {
    Box::pin(async move {
        (tokio::task::spawn_blocking(work).await)
            .unwrap_or_else(|e| Outcome::error(ErrorCode::Internal, format!("e2e failed: {e}")))
    })
}

impl Daemon {
    /// The job for an `e2e.*` request, else the request back. `e2e.start` and `e2e.stop` act
    /// here, on the read loop (their file and git work on blocking threads); the reads run in
    /// the job.
    #[allow(clippy::result_large_err)]
    pub(super) async fn e2e_job(&self, request: Request) -> Result<Job, Request> {
        let target = match &request {
            Request::E2eRuns(p) => p.target,
            Request::E2eRun(p) => p.target,
            Request::E2eFile(p) => p.target,
            Request::E2eStart(p) => p.target,
            Request::E2eStop(target) | Request::E2eRelease(target) | Request::E2eEnv(target) => {
                *target
            }
            _ => return Err(request),
        };
        if let Request::E2eRelease(_) = request {
            self.e2e.release(&target);
            self.hub
                .release_e2e_watch(target.project_id, target.worktree_task_id);
            return Ok(done(ok(&())));
        }
        let found = self
            .target(target.project_id, target.worktree_task_id, None)
            .await;
        let Target { project, dir, .. } = match found {
            Ok(found) => found,
            Err(outcome) => return Ok(done(outcome)),
        };
        // A pane that shows the runs follows its folder's files and git state, whether or not a
        // session or another view watches it. Here, on the read loop: a later release wins.
        if let Request::E2eRuns(E2eRunsParams { brief: false, .. }) = &request {
            self.hub
                .keep_e2e_watched(project.id, target.worktree_task_id, &dir);
        }
        let git = Arc::clone(&self.git);
        Ok(match request {
            Request::E2eRuns(params) => self.e2e_runs(params, dir),
            Request::E2eRun(params) => {
                let hub = Arc::clone(&self.e2e);
                blocking(move || {
                    let Some(harness) = Harness::find(&*git, &dir) else {
                        return no_harness();
                    };
                    match hub.reports.read(&harness, &params.run) {
                        Ok(run) => ok(&run),
                        Err(message) => Outcome::error(ErrorCode::NotFound, message),
                    }
                })
            }
            Request::E2eFile(params) if params.len > FS_READ_BYTES_MAX => done(Outcome::error(
                ErrorCode::InvalidRequest,
                format!("e2e.file: len {} is over {FS_READ_BYTES_MAX}", params.len),
            )),
            Request::E2eFile(params) => blocking(move || {
                let file = Harness::find(&*git, &dir)
                    .and_then(|harness| e2e::shot_file(&harness, &params.run, &params.path));
                let Some(file) = file else {
                    let message = format!("no screenshot {:?} in {}", params.path, params.run);
                    return Outcome::error(ErrorCode::NotFound, message);
                };
                match files::read_bytes(&file, params.offset, params.len) {
                    Ok(bytes) => ok(&bytes),
                    Err(_) => Outcome::error(ErrorCode::Internal, "cannot read the screenshot"),
                }
            }),
            Request::E2eStart(params) => done(self.e2e_start(params, project, dir).await),
            Request::E2eEnv(_) => Box::pin(e2e_env(git, dir)),
            Request::E2eStop(target) => done(self.e2e_stop(target, dir).await),
            // Every `e2e.*` request returned above or has an arm.
            other => return Err(other),
        })
    }

    fn e2e_runs(&self, params: E2eRunsParams, dir: PathBuf) -> Job {
        let (git, hub, sessions) = (
            Arc::clone(&self.git),
            Arc::clone(&self.e2e),
            Arc::clone(&self.hub),
        );
        let logs = self.paths.sessions_dir();
        // Taken on the read loop: a release read after this request is newer.
        let asked = hub.generation(&params.target);
        // The watch starts from inside the runtime; the blocking thread has its handle.
        blocking(move || {
            let Some(harness) = Harness::find(&*git, &dir) else {
                return ok(&E2eRuns::default());
            };
            let mut answer = E2eRuns {
                harness: true,
                installed: harness.e2e.join("node_modules").is_dir(),
                ..E2eRuns::default()
            };
            if params.brief {
                return ok(&answer);
            }
            let target = params.target;
            let events = sessions.events.clone();
            // Before the list: a report that lands in between is announced.
            hub.watch(target, &harness, asked, move || {
                let _ = events.send(Event::E2eChanged(target));
            });
            (answer.branch, answer.head) = e2e::code_of(&*git, &dir);
            answer.features = e2e::features(&harness);
            answer.active = hub.active(&harness).and_then(|run| {
                let live = sessions.sender(run.session_id).is_some();
                if !live && e2e::reported(&harness, &run.name) {
                    if hub.clear_active(&harness, run.session_id) {
                        hub.announce(&sessions.events, &harness.reports, target);
                    }
                    return None;
                }
                Some(E2eActive {
                    session_id: run.session_id,
                    scope: run.scope,
                    started_at: run.started_at,
                    ended: (!live).then(|| {
                        e2e::last_lines(&session_log::path(&logs, run.session_id), LAST_LINES)
                    }),
                })
            });
            // After `active`: a run that just ended has its report in the list.
            answer.runs = hub.reports.list(&harness);
            ok(&answer)
        })
    }

    async fn e2e_start(&self, params: E2eStartParams, project: Project, dir: PathBuf) -> Outcome {
        let refuse = |code, message: &str| Outcome::error(code, message.to_owned());
        if params.scope.is_empty() || !params.scope.iter().all(|t| kit::valid_token(t)) {
            return refuse(
                ErrorCode::InvalidRequest,
                "the scope is not a list of plain names",
            );
        }
        if params.scope.len() > kit::RERUN_MAX {
            let message = format!("a run takes at most {} names", kit::RERUN_MAX);
            return refuse(ErrorCode::InvalidRequest, &message);
        }
        if params.cols == 0 || params.rows == 0 {
            return refuse(ErrorCode::InvalidRequest, "cols and rows must be > 0");
        }
        let Some(harness) = self.e2e_harness(dir).await else {
            return no_harness();
        };
        if !harness.e2e.join("node_modules").is_dir() {
            return refuse(ErrorCode::InvalidState, "run `npm ci` in e2e/ first");
        }
        // Check and start under one lock: two clicks never start two runs.
        let _starting = self.run_starting.lock().await;
        let running = (self.e2e.active(&harness))
            .is_some_and(|run| self.hub.sender(run.session_id).is_some());
        if running {
            return refuse(ErrorCode::InvalidState, "an E2E run is already going on");
        }
        let profile = match self.load_profile("shell") {
            Ok(profile) => profile,
            Err(outcome) => return outcome,
        };
        // The random end of a ULID: two runs in one millisecond differ.
        let id = Ulid::new().to_string().to_ascii_lowercase();
        let name = format!("mkrew-{}", &id[id.len() - 8..]);
        let typed = run::typed_line(
            &crate::launch::program(&profile),
            &kit::command(&params.scope, params.keep_data, params.all_viewports, &name),
            true,
        );
        if typed.len() > TYPED_MAX {
            let message = "the scope is too long for one command; pick fewer cases or a feature";
            return refuse(ErrorCode::InvalidRequest, message);
        }
        // Before the start, so a run that ends at once is not missed.
        let events = self.hub.events.subscribe();
        let started = self.start_session(Start {
            project,
            profile,
            task_id: None,
            title: Some(format!("e2e:{}", kit::scope_label(&params.scope))),
            color: None,
            pinned: false,
            position: 0.0,
            cols: params.cols,
            rows: params.rows,
            typed: Some(typed),
            native_session_id: None,
            dir: Some(harness.e2e.clone()),
            banner: None,
            env: Vec::new(),
            plan_path: None,
        });
        let session_id = match started {
            Ok(session_id) => session_id,
            Err(outcome) => return outcome,
        };
        let active = Active {
            session_id,
            scope: params.scope,
            name,
            started_at: now_ms(),
            stopping: false,
        };
        self.e2e.set_active(&harness, active);
        self.e2e
            .announce(&self.hub.events, &harness.reports, params.target);
        tokio::spawn(announce_exit(
            events,
            Arc::clone(&self.hub),
            Arc::clone(&self.e2e),
            harness.reports,
            session_id,
            params.target,
        ));
        ok(&E2eStarted { session_id })
    }

    /// Ctrl+C, so the kit writes its report. The session is killed when it has not exited
    /// [`STOP_LINGER`] after the report, or after [`STOP_WAIT`] in all.
    async fn e2e_stop(&self, target: E2eTarget, dir: PathBuf) -> Outcome {
        let Some(harness) = self.e2e_harness(dir).await else {
            return no_harness();
        };
        let Some(run) = self.e2e.active(&harness) else {
            return ok(&());
        };
        let session_id = run.session_id;
        let Some(input) = self.hub.input(session_id) else {
            // It ended: Stop also dismisses its last lines.
            self.e2e.clear_active(&harness, session_id);
            self.e2e
                .announce(&self.hub.events, &harness.reports, target);
            return ok(&());
        };
        if !self.e2e.begin_stop(&harness, session_id) {
            return ok(&());
        }
        let (hub, e2e) = (Arc::clone(&self.hub), Arc::clone(&self.e2e));
        tokio::spawn(async move {
            let _ = input.lock().await.send(vec![3]).await;
            let mut deadline = tokio::time::Instant::now() + STOP_WAIT;
            let seen = Arc::new((harness, run.name));
            let mut reported = false;
            while hub.sender(session_id).is_some() && tokio::time::Instant::now() < deadline {
                if !reported {
                    let looked = Arc::clone(&seen);
                    let look =
                        tokio::task::spawn_blocking(move || e2e::reported(&looked.0, &looked.1));
                    reported = look.await.unwrap_or(false);
                    // `results.json` is the kit's first file: it still writes the rest, points
                    // `latest` at the run and drops its lock.
                    if reported {
                        deadline = deadline.min(tokio::time::Instant::now() + STOP_LINGER);
                    }
                }
                tokio::time::sleep(Duration::from_millis(200)).await;
            }
            // Before the kill: its exit event makes clients ask, and nothing failed to start.
            e2e.clear_active(&seen.0, session_id);
            // The session may have exited already: its exit was announced before the clear.
            e2e.announce(&hub.events, &seen.0.reports, target);
            hub.command(session_id, Command::Kill { force: false });
        });
        ok(&())
    }

    async fn e2e_harness(&self, dir: PathBuf) -> Option<Harness> {
        let git = Arc::clone(&self.git);
        (tokio::task::spawn_blocking(move || Harness::find(&*git, &dir)).await)
            .ok()
            .flatten()
    }
}

async fn e2e_env(git: Arc<dyn GitBackend>, dir: PathBuf) -> Outcome {
    let failed = |e| Outcome::error(ErrorCode::Internal, format!("e2e failed: {e}"));
    let finder = Arc::clone(&git);
    let harness = match tokio::task::spawn_blocking(move || Harness::find(&*finder, &dir)).await {
        Ok(Some(harness)) => harness,
        Ok(None) => return no_harness(),
        Err(e) => return failed(e),
    };
    let mut environment = match e2e::environment(&harness).await {
        Ok(environment) => environment,
        Err(message) => return Outcome::error(ErrorCode::InvalidState, message),
    };
    let read = tokio::task::spawn_blocking(move || {
        for repo in &mut environment.repos {
            (repo.branch, repo.sha) = e2e::code_of(&*git, Path::new(&repo.path));
        }
        environment
    });
    match read.await {
        Ok(environment) => ok(&environment),
        Err(e) => failed(e),
    }
}

/// Tells clients that the run's session ended (a refused run changes no report).
async fn announce_exit(
    mut events: broadcast::Receiver<Event>,
    hub: Arc<Hub>,
    e2e: Arc<E2eHub>,
    reports: PathBuf,
    session_id: Ulid,
    target: E2eTarget,
) {
    loop {
        match events.recv().await {
            Ok(Event::SessionExited(exited)) if exited.session_id == session_id => break,
            Ok(_) => {}
            // The exit may be among the lost ones: then the session is gone and no other event
            // will say so. Else say once that something may have been missed.
            Err(RecvError::Lagged(_)) => {
                if hub.sender(session_id).is_none() {
                    break;
                }
                e2e.announce(&hub.events, &reports, target);
            }
            Err(RecvError::Closed) => return,
        }
    }
    e2e.announce(&hub.events, &reports, target);
}

#[cfg(test)]
mod tests {
    use super::*;
    use mkrew_store::Store;

    #[tokio::test]
    async fn a_lost_exit_does_not_keep_the_task_waiting() {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(&dir.path().join("mkrew.db")).unwrap();
        let hub = Arc::new(Hub::new(store));
        let (events, receiver) = broadcast::channel(1);
        let target = E2eTarget {
            project_id: Ulid::new(),
            worktree_task_id: None,
        };
        // Two events in a channel of one: the first, say the exit, is lost.
        for _ in 0..2 {
            events.send(Event::E2eChanged(target)).unwrap();
        }
        let mut told = hub.events.subscribe();
        let waiting = announce_exit(
            receiver,
            Arc::clone(&hub),
            Arc::default(),
            dir.path().to_path_buf(),
            Ulid::new(),
            target,
        );
        tokio::time::timeout(Duration::from_secs(5), waiting)
            .await
            .expect("a session that is gone ends the wait");
        assert!(matches!(told.try_recv(), Ok(Event::E2eChanged(t)) if t == target));
    }
}
