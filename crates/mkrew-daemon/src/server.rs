//! Accept loop and per-connection request handling (SPEC §7, §8).

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use interprocess::local_socket::tokio::{Listener, Stream, prelude::*};
use mkrew_core::{HookAgent, Paths, PromptMode};
use mkrew_protocol::{
    AgentProfileInfo, AgentProfilesResult, CommentStatus, DaemonStatusResult, ErrorCode, Event,
    Frame, FrameDecoder, HelloParams, HelloResult, HookReportParams, Message, Outcome,
    PROTOCOL_VERSION, ProfileErrorInfo, Project, ProjectAddParams, ProjectUpdateParams, Request,
    Session, SessionHistory, SessionKillParams, SessionKind, SessionLinkPlanParams,
    SessionMoveParams, SessionPinParams, SessionPortsEvent, SessionReadParams, SessionRenameParams,
    SessionSendParams, SessionSendResult, SessionSetColorParams, SessionSpawnParams,
    SessionSpawnResult, SessionState, SessionUnqueueParams, SessionWaitParams, SessionWaitResult,
    StateSource, Task, TaskCreateParams, TaskDeletedEvent, TaskRunParams, TaskUndoParams,
    TaskUpdateParams, TerminalTab, WORKSPACE_COLORS, encode,
};
use mkrew_store::{ProjectChanges, Store, StoreError};
use serde::Serialize;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::{broadcast, mpsc, oneshot, watch};
use ulid::Ulid;

use crate::attach::{self, Attachment};
use crate::git::GitBackend;
use crate::git_view::GitCache;
use crate::launch::LaunchError;
use crate::notify::{self, Notifier};
use crate::session::{Command, Hub, INPUT_CHUNK_BYTES, SpawnError, SpawnSpec};
use crate::settings::{self, SettingsHolder};
use crate::{awake, backup, plan, session_log, undo, web, worktree};
pub(crate) use git::check_ref;

mod agent_review;
mod ai;
mod attachment;
mod clone;
mod comment;
mod db;
mod doc;
mod e2e;
mod fanout;
mod forge;
mod fork;
mod fs;
mod git;
mod meeting;
mod ports;
mod resume;
pub(crate) use resume::replace_session;
mod run;
mod schedule;
mod security;
mod security_fix;
mod session_read;
mod slash;
mod target;
mod task_worktree;
mod tsp;
mod turn;

const DAEMON_VERSION: &str = env!("CARGO_PKG_VERSION");

/// State shared by all connections.
pub struct Daemon {
    hub: Arc<Hub>,
    paths: Paths,
    settings: Arc<SettingsHolder>,
    /// What `mk web` is doing (phone access), kept by the task `serve` starts.
    web: Arc<web::Web>,
    git: Arc<dyn GitBackend>,
    git_cache: Arc<GitCache>,
    started_at: i64,
    shutdown: watch::Sender<bool>,
    /// Read-held while a change to the user's files runs; [`Daemon::serve`] ends only once it
    /// can write-lock it, so a stop never cuts one.
    writes: tokio::sync::RwLock<()>,
    /// Serializes run starts and restarts, so a command never runs twice.
    run_starting: tokio::sync::Mutex<()>,
    /// One pull request checkout at a time, so two never make two tasks of one.
    checking_out: Arc<tokio::sync::Mutex<()>>,
    /// Database panes' engines and the keyring (ADR 0123).
    db: Arc<crate::db::DbHub>,
    /// Parsed E2E reports, their folder watches and the runs started here.
    e2e: Arc<crate::e2e::E2eHub>,
    /// The live meeting and its key (ADR 0132).
    meetings: Arc<crate::meeting::hub::Meetings>,
    /// Security scans (ADR 0137).
    security: Arc<crate::security::hub::Security>,
    /// Signalled when a schedule changes, so the scheduler re-reads the next due time.
    schedule_wake: tokio::sync::Notify,
    /// Agent Review's scan and assessments (spec 2026-12-26).
    reviews: Arc<agent_review::Reviews>,
    /// GitHub and GitLab accounts (ADR 0139).
    forge: Arc<crate::forge::Accounts>,
}

/// Where and to what `task.undo` resets (ADR 0005).
struct UndoTarget {
    project_dir: PathBuf,
    /// The task's worktree; its copy of the project folder is reset instead.
    worktree: Option<PathBuf>,
    checkpoint: String,
    /// Unix ms the checkpoint was taken.
    since: i64,
    /// A session of the task has not exited.
    live: bool,
}

/// What the connection does after replying.
#[derive(Debug, PartialEq)]
enum After {
    Continue,
    Close,
    Shutdown,
}

impl Daemon {
    pub fn new(store: Store, paths: Paths) -> Arc<Self> {
        let hub = Arc::new(Hub::new(store));
        let secrets = crate::db::secret::open();
        let reviews = agent_review::Reviews::new(Arc::clone(&hub), paths.clone());
        let meetings = crate::meeting::hub::Meetings::new(Arc::clone(&hub), Arc::clone(&secrets));
        let settings = Arc::new(SettingsHolder::load(paths.settings_file()));
        let security =
            crate::security::hub::Security::new(Arc::clone(&hub), Arc::clone(&settings), &paths);
        let forge = crate::forge::Accounts::new(Arc::clone(&hub), Arc::clone(&secrets));
        Arc::new(Self {
            forge,
            git: Arc::clone(&hub.git),
            hub,
            settings,
            security,
            web: Arc::default(),
            paths,
            git_cache: Arc::default(),
            started_at: now_ms(),
            shutdown: watch::channel(false).0,
            writes: Default::default(),
            run_starting: tokio::sync::Mutex::new(()),
            checking_out: Arc::default(),
            db: Arc::new(crate::db::DbHub::new(secrets)),
            e2e: Arc::default(),
            meetings: Arc::new(meetings),
            schedule_wake: tokio::sync::Notify::new(),
            reviews: Arc::new(reviews),
        })
    }

    /// Watches `settings.toml`, starts keep awake, `mk web` (phone access, while `[web] enabled`)
    /// and daily DB backups, deletes expired turn refs (in the background), resumes interrupted
    /// tasks and agent panes, auto-starts run commands, then serves `listener` until
    /// `daemon.stop` or Ctrl+C, then stops every session (SPEC §8).
    /// `notifier` = `None` turns OS notifications off.
    pub async fn serve(self: Arc<Self>, listener: Listener, notifier: Option<Arc<dyn Notifier>>) {
        let _settings_watch = settings::watch(Arc::clone(&self.settings))
            .inspect_err(|e| tracing::warn!("settings.toml is not watched: {e}"))
            .ok();
        let schedule_notifier = notifier.clone();
        if let Some(notifier) = &notifier {
            self.meetings
                .notify_with(Arc::clone(notifier), Arc::clone(&self.settings));
        }
        let notifications = notifier.map(|n| {
            let news = self.forge.listen();
            notify::start(Arc::clone(&self.hub), Arc::clone(&self.settings), news, n)
        });
        let keep_awake = awake::start(
            Arc::clone(&self.hub),
            Arc::clone(&self.settings),
            awake::os::inhibitor(),
        );
        let web_task = web::start(Arc::clone(&self.web), Arc::clone(&self.settings));
        let backups = backup::start(
            Arc::clone(&self.hub),
            self.paths.backups_dir(),
            self.paths.attachments_dir(),
            self.paths.sessions_dir(),
        );
        let hub = Arc::clone(&self.hub);
        tokio::task::spawn_blocking(move || crate::turns::delete_expired_refs(&hub, now_ms()));
        let security = Arc::clone(&self.security);
        // Awaited: a scan must not start in a folder that is being deleted.
        let _ = tokio::task::spawn_blocking(move || security.clean()).await;
        // Before the sessions: it learns from their events which ones work.
        let events = self.hub.events.subscribe();
        let fixes = tokio::spawn(Arc::clone(&self).watch_fixes(events));
        self.resume_sessions().await;
        self.autostart_runs().await;
        let schedules = tokio::spawn(Arc::clone(&self).run_schedules(schedule_notifier));
        let pull_requests = tokio::spawn(crate::forge::sync::run(Arc::clone(&self.forge)));
        Arc::clone(&self).accept(listener).await;
        // The runtime waits for its blocking threads; a scan can take minutes.
        self.reviews.cancel_scan();
        // The flag also ends a round that is already on a blocking thread.
        self.forge.stop();
        pull_requests.abort();
        // Awaited, so no schedule starts a session after the hub shut down.
        schedules.abort();
        let _ = schedules.await;
        backups.abort();
        keep_awake.abort();
        // Awaited: dropping the task kills `mk web`, and that must have happened before the
        // daemon returns.
        web_task.abort();
        let _ = web_task.await;
        if let Some(task) = notifications {
            task.abort();
        }
        fixes.abort();
        self.security.shutdown().await;
        self.meetings.shutdown().await;
        self.hub.shutdown().await;
        // Without a limit: half of an undo or of a merge is worse than a slow stop.
        // Never released, so that no change starts now.
        std::mem::forget(self.writes.write().await);
    }

    async fn accept(self: Arc<Self>, listener: Listener) {
        let mut shutdown = self.shutdown.subscribe();
        let ctrl_c = tokio::signal::ctrl_c();
        tokio::pin!(ctrl_c);
        loop {
            tokio::select! {
                accepted = listener.accept() => match accepted {
                    Ok(stream) => {
                        let daemon = Arc::clone(&self);
                        tokio::spawn(async move {
                            if let Err(e) = daemon.connection(stream).await {
                                tracing::debug!("connection closed: {e}");
                            }
                        });
                    }
                    Err(e) => {
                        tracing::warn!("accept failed: {e}");
                        // A persistent failure (e.g. no pipe instance can be created) would
                        // otherwise spin a core and flood the log.
                        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
                    }
                },
                _ = shutdown.changed() => {
                    tracing::info!("daemon.stop received, shutting down");
                    return;
                }
                _ = &mut ctrl_c => {
                    tracing::info!("Ctrl+C received, shutting down");
                    return;
                }
            }
        }
    }

    /// The first request must be `hello`. Replies normally follow request order; `fs.search`,
    /// the long `db.*` requests and the `meeting.*` requests that wait answer from their own task,
    /// so match replies by id. Once greeted, the client also receives every event
    /// (`session.state`, `session.exited`, …).
    ///
    /// The read loop is never cancelled (racing a pipe read against events in `select!`
    /// loses requests on Windows); replies and events reach the socket through one writer task.
    async fn connection(&self, stream: Stream) -> anyhow::Result<()> {
        let (mut rx, mut tx) = stream.split();
        let (out, mut outbox) = mpsc::channel::<Outgoing>(OUTBOX_FRAMES);
        let writer = tokio::spawn(async move {
            while let Some(item) = outbox.recv().await {
                tx.write_all(&item.bytes).await?;
                drop(item.written);
            }
            tx.flush().await
        });
        let mut decoder = FrameDecoder::new();
        let mut buf = vec![0u8; 64 * 1024];
        let mut conn = Conn::default();
        let mut forwarder: Option<AbortOnDrop> = None;
        loop {
            while let Some(frame) = decoder.next_frame()? {
                let Frame::Message(Message::Request { id, request }) = frame else {
                    anyhow::bail!("client sent a non-request frame");
                };
                // A content search runs beside the read loop: the connection's next
                // `fs.search` has to be read while this one walks, or it could never stop it.
                // Its reply is sent by its own task, so replies can pass each other (they
                // carry their request's id).
                if conn.greeted
                    && let Request::FsSearch(params) = request
                {
                    let mine = conn.search_generation.fetch_add(1, Ordering::SeqCst) + 1;
                    let generation = Arc::clone(&conn.search_generation);
                    let started = self.fs_search_start(params, generation, mine).await;
                    let out = out.clone();
                    tokio::spawn(async move {
                        let outcome = match started {
                            Ok(job) => job.await.unwrap_or_else(|e| {
                                Outcome::error(
                                    ErrorCode::Internal,
                                    format!("fs.search failed: {e}"),
                                )
                            }),
                            Err(outcome) => outcome,
                        };
                        if let Ok(bytes) =
                            encode(&Frame::Message(Message::Response { id, outcome }))
                        {
                            let _ = out.send(bytes.into()).await;
                        }
                    });
                    continue;
                }
                // The long `db.*` requests, the `e2e.*` reads and the `meeting.*` requests that
                // wait for a device, the network or the keyring also run beside the read loop:
                // a slow one must not block the client's other requests, and `db.cancel` has to
                // be read while a query runs. The inner spawn turns a panic into an `internal`
                // reply instead of a request that never answers.
                let request = if conn.greeted {
                    // Not `or_else`: clippy objects to a closure whose `Err` is a whole request.
                    let job = match self.db_job(request) {
                        Err(request) => match self.meeting_job(request) {
                            Err(request) => self.e2e_job(request).await,
                            job => job,
                        },
                        job => job,
                    };
                    let job = match job {
                        Err(request) => self.forge_job(request),
                        job => job,
                    };
                    let job = match job {
                        Err(request) => self.agent_review_job(request),
                        job => job,
                    };
                    match job {
                        Ok(job) => {
                            let out = out.clone();
                            tokio::spawn(async move {
                                let outcome = tokio::spawn(job).await.unwrap_or_else(|e| {
                                    Outcome::error(
                                        ErrorCode::Internal,
                                        format!("request failed: {e}"),
                                    )
                                });
                                if let Ok(bytes) =
                                    encode(&Frame::Message(Message::Response { id, outcome }))
                                {
                                    let _ = out.send(bytes.into()).await;
                                }
                            });
                            continue;
                        }
                        Err(request) => request,
                    }
                } else {
                    request
                };
                let (outcome, after) = self.handle(&mut conn, request).await;
                if conn.greeted && forwarder.is_none() {
                    // Subscribed before the hello reply goes out: no event is missed.
                    let events = self.hub.events.subscribe();
                    forwarder = Some(AbortOnDrop(tokio::spawn(forward(events, out.clone()))));
                }
                let reply = Frame::Message(Message::Response { id, outcome });
                let new_attachment = conn.new_attachment.take();
                let sent = async { anyhow::Ok(out.send(encode(&reply)?.into()).await?) }.await;
                if let Err(e) = sent {
                    // The session already holds it; closing stops it from queueing output.
                    if let Some(new) = new_attachment {
                        new.attachment.close();
                    }
                    return Err(e);
                }
                if let Some(new) = new_attachment {
                    // Started after the attach reply is queued, so output frames follow it.
                    let flusher = attach::flush(
                        new.session_id,
                        Arc::clone(&new.attachment),
                        new.session,
                        out.clone(),
                    );
                    let attached = Attached {
                        attachment: new.attachment,
                        _flusher: AbortOnDrop(tokio::spawn(flusher)),
                    };
                    conn.attachments.insert(new.session_id, attached);
                }
                if after == After::Continue {
                    continue;
                }
                drop((forwarder, out, conn));
                writer.await??;
                if after == After::Shutdown {
                    self.shutdown.send_replace(true);
                }
                return Ok(());
            }
            let n = rx.read(&mut buf).await?;
            if n == 0 {
                return Ok(());
            }
            decoder.push(&buf[..n]);
        }
    }

    async fn handle(&self, conn: &mut Conn, request: Request) -> (Outcome, After) {
        let request = match request {
            Request::Hello(params) => return self.hello(&mut conn.greeted, params),
            _ if !conn.greeted => {
                let outcome = Outcome::error(ErrorCode::HelloRequired, "send hello first");
                return (outcome, After::Close);
            }
            request => request,
        };
        match request {
            Request::DaemonStatus => (self.status(), After::Continue),
            Request::DaemonStop => (ok(&()), After::Shutdown),
            Request::ProjectAdd(params) => (self.project_add(params), After::Continue),
            Request::ProjectClone(params) => (self.project_clone(params), After::Continue),
            Request::ProjectList => {
                let projects = self.store().list_projects();
                (store_outcome(projects), After::Continue)
            }
            Request::ProjectUpdate(params) => (self.project_update(params), After::Continue),
            Request::ProjectRunStart(params) => (self.run_start(params).await, After::Continue),
            Request::ProjectRunRestart(params) => (self.run_restart(params).await, After::Continue),
            Request::ProjectRunStop(params) => (self.run_stop(params), After::Continue),
            Request::ProjectArchive(params) => {
                (self.project_archive(params.project_id), After::Continue)
            }
            Request::TabList(params) => {
                let tabs = self.store().list_tabs(params.project_id);
                (store_outcome(tabs), After::Continue)
            }
            Request::TabCreate(params) => {
                let tab =
                    self.store()
                        .create_tab(params.project_id, &params.title, params.position);
                (self.tab_updated(tab), After::Continue)
            }
            Request::TabRename(params) => {
                let tab = self.store().rename_tab(params.tab_id, &params.title);
                (self.tab_updated(tab), After::Continue)
            }
            Request::TabPin(params) => {
                let tab = self.store().set_tab_pinned(params.tab_id, params.pinned);
                (self.tab_updated(tab), After::Continue)
            }
            Request::TabArrange(params) => {
                let tabs = self.store().arrange_tabs(params.project_id, &params.tabs);
                for tab in tabs.iter().flatten() {
                    let _ = self.hub.events.send(Event::TabUpdated(tab.clone()));
                }
                (store_outcome(tabs), After::Continue)
            }
            Request::TabSetLayout(params) => {
                let tab = self.store().set_tab_layout(params.tab_id, &params.layout);
                // SPEC §7: `ok`, the new tab goes out as `tab.updated`.
                let outcome = match self.tab_updated(tab) {
                    Outcome::Result(_) => ok(&()),
                    error => error,
                };
                (outcome, After::Continue)
            }
            Request::TabClose(params) => (self.tab_close(params.tab_id), After::Continue),
            Request::TaskList(params) => {
                let tasks = self.store().list_tasks(params.project_id, params.status);
                (store_outcome(tasks), After::Continue)
            }
            Request::SecurityStatus => (ok(&self.security.status()), After::Continue),
            Request::SecurityInstall => {
                self.security.install();
                (ok(&()), After::Continue)
            }
            Request::SecurityCancelInstall => {
                self.security.cancel_install();
                (ok(&()), After::Continue)
            }
            Request::SecurityScan(p) => (self.security_scan(p).await, After::Continue),
            Request::SecurityCancel(t) => {
                self.security.cancel(t);
                (ok(&()), After::Continue)
            }
            Request::SecurityList(t) => (self.security_list(t), After::Continue),
            Request::SecurityGet(p) => (self.security_get(p), After::Continue),
            Request::SecurityIgnore(p) => (self.security_ignore(p), After::Continue),
            Request::SecurityReopen(p) => (self.security_reopen(p), After::Continue),
            Request::SecurityFixCheck(p) => (self.security_fix_check(p).await, After::Continue),
            Request::SecurityFix(p) => (self.security_fix(p).await, After::Continue),
            Request::TaskCreate(params) => (self.task_create(params), After::Continue),
            Request::TaskUpdate(params) => (self.task_update(params), After::Continue),
            Request::TaskMove(params) => {
                let task = self
                    .store()
                    .move_task(params.task_id, params.status, params.position);
                (self.task_updated(task), After::Continue)
            }
            Request::TaskDelete(params) => (self.task_delete(params.task_id), After::Continue),
            Request::TaskRun(params) => (self.task_run(params).await, After::Continue),
            Request::TaskUndoPreview(params) => (
                self.task_undo_preview(params.task_id).await,
                After::Continue,
            ),
            Request::TaskUndo(params) => (self.task_undo(params).await, After::Continue),
            Request::TaskMerge(params) => (self.task_merge(params).await, After::Continue),
            Request::TaskRemoveWorktree(params) => {
                (self.task_remove_worktree(params).await, After::Continue)
            }
            Request::TaskFanout(params) => (self.task_fanout(params).await, After::Continue),
            Request::SessionSpawn(params) => (self.session_spawn(params), After::Continue),
            Request::SessionList(params) => {
                let sessions = self.store().list_sessions(params.project_id);
                let sessions = sessions.map(|mut sessions| {
                    for session in &mut sessions {
                        session.terminal_title = self.hub.terminal_title(session.id);
                        session.tsp = self.hub.tsp_state(session.id);
                    }
                    sessions
                });
                (store_outcome(sessions), After::Continue)
            }
            Request::SessionKill(params) => (self.session_kill(params), After::Continue),
            Request::SessionRemove(params) => {
                (self.session_remove(params.session_id), After::Continue)
            }
            Request::SessionRename(params) => (self.session_rename(params).await, After::Continue),
            Request::SessionPin(params) => (self.session_pin(params).await, After::Continue),
            Request::SessionMove(params) => (self.session_move(params).await, After::Continue),
            Request::SessionSetColor(params) => {
                (self.session_set_color(params).await, After::Continue)
            }
            Request::SessionHistory(params) => {
                let session = self.store().get_session(params.session_id);
                let history = session.map(|s| SessionHistory {
                    files: session_log::files(&session_log::path(&self.paths.sessions_dir(), s.id)),
                });
                (store_outcome(history), After::Continue)
            }
            Request::SessionLogTail(params) => {
                (self.session_log_tail(params).await, After::Continue)
            }
            Request::SessionTranscript(params) => {
                (self.session_transcript(params).await, After::Continue)
            }
            Request::SessionResume(params) => (self.session_resume(params).await, After::Continue),
            Request::SessionRelaunch(params) => {
                (self.session_relaunch(params).await, After::Continue)
            }
            Request::SessionFork(params) => (self.session_fork(params).await, After::Continue),
            Request::SessionRead(params) if !(1..=200).contains(&params.lines) => (
                Outcome::error(ErrorCode::InvalidRequest, "lines must be 1–200"),
                After::Continue,
            ),
            Request::SessionRead(params) => (self.session_read(params).await, After::Continue),
            Request::SessionAttach(params) => {
                let outcome = self.session_attach(conn, params.session_id).await;
                (outcome, After::Continue)
            }
            Request::SessionDetach(params) => {
                // Idempotent: detaching a session that is not attached is fine.
                conn.attachments.remove(&params.session_id);
                (ok(&()), After::Continue)
            }
            Request::SessionInput(params) => {
                let outcome = self.session_input(params.session_id, &params.data).await;
                (outcome, After::Continue)
            }
            Request::SessionResize(params) if params.cols == 0 || params.rows == 0 => (
                Outcome::error(ErrorCode::InvalidRequest, "cols and rows must be > 0"),
                After::Continue,
            ),
            Request::SessionResize(params) => {
                let command = Command::Resize {
                    cols: params.cols,
                    rows: params.rows,
                };
                let outcome = self.session_command(params.session_id, command).await;
                (outcome, After::Continue)
            }
            Request::SessionSend(params) => (self.session_send(params).await, After::Continue),
            Request::SessionUnqueue(params) => {
                (self.session_unqueue(params).await, After::Continue)
            }
            Request::SessionWait(params) => (self.session_wait(params).await, After::Continue),
            Request::HookReport(params) => (self.hook_report(params).await, After::Continue),
            Request::AgentProfiles => (ok(&self.agent_profiles()), After::Continue),
            Request::DocList(params) => (self.doc_list(params).await, After::Continue),
            Request::DocRead(params) => (self.doc_read(params).await, After::Continue),
            Request::CommentList(params) => (self.comment_list(params), After::Continue),
            Request::CommentCreate(params) => (self.comment_create(params), After::Continue),
            Request::CommentReply(params) => (self.comment_reply(params), After::Continue),
            Request::CommentResolve(params) => (
                self.comment_set_status(params.comment_id, CommentStatus::Resolved),
                After::Continue,
            ),
            Request::CommentReopen(params) => (
                self.comment_set_status(params.comment_id, CommentStatus::Open),
                After::Continue,
            ),
            Request::CommentSendToAgent(params) => {
                (self.comment_send_to_agent(params).await, After::Continue)
            }
            Request::GitSetBase(params) => (self.git_set_base(params), After::Continue),
            Request::GitRepos(params) => (self.git_repos(params).await, After::Continue),
            Request::GitStatus(params) => (self.git_status(params).await, After::Continue),
            Request::GitDiff(params) => (self.git_diff(params).await, After::Continue),
            Request::GitViewed(params) => (self.git_viewed(params).await, After::Continue),
            Request::GitSetViewed(params) => (self.git_set_viewed(params).await, After::Continue),
            Request::GitStage(params) => (self.git_stage(params, false).await, After::Continue),
            Request::GitUnstage(params) => (self.git_stage(params, true).await, After::Continue),
            Request::GitDiscard(params) => (self.git_discard(params).await, After::Continue),
            Request::GitCommit(params) => (self.git_commit(params).await, After::Continue),
            Request::AiGenerate(params) => (self.ai_generate(params).await, After::Continue),
            Request::GitLog(params) => (self.git_log(params).await, After::Continue),
            Request::GitShow(params) => (self.git_show(params).await, After::Continue),
            Request::GitBranches(params) => (self.git_branches(params).await, After::Continue),
            Request::GitCheckout(params) => (self.git_checkout(params).await, After::Continue),
            Request::GitFetch(params) => (self.git_remote(params, false).await, After::Continue),
            Request::GitPush(params) => (self.git_remote(params, true).await, After::Continue),
            Request::FsList(params) => (self.fs_list(params).await, After::Continue),
            Request::FsRead(params) => (self.fs_read(params).await, After::Continue),
            Request::FsReadBytes(params) => (self.fs_read_bytes(params).await, After::Continue),
            // `db.test`, `db.tables`, `db.page`, `db.query` and `db.write` are jobs served from
            // `connection`; they never reach this match.
            Request::DbList(params) => (self.db_list(params).await, After::Continue),
            Request::DbSave(params) => (self.db_save(params).await, After::Continue),
            Request::DbRemove(params) => (self.db_remove(params).await, After::Continue),
            Request::DbCancel(params) => (self.db_cancel(params), After::Continue),
            Request::DbPane(params) => (self.db_pane(params), After::Continue),
            Request::DbPaneSave(params) => (self.db_pane_save(params), After::Continue),
            Request::DbClose(params) => (self.db_close(params), After::Continue),
            Request::AgentReviewApply(params) => (self.agent_review_apply(params), After::Continue),
            Request::ScheduleList(params) => (self.schedule_list(params), After::Continue),
            Request::ScheduleCreate(params) => (self.schedule_create(params), After::Continue),
            Request::ScheduleUpdate(params) => (self.schedule_update(params), After::Continue),
            Request::ScheduleDelete(params) => (self.schedule_delete(params), After::Continue),
            Request::ScheduleRuns(params) => (self.schedule_runs(params), After::Continue),
            Request::ScheduleRunNow(params) => {
                (self.schedule_run_now(params).await, After::Continue)
            }
            Request::FsWrite(params) => (self.fs_write(params).await, After::Continue),
            Request::FsCreate(params) => (self.fs_create(params).await, After::Continue),
            Request::FsNewNote(params) => (self.fs_new_note(params).await, After::Continue),
            Request::FsIgnore(params) => (self.fs_ignore(params).await, After::Continue),
            Request::FsFind(params) => (self.fs_find(params).await, After::Continue),
            Request::SlashList(params) => (self.slash_list(params).await, After::Continue),
            Request::AttachmentSave(params) => {
                (self.attachment_save(params).await, After::Continue)
            }
            Request::TurnList(params) => (self.turn_list(params.session_id), After::Continue),
            Request::TurnRestorePreview(params) => {
                (self.turn_restore_preview(params).await, After::Continue)
            }
            Request::TurnRestore(params) => (self.turn_restore(params).await, After::Continue),
            Request::SessionFiles(params) => (self.session_files(params), After::Continue),
            Request::SessionUsage(params) => {
                (self.session_usage(params.project_id), After::Continue)
            }
            Request::SessionPorts(params) => {
                (self.session_ports(params.project_id), After::Continue)
            }
            Request::PortList => (self.port_list().await, After::Continue),
            Request::PortStop(params) => (self.port_stop(params).await, After::Continue),
            Request::WatchRelease(params) => (self.watch_release(params), After::Continue),
            Request::SessionLinkPlan(params) => {
                (self.session_link_plan(params).await, After::Continue)
            }
            Request::SessionPlan(params) => (
                ok(&self.hub.plans.for_project(params.project_id)),
                After::Continue,
            ),
            Request::MeetingGet(p) => (self.meeting_get(p).await, After::Continue),
            Request::MeetingStatus => (ok(&self.meetings.status()), After::Continue),
            Request::MeetingSet(p) => (self.meeting_set(p), After::Continue),
            Request::MeetingUpdateInfo(p) => (self.meeting_update_info(p), After::Continue),
            Request::MeetingSummarize(p) => (self.meeting_summarize(p), After::Continue),
            Request::GlossaryGet(p) => (
                store_outcome(self.store().glossary(p.project_id)),
                After::Continue,
            ),
            Request::GlossarySave(p) => (self.glossary_save(p), After::Continue),
            Request::LimitsGet => (ok(&self.hub.limits()), After::Continue),
            Request::LimitsReport(params) => match self.hub.offer_limits(params) {
                Ok(_) => (ok(&()), After::Continue),
                Err(message) => (
                    Outcome::error(ErrorCode::InvalidRequest, message),
                    After::Continue,
                ),
            },
            Request::TspSnapshot(params) => (self.tsp_snapshot(params).await, After::Continue),
            Request::TspEvent(params) => (self.tsp_event(params).await, After::Continue),
            Request::ForgeViewing(params) => {
                let viewing = conn.viewing.get_or_insert_with(|| self.forge.viewing());
                viewing.set(params.pr);
                (ok(&()), After::Continue)
            }
            request if request.is_forge() => (self.forge_now(request), After::Continue),
            other => {
                let message = format!("{} is not implemented yet", method_name(&other));
                (
                    Outcome::error(ErrorCode::InvalidRequest, message),
                    After::Continue,
                )
            }
        }
    }

    fn hello(&self, greeted: &mut bool, params: HelloParams) -> (Outcome, After) {
        if params.protocol_version != PROTOCOL_VERSION {
            let message = format!(
                "client speaks protocol {}, daemon speaks {PROTOCOL_VERSION}; restart the daemon",
                params.protocol_version
            );
            tracing::warn!(client = ?params.client, "hello refused: {message}");
            return (
                Outcome::error(ErrorCode::VersionMismatch, message),
                After::Close,
            );
        }
        *greeted = true;
        tracing::debug!(client = ?params.client, "hello");
        let result = HelloResult {
            daemon_version: DAEMON_VERSION.into(),
            protocol_version: PROTOCOL_VERSION,
        };
        (ok(&result), After::Continue)
    }

    fn status(&self) -> Outcome {
        ok(&DaemonStatusResult {
            daemon_version: DAEMON_VERSION.into(),
            protocol_version: PROTOCOL_VERSION,
            pid: std::process::id(),
            started_at: self.started_at,
            sessions: u32::try_from(self.hub.live_count()).unwrap_or(u32::MAX),
            settings_error: self.settings.error(),
            web: self.web.status(),
        })
    }

    /// Profiles are re-read on every spawn, so edits apply without a daemon restart.
    fn session_spawn(&self, params: SessionSpawnParams) -> Outcome {
        if params.cols == 0 || params.rows == 0 {
            return Outcome::error(ErrorCode::InvalidRequest, "cols and rows must be > 0");
        }
        let project = match self.store().get_project(params.project_id) {
            Ok(project) => project,
            Err(e) => return store_outcome::<()>(Err(e)),
        };
        if let Some(tab_id) = params.tab_id {
            match self.store().get_tab(tab_id) {
                Ok(tab) if tab.project_id == project.id => {}
                Ok(_) => {
                    let message = format!("tab {tab_id} belongs to another project");
                    return Outcome::error(ErrorCode::InvalidRequest, message);
                }
                Err(e) => return store_outcome::<()>(Err(e)),
            }
        }
        let profile_id = match (params.agent_profile, params.kind) {
            (Some(id), _) => id,
            (None, kind) => {
                let (default, what) = match kind {
                    SessionKind::Agent => (&project.default_agent, "agent; name an agent profile"),
                    SessionKind::Shell => (
                        &project.default_shell,
                        "shell; pick one in the workspace menu",
                    ),
                };
                match default.clone() {
                    Some(id) => id,
                    None => {
                        let message = format!("project {} has no default {what}", project.name);
                        return Outcome::error(ErrorCode::InvalidRequest, message);
                    }
                }
            }
        };
        let profile = match self.load_profile(&profile_id) {
            Ok(profile) => profile,
            Err(outcome) => return outcome,
        };
        let start = Start {
            project,
            profile,
            task_id: None,
            title: params.title,
            color: None,
            pinned: false,
            position: 0.0,
            cols: params.cols,
            rows: params.rows,
            typed: None,
            native_session_id: None,
            dir: None,
            banner: None,
            env: Vec::new(),
            plan_path: None,
        };
        match self.start_session(start) {
            Ok(session_id) => {
                if let Some(tab_id) = params.tab_id {
                    self.place_in_empty_tab(tab_id, session_id);
                }
                ok(&SessionSpawnResult { session_id })
            }
            Err(outcome) => outcome,
        }
    }

    /// Runs the task (SPEC §5, §6): its agent, else the project's default, in the project
    /// folder, with the prompt per the profile's `prompt_mode`. Refused while the task already
    /// has a live session or fan-out children. In a git repo, HEAD before the run becomes
    /// `task.checkpoint`.
    async fn task_run(&self, params: TaskRunParams) -> Outcome {
        if params.cols == 0 || params.rows == 0 {
            return Outcome::error(ErrorCode::InvalidRequest, "cols and rows must be > 0");
        }
        let found = {
            let store = self.store();
            store.get_task(params.task_id).and_then(|task| {
                let project = store.get_project(task.project_id)?;
                let sessions = store.list_sessions(Some(project.id))?;
                let live = sessions
                    .iter()
                    .any(|s| s.task_id == Some(task.id) && s.state != SessionState::Exited);
                let fanned_out = !store.list_fanout_children(task.id)?.is_empty();
                Ok((task, project, live, fanned_out))
            })
        };
        let (task, project, live, fanned_out) = match found {
            Ok(found) => found,
            Err(e) => return store_outcome::<()>(Err(e)),
        };
        if live {
            let message = format!("task {} is already running", task.id);
            return Outcome::error(ErrorCode::InvalidState, message);
        }
        if fanned_out {
            let message = format!("task {} fanned out: its children run instead", task.id);
            return Outcome::error(ErrorCode::InvalidState, message);
        }
        let agent_profile = task.agent_profile.clone();
        let Some(profile_id) = agent_profile.or(project.default_agent.clone()) else {
            let message = format!(
                "task has no agent and project {} has no default agent",
                project.name
            );
            return Outcome::error(ErrorCode::InvalidRequest, message);
        };
        let mut profile = match self.load_profile(&profile_id) {
            Ok(profile) if profile.kind == mkrew_core::ProfileKind::Agent => profile,
            Ok(_) => {
                let message = format!("{profile_id} is a shell profile, not an agent");
                return Outcome::error(ErrorCode::InvalidRequest, message);
            }
            Err(outcome) => return outcome,
        };
        let (dir, banner) = match self.run_dir(&project, &task).await {
            Ok(found) => found,
            Err(outcome) => return outcome,
        };
        let typed = deliver_prompt(&mut profile, &task.prompt);
        // Taken before HEAD is read, so every file the run creates is newer (undo).
        let checkpoint_at = now_ms();
        let checkpoint = self.head(&dir).await;
        let start = Start {
            project,
            profile,
            task_id: Some(task.id),
            title: Some(task.title),
            color: None,
            pinned: false,
            position: 0.0,
            cols: params.cols,
            rows: params.rows,
            typed,
            native_session_id: None,
            dir: Some(dir),
            banner,
            env: Vec::new(),
            plan_path: None,
        };
        match self.start_session(start) {
            Ok(session_id) => {
                let task =
                    self.store()
                        .set_task_checkpoint(task.id, checkpoint.as_deref(), checkpoint_at);
                self.task_updated(task);
                ok(&SessionSpawnResult { session_id })
            }
            Err(outcome) => outcome,
        }
    }

    /// Where a run of `task` works (SPEC §20E.1): the project folder, or for a worktree task in
    /// a git repo the project's folder inside the task's worktree, which the first run creates
    /// (and records on the task). Also the line to show first in the session: the
    /// `.worktreeinclude` entries that were skipped.
    async fn run_dir(
        &self,
        project: &Project,
        task: &Task,
    ) -> Result<(PathBuf, Option<String>), Outcome> {
        let project_dir = PathBuf::from(&project.path);
        if !task.worktree {
            return Ok((project_dir, None));
        }
        let git = Arc::clone(&self.git);
        let existing = task.worktree_path.as_ref().map(PathBuf::from);
        let root = worktree::dir(&self.paths, project.id, task.id);
        let branch = worktree::branch_name(&task.title, task.id);
        let (dest, new_branch) = (root.clone(), branch.clone());
        // The folder to run in, the skipped includes, whether the worktree is new.
        type Prepared = (PathBuf, Vec<String>, bool);
        let prepared = tokio::task::spawn_blocking(move || -> io::Result<Option<Prepared>> {
            if let Some(root) = existing {
                let dir = task_dir(&*git, &project_dir, Some(&root))?;
                return Ok(Some((dir, Vec::new(), false)));
            }
            let Some(dir) = worktree::project_dir(&*git, &project_dir, &dest)? else {
                return Ok(None);
            };
            let warnings = worktree::create(&*git, &project_dir, &dest, &new_branch, "HEAD")?;
            Ok(Some((dir, warnings, true)))
        })
        .await;
        let (dir, warnings, created) = match prepared {
            Ok(Ok(Some(prepared))) => prepared,
            // Not a git repo: the task runs in the project folder like any other.
            Ok(Ok(None)) => {
                let banner = "mkrew: not a git repository; running in the project folder";
                return Ok((PathBuf::from(&project.path), Some(banner.to_owned())));
            }
            Ok(Err(e)) => {
                let message = format!("cannot prepare the task's worktree: {e}");
                return Err(Outcome::error(ErrorCode::InvalidState, message));
            }
            Err(e) => {
                let message = format!("worktree task failed: {e}");
                return Err(Outcome::error(ErrorCode::Internal, message));
            }
        };
        if created {
            tracing::info!(task_id = %task.id, %branch, root = %root.display(), "worktree added");
            let recorded = self
                .store()
                .set_task_worktree(task.id, Some((&root.to_string_lossy(), &branch)));
            if let Err(e) = &recorded {
                tracing::error!(task_id = %task.id, "worktree not recorded: {e}");
                let message = format!(
                    "worktree {} (branch {branch}) was added but not recorded: {e}; \
                     remove that folder and branch by hand before running again",
                    root.display()
                );
                return Err(Outcome::error(ErrorCode::Internal, message));
            }
            self.task_updated(recorded);
        }
        let banner = (!warnings.is_empty())
            .then(|| format!("mkrew: .worktreeinclude skipped {}", warnings.join("; ")));
        Ok((dir, banner))
    }

    /// What `task.undo` would discard (ADR 0005).
    async fn task_undo_preview(&self, task_id: Ulid) -> Outcome {
        let target = match self.undo_target(task_id) {
            Ok(target) => target,
            Err(outcome) => return outcome,
        };
        let git = Arc::clone(&self.git);
        let previewed = tokio::task::spawn_blocking(move || {
            let dir = task_dir(&*git, &target.project_dir, target.worktree.as_deref())?;
            undo::preview(&*git, &dir, &target.checkpoint, target.since)
        })
        .await;
        match previewed {
            Ok(Ok(preview)) => ok(&preview),
            Ok(Err(e)) => Outcome::error(ErrorCode::Internal, e.to_string()),
            Err(e) => Outcome::error(ErrorCode::Internal, format!("undo preview failed: {e}")),
        }
    }

    /// Discards everything since the task's checkpoint (ADR 0005): only with `confirm` and
    /// while no session of the task is live.
    async fn task_undo(&self, params: TaskUndoParams) -> Outcome {
        if !params.confirm {
            let message = "task.undo discards changes; it needs confirm: true";
            return Outcome::error(ErrorCode::InvalidRequest, message);
        }
        let target = match self.undo_target(params.task_id) {
            Ok(target) => target,
            Err(outcome) => return outcome,
        };
        if target.live {
            let message = format!("task {} is running; stop it before undoing", params.task_id);
            return Outcome::error(ErrorCode::InvalidState, message);
        }
        let git = Arc::clone(&self.git);
        let _write = self.writes.read().await;
        let undone = tokio::task::spawn_blocking(move || {
            let dir = task_dir(&*git, &target.project_dir, target.worktree.as_deref())?;
            let (previewed, created) = (&params.fingerprint, &params.created);
            let checkpoint = &target.checkpoint;
            undo::undo(&*git, &dir, checkpoint, target.since, previewed, created)
        })
        .await;
        match undone {
            Ok(Ok(undo::Undone::Done)) => {
                tracing::info!(task = %params.task_id, "task undone");
                ok(&())
            }
            Ok(Ok(undo::Undone::Stale)) => {
                let message = "the changes differ from the preview; preview again";
                Outcome::error(ErrorCode::InvalidState, message)
            }
            Ok(Err(e)) => Outcome::error(ErrorCode::Internal, e.to_string()),
            Err(e) => Outcome::error(ErrorCode::Internal, format!("undo failed: {e}")),
        }
    }

    /// The task's project folder and checkpoint; `invalid_state` without a checkpoint.
    fn undo_target(&self, task_id: Ulid) -> Result<UndoTarget, Outcome> {
        let found = {
            let store = self.store();
            store.get_task(task_id).and_then(|task| {
                let project = store.get_project(task.project_id)?;
                let live = store
                    .list_sessions(Some(project.id))?
                    .iter()
                    .any(|s| s.task_id == Some(task.id) && s.state != SessionState::Exited);
                let since = store.task_checkpoint_at(task.id)?;
                Ok((task, project, live, since))
            })
        };
        let (task, project, live, since) = found.map_err(|e| store_outcome::<()>(Err(e)))?;
        let Some(checkpoint) = task.checkpoint.filter(|c| undo::is_commit_id(c)) else {
            let message = format!("task {task_id} has no checkpoint; run it in a git repo first");
            return Err(Outcome::error(ErrorCode::InvalidState, message));
        };
        // Its checkpoint may be a commit of the worktree's branch: never reset the project
        // folder to it.
        if task.worktree && task.worktree_path.is_none() {
            let message = format!("task {task_id} has no worktree to undo in");
            return Err(Outcome::error(ErrorCode::InvalidState, message));
        }
        Ok(UndoTarget {
            project_dir: PathBuf::from(project.path),
            worktree: task.worktree_path.map(PathBuf::from),
            checkpoint,
            // A checkpoint from before `checkpoint_at` existed: delete no untracked file.
            since: since.unwrap_or(i64::MAX),
            live,
        })
    }

    /// HEAD of the repo holding `dir` (SPEC §12B: no network); `None` outside a repo or when
    /// git cannot run, which only costs the task its checkpoint.
    async fn head(&self, dir: &Path) -> Option<String> {
        let git = Arc::clone(&self.git);
        let dir = dir.to_path_buf();
        match tokio::task::spawn_blocking(move || git.head(&dir)).await {
            Ok(Ok(head)) => head,
            Ok(Err(e)) => {
                tracing::warn!(error = %e, "git rev-parse HEAD failed; no checkpoint");
                None
            }
            Err(e) => {
                tracing::warn!(error = %e, "git checkpoint task failed");
                None
            }
        }
    }

    /// Inserts the session row and starts its PTY; a task's card moves to running.
    fn start_session(&self, start: Start) -> Result<Ulid, Outcome> {
        let started_at = now_ms();
        let session = Session {
            id: Ulid::new(),
            task_id: start.task_id,
            project_id: start.project.id,
            agent_profile: start.profile.id.clone(),
            kind: session_kind(start.profile.kind),
            title: start.title,
            terminal_title: None,
            color: start.color,
            pinned: start.pinned,
            position: start.position,
            native_session_id: start.native_session_id,
            state: SessionState::Starting,
            state_source: StateSource::Daemon,
            state_changed_at: started_at,
            exit_code: None,
            cols: start.cols,
            rows: start.rows,
            started_at,
            ended_at: None,
            plan_path: start.plan_path,
            tsp: mkrew_protocol::TspState::Off,
        };
        let session_id = session.id;
        let spec = SpawnSpec {
            log_file: session_log::path(&self.paths.sessions_dir(), session_id),
            session,
            profile: start.profile,
            cwd: start
                .dir
                .unwrap_or_else(|| start.project.path.clone().into()),
            project_dir: start.project.path.into(),
            socket: self.paths.socket.clone(),
            typed: start.typed,
            banner: start.banner,
            env: start.env,
            turn_snapshots: self.settings.current().features.turns,
            // System counts as dark until a UI reports its theme (`tsp.event` theme).
            dark: !matches!(
                self.settings.current().ui.theme,
                mkrew_core::settings::ThemeMode::Light
            ),
        };
        match self.hub.spawn(spec) {
            Ok(()) => Ok(session_id),
            Err(SpawnError::Launch(e @ LaunchError::NotFound { .. })) => {
                Err(Outcome::error(ErrorCode::NotFound, e.to_string()))
            }
            Err(SpawnError::Launch(e)) => {
                Err(Outcome::error(ErrorCode::InvalidRequest, e.to_string()))
            }
            Err(e @ SpawnError::TaskRunning(_)) => {
                Err(Outcome::error(ErrorCode::InvalidState, e.to_string()))
            }
            Err(SpawnError::Other(e)) => {
                tracing::error!("spawn failed: {e:#}");
                Err(Outcome::error(ErrorCode::Internal, format!("{e:#}")))
            }
        }
    }

    /// Loads profile `id`, naming the parse error if its file is broken.
    fn load_profile(&self, id: &str) -> Result<mkrew_core::AgentProfile, Outcome> {
        let profiles = mkrew_core::load_dir(&self.paths.agents_dir());
        if let Some(profile) = profiles.get(id) {
            return Ok(profile.clone());
        }
        let wanted = format!("{id}.toml");
        let broken = profiles
            .errors
            .iter()
            .find(|e| e.file.file_name().is_some_and(|f| f == wanted.as_str()));
        let message = match broken {
            Some(e) => format!("agent profile {id} is broken: {e}"),
            None => format!(
                "agent profile {id} not found in {}",
                self.paths.agents_dir().display()
            ),
        };
        Err(Outcome::error(ErrorCode::NotFound, message))
    }

    /// Makes `session_id` the only pane of a tab that has no layout yet. A tab that already
    /// has panes is left to the client, which knows where the new pane goes.
    fn place_in_empty_tab(&self, tab_id: Ulid, session_id: Ulid) {
        let placed = {
            // One lock for check and set, so a concurrent `tab.set_layout` is not overwritten.
            let store = self.store();
            match store.get_tab(tab_id) {
                Ok(tab) if tab.layout.is_null() => {
                    let leaf = serde_json::json!({ "session": session_id.to_string() });
                    store.set_tab_layout(tab_id, &leaf).map(Some)
                }
                Ok(_) => Ok(None),
                Err(e) => Err(e),
            }
        };
        match placed {
            Ok(Some(tab)) => {
                let _ = self.hub.events.send(Event::TabUpdated(tab));
            }
            Ok(None) => {}
            // Closed meanwhile; the session still runs and shows in the sidebar.
            Err(e) => tracing::warn!(%tab_id, "cannot place session {session_id} in tab: {e}"),
        }
    }

    /// `project.archive` (ADR 0019): hides the project and stops its live sessions (run
    /// commands too); tasks, history and comments stay.
    fn project_archive(&self, project_id: Ulid) -> Outcome {
        let archived = self.meetings.unless_live(project_id, || {
            // One lock for archive and list.
            let store = self.store();
            store.archive_project(project_id).and_then(|project| {
                let sessions = store.list_sessions(Some(project_id))?;
                Ok((project, sessions))
            })
        });
        let Some(archived) = archived else {
            return Outcome::error(ErrorCode::InvalidState, "End the meeting first.");
        };
        let (project, sessions) = match archived {
            Ok(archived) => archived,
            Err(e) => return store_outcome::<Project>(Err(e)),
        };
        for session in sessions.iter().filter(|s| s.state != SessionState::Exited) {
            self.hub.command(session.id, Command::Kill { force: false });
        }
        tracing::info!(%project_id, "project archived");
        let _ = self.hub.events.send(Event::ProjectUpdated(project.clone()));
        ok(&project)
    }

    /// Changes the project; a new `default_agent` must name an agent profile, a new
    /// `default_shell` a shell profile; run commands are checked and trimmed (SPEC §10); Jira
    /// keys are normalised (`mkrew_core::jira::normalize_keys`).
    fn project_update(&self, params: ProjectUpdateParams) -> Outcome {
        if let Some(Some(id)) = &params.default_agent
            && let Err(outcome) = self.check_profile_kind(id, mkrew_core::ProfileKind::Agent)
        {
            return outcome;
        }
        if let Some(Some(id)) = &params.default_shell
            && let Err(outcome) = self.check_profile_kind(id, mkrew_core::ProfileKind::Shell)
        {
            return outcome;
        }
        let run_commands = match params
            .run_commands
            .map(mkrew_core::run::normalize)
            .transpose()
        {
            Ok(commands) => commands,
            Err(e) => return Outcome::error(ErrorCode::InvalidRequest, e.to_string()),
        };
        let jira_keys = match params
            .jira_keys
            .map(mkrew_core::jira::normalize_keys)
            .transpose()
        {
            Ok(keys) => keys,
            Err(message) => return Outcome::error(ErrorCode::InvalidRequest, message),
        };
        if let Some(Some(color)) = &params.color
            && !WORKSPACE_COLORS.contains(&color.as_str())
        {
            let message = format!(
                "unknown color {color:?}; use one of {}",
                WORKSPACE_COLORS.join(", ")
            );
            return Outcome::error(ErrorCode::InvalidRequest, message);
        }
        let updated = self.store().update_project(
            params.project_id,
            ProjectChanges {
                name: params.name.as_deref(),
                default_agent: params.default_agent.as_ref().map(Option::as_deref),
                default_shell: params.default_shell.as_ref().map(Option::as_deref),
                run_commands: run_commands.as_deref(),
                run_autostart: params.run_autostart,
                color: params.color.as_ref().map(Option::as_deref),
                pinned: params.pinned,
                jira_keys: jira_keys.as_deref(),
                position: params.position,
            },
        );
        if let Ok(project) = &updated {
            let _ = self.hub.events.send(Event::ProjectUpdated(project.clone()));
        }
        store_outcome(updated)
    }

    /// `id` must name a profile of `kind`: `default_agent` and task agents an agent,
    /// `default_shell` a shell.
    fn check_profile_kind(&self, id: &str, kind: mkrew_core::ProfileKind) -> Result<(), Outcome> {
        if self.load_profile(id)?.kind == kind {
            return Ok(());
        }
        let message = match kind {
            mkrew_core::ProfileKind::Agent => format!("{id} is a shell profile, not an agent"),
            mkrew_core::ProfileKind::Shell => format!("{id} is an agent profile, not a shell"),
        };
        Err(Outcome::error(ErrorCode::InvalidRequest, message))
    }

    fn task_create(&self, params: TaskCreateParams) -> Outcome {
        if params.title.trim().is_empty() {
            return Outcome::error(ErrorCode::InvalidRequest, "task title is empty");
        }
        if let Some(id) = &params.agent_profile
            && let Err(outcome) = self.check_profile_kind(id, mkrew_core::ProfileKind::Agent)
        {
            return outcome;
        }
        let task = self.store().create_task(
            params.project_id,
            &params.title,
            &params.prompt,
            params.agent_profile.as_deref(),
            params.position,
            params.worktree,
        );
        self.task_updated(task)
    }

    fn task_update(&self, params: TaskUpdateParams) -> Outcome {
        if params.title.as_deref().is_some_and(|t| t.trim().is_empty()) {
            return Outcome::error(ErrorCode::InvalidRequest, "task title is empty");
        }
        if let Some(Some(id)) = &params.agent_profile
            && let Err(outcome) = self.check_profile_kind(id, mkrew_core::ProfileKind::Agent)
        {
            return outcome;
        }
        let task = {
            // One lock for check and update.
            let store = self.store();
            match store.get_task(params.task_id) {
                Ok(task) if params.worktree == Some(false) && task.worktree_path.is_some() => {
                    let message = "the task has a worktree; remove it before turning it off";
                    return Outcome::error(ErrorCode::InvalidState, message);
                }
                Ok(_) => store.update_task(
                    params.task_id,
                    params.title.as_deref(),
                    params.prompt.as_deref(),
                    params.agent_profile.as_ref().map(Option::as_deref),
                    params.worktree,
                ),
                Err(e) => Err(e),
            }
        };
        self.task_updated(task)
    }

    /// Deletes the task (refused while it has a live session or a worktree, SPEC §20E.1) and
    /// announces `task.deleted`.
    fn task_delete(&self, task_id: Ulid) -> Outcome {
        let fixes = self.store().is_security_fix(task_id).unwrap_or(false);
        let deleted = {
            // One lock for check and delete.
            let store = self.store();
            match store.get_task(task_id) {
                Ok(task) if task.worktree_path.is_some() => {
                    let message = "the task has a worktree; remove it before deleting the task";
                    return Outcome::error(ErrorCode::InvalidState, message);
                }
                Ok(_) => store.delete_task(task_id),
                Err(e) => Err(e),
            }
        };
        match deleted {
            Ok(task) => {
                let event = TaskDeletedEvent {
                    task_id,
                    project_id: task.project_id,
                };
                let _ = self.hub.events.send(Event::TaskDeleted(event));
                if fixes {
                    self.security_changed(task.project_id);
                }
                ok(&())
            }
            Err(e) => store_outcome::<()>(Err(e)),
        }
    }

    /// Replies with the task and announces it as `task.updated`.
    fn task_updated(&self, task: Result<Task, StoreError>) -> Outcome {
        if let Ok(task) = &task {
            let _ = self.hub.events.send(Event::TaskUpdated(task.clone()));
        }
        store_outcome(task)
    }

    /// Replies with the tab and announces it as `tab.updated`.
    fn tab_updated(&self, tab: Result<TerminalTab, StoreError>) -> Outcome {
        if let Ok(tab) = &tab {
            let _ = self.hub.events.send(Event::TabUpdated(tab.clone()));
        }
        store_outcome(tab)
    }

    /// Killing an already exited session succeeds (idempotent).
    fn session_kill(&self, params: SessionKillParams) -> Outcome {
        let command = Command::Kill {
            force: params.force,
        };
        if self.hub.command(params.session_id, command) {
            return ok(&());
        }
        let known = self
            .store()
            .list_sessions(None)
            .map(|all| all.iter().any(|s| s.id == params.session_id));
        match known {
            Ok(true) => ok(&()),
            Ok(false) => {
                let message = format!("session {} not found", params.session_id);
                Outcome::error(ErrorCode::NotFound, message)
            }
            Err(e) => store_outcome::<()>(Err(e)),
        }
    }

    /// `session.remove` (ADR 0019): hidden from `session.list` for good; a live session is
    /// asked to stop (its exit still goes out as `session.exited`).
    fn session_remove(&self, session_id: Ulid) -> Outcome {
        let hidden = self.store().hide_session(session_id);
        if hidden.is_ok() {
            self.hub.command(session_id, Command::Kill { force: false });
            self.hub.forget_tsp(session_id);
        }
        store_outcome(hidden)
    }

    /// `tab.close` (ADR 0041): deletes the tab and removes (`session.remove`) every session
    /// with a pane in it, so none of them lingers in the sidebar.
    fn tab_close(&self, tab_id: Ulid) -> Outcome {
        let closed = {
            let store = self.store();
            store
                .get_tab(tab_id)
                .and_then(|tab| store.close_tab(tab_id).map(|()| tab))
        };
        let tab = match closed {
            Ok(tab) => tab,
            Err(e) => return store_outcome::<()>(Err(e)),
        };
        for session_id in crate::tabs::layout_sessions(&tab.layout) {
            if let Outcome::Error(error) = self.session_remove(session_id) {
                tracing::warn!(%session_id, "session of a closed tab not removed: {error:?}");
            }
        }
        ok(&())
    }

    /// `session.rename` (ADR 0031): a live session through its task, an exited one in the
    /// store. Run sessions are named by their command (`run:<name>`, ADR 0018), so they and
    /// `run:` titles are refused.
    async fn session_rename(&self, params: SessionRenameParams) -> Outcome {
        use mkrew_core::run::{SESSION_PREFIX, command_name};
        let title = params
            .title
            .as_deref()
            .map(str::trim)
            .filter(|title| !title.is_empty())
            .map(str::to_owned);
        if title
            .as_deref()
            .is_some_and(|t| t.starts_with(SESSION_PREFIX))
        {
            let message = format!("a pane title cannot start with {SESSION_PREFIX:?}");
            return Outcome::error(ErrorCode::InvalidRequest, message);
        }
        let found = self.store().get_session(params.session_id);
        let session = match found {
            Ok(session) => session,
            Err(e) => return store_outcome::<()>(Err(e)),
        };
        if command_name(&session).is_some() {
            let message = "a run session is named by its command";
            return Outcome::error(ErrorCode::InvalidState, message);
        }
        let for_actor = title.clone();
        self.edit_session(
            session.id,
            move |reply| Command::Rename {
                title: for_actor,
                reply,
            },
            move |session| session.title = title,
        )
        .await
    }

    /// `session.set_color` (ADR 0037): `null` clears; any other value must be a palette
    /// name. Run sessions may be colored.
    async fn session_set_color(&self, params: SessionSetColorParams) -> Outcome {
        if let Some(color) = &params.color
            && !WORKSPACE_COLORS.contains(&color.as_str())
        {
            let message = format!(
                "unknown color {color:?}; use one of {}",
                WORKSPACE_COLORS.join(", ")
            );
            return Outcome::error(ErrorCode::InvalidRequest, message);
        }
        let for_actor = params.color.clone();
        let color = params.color;
        self.edit_session(
            params.session_id,
            move |reply| Command::SetColor {
                color: for_actor,
                reply,
            },
            move |session| session.color = color,
        )
        .await
    }

    /// `session.pin`: through the session's task while it lives (it owns the row, ADR 0031),
    /// in the store once it exited. Run sessions can be pinned too.
    async fn session_pin(&self, params: SessionPinParams) -> Outcome {
        let pinned = params.pinned;
        self.edit_session(
            params.session_id,
            move |reply| Command::Pin { pinned, reply },
            move |session| session.pinned = pinned,
        )
        .await
    }

    /// `session.move`: like `session.pin` (live through its task, exited in the store).
    async fn session_move(&self, params: SessionMoveParams) -> Outcome {
        let position = params.position;
        if !position.is_finite() {
            return Outcome::error(
                ErrorCode::InvalidRequest,
                "position must be a finite number",
            );
        }
        self.edit_session(
            params.session_id,
            move |reply| Command::Move { position, reply },
            move |session| session.position = position,
        )
        .await
    }

    /// `session.link_plan` (ADR 0039): a live session's task stores the link and starts or
    /// stops the file watch; the file is checked first, so a bad path changes nothing.
    async fn session_link_plan(&self, params: SessionLinkPlanParams) -> Outcome {
        let Some(sender) = self.hub.sender(params.session_id) else {
            return self.not_live(params.session_id);
        };
        let found = self.store().get_session(params.session_id);
        let project_id = match found {
            Ok(session) => session.project_id,
            Err(e) => return store_outcome::<()>(Err(e)),
        };
        let found = self.store().get_project(project_id);
        let root = match found {
            Ok(project) => PathBuf::from(project.path),
            Err(e) => return store_outcome::<()>(Err(e)),
        };
        let (plan_path, file) = match params.path.as_deref() {
            None => (None, None),
            Some(picked) => match plan::locate(&root, picked) {
                Ok((stored, file)) => (Some(stored), Some(file)),
                Err(message) => return Outcome::error(ErrorCode::InvalidRequest, message),
            },
        };
        let (reply, linked) = oneshot::channel();
        let command = Command::LinkPlan {
            plan_path,
            file,
            reply,
        };
        if sender.send(command).await.is_ok()
            && let Ok(session) = linked.await
        {
            return ok(&session);
        }
        // Exited while the request was on its way.
        self.not_live(params.session_id)
    }

    /// Edits a session's row: a live session through its task (`command` builds the message;
    /// the task owns the row and saves it on every state change, so a store-only edit would be
    /// undone), an exited one in the store (`stored` applies the edit). Replies with the edited
    /// session, announced as `session.updated`.
    async fn edit_session(
        &self,
        session_id: Ulid,
        command: impl FnOnce(oneshot::Sender<Session>) -> Command,
        stored: impl FnOnce(&mut Session),
    ) -> Outcome {
        if let Some(sender) = self.hub.sender(session_id) {
            let (reply, edited) = oneshot::channel();
            if sender.send(command(reply)).await.is_ok()
                && let Ok(edited) = edited.await
            {
                return ok(&edited);
            }
        }
        // Not live (any more): re-read, its task may have saved the exit meanwhile.
        let found = self.store().get_session(session_id);
        let mut session = match found {
            Ok(session) => session,
            Err(e) => return store_outcome::<()>(Err(e)),
        };
        if session.state != SessionState::Exited {
            // Between leaving `live` and its final save: that save would undo this edit.
            let message = format!("session {} is exiting; try again", session.id);
            return Outcome::error(ErrorCode::InvalidState, message);
        }
        stored(&mut session);
        let saved = self.store().update_session(&session);
        if let Err(e) = saved {
            return store_outcome::<()>(Err(e));
        }
        session.terminal_title = self.hub.terminal_title(session.id);
        session.tsp = self.hub.tsp_state(session.id);
        let _ = self
            .hub
            .events
            .send(Event::SessionUpdated(Box::new(session.clone())));
        ok(&session)
    }

    /// `session.ports`: the ports of the project's live run sessions that printed some.
    fn session_ports(&self, project_id: Ulid) -> Outcome {
        let sessions = match self.store().list_sessions(Some(project_id)) {
            Ok(sessions) => sessions,
            Err(e) => return store_outcome::<()>(Err(e)),
        };
        let ports: Vec<SessionPortsEvent> = sessions
            .iter()
            .filter_map(|s| {
                Some(SessionPortsEvent {
                    session_id: s.id,
                    ports: self.hub.session_ports(s.id)?,
                })
            })
            .collect();
        ok(&ports)
    }

    /// Replies with the screen snapshot; the flusher is started once the reply is queued.
    async fn session_attach(&self, conn: &mut Conn, session_id: Ulid) -> Outcome {
        let Some(session) = self.hub.sender(session_id) else {
            return self.not_live(session_id);
        };
        let attachment = Arc::new(Attachment::default());
        let (reply, result) = oneshot::channel();
        let command = Command::Attach {
            attachment: Arc::clone(&attachment),
            reply,
        };
        if session.send(command).await.is_err() {
            return self.not_live(session_id);
        }
        // Dropped unanswered when the session exits first.
        let Ok(result) = result.await else {
            return self.not_live(session_id);
        };
        conn.new_attachment = Some(NewAttachment {
            session_id,
            attachment,
            session,
        });
        ok(&result)
    }

    /// Asks the session task for its last screen lines; never attaches.
    async fn session_read(&self, params: SessionReadParams) -> Outcome {
        let Some(session) = self.hub.sender(params.session_id) else {
            return self.not_live(params.session_id);
        };
        let (reply, result) = oneshot::channel();
        let command = Command::Read {
            lines: usize::from(params.lines),
            reply,
        };
        if session.send(command).await.is_err() {
            return self.not_live(params.session_id);
        }
        // Dropped unanswered when the session exits first.
        match result.await {
            Ok(result) => ok(&result),
            Err(_) => self.not_live(params.session_id),
        }
    }

    /// Queues the text under a new `send_id`; replies once the session task decided whether it
    /// waits (SPEC §20B.2).
    async fn session_send(&self, params: SessionSendParams) -> Outcome {
        let Some(session) = self.hub.sender(params.session_id) else {
            return self.not_live(params.session_id);
        };
        let mut text = params.text;
        if params.submit {
            text.push('\r');
        }
        let send_id = Ulid::new();
        let (reply, queued) = oneshot::channel();
        let command = Command::Send {
            id: send_id,
            text,
            reply: Some(reply),
        };
        if session.send(command).await.is_err() {
            return self.not_live(params.session_id);
        }
        // Dropped unanswered when the session exits first.
        match queued.await {
            Ok(queued) => ok(&SessionSendResult { send_id, queued }),
            Err(_) => self.not_live(params.session_id),
        }
    }

    async fn session_unqueue(&self, params: SessionUnqueueParams) -> Outcome {
        let Some(session) = self.hub.sender(params.session_id) else {
            return self.not_live(params.session_id);
        };
        let (reply, removed) = oneshot::channel();
        let command = Command::Unqueue {
            id: params.send_id,
            reply,
        };
        if session.send(command).await.is_err() {
            return self.not_live(params.session_id);
        }
        match removed.await {
            Ok(true) => ok(&()),
            Ok(false) => {
                let message = format!("send {} is not queued (already written?)", params.send_id);
                Outcome::error(ErrorCode::NotFound, message)
            }
            Err(_) => self.not_live(params.session_id),
        }
    }

    /// Delivers `command` to a live session, waiting for room in its queue.
    async fn session_command(&self, session_id: Ulid, command: Command) -> Outcome {
        match self.hub.sender(session_id) {
            Some(session) if session.send(command).await.is_ok() => ok(&()),
            _ => self.not_live(session_id),
        }
    }

    /// Hands a hook report to its session. Only a live session may report (SPEC §15): an
    /// exited or unknown id is rejected like any other session request.
    async fn hook_report(&self, report: HookReportParams) -> Outcome {
        let Some(agent) = HookAgent::parse(&report.agent) else {
            let message = format!("unknown hook agent {:?}", report.agent);
            return Outcome::error(ErrorCode::InvalidRequest, message);
        };
        let session_id = report.mkrew_session_id;
        let (reply, handled) = oneshot::channel();
        let outcome = self
            .session_command(
                session_id,
                Command::Hook {
                    agent,
                    report,
                    reply,
                },
            )
            .await;
        // Dropped (never sent) once handled: after the start snapshot of a turn the hook
        // started, so the agent has not edited yet (SPEC §20C.1).
        let _ = handled.await;
        outcome
    }

    /// Queues `data` for the session's PTY writer thread. A child that does not read its
    /// input makes this wait (in this connection only), never the session task.
    async fn session_input(&self, session_id: Ulid, data: &[u8]) -> Outcome {
        let (Some(input), Some(session)) =
            (self.hub.input(session_id), self.hub.sender(session_id))
        else {
            return self.not_live(session_id);
        };
        let input = input.lock().await;
        for chunk in data.chunks(INPUT_CHUNK_BYTES) {
            // Linux (likely macOS too) never wakes a PTY write blocked on a child that exited
            // without reading, so the writer never takes the rest: the session's end (its
            // command channel closing) releases this request instead.
            tokio::select! {
                sent = input.send(chunk.to_vec()) => if sent.is_err() {
                    return self.not_live(session_id);
                },
                () = session.closed() => return self.not_live(session_id),
            }
        }
        ok(&())
    }

    /// Answers once the session is in one of `until` or has exited (nothing changes after
    /// that). Blocks this connection's later requests meanwhile, like any request.
    async fn session_wait(&self, params: SessionWaitParams) -> Outcome {
        if params.until.is_empty() {
            return Outcome::error(ErrorCode::InvalidRequest, "until must name a state");
        }
        let id = params.session_id;
        // Subscribed before reading the state, so no change in between is missed.
        let mut events = self.hub.events.subscribe();
        let wait = async {
            loop {
                let session = match self.store().list_sessions(None) {
                    Ok(all) => all.into_iter().find(|s| s.id == id),
                    Err(e) => return store_outcome::<()>(Err(e)),
                };
                let Some(session) = session else {
                    return Outcome::error(ErrorCode::NotFound, format!("session {id} not found"));
                };
                if params.until.contains(&session.state) || session.state == SessionState::Exited {
                    return ok(&SessionWaitResult {
                        state: session.state,
                        exit_code: session.exit_code,
                    });
                }
                // The session task saves the state before announcing it: re-read on change.
                loop {
                    match events.recv().await {
                        Ok(Event::SessionState(e)) if e.session_id == id => break,
                        Ok(_) => {}
                        Err(broadcast::error::RecvError::Lagged(_)) => break,
                        Err(broadcast::error::RecvError::Closed) => {
                            return Outcome::error(ErrorCode::Internal, "daemon is stopping");
                        }
                    }
                }
            }
        };
        let Some(timeout_ms) = params.timeout_ms else {
            return wait.await;
        };
        let limit = std::time::Duration::from_millis(timeout_ms);
        tokio::time::timeout(limit, wait).await.unwrap_or_else(|_| {
            let message = format!("session {id} did not reach the state within {timeout_ms} ms");
            Outcome::error(ErrorCode::Timeout, message)
        })
    }

    /// Error for a session that is not running: exited (`invalid_state`) or unknown.
    fn not_live(&self, session_id: Ulid) -> Outcome {
        let known = self
            .store()
            .list_sessions(None)
            .map(|all| all.iter().any(|s| s.id == session_id));
        match known {
            Ok(true) => {
                let message = format!("session {session_id} has exited");
                Outcome::error(ErrorCode::InvalidState, message)
            }
            Ok(false) => {
                let message = format!("session {session_id} not found");
                Outcome::error(ErrorCode::NotFound, message)
            }
            Err(e) => store_outcome::<()>(Err(e)),
        }
    }

    fn agent_profiles(&self) -> AgentProfilesResult {
        let set = mkrew_core::load_dir(&self.paths.agents_dir());
        let profiles = set
            .profiles
            .into_iter()
            .map(|p| {
                // What a spawn would run (the OS shell for a shell without `command`).
                let program = crate::launch::program(&p);
                AgentProfileInfo {
                    installed: mkrew_core::lookup::find(std::ffi::OsStr::new(&program)).is_some(),
                    ask: p.ask_command(false).is_some(),
                    ask_web: p.ask_command(true).is_some(),
                    kind: session_kind(p.kind),
                    icon: p.icon.or_else(|| crate::sample_icon(&p.id)),
                    id: p.id,
                    name: p.name,
                    command: p.command,
                }
            })
            .collect();
        let errors = set
            .errors
            .into_iter()
            .map(|e| ProfileErrorInfo {
                file: e.file.display().to_string(),
                line: e.line,
                column: e.column,
                message: e.message,
            })
            .collect();
        AgentProfilesResult { profiles, errors }
    }

    fn project_add(&self, params: ProjectAddParams) -> Outcome {
        let added = self
            .store()
            .add_project(std::path::Path::new(&params.path), params.name.as_deref());
        if let Ok(project) = &added {
            tracing::info!(id = %project.id, path = %project.path, "project added");
            let _ = self.hub.events.send(Event::ProjectUpdated(project.clone()));
        }
        store_outcome(added)
    }

    fn store(&self) -> std::sync::MutexGuard<'_, Store> {
        self.hub.store()
    }
}

/// Frames queued for one client's writer task.
const OUTBOX_FRAMES: usize = 256;

/// One encoded frame for a connection's writer task.
pub struct Outgoing {
    pub bytes: Vec<u8>,
    /// Dropped once the frame is written, so an output flusher can wait for it.
    pub written: Option<oneshot::Sender<()>>,
}

impl From<Vec<u8>> for Outgoing {
    fn from(bytes: Vec<u8>) -> Self {
        Self {
            bytes,
            written: None,
        }
    }
}

/// How a prompt reaches a new agent by its profile's `prompt_mode` (SPEC §6): an extra
/// argument, or text typed once the agent is ready (returned). An empty prompt starts the agent
/// without one, whatever the mode.
fn deliver_prompt(profile: &mut mkrew_core::AgentProfile, prompt: &str) -> Option<String> {
    if prompt.is_empty() {
        return None;
    }
    match profile.prompt_mode {
        PromptMode::Arg => {
            profile.args.push(prompt.to_owned());
            None
        }
        PromptMode::Type => Some(format!("{prompt}\r")),
        PromptMode::None => None,
    }
}

/// What [`Daemon::start_session`] starts.
struct Start {
    project: Project,
    profile: mkrew_core::AgentProfile,
    task_id: Option<Ulid>,
    title: Option<String>,
    /// The pane's color, kept by a resume (ADR 0037).
    color: Option<String>,
    /// A resumed session keeps the pin of the one it replaces.
    pinned: bool,
    /// Likewise its sidebar position.
    position: f64,
    cols: u16,
    rows: u16,
    typed: Option<String>,
    /// Known up front only for a resumed conversation.
    native_session_id: Option<String>,
    /// The `cwd`; `None` = the project folder.
    dir: Option<PathBuf>,
    banner: Option<String>,
    /// Extra environment for the session (run commands).
    env: Vec<(String, String)>,
    /// The plan of the session being resumed (SPEC §8); `None` for a new one.
    plan_path: Option<String>,
}

/// The folder a task's agent works in (blocking): the project folder, or the project's folder
/// inside the task's `worktree` (SPEC §20E.1), which must still exist.
fn task_dir(
    git: &dyn GitBackend,
    project_dir: &Path,
    worktree: Option<&Path>,
) -> io::Result<PathBuf> {
    let Some(root) = worktree else {
        return Ok(project_dir.to_path_buf());
    };
    if !root.is_dir() {
        let message = format!("worktree {} is missing", root.display());
        return Err(io::Error::new(io::ErrorKind::NotFound, message));
    }
    worktree::project_dir(git, project_dir, root)?.ok_or_else(|| {
        io::Error::other(format!(
            "{} is not in a git repository",
            project_dir.display()
        ))
    })
}

/// Per-connection state kept by the read loop.
#[derive(Default)]
struct Conn {
    greeted: bool,
    /// Sessions this client is attached to; dropping an entry detaches it.
    attachments: HashMap<Ulid, Attached>,
    /// Set by `session.attach`; its flusher starts after the reply is queued.
    new_attachment: Option<NewAttachment>,
    /// Number of the latest `fs.search` read on this connection: a newer one makes the walks
    /// of older ones stop before they open their next file.
    search_generation: Arc<AtomicU64>,
    /// The PR this client has on screen, from its first `forge.viewing` on.
    viewing: Option<crate::forge::Viewing>,
}

impl Drop for Conn {
    /// A closed connection stops the search it left running.
    fn drop(&mut self) {
        self.search_generation.fetch_add(1, Ordering::SeqCst);
    }
}

struct NewAttachment {
    session_id: Ulid,
    attachment: Arc<Attachment>,
    session: mpsc::Sender<Command>,
}

struct Attached {
    attachment: Arc<Attachment>,
    _flusher: AbortOnDrop,
}

impl Drop for Attached {
    fn drop(&mut self) {
        self.attachment.close();
    }
}

/// Pushes every event to one client until it disconnects.
async fn forward(mut events: broadcast::Receiver<Event>, out: mpsc::Sender<Outgoing>) {
    loop {
        match events.recv().await {
            Ok(event) => match encode(&Frame::Message(Message::Event(event))) {
                Ok(bytes) => {
                    if out.send(bytes.into()).await.is_err() {
                        return;
                    }
                }
                Err(e) => tracing::error!("encode event: {e}"),
            },
            Err(broadcast::error::RecvError::Lagged(missed)) => {
                tracing::warn!(missed, "client too slow; events dropped");
            }
            Err(broadcast::error::RecvError::Closed) => return,
        }
    }
}

/// Stops the event forwarder when the connection ends.
struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

fn ok<T: Serialize>(result: &T) -> Outcome {
    Outcome::ok(result)
        .unwrap_or_else(|e| Outcome::error(ErrorCode::Internal, format!("encode result: {e}")))
}

fn store_outcome<T: Serialize>(result: Result<T, StoreError>) -> Outcome {
    match result {
        Ok(value) => ok(&value),
        Err(e) => {
            let code = match e {
                StoreError::DuplicateProject(_) | StoreError::DuplicateDbName(_) => {
                    ErrorCode::AlreadyExists
                }
                StoreError::Path { .. }
                | StoreError::NotADirectory(_)
                | StoreError::TabPlace(_) => ErrorCode::InvalidRequest,
                StoreError::SessionNotFound(_)
                | StoreError::ProjectNotFound(_)
                | StoreError::TabNotFound(_)
                | StoreError::TaskNotFound(_)
                | StoreError::CommentNotFound(_)
                | StoreError::DbConnectionNotFound(_)
                | StoreError::ScheduleNotFound(_)
                | StoreError::MeetingNotFound(_)
                | StoreError::ForgeAccountNotFound(_)
                | StoreError::PrDraftNotFound(_)
                | StoreError::FindingNotFound(_)
                | StoreError::TurnNotFound { .. } => ErrorCode::NotFound,
                StoreError::TaskHasLiveSession(_)
                | StoreError::MeetingLive(_)
                | StoreError::PrReviewLocked => ErrorCode::InvalidState,
                _ => {
                    tracing::error!("store error: {e}");
                    ErrorCode::Internal
                }
            };
            Outcome::error(code, e.to_string())
        }
    }
}

fn session_kind(kind: mkrew_core::ProfileKind) -> SessionKind {
    match kind {
        mkrew_core::ProfileKind::Agent => SessionKind::Agent,
        mkrew_core::ProfileKind::Shell => SessionKind::Shell,
    }
}

/// The wire method name, taken from the serialized request.
fn method_name(request: &Request) -> String {
    serde_json::to_value(request)
        .ok()
        .and_then(|v| v.get("method")?.as_str().map(str::to_owned))
        .unwrap_or_else(|| "this method".into())
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or(0)
}
