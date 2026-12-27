//! One scanner process: started without a shell, with a limit on time and output, and ended with
//! everything it started.

use std::io;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Child;
use tokio::sync::watch;

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub time: Duration,
    /// Bytes of stdout, and of the report file.
    pub output: u64,
    /// Bytes of stderr that are kept; the rest is dropped. It is never stored or logged.
    pub errors: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum End {
    Exited {
        /// `None`: ended by a signal.
        code: Option<i32>,
        stdout: Vec<u8>,
        stderr: String,
        /// There was more of it.
        stderr_cut: bool,
    },
    TimedOut,
    TooMuchOutput,
    Canceled,
}

/// Runs `command` to its end. `cancel` turning true, a limit, and dropping the future all end the
/// whole process tree. `report` is the file it writes its result to, if any.
pub async fn run(
    mut command: Command,
    limits: Limits,
    report: Option<&Path>,
    mut cancel: watch::Receiver<bool>,
) -> io::Result<End> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // The daemon has no console; without this the scanner would open one.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut command = tokio::process::Command::from(command);
    command.kill_on_drop(true);
    let mut child = command.spawn()?;
    let tree = tree::Tree::of(&child)?;
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let end = {
        let work = read(&mut child, stdout, stderr, limits);
        tokio::select! {
            end = work => end,
            () = tokio::time::sleep(limits.time) => Ok(End::TimedOut),
            () = outgrown(report, limits.output) => Ok(End::TooMuchOutput),
            // A dropped sender counts as canceled: nobody waits for the result any more.
            _ = cancel.wait_for(|canceled| *canceled) => Ok(End::Canceled),
        }
    };
    // Also after a normal exit: a helper the scanner left behind must not live on.
    drop(tree);
    let _ = child.wait().await;
    end
}

/// Ends when `file` holds more than `max` bytes. The disk must not fill up meanwhile.
async fn outgrown(file: Option<&Path>, max: u64) {
    let Some(file) = file else {
        return std::future::pending().await;
    };
    while !std::fs::metadata(file).is_ok_and(|m| m.len() > max) {
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

async fn read(
    child: &mut Child,
    stdout: Option<impl AsyncRead + Unpin>,
    stderr: Option<impl AsyncRead + Unpin>,
    limits: Limits,
) -> io::Result<End> {
    let max = limits.output;
    let out = async {
        let mut bytes = Vec::new();
        if let Some(pipe) = stdout {
            // One byte more than allowed tells "full" from "too much".
            pipe.take(max + 1).read_to_end(&mut bytes).await?;
        }
        if bytes.len() as u64 > max {
            // An error ends `try_join` at once; reading on would wait for a flood to stop.
            return Err(io::Error::from(io::ErrorKind::FileTooLarge));
        }
        Ok(bytes)
    };
    let err = async {
        let (mut bytes, mut more) = (Vec::new(), 0);
        if let Some(mut pipe) = stderr {
            (&mut pipe)
                .take(limits.errors)
                .read_to_end(&mut bytes)
                .await?;
            // Keep the pipe empty, or a chatty scanner blocks on it.
            more = tokio::io::copy(&mut pipe, &mut tokio::io::sink()).await?;
        }
        Ok((bytes, more > 0))
    };
    match tokio::try_join!(out, err, child.wait()) {
        Ok((stdout, (stderr, stderr_cut), status)) => Ok(End::Exited {
            code: status.code(),
            stdout,
            stderr: String::from_utf8_lossy(&stderr).into_owned(),
            stderr_cut,
        }),
        Err(e) if e.kind() == io::ErrorKind::FileTooLarge => Ok(End::TooMuchOutput),
        Err(e) => Err(e),
    }
}

#[cfg(windows)]
mod tree {
    use std::ffi::c_void;
    use std::io;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

    use tokio::process::Child;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };

    /// A job object that Windows closes with its last handle, also when the daemon is killed;
    /// that ends every process in it.
    // ponytail: a process the scanner starts before `AssignProcessToJobObject` escapes; start it
    // suspended if one ever does.
    pub struct Tree(#[allow(dead_code)] OwnedHandle);

    impl Tree {
        #[allow(unsafe_code)]
        pub fn of(child: &Child) -> io::Result<Self> {
            // SAFETY: plain Win32 calls with valid arguments. `job` is owned from here on, `info`
            // outlives the call, and `child` owns its handle.
            unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if job.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let job = OwnedHandle::from_raw_handle(job);
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let set = SetInformationJobObject(
                    job.as_raw_handle() as HANDLE,
                    JobObjectExtendedLimitInformation,
                    std::ptr::addr_of!(info).cast::<c_void>(),
                    std::mem::size_of_val(&info) as u32,
                );
                if set == 0 {
                    return Err(io::Error::last_os_error());
                }
                // No handle: the process has ended already.
                if let Some(process) = child.raw_handle()
                    && AssignProcessToJobObject(job.as_raw_handle() as HANDLE, process as HANDLE)
                        == 0
                {
                    return Err(io::Error::last_os_error());
                }
                Ok(Self(job))
            }
        }
    }
}

#[cfg(unix)]
mod tree {
    use std::io;

    use rustix::process::{Pid, Signal, kill_process_group};
    use tokio::process::Child;

    /// The process group the scanner leads.
    pub struct Tree(Option<Pid>);

    impl Tree {
        pub fn of(child: &Child) -> io::Result<Self> {
            let pid = child.id().and_then(|id| i32::try_from(id).ok());
            Ok(Self(pid.and_then(Pid::from_raw)))
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            if let Some(group) = self.0 {
                let _ = kill_process_group(group, Signal::KILL);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::time::Instant;

    use super::*;

    const LIMITS: Limits = Limits {
        time: Duration::from_secs(30),
        output: 1024,
        errors: 8,
    };

    /// The shell of the system runs `windows` or `unix`; what it starts is a grandchild.
    fn shell(windows: &str, unix: &str) -> Command {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let _ = unix;
            let mut command = Command::new("cmd.exe");
            command.raw_arg(format!("/d /s /c \"{windows}\""));
            command
        }
        #[cfg(unix)]
        {
            let _ = windows;
            let mut command = Command::new("sh");
            command.args(["-c", unix]);
            command
        }
    }

    /// Writes a line to `file` twice a second for a minute, from a grandchild.
    fn ticking(file: &std::path::Path) -> Command {
        let file = file.display();
        shell(
            &format!(
                "powershell -NoProfile -Command \"1..120 | % {{ Add-Content -LiteralPath '{file}' x; Start-Sleep -Milliseconds 500 }}\" & rem"
            ),
            &format!("(for i in $(seq 120); do echo x >> '{file}'; sleep 0.5; done); true"),
        )
    }

    async fn run_ticking(file: PathBuf, cancel: watch::Receiver<bool>) -> io::Result<End> {
        run(ticking(&file), LIMITS, None, cancel).await
    }

    fn size(file: &std::path::Path) -> u64 {
        std::fs::metadata(file).map_or(0, |m| m.len())
    }

    async fn wait_for_ticks(file: &std::path::Path) {
        let start = Instant::now();
        while size(file) == 0 {
            assert!(start.elapsed() < Duration::from_secs(25), "never started");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    async fn assert_stopped(file: &std::path::Path) {
        let before = size(file);
        tokio::time::sleep(Duration::from_millis(1500)).await;
        assert_eq!(size(file), before, "a grandchild still runs");
    }

    #[tokio::test]
    async fn exit_code_and_both_streams_are_kept_apart() {
        let (_keep, cancel) = watch::channel(false);
        let command = shell(
            "echo out& echo err>&2& exit 3",
            "echo out; echo err >&2; exit 3",
        );
        let End::Exited {
            code,
            stdout,
            stderr,
            stderr_cut,
        } = run(command, LIMITS, None, cancel).await.unwrap()
        else {
            panic!("no exit")
        };
        assert_eq!(code, Some(3));
        assert_eq!(String::from_utf8_lossy(&stdout).trim(), "out");
        assert_eq!(stderr.trim(), "err");
        assert!(!stderr_cut);
    }

    #[tokio::test]
    async fn cut_errors_are_told_apart_from_all_of_them() {
        let (_keep, cancel) = watch::channel(false);
        let command = shell("echo 0123456789>&2", "echo 0123456789 >&2");
        let end = run(command, LIMITS, None, cancel).await.unwrap();
        let End::Exited {
            stderr, stderr_cut, ..
        } = end
        else {
            panic!("no exit")
        };
        assert_eq!((stderr.as_str(), stderr_cut), ("01234567", true));
    }

    #[tokio::test]
    async fn a_report_that_grows_too_large_ends_the_scanner() {
        let dir = tempfile::tempdir().unwrap();
        let report = dir.path().join("report");
        std::fs::write(&report, [0; 1025]).unwrap();
        let (_keep, cancel) = watch::channel(false);
        let sleep = shell("ping -n 60 127.0.0.1 >nul", "sleep 60");
        let end = run(sleep, LIMITS, Some(&report), cancel).await.unwrap();
        assert_eq!(end, End::TooMuchOutput);
    }

    #[tokio::test]
    async fn cancel_ends_the_grandchildren_too() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("ticks");
        let (stop, cancel) = watch::channel(false);
        let running = tokio::spawn(run_ticking(file.clone(), cancel));
        wait_for_ticks(&file).await;
        stop.send(true).unwrap();
        assert_eq!(running.await.unwrap().unwrap(), End::Canceled);
        assert_stopped(&file).await;
    }

    /// The daemon stops, or the task that waits is dropped.
    #[tokio::test]
    async fn a_dropped_run_ends_the_grandchildren_too() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("ticks");
        let (_keep, cancel) = watch::channel(false);
        let running = tokio::spawn(run_ticking(file.clone(), cancel));
        wait_for_ticks(&file).await;
        running.abort();
        let _ = running.await;
        assert_stopped(&file).await;
    }

    #[tokio::test]
    async fn time_and_output_are_limited() {
        let (_keep, cancel) = watch::channel(false);
        let sleep = shell("ping -n 60 127.0.0.1 >nul", "sleep 60");
        let short = Limits {
            time: Duration::from_millis(300),
            ..LIMITS
        };
        let start = Instant::now();
        assert_eq!(
            run(sleep, short, None, cancel.clone()).await.unwrap(),
            End::TimedOut
        );
        // Endless output: only the limit can end this.
        let flood = shell("for /l %i in (0,0,1) do @echo xxxxxxxxxxxxxxxx", "yes");
        assert_eq!(
            run(flood, LIMITS, None, cancel).await.unwrap(),
            End::TooMuchOutput
        );
        assert!(start.elapsed() < Duration::from_secs(20));
    }

    #[tokio::test]
    async fn a_missing_program_is_an_error() {
        let (_keep, cancel) = watch::channel(false);
        assert!(
            run(Command::new("mkrew-no-such-scanner"), LIMITS, None, cancel)
                .await
                .is_err()
        );
    }
}
