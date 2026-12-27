//! Mkrew daemon (SPEC §8): single instance per data dir, serves the local socket.
//!
//! The binary is a thin wrapper around [`run`]; the library also exposes [`ipc::name`] so
//! clients and tests resolve the endpoint exactly like the daemon does.

mod agent_review;
mod attach;
mod attachment;
mod awake;
mod backup;
pub mod conpty;
pub mod db;
mod docs;
mod e2e;
mod emulator;
mod file_ops;
mod files;
mod forge;
mod git;
mod git_view;
pub mod ipc;
mod launch;
mod limits;
pub mod lock;
mod meeting;
mod notify;
mod omp_recap;
mod plan;
mod ports;
mod retention;
mod scan;
mod search;
pub mod security;
mod server;
mod session;
mod session_log;
mod settings;
mod snapshot;
pub mod spawn;
mod tabs;
mod turns;
mod undo;
mod usage;
mod watch;
mod web;
#[cfg(windows)]
mod wintoast;
mod worktree;

use anyhow::Context;
use mkrew_core::Paths;
use mkrew_store::Store;

pub use lock::{InstanceLock, LockError};
pub use notify::{Alert, Clicked, ENV_NOTIFY, Notice, Notifier, Throttle, decide, from_env};
pub use spawn::ENV_MK_EXE;
pub use usage::transcript_path;

/// How long a stop waits for blocking work that is still running.
const SHUTDOWN_LIMIT: std::time::Duration = std::time::Duration::from_secs(3);

/// Process exit code when another daemon already owns the data dir.
pub const EXIT_ALREADY_RUNNING: u8 = 2;

/// Startup (SPEC §8): lock → migrations → stale sessions → IPC endpoint → serve. Stale
/// sessions are marked before the endpoint opens so no client ever sees them as live.
/// Returns after `daemon.stop` (or Ctrl+C); the lock is released on return.
pub fn run(paths: &Paths) -> Result<(), RunError> {
    std::fs::create_dir_all(&paths.data_dir)
        .with_context(|| format!("create {}", paths.data_dir.display()))
        .map_err(RunError::Other)?;
    let _lock = InstanceLock::acquire(&paths.lock_file())?;
    tracing::info!(pid = std::process::id(), data_dir = %paths.data_dir.display(), "daemon starting");
    conpty::log_once();
    serve(paths).map_err(RunError::Other)
}

fn serve(paths: &Paths) -> anyhow::Result<()> {
    std::fs::create_dir_all(paths.sessions_dir())
        .with_context(|| format!("create {}", paths.sessions_dir().display()))?;
    let store = Store::open(&paths.db_file())
        .with_context(|| format!("open {}", paths.db_file().display()))?;
    let stale = store
        .mark_stale_sessions_exited()
        .context("mark stale sessions")?;
    if stale > 0 {
        tracing::info!(stale, "marked sessions from a previous run as exited");
    }
    let interrupted = store
        .interrupt_live_meetings()
        .context("mark interrupted meetings")?;
    if interrupted > 0 {
        tracing::info!(interrupted, "a meeting was live when the daemon stopped");
    }
    let unknown = store
        .interrupted_sends()
        .context("mark interrupted reviews")?;
    if unknown > 0 {
        tracing::info!(unknown, "a review was being sent when the daemon stopped");
    }
    // Retention before anyone connects, then reclaim what it freed (ADR 0060).
    match retention::run(&store, &paths.sessions_dir(), server::now_ms()) {
        Ok(purged) => tracing::info!(?purged, "retention at startup"),
        Err(e) => tracing::warn!("retention at startup failed: {e}"),
    }
    match store.vacuum_if_sparse() {
        Ok(true) => tracing::info!("database compacted"),
        Ok(false) => {}
        Err(e) => tracing::warn!("database not compacted: {e}"),
    }
    seed_profiles(&paths.agents_dir())?;

    let runtime = tokio::runtime::Runtime::new().context("start tokio runtime")?;
    let served = runtime.block_on(async {
        let listener =
            ipc::listen(&paths.socket).with_context(|| format!("listen on {}", paths.socket))?;
        tracing::info!(socket = %paths.socket, "listening");
        server::Daemon::new(store, paths.clone())
            .serve(listener, notify::from_env())
            .await;
        anyhow::Ok(())
    });
    // A host request, `gh` or `git fetch` still on a blocking thread must not hold up a stop:
    // the writes of the user are waited for in `serve`, and the rest is safe to cut.
    runtime.shutdown_timeout(SHUTDOWN_LIMIT);
    served?;
    tracing::info!("daemon stopped");
    Ok(())
}

/// The repo's sample profiles (SPEC §6), copied into the config dir when absent.
const SAMPLE_PROFILES: &[(&str, &str)] = &[
    ("bash.toml", include_str!("../../../agents/bash.toml")),
    ("claude.toml", include_str!("../../../agents/claude.toml")),
    ("cmd.toml", include_str!("../../../agents/cmd.toml")),
    ("codex.toml", include_str!("../../../agents/codex.toml")),
    ("copilot.toml", include_str!("../../../agents/copilot.toml")),
    ("fake.toml", include_str!("../../../agents/fake.toml")),
    (
        "git-bash.toml",
        include_str!("../../../agents/git-bash.toml"),
    ),
    ("omp.toml", include_str!("../../../agents/omp.toml")),
    (
        "powershell.toml",
        include_str!("../../../agents/powershell.toml"),
    ),
    ("pwsh.toml", include_str!("../../../agents/pwsh.toml")),
    ("shell.toml", include_str!("../../../agents/shell.toml")),
];

/// Writes each sample profile that does not exist yet; never overwrites user edits.
fn seed_profiles(dir: &std::path::Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(dir).with_context(|| format!("create {}", dir.display()))?;
    for (file, contents) in SAMPLE_PROFILES {
        let path = dir.join(file);
        if !path.exists() {
            std::fs::write(&path, contents).with_context(|| format!("write {}", path.display()))?;
        }
    }
    Ok(())
}

/// The shipped sample's `icon` for profile `id` (ADR 0025): profile files copied before the key
/// existed are never overwritten, so they borrow it. Data from the TOML samples, not per-agent
/// code (§2.1).
pub(crate) fn sample_icon(id: &str) -> Option<String> {
    let (file, src) = SAMPLE_PROFILES
        .iter()
        .find(|(file, _)| file.strip_suffix(".toml") == Some(id))?;
    mkrew_core::parse_profile(id, std::path::Path::new(file), src)
        .ok()?
        .icon
}

#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error(transparent)]
    Lock(#[from] LockError),
    #[error(transparent)]
    Other(anyhow::Error),
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sample_icon_comes_from_the_shipped_profile_of_the_same_id() {
        assert_eq!(sample_icon("claude").as_deref(), Some("✻"));
        assert_eq!(sample_icon("omp").as_deref(), Some("π"));
        // A user's own profile id has no shipped sample: the UI shows its first letter.
        assert_eq!(sample_icon("mybot"), None);
    }
}
