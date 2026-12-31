//! One folder, three scanners (spec 8.2, 8.3).

use std::collections::{BTreeSet, HashSet};
use std::ffi::OsStr;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use mkrew_core::security::osv::{self, Dependency};
use mkrew_core::security::parse::{self, SecretMatch, SourceReport};
use mkrew_protocol::security::{Category, Scanner, ScannerState};
use tokio::sync::watch;
use ulid::Ulid;

use super::process::{self, End, Limits};

pub(super) const LIMITS: Limits = Limits {
    time: Duration::from_secs(10 * 60),
    output: 64 * 1024 * 1024,
    // OSV-Scanner writes a line per lockfile and the broken ones last.
    errors: 8 * 1024 * 1024,
};
/// One bundled file made a scan take minutes (spec 8.6).
const MAX_SOURCE_BYTES: u64 = 300_000;
/// Seconds for one rule on one file.
const RULE_TIMEOUT: &str = "30";
/// Opengrep skips these by itself. Named as a target, a folder is scanned.
const SKIPPED: [&str; 4] = ["test", "tests", "build", "dist"];
/// Code of others: never named as a target. Opengrep skips most of these by itself.
const FOREIGN: [&str; 9] = [
    "node_modules",
    "vendor",
    ".venv",
    "venv",
    "site-packages",
    ".yarn",
    ".npm",
    ".tox",
    ".env",
];
/// Files the rules are for. One of these that Opengrep does not name was not read: it is over
/// [`MAX_SOURCE_BYTES`], or could not be opened. Opengrep says nothing about either.
const SOURCE: [&str; 15] = [
    "py", "pyi", "js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts", "go", "cs", "scala", "java",
    "swift",
];
/// Windows takes 32 767 characters for a whole command line.
const MAX_TARGET_CHARS: usize = 20_000;

/// Programs and rules; `None` = that scanner is not installed.
#[derive(Debug, Clone, Default)]
pub struct Tools {
    pub opengrep: Option<PathBuf>,
    pub osv_scanner: Option<PathBuf>,
    pub gitleaks: Option<PathBuf>,
    /// Folders with rules.
    pub rules: Vec<PathBuf>,
    /// Single rule files, next to `rules`.
    pub rule_files: Vec<PathBuf>,
    /// What to look for; empty = everything.
    pub categories: Vec<Category>,
    /// OSV-Scanner uses its local database.
    pub osv_offline: bool,
}

/// What one scanner made of the folder. Paths are relative to it, with `/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part<T> {
    pub state: ScannerState,
    /// Mkrew's own words.
    pub note: String,
    pub unread: Vec<String>,
    pub found: T,
}

impl<T: Default> Part<T> {
    fn failed(note: impl Into<String>) -> Self {
        Self {
            state: ScannerState::Failed,
            note: note.into(),
            unread: Vec::new(),
            found: T::default(),
        }
    }

    /// The part of a scanner that was not asked.
    fn not_asked() -> Self {
        Self {
            state: ScannerState::NothingToCheck,
            ..Self::failed("")
        }
    }

    /// The part of a scanner that did not come to its own end; `Err` holds what it left.
    fn ended(end: io::Result<End>) -> Result<Exited, Self> {
        match end {
            Ok(End::Exited {
                code,
                stdout,
                stderr,
                stderr_cut,
            }) => Ok(Exited {
                code,
                stdout,
                stderr,
                stderr_cut,
            }),
            Ok(End::TimedOut) => Err(Self::failed("It took longer than 10 minutes.")),
            Ok(End::TooMuchOutput) => Err(Self::failed(TOO_MUCH)),
            Ok(End::Canceled) => Err(Self {
                state: ScannerState::Canceled,
                ..Self::failed("")
            }),
            Err(e) => Err(Self::failed(format!(
                "It could not be started: {}.",
                e.kind()
            ))),
        }
    }
}

struct Exited {
    code: Option<i32>,
    stdout: Vec<u8>,
    stderr: String,
    stderr_cut: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Dependencies {
    pub found: Vec<Dependency>,
    pub lockfiles: Vec<String>,
}

#[derive(Debug)]
pub struct Report {
    pub source: Part<SourceReport>,
    pub dependencies: Part<Dependencies>,
    pub secrets: Part<Vec<SecretMatch>>,
}

/// Scans `dir`, an absolute path. `files` are its files that Git does not ignore, relative to it;
/// `work` is an empty folder outside of it for configs and reports.
pub async fn scan(
    tools: &Tools,
    dir: &Path,
    files: &[String],
    work: &Path,
    cancel: watch::Receiver<bool>,
) -> io::Result<Report> {
    // Mkrew's own configs: the ones in the repo must not hide anything.
    let gitleaks_config = work.join("gitleaks.toml");
    std::fs::write(&gitleaks_config, "[extend]\nuseDefault = true\n")?;
    let osv_config = work.join("osv-scanner.toml");
    std::fs::write(&osv_config, "")?;
    let (secrets, packages) = (work.join("secrets.sarif"), work.join("packages.json"));

    let asked = |scanner: Scanner| scanner.is_for(&tools.categories);
    let mut rules = tools.rules.clone();
    if asked(Scanner::Opengrep) && !tools.rule_files.is_empty() {
        // In a folder: all their paths would not fit into a command line of Windows.
        let folder = work.join("rules");
        std::fs::create_dir_all(&folder)?;
        for (n, file) in tools.rule_files.iter().enumerate() {
            std::fs::copy(file, folder.join(format!("{n}.yml")))?;
        }
        rules.push(folder);
    }

    let source = async {
        if !asked(Scanner::Opengrep) {
            return Part::not_asked();
        }
        let Some(program) = &tools.opengrep else {
            return Part::failed(NOT_INSTALLED);
        };
        let (extra, complete) = skipped_folders(files);
        let command = opengrep(program, &rules, dir, &extra, work);
        let end = process::run(command, LIMITS, None, cancel.clone()).await;
        let at = dir.to_owned();
        let files = files.to_owned();
        let chosen = tools.categories.clone();
        let read = move || {
            let mut part = read_opengrep(end, &at);
            // A rule of the user may be for another category.
            let wanted = |cwe| Category::of_cwe(cwe).is_in(&chosen);
            part.found.matches.retain(|m| wanted(m.cwe));
            add_not_scanned(&mut part, &at, &files, chosen.is_empty());
            // No rule is for this code: that is not the same as clean code.
            if part.state == ScannerState::Done && part.found.scanned.is_empty() {
                part.state = ScannerState::NothingToCheck;
            }
            part
        };
        let mut part = off_thread(read).await;
        if !complete && matches!(part.state, ScannerState::Done | ScannerState::Partial) {
            part.state = ScannerState::Partial;
            part.note = "Too many test and build folders to name them all.".into();
        }
        part
    };
    let dependencies = async {
        if !asked(Scanner::OsvScanner) {
            return Part::not_asked();
        }
        let Some(program) = &tools.osv_scanner else {
            return Part::failed(NOT_INSTALLED);
        };
        let command = osv_scanner(
            program,
            &osv_config,
            dir,
            &packages,
            tools.osv_offline,
            work,
        );
        let end = process::run(command, LIMITS, Some(&packages), cancel.clone()).await;
        let at = dir.to_owned();
        off_thread(move || read_osv(end, &packages, &at)).await
    };
    let found_secrets = async {
        if !asked(Scanner::Gitleaks) {
            return Part::not_asked();
        }
        let Some(program) = &tools.gitleaks else {
            return Part::failed(NOT_INSTALLED);
        };
        let command = gitleaks(program, &gitleaks_config, dir, &secrets, work);
        let end = process::run(command, LIMITS, Some(&secrets), cancel.clone()).await;
        let at = dir.to_owned();
        off_thread(move || read_gitleaks(end, &secrets, &at)).await
    };
    let (source, dependencies, secrets) = tokio::join!(source, dependencies, found_secrets);
    Ok(Report {
        source,
        dependencies,
        secrets,
    })
}

/// About a limited scan.
pub(super) const NO_RULE: &str = "Some code has no rule in the chosen categories.";
const NOT_INSTALLED: &str = "It is not installed.";
const UNREADABLE: &str = "Its report could not be read.";
const TOO_MUCH: &str = "It wrote more than 64 MB.";
const SKIPPED_FILES: &str = "It could not read every file.";

/// Reading and parsing 64 MB is no work for a thread that others wait for.
async fn off_thread<T: Default + Send + 'static>(
    read: impl FnOnce() -> Part<T> + Send + 'static,
) -> Part<T> {
    let done = tokio::task::spawn_blocking(read).await;
    done.unwrap_or_else(|_| Part::failed(UNREADABLE))
}

/// A report file. `Err` is Mkrew's note.
fn read_report(path: &Path) -> Result<Vec<u8>, &'static str> {
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).map_err(|_| UNREADABLE)?;
    (file.take(LIMITS.output + 1).read_to_end(&mut bytes)).map_err(|_| UNREADABLE)?;
    if bytes.len() as u64 > LIMITS.output {
        return Err(TOO_MUCH);
    }
    Ok(bytes)
}

/// The folders of `files` that Opengrep would skip, and whether all fit into a command. One inside
/// another is named too: Opengrep skips it there all the same.
fn skipped_folders(files: &[String]) -> (Vec<String>, bool) {
    let mut folders = BTreeSet::new();
    for file in files {
        let mut end = 0;
        for part in file.split('/') {
            let start = end;
            end += part.len() + 1;
            if FOREIGN.contains(&part) {
                break;
            }
            // `end > file.len()`: the file itself.
            if SKIPPED.contains(&part) && end <= file.len() {
                folders.insert(&file[..start + part.len()]);
            }
        }
    }
    let mut chars = 0;
    let all = folders.len();
    let named: Vec<String> = (folders.into_iter())
        .take_while(|f| {
            chars += f.len() + 1;
            chars < MAX_TARGET_CHARS
        })
        .map(str::to_owned)
        .collect();
    let complete = named.len() == all;
    (named, complete)
}

fn command(program: &Path, work: &Path) -> Command {
    let mut command = Command::new(program);
    // Not the repo: a scanner must not pick up a config from its working folder.
    command.current_dir(work);
    command
}

fn opengrep(
    program: &Path,
    rules: &[PathBuf],
    dir: &Path,
    extra: &[String],
    work: &Path,
) -> Command {
    let mut command = command(program, work);
    // Text in the output is UTF-8, whatever the code page of Windows is.
    command.env("PYTHONUTF8", "1");
    command.args(["scan", "--json", "--quiet", "--disable-nosem"]);
    command.args(["--no-rewrite-rule-ids", "--dataflow-traces"]);
    command.args(["--max-target-bytes", &MAX_SOURCE_BYTES.to_string()]);
    command.args(["--timeout", RULE_TIMEOUT, "--timeout-threshold", "0"]);
    // A name no repo can hold, so its `.semgrepignore` has no effect.
    command.arg("--semgrepignore-filename");
    command.arg(format!(".mkrew-{}", Ulid::new()));
    for folder in rules {
        command.arg("--config").arg(folder);
    }
    command.arg(dir);
    // Relative to the scanned folder: the working folder is another one.
    command.args(extra.iter().map(|f| dir.join(f)));
    command
}

fn osv_scanner(
    program: &Path,
    config: &Path,
    dir: &Path,
    report: &Path,
    offline: bool,
    work: &Path,
) -> Command {
    let mut command = command(program, work);
    command.args(["scan", "source", "-r", "--no-ignore", "--format", "json"]);
    command.arg("--output-file").arg(report);
    let mut flag = OsStr::new("--config=").to_owned();
    flag.push(config);
    command.arg(flag);
    if offline {
        command.arg("--offline");
    }
    command.arg(dir);
    command
}

fn gitleaks(program: &Path, config: &Path, dir: &Path, report: &Path, work: &Path) -> Command {
    let mut command = command(program, work);
    // These would replace Mkrew's config.
    command.env_remove("GITLEAKS_CONFIG");
    command.env_remove("GITLEAKS_CONFIG_TOML");
    command.arg("dir").arg(dir);
    command.args(["--report-format", "sarif", "--report-path"]);
    command.arg(report);
    command.arg("--config").arg(config);
    command.args(["--redact=100", "--exit-code", "0"]);
    command.args(["--ignore-gitleaks-allow", "--no-banner"]);
    command
}

/// `raw`, as a scanner wrote it, relative to `dir`; `None` = outside of it.
fn inside(dir: &Path, raw: &str) -> Option<String> {
    let slashes = |text: &str| text.replace('\\', "/");
    // Backslashes are plain letters in a file name on the other systems.
    let (dir, raw) = if cfg!(windows) {
        (slashes(&dir.to_string_lossy()), slashes(raw))
    } else {
        (dir.to_string_lossy().into_owned(), raw.to_owned())
    };
    let dir = dir.trim_end_matches('/');
    let head = raw.get(..dir.len())?;
    let same = if cfg!(windows) {
        head.eq_ignore_ascii_case(dir)
    } else {
        head == dir
    };
    let rest = raw[dir.len()..].strip_prefix('/').filter(|_| same)?;
    let plain = !rest.is_empty() && rest.split('/').all(|p| !matches!(p, "" | "." | ".."));
    plain.then(|| rest.to_owned())
}

/// Paths outside the folder are dropped and counted in the log, never named there.
fn all_inside(dir: &Path, raw: Vec<String>) -> Vec<String> {
    let before = raw.len();
    let kept: Vec<String> = raw.iter().filter_map(|p| inside(dir, p)).collect();
    if kept.len() < before {
        tracing::warn!(
            "{} scanner paths outside the folder dropped",
            before - kept.len()
        );
    }
    kept
}

fn read_opengrep(end: io::Result<End>, dir: &Path) -> Part<SourceReport> {
    let exited = match Part::ended(end) {
        Ok(exited) => exited,
        Err(part) => return part,
    };
    if exited.code != Some(0) {
        return Part::failed(exit_note(exited.code));
    }
    let Ok(mut found) = parse::opengrep(&exited.stdout) else {
        return Part::failed(UNREADABLE);
    };
    found.matches.retain_mut(|m| {
        m.flow.retain_mut(|step| replace(dir, &mut step.path));
        replace(dir, &mut m.place.path)
    });
    found.scanned = all_inside(dir, std::mem::take(&mut found.scanned));
    let unread = all_inside(dir, std::mem::take(&mut found.unread));
    let partial = !unread.is_empty() || found.other_errors > 0;
    Part {
        state: if partial {
            ScannerState::Partial
        } else {
            ScannerState::Done
        },
        note: match found.other_errors {
            0 => String::new(),
            n => format!("{n} problems without a file, for example a rule that does not parse."),
        },
        unread,
        found,
    }
}

/// The source files of `files` that Opengrep left out without a word. Not the code of others: a
/// scan would never be complete then.
fn left_out(part: &Part<SourceReport>, dir: &Path, files: &[String]) -> Vec<String> {
    let scanned: HashSet<&str> = part.found.scanned.iter().map(String::as_str).collect();
    let wanted = |file: &&String| {
        let name = file.rsplit('/').next().unwrap_or(file);
        let source = (name.rsplit_once('.')).is_some_and(|(_, end)| SOURCE.contains(&end));
        source
            && !scanned.contains(file.as_str())
            // Opengrep leaves these out by itself.
            && !name.ends_with(".min.js")
            && !name.ends_with("_test.go")
            && !file.split('/').any(|part| FOREIGN.contains(&part))
            // Not a link, and not a file that is deleted but still in Git's index.
            && std::fs::symlink_metadata(dir.join(file)).is_ok_and(|m| m.is_file())
    };
    files.iter().filter(wanted).cloned().collect()
}

/// After a limited scan: a source file was readable, but no chosen rule is for its language.
pub(super) fn has_code_without_rule(
    part: &Part<SourceReport>,
    dir: &Path,
    files: &[String],
) -> bool {
    let left_out = left_out(part, dir, files);
    left_out.iter().any(|file| !part.unread.contains(file))
}

/// Adds the files of [`left_out`]. Without `all_rules` a file can also be left out because no rule
/// reads its language, so only a file that nobody could read counts.
fn add_not_scanned(part: &mut Part<SourceReport>, dir: &Path, files: &[String], all_rules: bool) {
    if !matches!(part.state, ScannerState::Done | ScannerState::Partial) {
        return;
    }
    let mut missing = left_out(part, dir, files);
    if !all_rules {
        missing.retain(|file| {
            let path = dir.join(file);
            let large = std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_SOURCE_BYTES);
            large || std::fs::File::open(path).is_err()
        });
    }
    if missing.is_empty() {
        return;
    }
    missing.sort();
    part.state = ScannerState::Partial;
    part.unread.append(&mut missing);
}

fn replace(dir: &Path, path: &mut String) -> bool {
    match inside(dir, path) {
        Some(relative) => {
            *path = relative;
            true
        }
        None => false,
    }
}

fn read_osv(end: io::Result<End>, report: &Path, dir: &Path) -> Part<Dependencies> {
    let exited = match Part::ended(end) {
        Ok(exited) => exited,
        Err(part) => return part,
    };
    let seen = osv::lockfiles(&exited.stderr);
    let unread = all_inside(dir, seen.unread);
    // The exit code first: without network the report is there and empty.
    let found = match exited.code {
        Some(0 | 1) => match read_report(report).map(|json| osv::read(&json)) {
            Ok(Ok(found)) => found,
            Ok(Err(_)) => return Part::failed(UNREADABLE),
            Err(note) => return Part::failed(note),
        },
        // No package was read.
        Some(128) => Vec::new(),
        code => return Part::failed(exit_note(code)),
    };
    let mut found = Dependencies {
        found,
        lockfiles: all_inside(dir, seen.read),
    };
    found.found.retain_mut(|d| replace(dir, &mut d.lockfile));
    let state = if !unread.is_empty() || exited.stderr_cut {
        ScannerState::Partial
    } else if exited.code == Some(128) {
        ScannerState::NothingToCheck
    } else {
        ScannerState::Done
    };
    Part {
        state,
        // The lines that name broken lockfiles may be in what was cut.
        note: if exited.stderr_cut {
            SKIPPED_FILES.into()
        } else {
            String::new()
        },
        unread,
        found,
    }
}

fn read_gitleaks(end: io::Result<End>, report: &Path, dir: &Path) -> Part<Vec<SecretMatch>> {
    let exited = match Part::ended(end) {
        Ok(exited) => exited,
        Err(part) => return part,
    };
    if exited.code != Some(0) {
        return Part::failed(exit_note(exited.code));
    }
    let mut found = match read_report(report).map(|json| parse::gitleaks(&json)) {
        Ok(Ok(found)) => found,
        Ok(Err(_)) => return Part::failed(UNREADABLE),
        Err(note) => return Part::failed(note),
    };
    found.retain_mut(|m| replace(dir, &mut m.place.path));
    // It ends with 0 also after files it could not open; only its log tells.
    // Colors may stand around the level, so not " WRN ". One warning is a result, not trouble.
    let result = |l: &str| l.contains("leaks found: ") && !l.contains("path=");
    let trouble = |l: &str| (l.contains("WRN") || l.contains("ERR")) && !result(l);
    let note = if hides_secrets(dir) {
        "The .gitleaksignore of this repository hides secrets."
    } else if exited.stderr_cut || exited.stderr.lines().any(trouble) {
        SKIPPED_FILES
    } else {
        ""
    };
    Part {
        state: if note.is_empty() {
            ScannerState::Done
        } else {
            ScannerState::Partial
        },
        note: note.into(),
        unread: Vec::new(),
        found,
    }
}

/// Whether the `.gitleaksignore` in `dir` names a file by its full path. Gitleaks obeys such a
/// line and has no switch against it; lines with relative paths have no effect here.
fn hides_secrets(dir: &Path) -> bool {
    const MAX: u64 = 1024 * 1024;
    let mut bytes = Vec::new();
    let Ok(file) = std::fs::File::open(dir.join(".gitleaksignore")) else {
        return false;
    };
    let read = file.take(MAX).read_to_end(&mut bytes);
    read.is_err()
        || bytes.len() as u64 == MAX
        || (String::from_utf8_lossy(&bytes).lines()).any(|l| inside(dir, l.trim()).is_some())
}

/// Stderr is not quoted: it can hold paths and source text.
fn exit_note(code: Option<i32>) -> String {
    match code {
        Some(127) => "It ended with code 127. Without network it cannot look up packages.".into(),
        Some(code) => format!("It ended with code {code}."),
        None => "It was ended by the system.".into(),
    }
}

#[cfg(test)]
mod tests;
