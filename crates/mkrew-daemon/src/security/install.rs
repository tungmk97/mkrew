//! Downloads the scanners Mkrew was built for (spec 8.1). Blocking: call it off the async threads.
//!
//! A file is unpacked only after its SHA-256 matched, and appears in its final folder only when
//! it is complete.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use mkrew_protocol::security::Scanner;
use sha2::{Digest, Sha256};
use ulid::Ulid;

/// The largest file is 176 MB; a slow link gets time, a dead one still ends.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// How long a virus scanner may hold a new file.
const RENAME_TIMEOUT: Duration = Duration::from_secs(30);
const USER_AGENT: &str = concat!("mkrew/", env!("CARGO_PKG_VERSION"));

/// One scanner for one system. The versions change only with Mkrew.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub scanner: Scanner,
    pub version: &'static str,
    pub license: &'static str,
    pub url: String,
    pub size: u64,
    pub sha256: String,
    /// The file to start, inside the scanner's folder.
    pub program: &'static str,
    /// `.zip` or `.tar.gz`; else the download is the program itself.
    pub archive: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    #[error("cannot download {url}: {why}")]
    Download { url: String, why: String },
    #[error("the download of {url} is not the expected file (wrong SHA-256); it was deleted")]
    WrongHash { url: String },
    #[error("canceled")]
    Canceled,
    #[error("cannot unpack the download: {0}")]
    Unpack(String),
    #[error("cannot save the scanner: {0}")]
    Io(#[from] io::Error),
}

/// The package of `scanner` for `os` and `arch` (`std::env::consts`); `None` = there is none.
pub fn package(scanner: Scanner, os: &str, arch: &str) -> Option<Package> {
    let windows = os == "windows";
    // On ARM Windows runs the x64 build; Opengrep has no other.
    let (file, size, sha256) = match (scanner, os, arch) {
        (Scanner::Opengrep, "windows", "x86_64" | "aarch64") => (
            "opengrep_windows_x86.zip",
            44_306_041,
            "2e48572b683226f2ee4aa76dfc00e58118499e133a595c8bd2dd86c7aeac940c",
        ),
        (Scanner::Opengrep, "macos", "aarch64") => (
            "opengrep_osx_arm64",
            176_067_752,
            "d7883ca87e3f6370cf3c86719ac478c688bbc91a6a959b52ed513b4e55f26618",
        ),
        (Scanner::Opengrep, "macos", "x86_64") => (
            "opengrep_osx_x86",
            167_484_288,
            "764387bef0eab6ce0ce211c4e7c515530a772c1bd08c28e6863963bbe77035fc",
        ),
        (Scanner::Opengrep, "linux", "aarch64") => (
            "opengrep_linux_aarch64",
            166_232_568,
            "135a399a546e555f386dec49fd66ccd4a569245d0e304b0109974c98d97470ca",
        ),
        (Scanner::Opengrep, "linux", "x86_64") => (
            "opengrep_linux_x86",
            162_012_064,
            "c5c4eaa125fb86348107e90faedee4fb8dfcd69b02eede3d035a7dd798e73a74",
        ),
        (Scanner::OsvScanner, "windows", "x86_64") => (
            "osv-scanner_windows_amd64.exe",
            64_193_024,
            "aa70d283726977941ff7a0f227601f763b359b68d81f24e8514e7fe7b90809af",
        ),
        (Scanner::OsvScanner, "windows", "aarch64") => (
            "osv-scanner_windows_arm64.exe",
            59_163_136,
            "b69ad6146847a06e01047dd1f67512745fd725289b67394235608943f6a087d9",
        ),
        (Scanner::OsvScanner, "macos", "aarch64") => (
            "osv-scanner_darwin_arm64",
            60_378_802,
            "93c32a5854767fe0d99a5065ee082d9d9f62a20499b3dae2d0d7d21e62d84fe5",
        ),
        (Scanner::OsvScanner, "macos", "x86_64") => (
            "osv-scanner_darwin_amd64",
            64_232_496,
            "a4c9f489224ef5e0696fb7bb4d85bacdf24b668107af0c072f91298d68662c45",
        ),
        (Scanner::OsvScanner, "linux", "aarch64") => (
            "osv-scanner_linux_arm64",
            58_654_880,
            "883a9bd165b837e92a745ec87d7a307d663420009f553d1a78415a399a7d63fc",
        ),
        (Scanner::OsvScanner, "linux", "x86_64") => (
            "osv-scanner_linux_amd64",
            62_931_104,
            "57f5f728d1d2e5fe74c38e9e900d3ce707316b206360cfc3a798eb997d183b1f",
        ),
        (Scanner::Gitleaks, "windows", "x86_64") => (
            "gitleaks_8.30.1_windows_x64.zip",
            8_438_883,
            "d29144deff3a68aa93ced33dddf84b7fdc26070add4aa0f4513094c8332afc4e",
        ),
        (Scanner::Gitleaks, "windows", "aarch64") => (
            "gitleaks_8.30.1_windows_arm64.zip",
            7_701_820,
            "b95f5e4f5c425cedca7ee203d9afd29597e692c4924a12ed42f970537c72cc0f",
        ),
        (Scanner::Gitleaks, "macos", "aarch64") => (
            "gitleaks_8.30.1_darwin_arm64.tar.gz",
            7_897_593,
            "b40ab0ae55c505963e365f271a8d3846efbc170aa17f2607f13df610a9aeb6a5",
        ),
        (Scanner::Gitleaks, "macos", "x86_64") => (
            "gitleaks_8.30.1_darwin_x64.tar.gz",
            8_359_235,
            "dfe101a4db2255fc85120ac7f3d25e4342c3c20cf749f2c20a18081af1952709",
        ),
        (Scanner::Gitleaks, "linux", "aarch64") => (
            "gitleaks_8.30.1_linux_arm64.tar.gz",
            7_601_421,
            "e4a487ee7ccd7d3a7f7ec08657610aa3606637dab924210b3aee62570fb4b080",
        ),
        (Scanner::Gitleaks, "linux", "x86_64") => (
            "gitleaks_8.30.1_linux_x64.tar.gz",
            8_230_402,
            "551f6fc83ea457d62a0d98237cbad105af8d557003051f41f3e7ca7b3f2470eb",
        ),
        _ => return None,
    };
    let (repo, version, license, program) = match scanner {
        Scanner::Opengrep if windows => ("opengrep/opengrep", "2.2.0", "LGPL-2.1", "opengrep.exe"),
        Scanner::Opengrep => ("opengrep/opengrep", "2.2.0", "LGPL-2.1", "opengrep"),
        Scanner::OsvScanner if windows => (
            "google/osv-scanner",
            "2.8.1",
            "Apache-2.0",
            "osv-scanner.exe",
        ),
        Scanner::OsvScanner => ("google/osv-scanner", "2.8.1", "Apache-2.0", "osv-scanner"),
        Scanner::Gitleaks if windows => ("gitleaks/gitleaks", "8.30.1", "MIT", "gitleaks.exe"),
        Scanner::Gitleaks => ("gitleaks/gitleaks", "8.30.1", "MIT", "gitleaks"),
    };
    Some(Package {
        scanner,
        version,
        license,
        url: format!("https://github.com/{repo}/releases/download/v{version}/{file}"),
        size,
        sha256: sha256.to_owned(),
        program,
        archive: file.ends_with(".zip") || file.ends_with(".tar.gz"),
    })
}

fn folder(p: &Package, root: &Path) -> PathBuf {
    let name = match p.scanner {
        Scanner::Opengrep => "opengrep",
        Scanner::OsvScanner => "osv-scanner",
        Scanner::Gitleaks => "gitleaks",
    };
    root.join(name).join(p.version)
}

/// The installed program under `root` (`<data>/scanners`).
pub fn installed(p: &Package, root: &Path) -> Option<PathBuf> {
    let program = folder(p, root).join(p.program);
    program.is_file().then_some(program)
}

/// Deletes the folder of an unfinished install, whatever ended it.
struct Temporary(PathBuf);

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Installs `p` under `root` and returns its program. `progress` gets the bytes so far.
pub fn install(
    p: &Package,
    root: &Path,
    progress: &dyn Fn(u64),
    cancel: &AtomicBool,
) -> Result<PathBuf, InstallError> {
    if let Some(program) = installed(p, root) {
        return Ok(program);
    }
    // Under `root`: the rename at the end must stay on one drive.
    let temporary = Temporary(root.join(format!(".install-{}", Ulid::new())));
    let ready = temporary.0.join("ready");
    fs::create_dir_all(&ready)?;
    let file = if p.archive {
        temporary.0.join("download")
    } else {
        ready.join(p.program)
    };
    if download(p, &file, progress, cancel)? != p.sha256 {
        return Err(InstallError::WrongHash { url: p.url.clone() });
    }
    if p.archive {
        unpack(&temporary.0)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(ready.join(p.program), fs::Permissions::from_mode(0o755))?;
    }
    if !ready.join(p.program).is_file() {
        return Err(InstallError::Unpack(format!("{} is missing", p.program)));
    }
    let target = folder(p, root);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    // A folder without the program is left from something else; it would block the rename.
    if target.exists() {
        fs::remove_dir_all(&target)?;
    }
    rename_when_free(&ready, &target)?;
    Ok(target.join(p.program))
}

/// Windows refuses to rename a folder while a file in it is open, and a virus scanner opens every
/// new program for a moment.
fn rename_when_free(from: &Path, to: &Path) -> io::Result<()> {
    let give_up = Instant::now() + RENAME_TIMEOUT;
    loop {
        match fs::rename(from, to) {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied && Instant::now() < give_up => {
                std::thread::sleep(Duration::from_millis(100));
            }
            done => return done,
        }
    }
}

/// Writes the download to `file`; returns its SHA-256.
fn download(
    p: &Package,
    file: &Path,
    progress: &dyn Fn(u64),
    cancel: &AtomicBool,
) -> Result<String, InstallError> {
    let failed = |why: String| InstallError::Download {
        url: p.url.clone(),
        why,
    };
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_global(Some(DOWNLOAD_TIMEOUT))
        .http_status_as_error(false)
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into();
    let mut response = (agent.get(&p.url).header("User-Agent", USER_AGENT).call())
        .map_err(|e| failed(e.to_string()))?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(failed(format!("the server answered {status}")));
    }
    // ureq's limit fails on the read after its last byte, also at the end of the body.
    let mut body = (response.body_mut().with_config())
        .limit(p.size + 1)
        .reader();
    let mut file = File::create(file)?;
    let mut sha = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    let mut done = 0;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(InstallError::Canceled);
        }
        let n = body.read(&mut buffer).map_err(|e| failed(e.to_string()))?;
        if n == 0 {
            break;
        }
        sha.update(&buffer[..n]);
        file.write_all(&buffer[..n])?;
        done += n as u64;
        progress(done);
    }
    if done != p.size {
        return Err(failed(format!("it stopped at {done} of {} bytes", p.size)));
    }
    file.sync_all()?;
    Ok(sha.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Unpacks `download` into `ready`, both in `dir`, with the system's `tar`: Windows 10 and macOS
/// ship one that reads zip, and Linux gets `.tar.gz` files only.
fn unpack(dir: &Path) -> Result<(), InstallError> {
    #[cfg(windows)]
    let program = {
        // Never a `tar` from `PATH`: Git's cannot read zip.
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        PathBuf::from(root).join("System32").join("tar.exe")
    };
    #[cfg(not(windows))]
    let program = PathBuf::from("tar");
    let mut command = Command::new(program);
    // Relative names: Windows' `tar` does not read every letter in an argument.
    command
        .args(["-xf", "../download"])
        .current_dir(dir.join("ready"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    match command.status() {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(InstallError::Unpack(format!("tar ended with {status}"))),
        Err(e) => Err(InstallError::Unpack(format!("tar did not start: {e}"))),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::net::TcpListener;

    use super::*;

    static GO: AtomicBool = AtomicBool::new(false);

    /// Serves `body` once.
    fn served(body: Vec<u8>, program: &'static str, archive: bool) -> Package {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file", listener.local_addr().unwrap());
        let (size, sha256) = (body.len() as u64, Sha256::digest(&body));
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 4096]);
            let head =
                format!("HTTP/1.1 200 OK\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n");
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
        });
        Package {
            scanner: Scanner::Gitleaks,
            version: "1.0.0",
            license: "MIT",
            url,
            size,
            sha256: sha256.iter().map(|b| format!("{b:02x}")).collect(),
            program,
            archive,
        }
    }

    /// `<temp>/thử nghiệm có dấu/scanners`, and what is in it afterwards.
    fn root(dir: &tempfile::TempDir) -> PathBuf {
        dir.path().join("thử nghiệm có dấu").join("scanners")
    }

    fn names(root: &Path) -> Vec<String> {
        let entries = fs::read_dir(root).into_iter().flatten();
        entries
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    #[test]
    fn a_checked_download_is_installed_once() {
        let dir = tempfile::tempdir().unwrap();
        let p = served(b"program".repeat(20_000), "scan", false);
        let seen = Cell::new(0);
        let program = install(&p, &root(&dir), &|n| seen.set(n), &GO).unwrap();
        assert_eq!(fs::read(&program).unwrap().len() as u64, p.size);
        assert_eq!(seen.get(), p.size);
        assert_eq!(names(&root(&dir)), ["gitleaks"]);
        // The server is gone: a second install must not need it.
        assert_eq!(install(&p, &root(&dir), &|_| {}, &GO).unwrap(), program);
    }

    #[test]
    fn a_wrong_file_is_refused_and_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = served(b"changed on the way".to_vec(), "scan", false);
        p.sha256 = "0".repeat(64);
        let error = install(&p, &root(&dir), &|_| {}, &GO).unwrap_err();
        assert!(matches!(error, InstallError::WrongHash { .. }), "{error}");
        assert_eq!(names(&root(&dir)), Vec::<String>::new());
        assert_eq!(installed(&p, &root(&dir)), None);
    }

    #[test]
    fn a_short_download_and_a_cancel_leave_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = served(b"half".to_vec(), "scan", false);
        p.size = 8;
        let error = install(&p, &root(&dir), &|_| {}, &GO).unwrap_err();
        assert!(matches!(error, InstallError::Download { .. }), "{error}");
        let p = served(b"whole".to_vec(), "scan", false);
        let error = install(&p, &root(&dir), &|_| {}, &AtomicBool::new(true)).unwrap_err();
        assert!(matches!(error, InstallError::Canceled), "{error}");
        assert_eq!(names(&root(&dir)), Vec::<String>::new());
    }

    #[test]
    fn an_archive_without_the_program_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let p = served(b"not an archive".to_vec(), "scan", true);
        let error = install(&p, &root(&dir), &|_| {}, &GO).unwrap_err();
        assert!(matches!(error, InstallError::Unpack(_)), "{error}");
        assert_eq!(names(&root(&dir)), Vec::<String>::new());
    }

    #[test]
    fn every_supported_system_has_all_scanners() {
        let scanners = [Scanner::Opengrep, Scanner::OsvScanner, Scanner::Gitleaks];
        for os in ["windows", "macos", "linux"] {
            for arch in ["x86_64", "aarch64"] {
                for scanner in scanners {
                    let p = package(scanner, os, arch).unwrap();
                    assert_eq!(p.sha256.len(), 64);
                    assert!(p.url.contains(p.version), "{}", p.url);
                }
            }
        }
        assert_eq!(package(Scanner::Opengrep, "freebsd", "x86_64"), None);
    }

    /// What a virus scanner does to a new program on Windows.
    #[test]
    fn a_file_that_is_open_for_a_moment_does_not_fail_the_install() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("ready"), dir.path().join("final"));
        fs::create_dir(&from).unwrap();
        fs::write(from.join("scan"), "program").unwrap();
        let held = File::open(from.join("scan")).unwrap();
        let holder = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            drop(held);
        });
        rename_when_free(&from, &to).unwrap();
        holder.join().unwrap();
        assert!(to.join("scan").is_file());
    }
}
