//! The requests that can take long (git, transcripts, folder walks, the port scan) run beside
//! the connection's read loop, so typing and `session.read` never wait for them.
//!
//! Git writes of one connection keep their order through its [`GitOrder`]; `git.fetch` and
//! `git.push` wait for the earlier ones but hold no later one back, and git reads do not wait at
//! all. Whatever a later request can end (a watch) is done on the read loop, before the job is
//! returned.

use std::sync::{Arc, Mutex, PoisonError};

use mkrew_protocol::{ErrorCode, Outcome, Request};
use tokio::sync::oneshot;

use super::Daemon;
use super::db::Job;

/// One connection's line of git writes: each place waits for the one before it.
#[derive(Default)]
pub(super) struct GitOrder(Mutex<Option<oneshot::Receiver<()>>>);

impl GitOrder {
    /// Takes the next place now. The future resolves once every earlier place is given up;
    /// what it returns holds this place until dropped.
    fn place(&self) -> impl Future<Output = oneshot::Sender<()>> + Send + 'static {
        let (done, next) = oneshot::channel();
        // Nothing can panic while the lock is held.
        let before = (self.0.lock().unwrap_or_else(PoisonError::into_inner)).replace(next);
        async move {
            if let Some(before) = before {
                // An error is the sender being dropped: the earlier write is over.
                let _ = before.await;
            }
            done
        }
    }
}

impl Daemon {
    /// The job for a request that can take long, else the request back.
    #[allow(clippy::result_large_err)]
    pub(super) async fn slow_job(
        self: &Arc<Self>,
        request: Request,
        order: &GitOrder,
    ) -> Result<Job, Request> {
        Ok(match request {
            // These three keep a folder watched, which `watch.release` can end: they do that
            // here, before their job.
            Request::GitStatus(p) => self.git_status(p).await,
            Request::FsFind(p) => self.fs_find(p).await,
            Request::DocList(p) => self.doc_list(p),
            Request::GitRepos(p) => self.job(|d| async move { d.git_repos(p).await }),
            Request::GitDiff(p) => self.job(|d| async move { d.git_diff(p).await }),
            Request::GitViewed(p) => self.job(|d| async move { d.git_viewed(p).await }),
            Request::GitLog(p) => self.job(|d| async move { d.git_log(p).await }),
            Request::GitShow(p) => self.job(|d| async move { d.git_show(p).await }),
            Request::GitBranches(p) => self.job(|d| async move { d.git_branches(p).await }),
            Request::GitSetViewed(p) => {
                self.git_write(order, |d| async move { d.git_set_viewed(p).await })
            }
            Request::GitStage(p) => {
                self.git_write(order, |d| async move { d.git_stage(p, false).await })
            }
            Request::GitUnstage(p) => {
                self.git_write(order, |d| async move { d.git_stage(p, true).await })
            }
            Request::GitDiscard(p) => {
                self.git_write(order, |d| async move { d.git_discard(p).await })
            }
            Request::GitCommit(p) => {
                self.git_write(order, |d| async move { d.git_commit(p).await })
            }
            Request::GitCheckout(p) => {
                self.git_write(order, |d| async move { d.git_checkout(p).await })
            }
            Request::GitFetch(p) => {
                self.git_remote_job(order, |d| async move { d.git_remote(p, false).await })
            }
            Request::GitPush(p) => {
                self.git_remote_job(order, |d| async move { d.git_remote(p, true).await })
            }
            Request::SessionTranscript(p) => {
                self.job(|d| async move { d.session_transcript(p).await })
            }
            Request::SessionLogTail(p) => self.job(|d| async move { d.session_log_tail(p).await }),
            Request::SessionFiles(p) => self.job(|d| async move {
                (tokio::task::spawn_blocking(move || d.session_files(p)).await).unwrap_or_else(
                    |e| Outcome::error(ErrorCode::Internal, format!("session.files failed: {e}")),
                )
            }),
            Request::SlashList(p) => self.job(|d| async move { d.slash_list(p).await }),
            Request::PortList => self.job(|d| async move { d.port_list().await }),
            other => return Err(other),
        })
    }

    fn job<F>(self: &Arc<Self>, work: impl FnOnce(Arc<Self>) -> F) -> Job
    where
        F: Future<Output = Outcome> + Send + 'static,
    {
        Box::pin(work(Arc::clone(self)))
    }

    /// [`Daemon::job`] that starts after the connection's earlier git writes and then leaves
    /// the line: a remote that hangs must not block a later stage or commit.
    fn git_remote_job<F>(
        self: &Arc<Self>,
        order: &GitOrder,
        work: impl FnOnce(Arc<Self>) -> F + Send + 'static,
    ) -> Job
    where
        F: Future<Output = Outcome> + Send + 'static,
    {
        let place = order.place();
        self.job(|daemon| async move {
            drop(place.await);
            work(daemon).await
        })
    }

    /// [`Daemon::job`] that runs after the connection's earlier git writes.
    fn git_write<F>(
        self: &Arc<Self>,
        order: &GitOrder,
        work: impl FnOnce(Arc<Self>) -> F + Send + 'static,
    ) -> Job
    where
        F: Future<Output = Outcome> + Send + 'static,
    {
        let place = order.place();
        self.job(|daemon| async move {
            let _place = place.await;
            work(daemon).await
        })
    }
}
