//! The `e2e-kit` harness of a workspace (spec 2026-12-26 §6): where it and its reports are, and
//! reading them. Everything here blocks; callers use `spawn_blocking`.

use std::collections::HashMap;
use std::fs::{File, Metadata};
use std::io::{Read as _, Seek as _, SeekFrom};
use std::path::{Component, Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use mkrew_core::e2e as kit;
use mkrew_protocol::{E2eEnvironment, E2eRun, E2eRunRow, E2eTarget, Event};
use tokio::sync::broadcast;
use ulid::Ulid;

use crate::emulator::Emulator;
use crate::git::GitBackend;
use crate::settings::{Watch, watch_dir};

const RUNS_MAX: usize = 50;
const REPORT_BYTES_MAX: u64 = 8 * 1024 * 1024;

/// The harness of one target folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Harness {
    /// The target's own `e2e/`: its cases, specs and runner.
    pub e2e: PathBuf,
    /// `reports/` of the main worktree's `e2e/`, which every worktree writes to. It may not
    /// exist yet.
    pub reports: PathBuf,
}

impl Harness {
    pub fn find(git: &dyn GitBackend, target: &Path) -> Option<Harness> {
        let e2e = target.join("e2e");
        if !e2e.join("e2e.config.ts").is_file() {
            return None;
        }
        let shared = shared_dir(git, &e2e).unwrap_or_else(|| e2e.clone());
        Some(Harness {
            reports: shared.join("reports"),
            e2e,
        })
    }

    /// The folder that shows a change of the reports without looking into the runs.
    pub fn watched(&self) -> &Path {
        match self.reports.parent() {
            Some(shared) if !self.reports.is_dir() => shared,
            _ => &self.reports,
        }
    }
}

/// The same folder in the main worktree: the rule of the kit's `sharedDir()`.
fn shared_dir(git: &dyn GitBackend, e2e: &Path) -> Option<PathBuf> {
    let repo = git.repo(e2e).ok()??;
    // A linked worktree's git dir names the common one, relative to itself.
    let common = match std::fs::read_to_string(repo.git_dir.join("commondir")) {
        Ok(path) => dunce::canonicalize(repo.git_dir.join(path.trim())).ok()?,
        Err(_) => repo.git_dir.clone(),
    };
    if common.file_name()? != ".git" {
        return None;
    }
    let parts = repo.prefix.split('/').filter(|part| !part.is_empty());
    let main = parts.fold(common.parent()?.to_path_buf(), |dir, part| dir.join(part));
    main.is_dir().then_some(main)
}

/// The features of `e2e/cases/*.yaml` and `*.yml`, sorted, each once: the kit reads both.
pub fn features(harness: &Harness) -> Vec<String> {
    let mut names: Vec<String> = (std::fs::read_dir(harness.e2e.join("cases")))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let feature = (name.strip_suffix(".yaml")).or_else(|| name.strip_suffix(".yml"))?;
            kit::valid_token(feature).then(|| feature.to_owned())
        })
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// The screenshot `path` of `run`, only when it really is a `.png` file under that run's
/// `shots/`.
pub fn shot_file(harness: &Harness, run: &str, path: &str) -> Option<PathBuf> {
    let relative = Path::new(path);
    let plain = (relative.components()).all(|part| matches!(part, Component::Normal(_)));
    // `:` names a drive or an alternate data stream (`trace.zip:x.png`).
    if !kit::is_run_name(run) || !plain || path.contains(':') || !path.ends_with(".png") {
        return None;
    }
    report_file(harness, run)?;
    // Built from the real `reports/`, so a run folder or a `shots/` that is a link or a
    // junction is refused. Both sides are verbatim paths: `dunce` would keep that form for
    // only one of them past the Windows path limit.
    let mut shots = std::fs::canonicalize(&harness.reports).ok()?;
    shots.extend([run, "shots"]);
    let file = std::fs::canonicalize(harness.reports.join(run).join(relative)).ok()?;
    let png = (file.extension()).is_some_and(|ext| ext.eq_ignore_ascii_case("png"));
    (png && file.starts_with(&shots) && file.is_file()).then_some(file)
}

/// What a run from this harness would use. Runs its `e2e.config.ts`, which is the workspace's
/// own code: only for a request the user made.
pub async fn environment(harness: &Harness) -> Result<E2eEnvironment, String> {
    const TIMEOUT: Duration = Duration::from_secs(20);
    let mut command = tokio::process::Command::new("node");
    command
        .args(["-e", kit::ENVIRONMENT_SCRIPT])
        .current_dir(&harness.e2e)
        .stdin(Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    {
        // The daemon has no console; without this Node would open one.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let output = tokio::time::timeout(TIMEOUT, command.output())
        .await
        .map_err(|_| {
            format!(
                "e2e.config.ts did not finish within {} s",
                TIMEOUT.as_secs()
            )
        })?
        .map_err(|e| format!("cannot start node: {e}"))?;
    kit::parse_environment(&String::from_utf8_lossy(&output.stdout))
}

/// The branch and the short commit of `dir`; `None` for what git does not say.
pub fn code_of(git: &dyn GitBackend, dir: &Path) -> (Option<String>, Option<String>) {
    let branch = (git.current_branch(dir).ok().flatten()).map(|branch| {
        (branch.name.strip_prefix("refs/heads/")).map_or(branch.name.clone(), str::to_owned)
    });
    let head = (git.head(dir).ok().flatten()).map(|id| id.chars().take(7).collect());
    (branch, head)
}

type Parsed = Arc<Result<E2eRun, String>>;

/// Parsed reports, kept while their file is unchanged.
#[derive(Default)]
pub struct Reports {
    cache: Mutex<HashMap<PathBuf, (u64, SystemTime, Parsed)>>,
}

impl Reports {
    /// The newest runs that wrote a report.
    pub fn list(&self, harness: &Harness) -> Vec<E2eRunRow> {
        let mut names: Vec<String> = (std::fs::read_dir(&harness.reports))
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| kit::is_run_name(name))
            .collect();
        // The stamp makes the name's order the time's.
        names.sort_unstable_by(|a, b| b.cmp(a));
        let rows: Vec<E2eRunRow> = (names.into_iter())
            .filter_map(|run| {
                let parsed = self.parsed(harness, &run)?;
                Some(match parsed.as_ref() {
                    Ok(read) => E2eRunRow {
                        run,
                        ..read.row.clone()
                    },
                    Err(problem) => E2eRunRow {
                        run,
                        problem: Some(problem.clone()),
                        ..E2eRunRow::default()
                    },
                })
            })
            .take(RUNS_MAX)
            .collect();
        // Runs that fell off the list or were deleted leave the cache.
        let mut cache = self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        cache.retain(|dir, _| {
            dir.parent() != Some(&harness.reports)
                || rows
                    .iter()
                    .any(|row| dir.file_name() == Some(row.run.as_ref()))
        });
        rows
    }

    pub fn read(&self, harness: &Harness, run: &str) -> Result<E2eRun, String> {
        if !kit::is_run_name(run) {
            return Err(format!("{run:?} is not a run"));
        }
        let parsed =
            (self.parsed(harness, run)).ok_or_else(|| format!("run {run} has no report"))?;
        let mut read = parsed.as_ref().clone()?;
        read.row.run = run.to_owned();
        read.dir = (harness.reports.join(run).to_string_lossy()).replace('\\', "/");
        for case in &mut read.cases {
            let spec = kit::spec_path(case);
            let file = harness.e2e.join(spec.strip_prefix("e2e/").unwrap_or(&spec));
            case.spec = file.is_file().then_some(spec);
            let has = |ext| {
                let name = format!("{}.{ext}", case.feature);
                harness.e2e.join("cases").join(name).is_file()
            };
            case.cases_file = (!case.feature.is_empty() && !has("yaml") && has("yml"))
                .then(|| format!("e2e/cases/{}.yml", case.feature));
        }
        Ok(read)
    }

    /// `None` when the run has no `results.json`.
    fn parsed(&self, harness: &Harness, run: &str) -> Option<Parsed> {
        let (file, meta) = report_file(harness, run)?;
        let dir = harness.reports.join(run);
        let changed = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
        let lock = || self.cache.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((size, time, parsed)) = lock().get(&dir)
            && (*size, *time) == (meta.len(), changed)
        {
            return Some(Arc::clone(parsed));
        }
        // Read without the lock: a large report does not hold up another target.
        let bytes = match read_capped(&file, meta.len()) {
            Ok(bytes) => bytes,
            // Not cached: a virus scanner holding the file does not change its stamp.
            Err(e) => return Some(Arc::new(Err(format!("Cannot read this report: {e}")))),
        };
        let parsed: Parsed = Arc::new(if bytes.len() as u64 > REPORT_BYTES_MAX {
            Err("This report is too large to show".to_owned())
        } else {
            String::from_utf8(bytes)
                .map_err(|e| format!("Cannot read this report: {e}"))
                .and_then(|text| kit::parse(&text))
        });
        lock().insert(dir, (meta.len(), changed, Arc::clone(&parsed)));
        Some(parsed)
    }
}

/// `results.json` of `run`. Neither it nor the run folder may be a link or a junction, which
/// would read from elsewhere.
fn report_file(harness: &Harness, run: &str) -> Option<(PathBuf, Metadata)> {
    let mut file = harness.reports.join(run);
    if !std::fs::symlink_metadata(&file).ok()?.is_dir() {
        return None;
    }
    file.push("results.json");
    let meta = std::fs::symlink_metadata(&file).ok()?;
    meta.is_file().then_some((file, meta))
}

/// At most one byte over the cap, however much the file grew since its size was `len`.
fn read_capped(file: &Path, len: u64) -> std::io::Result<Vec<u8>> {
    let limit = REPORT_BYTES_MAX + 1;
    let mut bytes = Vec::with_capacity(usize::try_from(len.min(limit)).unwrap_or(0));
    File::open(file)?.take(limit).read_to_end(&mut bytes)?;
    Ok(bytes)
}

/// What the daemon keeps for `e2e.*`: parsed reports, folder watches and the runs it started.
#[derive(Default)]
pub struct E2eHub {
    pub reports: Reports,
    watches: Mutex<Watches>,
    /// By reports folder: the kit runs one at a time there.
    active: Mutex<HashMap<PathBuf, Active>>,
}

#[derive(Default)]
struct Watches {
    live: HashMap<E2eTarget, Watched>,
    /// How often each target was released.
    released: HashMap<E2eTarget, u64>,
}

struct Watched {
    /// The reports folder the target reads; several targets may share one.
    reports: PathBuf,
    _watch: Watch,
}

/// A run Mkrew started and that has not left a report yet.
#[derive(Debug, Clone)]
pub struct Active {
    pub session_id: Ulid,
    pub scope: Vec<String>,
    /// The end of its run folder's name.
    pub name: String,
    pub started_at: i64,
    /// Stop sent its Ctrl+C: a second one could cost the report.
    pub stopping: bool,
}

impl E2eHub {
    /// Watches the harness's reports for `target`, or its `e2e/` until `reports/` exists. The
    /// client asks `e2e.runs` after each change, which watches anew: the folder may be another
    /// one by then, also under the same path. `asked` is the target's [`E2eHub::generation`]
    /// when that request was read: a release read since then wins.
    pub fn watch(
        &self,
        target: E2eTarget,
        harness: &Harness,
        asked: u64,
        on_change: impl Fn() + Send + 'static,
    ) {
        let dir = harness.watched();
        let mut watches = self.watches();
        if watches.released.get(&target).copied().unwrap_or(0) != asked {
            return;
        }
        match watch_dir(dir, on_change) {
            Ok(watch) => {
                let watched = Watched {
                    reports: harness.reports.clone(),
                    _watch: watch,
                };
                watches.live.insert(target, watched);
            }
            Err(e) => tracing::warn!(dir = %dir.display(), "e2e reports are not watched: {e}"),
        }
    }

    /// `e2e.changed` to every watched target that reads `reports`, and to `origin`, which may
    /// not be watched. Each once, `origin` last.
    pub fn announce(&self, events: &broadcast::Sender<Event>, reports: &Path, origin: E2eTarget) {
        let others: Vec<E2eTarget> = (self.watches().live.iter())
            .filter(|(target, watched)| **target != origin && watched.reports == reports)
            .map(|(target, _)| *target)
            .collect();
        for target in others.into_iter().chain([origin]) {
            let _ = events.send(Event::E2eChanged(target));
        }
    }

    pub fn generation(&self, target: &E2eTarget) -> u64 {
        self.watches().released.get(target).copied().unwrap_or(0)
    }

    pub fn release(&self, target: &E2eTarget) {
        let mut watches = self.watches();
        watches.live.remove(target);
        *watches.released.entry(*target).or_default() += 1;
    }

    fn watches(&self) -> MutexGuard<'_, Watches> {
        self.watches.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn active(&self, harness: &Harness) -> Option<Active> {
        let active = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        active.get(&harness.reports).cloned()
    }

    pub fn set_active(&self, harness: &Harness, run: Active) {
        let mut active = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        active.insert(harness.reports.clone(), run);
    }

    /// Marks the run of `session_id` as being stopped; `false` when a Stop already did.
    pub fn begin_stop(&self, harness: &Harness, session_id: Ulid) -> bool {
        let mut active = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        match active.get_mut(&harness.reports) {
            Some(run) if run.session_id == session_id => {
                !std::mem::replace(&mut run.stopping, true)
            }
            _ => false,
        }
    }

    /// Forgets the run of `session_id`; a newer run that replaced it stays. `false` when
    /// there was nothing to forget.
    pub fn clear_active(&self, harness: &Harness, session_id: Ulid) -> bool {
        let mut active = self.active.lock().unwrap_or_else(PoisonError::into_inner);
        let ours = (active.get(&harness.reports)).is_some_and(|run| run.session_id == session_id);
        if ours {
            active.remove(&harness.reports);
        }
        ours
    }
}

/// The run called `name` wrote its report.
pub fn reported(harness: &Harness, name: &str) -> bool {
    (std::fs::read_dir(&harness.reports)
        .into_iter()
        .flatten()
        .flatten())
    .any(|entry| {
        let folder = entry.file_name();
        let folder = folder.to_string_lossy();
        kit::is_run_name(&folder)
            && folder.ends_with(&format!("-{name}"))
            && entry.path().join("results.json").is_file()
    })
}

/// The last `count` lines a session's terminal showed, from its log.
pub fn last_lines(log: &Path, count: usize) -> Vec<String> {
    const TAIL: u64 = 64 * 1024;
    let mut bytes = Vec::new();
    if let Ok(mut file) = File::open(log) {
        let size = file.metadata().map_or(0, |meta| meta.len());
        // A failed seek or read leaves the lines out; there is nothing better to show.
        if file
            .seek(SeekFrom::Start(size.saturating_sub(TAIL)))
            .is_ok()
        {
            let _ = file.take(TAIL).read_to_end(&mut bytes);
        }
    }
    // Drawn again, so escape codes and rewritten lines read as the user saw them.
    let mut screen = Emulator::new(200, 60);
    screen.advance(&bytes);
    screen.last_lines(count)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::GitCli;
    use std::time::Duration;

    fn harness(root: &Path) -> Harness {
        std::fs::create_dir_all(root.join("e2e/reports")).unwrap();
        std::fs::write(root.join("e2e/e2e.config.ts"), "").unwrap();
        Harness::find(&GitCli, root).unwrap()
    }

    fn report(harness: &Harness, run: &str, text: &str) {
        let dir = harness.reports.join(run);
        std::fs::create_dir_all(dir.join("shots/A-001/v")).unwrap();
        std::fs::write(dir.join("results.json"), text).unwrap();
        std::fs::write(dir.join("shots/A-001/v/01-x.png"), b"png").unwrap();
        std::fs::write(dir.join("trace.zip"), b"zip").unwrap();
    }

    fn good(run: &str) -> String {
        format!(
            r#"{{"run":"{run}","status":"passed","cases":[{{"id":"A-001","feature":"a","result":"PASS"}}]}}"#
        )
    }

    fn git(dir: &Path, args: &[&str]) {
        let done = std::process::Command::new("git")
            .arg("-C")
            .arg(dir)
            .args([
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(done.status.success(), "{done:?}");
    }

    #[test]
    fn no_config_means_no_harness() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("e2e")).unwrap();
        assert!(Harness::find(&GitCli, dir.path()).is_none());
    }

    #[test]
    fn a_worktree_reads_the_reports_of_the_main_one() {
        let dir = tempfile::tempdir().unwrap();
        let (main, tree) = (dir.path().join("main"), dir.path().join("tree"));
        std::fs::create_dir_all(main.join("web/e2e")).unwrap();
        std::fs::write(main.join("web/e2e/e2e.config.ts"), "").unwrap();
        git(&main, &["init", "-q", "-b", "main"]);
        git(&main, &["add", "."]);
        git(&main, &["commit", "-q", "-m", "one"]);
        git(
            &main,
            &[
                "worktree",
                "add",
                "-q",
                "-b",
                "feat",
                tree.to_str().unwrap(),
            ],
        );
        // The project is a subfolder of the repository.
        let found = Harness::find(&GitCli, &tree.join("web")).unwrap();
        let same = |a: &Path, b: &Path| {
            assert_eq!(
                dunce::canonicalize(a).unwrap(),
                dunce::canonicalize(b).unwrap()
            );
        };
        same(found.reports.parent().unwrap(), &main.join("web/e2e"));
        same(&found.e2e, &tree.join("web/e2e"));
    }

    #[test]
    fn runs_are_listed_newest_first_and_at_most_fifty() {
        let dir = tempfile::tempdir().unwrap();
        let harness = harness(dir.path());
        for n in 10..65 {
            let run = format!("2026-12-26-1402{n}-smoke");
            report(&harness, &run, &good(&run));
        }
        std::fs::create_dir(harness.reports.join("2026-12-26-150000-running")).unwrap();
        std::fs::create_dir(harness.reports.join("stack")).unwrap();
        let rows = Reports::default().list(&harness);
        assert_eq!(rows.len(), 50);
        assert_eq!(rows[0].run, "2026-12-26-140264-smoke");
    }

    #[test]
    fn a_broken_report_keeps_its_row() {
        let dir = tempfile::tempdir().unwrap();
        let harness = harness(dir.path());
        report(&harness, "2026-12-26-140210-smoke", "{\"run\": \"2026-");
        report(
            &harness,
            "2026-12-26-140209-smoke",
            &good("2026-12-26-140209-smoke"),
        );
        let reports = Reports::default();
        let rows = reports.list(&harness);
        assert_eq!(rows[0].run, "2026-12-26-140210-smoke");
        assert!(
            rows[0]
                .problem
                .as_deref()
                .unwrap()
                .contains("Cannot read this report")
        );
        assert_eq!(rows[1].problem, None);
        // A report written again is read again.
        report(
            &harness,
            "2026-12-26-140210-smoke",
            &good("2026-12-26-140210-smoke"),
        );
        assert_eq!(reports.list(&harness)[0].problem, None);
    }

    #[test]
    fn a_run_names_its_folder_and_the_specs_that_exist() {
        let dir = tempfile::tempdir().unwrap();
        let harness = harness(dir.path());
        let run = "2026-12-26-140210-smoke";
        report(&harness, run, &good(run));
        let reports = Reports::default();
        assert_eq!(reports.read(&harness, run).unwrap().cases[0].spec, None);
        std::fs::create_dir_all(harness.e2e.join("features/a")).unwrap();
        std::fs::write(harness.e2e.join("features/a/A-001.spec.ts"), "").unwrap();
        let read = reports.read(&harness, run).unwrap();
        assert_eq!(
            read.cases[0].spec.as_deref(),
            Some("e2e/features/a/A-001.spec.ts")
        );
        assert!(
            read.dir.ends_with(run) && !read.dir.contains('\\'),
            "{}",
            read.dir
        );
        assert!(reports.read(&harness, "latest").is_err());
    }

    #[test]
    fn only_pngs_of_a_listed_run_are_served() {
        let dir = tempfile::tempdir().unwrap();
        let harness = harness(dir.path());
        let run = "2026-12-26-140210-smoke";
        report(&harness, run, &good(run));
        std::fs::write(dir.path().join("secret.png"), b"x").unwrap();
        assert!(shot_file(&harness, run, "shots/A-001/v/01-x.png").is_some());
        for (run, path) in [
            (run, "trace.zip"),
            (run, "results.json"),
            (run, "shots/../trace.zip"),
            (run, "shots/../../../../secret.png"),
            (run, "/shots/A-001/v/01-x.png"),
            (run, "shots/A-001/v/gone.png"),
            ("latest", "shots/A-001/v/01-x.png"),
            ("..", "shots/A-001/v/01-x.png"),
        ] {
            assert!(shot_file(&harness, run, path).is_none(), "{run} {path}");
        }
        let absolute = dir.path().join("secret.png");
        assert!(shot_file(&harness, run, absolute.to_str().unwrap()).is_none());
    }

    #[test]
    #[cfg(unix)]
    fn a_link_out_of_the_run_is_not_served() {
        let dir = tempfile::tempdir().unwrap();
        let harness = harness(dir.path());
        let run = "2026-12-26-140210-smoke";
        report(&harness, run, &good(run));
        std::fs::write(dir.path().join("secret.png"), b"x").unwrap();
        let link = harness.reports.join(run).join("shots/link.png");
        std::os::unix::fs::symlink(dir.path().join("secret.png"), link).unwrap();
        assert!(shot_file(&harness, run, "shots/link.png").is_none());
    }

    #[test]
    fn features_are_the_case_files() {
        let dir = tempfile::tempdir().unwrap();
        let harness = harness(dir.path());
        assert!(features(&harness).is_empty());
        std::fs::create_dir(harness.e2e.join("cases")).unwrap();
        let names = [
            "leave.yaml",
            "auth.yaml",
            "auth.yml",
            "pay.yml",
            "notes.md",
            "bad name.yaml",
        ];
        for name in names {
            std::fs::write(harness.e2e.join("cases").join(name), "").unwrap();
        }
        assert_eq!(features(&harness), ["auth", "leave", "pay"]);
    }

    #[test]
    fn a_case_file_ending_in_yml_is_named() {
        let dir = tempfile::tempdir().unwrap();
        let harness = harness(dir.path());
        let run = "2026-12-26-140210-smoke";
        report(&harness, run, &good(run));
        std::fs::create_dir(harness.e2e.join("cases")).unwrap();
        std::fs::write(harness.e2e.join("cases/a.yml"), "").unwrap();
        let read = |reports: &Reports| reports.read(&harness, run).unwrap().cases.remove(0);
        let reports = Reports::default();
        assert_eq!(
            read(&reports).cases_file.as_deref(),
            Some("e2e/cases/a.yml")
        );
        std::fs::write(harness.e2e.join("cases/a.yaml"), "").unwrap();
        assert_eq!(read(&reports).cases_file, None);
    }

    fn run_with_secret(dir: &Path) -> (Harness, &'static str) {
        let harness = harness(dir);
        let run = "2026-12-26-140210-smoke";
        report(&harness, run, &good(run));
        std::fs::create_dir(dir.join("outside")).unwrap();
        std::fs::write(dir.join("outside/secret.png"), b"x").unwrap();
        (harness, run)
    }

    /// A junction needs no special right, unlike a symlink.
    #[cfg(windows)]
    fn junction(link: &Path, target: &Path) {
        use std::os::windows::process::CommandExt;
        let native = |path: &Path| path.to_str().unwrap().replace('/', "\\");
        let done = std::process::Command::new("cmd")
            .raw_arg(format!(
                r#"/c mklink /J "{}" "{}""#,
                native(link),
                native(target)
            ))
            .output()
            .unwrap();
        assert!(done.status.success(), "{done:?}");
    }

    #[test]
    #[cfg(windows)]
    fn a_junction_out_of_the_run_is_not_served() {
        let dir = tempfile::tempdir().unwrap();
        let (harness, run) = run_with_secret(dir.path());
        let outside = dir.path().join("outside");
        let folder = harness.reports.join(run);
        junction(&folder.join("shots/out"), &outside);
        assert!(shot_file(&harness, run, "shots/out/secret.png").is_none());
        // `shots` itself leads elsewhere.
        std::fs::remove_dir_all(folder.join("shots")).unwrap();
        junction(&folder.join("shots"), &outside);
        assert!(shot_file(&harness, run, "shots/secret.png").is_none());
        // So does the whole run folder.
        let other = "2026-12-26-140211-smoke";
        let elsewhere = dir.path().join("elsewhere");
        std::fs::create_dir_all(elsewhere.join("shots")).unwrap();
        std::fs::write(elsewhere.join("results.json"), good(other)).unwrap();
        std::fs::write(elsewhere.join("shots/secret.png"), b"x").unwrap();
        junction(&harness.reports.join(other), &elsewhere);
        assert!(shot_file(&harness, other, "shots/secret.png").is_none());
        // std does not call a junction a folder unless it follows it.
        let link = std::fs::symlink_metadata(harness.reports.join(other)).unwrap();
        assert!(!link.is_dir() && link.file_type().is_symlink());
        let reports = Reports::default();
        let rows = reports.list(&harness);
        assert_eq!(rows.iter().map(|row| &row.run).collect::<Vec<_>>(), [run]);
        assert!(reports.read(&harness, other).is_err());
    }

    #[test]
    #[cfg(unix)]
    fn a_linked_report_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let harness = harness(dir.path());
        let run = "2026-12-26-140210-smoke";
        report(&harness, run, &good(run));
        let file = harness.reports.join(run).join("results.json");
        std::fs::rename(&file, dir.path().join("elsewhere.json")).unwrap();
        std::os::unix::fs::symlink(dir.path().join("elsewhere.json"), &file).unwrap();
        let reports = Reports::default();
        assert!(reports.list(&harness).is_empty());
        assert!(reports.read(&harness, run).is_err());
        assert!(shot_file(&harness, run, "shots/A-001/v/01-x.png").is_none());
    }

    /// As a virus scanner does for a moment: the file is there but cannot be opened.
    #[test]
    #[cfg(windows)]
    fn a_report_that_could_not_be_opened_is_read_again() {
        use std::os::windows::fs::OpenOptionsExt;
        let dir = tempfile::tempdir().unwrap();
        let harness = harness(dir.path());
        let run = "2026-12-26-140210-smoke";
        report(&harness, run, &good(run));
        let reports = Reports::default();
        let held = std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(harness.reports.join(run).join("results.json"))
            .unwrap();
        let problem = reports.list(&harness)[0].problem.clone().unwrap();
        assert!(problem.contains("Cannot read this report"), "{problem}");
        drop(held);
        assert_eq!(reports.list(&harness)[0].problem, None);
    }

    #[test]
    #[cfg(windows)]
    fn windows_path_tricks_are_not_served() {
        let dir = tempfile::tempdir().unwrap();
        let (harness, run) = run_with_secret(dir.path());
        let shots = harness.reports.join(run).join("shots");
        std::fs::write(shots.join("t.zip"), b"zip").unwrap();
        // Alternate data streams that do exist.
        std::fs::write(shots.join("t.zip:s.png"), b"x").unwrap();
        std::fs::write(shots.join("A-001/v/01-x.png:s.png"), b"x").unwrap();
        let up = r"shots\..\..\..\..\outside\secret.png";
        // Without the guard this path opens the file outside.
        assert!(harness.reports.join(run).join(up).is_file());
        for path in [
            "shots/t.zip:s.png",
            "shots/A-001/v/01-x.png:s.png",
            up,
            r"C:shots\A-001\v\01-x.png",
            r"\shots\A-001\v\01-x.png",
            r"\\localhost\c$\secret.png",
            "//localhost/c$/secret.png",
        ] {
            assert!(shot_file(&harness, run, path).is_none(), "{path}");
        }
    }

    #[test]
    fn only_a_png_file_under_shots_of_a_reported_run_is_served() {
        let dir = tempfile::tempdir().unwrap();
        let (harness, run) = run_with_secret(dir.path());
        let folder = harness.reports.join(run);
        std::fs::write(folder.join("top.png"), b"x").unwrap();
        std::fs::create_dir(folder.join("shots/folder.png")).unwrap();
        assert!(shot_file(&harness, run, "top.png").is_none());
        assert!(shot_file(&harness, run, "shots/folder.png").is_none());
        std::fs::remove_file(folder.join("results.json")).unwrap();
        assert!(shot_file(&harness, run, "shots/A-001/v/01-x.png").is_none());
    }

    #[test]
    #[cfg(unix)]
    fn a_link_to_a_trace_is_not_served() {
        let dir = tempfile::tempdir().unwrap();
        let (harness, run) = run_with_secret(dir.path());
        let shots = harness.reports.join(run).join("shots");
        std::fs::write(shots.join("video.webm"), b"x").unwrap();
        std::os::unix::fs::symlink(shots.join("video.webm"), shots.join("video.png")).unwrap();
        assert!(shot_file(&harness, run, "shots/video.png").is_none());
    }

    #[test]
    fn a_shot_past_the_windows_path_limit_is_served() {
        let dir = tempfile::tempdir().unwrap();
        let (harness, run) = run_with_secret(dir.path());
        let path = format!("shots/{0}/{0}/01-x.png", "v".repeat(120));
        // Verbatim, so writing it needs no long-path setting.
        let file = std::fs::canonicalize(harness.reports.join(run)).unwrap();
        let file = path.split('/').fold(file, |dir, part| dir.join(part));
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, b"png").unwrap();
        assert!(shot_file(&harness, run, &path).is_some());
    }

    #[test]
    fn a_report_over_the_cap_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let harness = harness(dir.path());
        let run = "2026-12-26-140210-smoke";
        let pad = " ".repeat(usize::try_from(REPORT_BYTES_MAX).unwrap());
        report(&harness, run, &(good(run) + &pad));
        let rows = Reports::default().list(&harness);
        assert_eq!(
            rows[0].problem.as_deref(),
            Some("This report is too large to show")
        );
    }

    #[test]
    fn a_late_clear_leaves_a_newer_run() {
        let dir = tempfile::tempdir().unwrap();
        let harness = harness(dir.path());
        let hub = E2eHub::default();
        let run = |session_id| Active {
            session_id,
            scope: vec!["smoke".to_owned()],
            name: "mkrew-x".to_owned(),
            started_at: 0,
            stopping: false,
        };
        let (old, new) = (Ulid::new(), Ulid::new());
        hub.set_active(&harness, run(old));
        hub.set_active(&harness, run(new));
        hub.clear_active(&harness, old);
        assert_eq!(hub.active(&harness).map(|r| r.session_id), Some(new));
        hub.clear_active(&harness, new);
        assert!(hub.active(&harness).is_none());
    }

    #[tokio::test]
    async fn a_reports_folder_made_again_is_watched_again() {
        let dir = tempfile::tempdir().unwrap();
        let harness = harness(dir.path());
        let hub = E2eHub::default();
        let target = E2eTarget {
            project_id: Ulid::new(),
            worktree_task_id: None,
        };
        hub.watch(target, &harness, 0, || {});
        std::fs::remove_dir(&harness.reports).unwrap();
        std::fs::create_dir(&harness.reports).unwrap();
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        hub.watch(target, &harness, 0, move || {
            let _ = tx.send(());
        });
        std::fs::create_dir(harness.reports.join("new")).unwrap();
        let told = tokio::time::timeout(Duration::from_secs(10), rx.recv()).await;
        assert_eq!(told, Ok(Some(())));
    }

    #[test]
    fn the_last_lines_of_a_long_log_are_its_end() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("s.log");
        let text: String = (0..20_000).map(|n| format!("line {n}\r\n")).collect();
        std::fs::write(&log, text).unwrap();
        assert_eq!(last_lines(&log, 2), ["line 19998", "line 19999"]);
    }

    #[tokio::test]
    async fn a_release_is_not_undone_by_an_older_watch() {
        let dir = tempfile::tempdir().unwrap();
        let harness = harness(dir.path());
        let hub = E2eHub::default();
        let target = E2eTarget {
            project_id: Ulid::new(),
            worktree_task_id: None,
        };
        // `e2e.runs` was read, then `e2e.release`, then the job of the first one ran.
        let asked = hub.generation(&target);
        hub.release(&target);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<()>();
        hub.watch(target, &harness, asked, move || {
            let _ = tx.send(());
        });
        // A watch that was not installed drops its callback at once.
        let told = tokio::time::timeout(Duration::from_secs(10), rx.recv()).await;
        assert_eq!(told, Ok(None));
    }
}
