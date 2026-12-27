//! `mkrew-daemon` binary: logging setup around [`mkrew_daemon::run`].

use std::process::ExitCode;

use anyhow::Context;
use mkrew_core::Paths;
use mkrew_daemon::{EXIT_ALREADY_RUNNING, LockError, RunError};
use tracing_appender::rolling::{Builder, Rotation};
use tracing_subscriber::EnvFilter;

fn main() -> ExitCode {
    // Before any child starts and before tokio installs its Ctrl+C handler.
    #[cfg(windows)]
    let ctrl_c = enable_ctrl_c();
    let paths = match Paths::from_env() {
        Ok(paths) => paths,
        Err(e) => {
            eprintln!("mkrew-daemon: {e}");
            return ExitCode::FAILURE;
        }
    };
    let _log_guard = match init_logging(&paths) {
        Ok(guard) => guard,
        Err(e) => {
            eprintln!("mkrew-daemon: {e:#}");
            return ExitCode::FAILURE;
        }
    };
    #[cfg(windows)]
    if let Err(e) = ctrl_c {
        tracing::warn!("Ctrl+C stays off in sessions: {e}");
    }
    // macOS: the login shell's PATH (agents and shells get it), asked for while the daemon starts.
    mkrew_core::login_path::warm();
    match mkrew_daemon::run(&paths) {
        Ok(()) => ExitCode::SUCCESS,
        Err(RunError::Lock(e @ LockError::AlreadyRunning(_))) => {
            tracing::info!("{e}; exiting");
            eprintln!("mkrew-daemon: {e}");
            ExitCode::from(EXIT_ALREADY_RUNNING)
        }
        Err(e) => {
            tracing::error!("{e:#}");
            eprintln!("mkrew-daemon: {e:#}");
            ExitCode::FAILURE
        }
    }
}

/// Caps libraries that write secrets, after the user's own directives. At `trace` the WebSocket
/// library writes whole messages, which hold meeting text, and the handshake with the API key
/// (ADR 0132); `ureq_proto` writes the raw bytes of a request, its token included, and of the
/// answer, and `ureq` writes paths with their query and `Location` headers (ADR 0139).
// ponytail: a user who names a deeper module of the library still gets it.
fn quiet_libraries(mut filter: EnvFilter) -> EnvFilter {
    for directive in [
        "tungstenite=info",
        "tokio_tungstenite=info",
        "ureq=info",
        "ureq_proto=info",
    ] {
        // A constant that the test below parses.
        if let Ok(directive) = directive.parse() {
            filter = filter.add_directive(directive);
        }
    }
    filter
}

/// Clears the "ignore Ctrl+C" flag the daemon got from `CREATE_NEW_PROCESS_GROUP`
/// (`spawn::detach`). Every child inherits it, so Ctrl+C would reach no program in a session.
#[cfg(windows)]
#[allow(unsafe_code)]
fn enable_ctrl_c() -> std::io::Result<()> {
    use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;

    // SAFETY: a null handler with `FALSE` registers no callback; it only clears this
    // process's "ignore Ctrl+C" flag.
    if unsafe { SetConsoleCtrlHandler(None, 0) } == 0 {
        return Err(std::io::Error::last_os_error());
    }
    Ok(())
}

/// Daily rotating files in `<data>/logs` (7 kept), level from `MKREW_LOG` (default `info`).
/// Panics are logged with a backtrace.
fn init_logging(paths: &Paths) -> anyhow::Result<tracing_appender::non_blocking::WorkerGuard> {
    let dir = paths.logs_dir();
    std::fs::create_dir_all(&dir).with_context(|| format!("create {}", dir.display()))?;
    let appender = Builder::new()
        .rotation(Rotation::DAILY)
        .filename_prefix("daemon")
        .filename_suffix("log")
        .max_log_files(7)
        .build(&dir)
        .with_context(|| format!("open log file in {}", dir.display()))?;
    let (writer, guard) = tracing_appender::non_blocking(appender);
    let filter = EnvFilter::try_from_env("MKREW_LOG").unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .with_writer(writer)
        .with_ansi(false)
        .with_env_filter(quiet_libraries(filter))
        .init();
    std::panic::set_hook(Box::new(|info| {
        let backtrace = std::backtrace::Backtrace::force_capture();
        tracing::error!("panic: {info}\n{backtrace}");
    }));
    Ok(guard)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trace_does_not_turn_on_libraries_that_write_secrets() {
        for wanted in [
            "trace",
            "tungstenite=trace,tokio_tungstenite=trace,ureq=trace,ureq_proto=trace",
        ] {
            let filter = quiet_libraries(EnvFilter::new(wanted)).to_string();
            for library in ["tungstenite", "tokio_tungstenite", "ureq", "ureq_proto"] {
                let directives: Vec<&str> = (filter.split(','))
                    .filter(|d| d.split('=').next() == Some(library))
                    .collect();
                assert_eq!(
                    directives,
                    [format!("{library}=info")],
                    "{wanted}: {filter}"
                );
            }
        }
    }
}
