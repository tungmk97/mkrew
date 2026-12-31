//! The requests that can take long (git, transcripts, folder walks, the port scan) run beside
//! the connection's read loop, so typing and `session.read` never wait for them.
//!
//! Git writes of one connection keep their order through its [`GitOrder`]; `git.fetch` and
//! `git.push` wait for the earlier ones and hold no later one back over the network. Git reads
//! do not wait for writes (except `git.viewed`), but only [`GIT_READS`] of one connection run
//! at a time. Whatever a later request can end (a watch) is done on the read loop, before the
//! job is returned.

use std::sync::{Arc, Mutex, PoisonError};

use mkrew_protocol::{ErrorCode, Outcome, Request};
use tokio::sync::{Semaphore, oneshot};

use super::Daemon;
use super::db::Job;

/// How many git reads of one connection run at a time: a summary asks `git.status` of every
/// child repository at once, and each runs several git processes.
const GIT_READS: usize = 4;

/// One connection's git requests: the line of its writes, where each place waits for the one
/// before it, and the free places of its reads.
pub(super) struct GitOrder {
    last_write: Mutex<Option<oneshot::Receiver<()>>>,
    reads: Arc<Semaphore>,
}

impl Default for GitOrder {
    fn default() -> Self {
        Self {
            last_write: Mutex::default(),
            reads: Arc::new(Semaphore::new(GIT_READS)),
        }
    }
}

impl GitOrder {
    /// `job` once one of the [`GIT_READS`] places is free; it waits in the job, not on the loop.
    fn read(&self, job: Job) -> Job {
        let reads = Arc::clone(&self.reads);
        Box::pin(async move {
            // Held to the end of the job. Never closed, so never an error.
            let _place = reads.acquire_owned().await;
            job.await
        })
    }

    /// Waits until the git writes sent so far are over (a push: until it has read its
    /// branch). On the read loop, for a request that changes the working copy itself: no
    /// later write is taken while it runs.
    pub(super) async fn settle(&self) {
        drop(self.place().await);
    }

    /// Takes the next place now. The future resolves once every earlier place is given up;
    /// what it returns holds this place until dropped.
    fn place(&self) -> impl Future<Output = oneshot::Sender<()>> + Send + 'static {
        let (done, next) = oneshot::channel();
        // Nothing can panic while the lock is held.
        let before = (self.last_write.lock())
            .unwrap_or_else(PoisonError::into_inner)
            .replace(next);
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
            Request::GitStatus(p) => order.read(self.git_status(p).await),
            Request::FsFind(p) => self.fs_find(p).await,
            Request::DocList(p) => self.doc_list(p),
            Request::GitRepos(p) => order.read(self.job(|d| async move { d.git_repos(p).await })),
            Request::GitDiff(p) => order.read(self.job(|d| async move { d.git_diff(p).await })),
            // After the marks set before it: it takes its turn in the write line, then a read
            // place (never the other way round: a later one could hold every place).
            Request::GitViewed(p) => {
                let read = order.read(self.job(|d| async move { d.git_viewed(p).await }));
                self.git_in_line(order, |_, place| async move {
                    drop(place);
                    read.await
                })
            }
            Request::GitLog(p) => order.read(self.job(|d| async move { d.git_log(p).await })),
            Request::GitShow(p) => order.read(self.job(|d| async move { d.git_show(p).await })),
            Request::GitBranches(p) => {
                order.read(self.job(|d| async move { d.git_branches(p).await }))
            }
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
            Request::GitFetch(p) => self.git_in_line(order, |d, place| async move {
                d.git_remote(p, false, place).await
            }),
            Request::GitPush(p) => self.git_in_line(order, |d, place| async move {
                d.git_remote(p, true, place).await
            }),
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

    /// [`Daemon::job`] that starts after the connection's earlier git writes. It gets its
    /// place in their line: later writes wait until that is dropped.
    fn git_in_line<F>(
        self: &Arc<Self>,
        order: &GitOrder,
        work: impl FnOnce(Arc<Self>, oneshot::Sender<()>) -> F + Send + 'static,
    ) -> Job
    where
        F: Future<Output = Outcome> + Send + 'static,
    {
        let place = order.place();
        self.job(|daemon| async move { work(daemon, place.await).await })
    }

    /// [`Daemon::git_in_line`] that keeps its place to the end: a write of the repository.
    fn git_write<F>(
        self: &Arc<Self>,
        order: &GitOrder,
        work: impl FnOnce(Arc<Self>) -> F + Send + 'static,
    ) -> Job
    where
        F: Future<Output = Outcome> + Send + 'static,
    {
        self.git_in_line(order, |daemon, place| async move {
            let _place = place;
            work(daemon).await
        })
    }
}
