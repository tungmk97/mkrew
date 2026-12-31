//! The scans that wait and run, the scanners' install, and saving what was found.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use mkrew_core::Paths;
use mkrew_protocol::security::{
    Category, Download, InstallProgress, Scan, Scanner, ScannerInfo, ScannerRun, ScannerState,
    SecurityChangedEvent, SecurityStatus, SecurityTarget,
};
use mkrew_protocol::{Event, Project};
use tokio::sync::watch;
use tokio::task::JoinHandle;
use ulid::Ulid;

use super::install::{self, InstallError, Package};
use super::rules::{self, Rules};
use super::scan::Tools;
use super::workspace::{self, BaseCache, Job, Outcome};
use crate::session::Hub;
use crate::settings::SettingsHolder;

/// At most 4 `security.changed` a second while a download runs.
const PROGRESS_EVERY: Duration = Duration::from_millis(250);
/// Another folder with `mkrew` and `third-party` (tests).
pub const ENV_RULES: &str = "MKREW_SECURITY_RULES";

pub struct Security {
    hub: Arc<Hub>,
    settings: Arc<SettingsHolder>,
    /// `<data>/scanners`.
    scanners: PathBuf,
    /// `<data>/security`.
    work: PathBuf,
    state: Mutex<State>,
    /// Held by the scan that runs; the others wait in order.
    turn: tokio::sync::Mutex<()>,
}

#[derive(Default)]
struct State {
    active: Vec<Active>,
    installing: Option<InstallProgress>,
    install_error: Option<String>,
    /// The user stopped the install.
    stop_install: bool,
    stopping: bool,
}

impl State {
    /// The scan of `target` that nobody stopped.
    fn running(&self, target: SecurityTarget) -> Option<Scan> {
        let mut active = self.active.iter();
        let found = active.find(|a| a.is(target) && !*a.cancel.borrow());
        found.map(|a| a.scan.clone())
    }
}

struct Active {
    scan: Scan,
    cancel: watch::Sender<bool>,
    task: Option<JoinHandle<()>>,
}

impl Active {
    fn is(&self, t: SecurityTarget) -> bool {
        (self.scan.project_id, self.scan.task_id) == (t.project_id, t.task_id)
    }
}

/// The store as the cache of base scans.
struct Cache {
    hub: Arc<Hub>,
    project: Ulid,
}

impl BaseCache for Cache {
    fn get(&self, key: &str) -> Option<Vec<String>> {
        let known = lock(&self.hub.store).security_base(self.project, key);
        known.unwrap_or_else(|e| {
            tracing::warn!("base cache not read: {e}");
            None
        })
    }

    fn put(&self, key: &str, fingerprints: &[String]) {
        let now = now_ms();
        let saved = lock(&self.hub.store).save_security_base(self.project, key, fingerprints, now);
        if let Err(e) = saved {
            tracing::warn!("base cache not saved: {e}");
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}

/// The scanners for `chosen`, all in `state`.
fn runs(chosen: &[Category], state: ScannerState, note: &str) -> Vec<ScannerRun> {
    let run = |scanner| ScannerRun {
        scanner,
        state,
        note: note.to_owned(),
        unread: Vec::new(),
    };
    (Scanner::ALL.into_iter())
        .filter(|s| s.is_for(chosen))
        .map(run)
        .collect()
}

/// `security-rules` next to the program, else the one of the source tree (`cargo run`).
fn shipped_rules() -> PathBuf {
    if let Some(path) = std::env::var_os(ENV_RULES).filter(|v| !v.is_empty()) {
        return path.into();
    }
    let beside = std::env::current_exe().ok().and_then(|exe| {
        let exe = std::fs::canonicalize(&exe).unwrap_or(exe);
        let bin = exe.parent()?;
        // `bin/` beside `security-rules/`; in the macOS bundle `MacOS/` beside `Resources/`.
        let places = ["../security-rules", "../Resources/security-rules"];
        let found = places.iter().map(|p| bin.join(p)).find(|p| p.is_dir())?;
        dunce::canonicalize(found).ok()
    });
    beside.unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("security-rules"))
}

impl Security {
    pub fn new(hub: Arc<Hub>, settings: Arc<SettingsHolder>, paths: &Paths) -> Arc<Self> {
        Arc::new(Self {
            hub,
            settings,
            scanners: paths.scanners_dir(),
            work: paths.security_dir(),
            state: Mutex::default(),
            turn: tokio::sync::Mutex::new(()),
        })
    }

    /// Deletes what a killed daemon left behind. Blocking; before the first scan.
    pub fn clean(&self) {
        for left in [&self.work, &self.scanners] {
            for entry in std::fs::read_dir(left).into_iter().flatten().flatten() {
                let name = entry.file_name();
                if left == &self.work || name.to_string_lossy().starts_with(".install-") {
                    let _ = std::fs::remove_dir_all(entry.path());
                }
            }
        }
    }

    fn changed(&self, project_id: Option<Ulid>) {
        let event = Event::SecurityChanged(SecurityChangedEvent { project_id });
        let _ = self.hub.events.send(event);
    }

    fn custom(&self, scanner: Scanner) -> Option<PathBuf> {
        let s = self.settings.current().security;
        let path = match scanner {
            Scanner::Opengrep => s.opengrep,
            Scanner::OsvScanner => s.osv_scanner,
            Scanner::Gitleaks => s.gitleaks,
        };
        (!path.trim().is_empty()).then(|| PathBuf::from(path.trim()))
    }

    /// The program to start, and what names its version.
    fn program(&self, scanner: Scanner) -> Option<(PathBuf, String)> {
        if let Some(path) = self.custom(scanner) {
            let changed = std::fs::metadata(&path).ok()?.modified().ok();
            let version = format!("{}@{changed:?}", path.display());
            return Some((path, version));
        }
        let p = own_package(scanner)?;
        let program = install::installed(&p, &self.scanners)?;
        Some((program, p.version.to_owned()))
    }

    pub fn status(&self) -> SecurityStatus {
        let scanners = Scanner::ALL.map(|scanner| ScannerInfo {
            scanner,
            installed: self.program(scanner).is_some(),
            custom: self.custom(scanner).map(|p| p.display().to_string()),
            download: own_package(scanner).map(|p| Download {
                version: p.version.to_owned(),
                license: p.license.to_owned(),
                url: p.url,
                size: p.size,
            }),
        });
        let state = lock(&self.state);
        SecurityStatus {
            scanners: scanners.into(),
            installing: state.installing,
            install_error: state.install_error.clone(),
        }
    }

    /// Downloads what is missing, one after the other. A second call while one runs does nothing.
    pub fn install(self: &Arc<Self>) {
        let missing: Vec<Package> = (Scanner::ALL.into_iter())
            .filter(|s| self.custom(*s).is_none() && self.program(*s).is_none())
            .filter_map(own_package)
            .collect();
        {
            let mut state = lock(&self.state);
            let Some(first) = missing.first().filter(|_| state.installing.is_none()) else {
                return;
            };
            state.install_error = None;
            state.stop_install = false;
            state.installing = Some(InstallProgress {
                scanner: first.scanner,
                done: 0,
                total: first.size,
            });
        }
        self.changed(None);
        let this = Arc::clone(self);
        // No task of the runtime: a stalled download would hold up the end of the daemon.
        std::thread::spawn(move || {
            let done = missing.iter().try_for_each(|p| this.install_one(p));
            let mut state = lock(&this.state);
            state.installing = None;
            state.install_error = install_error(done);
            drop(state);
            this.changed(None);
        });
    }

    pub fn cancel_install(&self) {
        lock(&self.state).stop_install = true;
    }

    fn install_one(&self, p: &Package) -> Result<(), InstallError> {
        let last = std::cell::Cell::new(None::<Instant>);
        let stop = AtomicBool::new(false);
        let progress = |done| {
            if last.get().is_some_and(|at| at.elapsed() < PROGRESS_EVERY) {
                return;
            }
            last.set(Some(Instant::now()));
            let mut state = lock(&self.state);
            stop.store(state.stopping || state.stop_install, Ordering::Relaxed);
            state.installing = Some(InstallProgress {
                scanner: p.scanner,
                done,
                total: p.size,
            });
            drop(state);
            self.changed(None);
        };
        install::install(p, &self.scanners, &progress, &stop).map(drop)
    }

    /// Reads programs and rules. `Err` is for the user. Blocking.
    fn prepare(&self, categories: Vec<Category>) -> Result<(Tools, Rules, String), String> {
        let programs = Scanner::ALL.map(|s| self.program(s));
        // One that is missing is Failed in the result; the others still work.
        if programs.iter().all(Option::is_none) {
            return Err("The scanners are not installed.".into());
        }
        let settings = self.settings.current().security;
        let shipped = shipped_rules();
        let folders = vec![shipped.join("mkrew"), shipped.join("third-party")];
        let own = Some(settings.rules_dir.trim()).filter(|d| !d.is_empty());
        let rules = rules::load(folders, own.map(PathBuf::from))
            .map_err(|e| format!("The rules cannot be read: {e}"))?;
        let [opengrep, osv_scanner, gitleaks] = programs;
        let version =
            |p: &Option<(PathBuf, String)>| p.as_ref().map_or("-".into(), |p| p.1.clone());
        let versions = format!("{}|{}", version(&opengrep), version(&gitleaks));
        let (folders, rule_files) = rules.pick(&categories);
        let tools = Tools {
            opengrep: opengrep.map(|p| p.0),
            osv_scanner: osv_scanner.map(|p| p.0),
            gitleaks: gitleaks.map(|p| p.0),
            rules: folders,
            rule_files,
            categories,
            osv_offline: settings.osv_offline,
        };
        Ok((tools, rules, versions))
    }

    pub fn active(&self, target: SecurityTarget) -> Option<Scan> {
        let state = lock(&self.state);
        // The newest: one that was stopped may still be ending.
        let found = state.active.iter().rev().find(|a| a.is(target));
        found.map(|a| a.scan.clone())
    }

    /// Queues a scan of `dir`. `Err` is for the user.
    pub async fn scan(
        self: &Arc<Self>,
        project: Project,
        task_id: Option<Ulid>,
        dir: PathBuf,
        categories: Vec<Category>,
    ) -> Result<Scan, String> {
        let categories = Category::normal(categories);
        let target = SecurityTarget {
            project_id: project.id,
            task_id,
        };
        let running = lock(&self.state).running(target);
        if let Some(scan) = running {
            return Ok(scan);
        }
        let this = Arc::clone(self);
        let chosen = categories.clone();
        let (tools, rules, versions) = tokio::task::spawn_blocking(move || this.prepare(chosen))
            .await
            .map_err(|e| e.to_string())??;
        let job = Arc::new(Job {
            git: Arc::clone(&self.hub.git),
            dir,
            base_ref: project.base_ref,
            tools,
            rules,
            versions,
            work: self.work.clone(),
        });
        let scan = Scan {
            id: Ulid::new(),
            project_id: project.id,
            task_id,
            started_at: now_ms(),
            ended_at: None,
            scanners: runs(&categories, ScannerState::Queued, ""),
            categories,
            base_note: None,
        };
        {
            let mut state = lock(&self.state);
            if state.stopping {
                return Err("Mkrew is stopping.".into());
            }
            // Another client was faster while the rules were read.
            if let Some(scan) = state.running(target) {
                return Ok(scan);
            }
            let (cancel, canceled) = watch::channel(false);
            let work = Arc::clone(self).work(scan.clone(), job, canceled);
            // Under the lock: the task removes its entry, so the entry has to be there first.
            state.active.push(Active {
                scan: scan.clone(),
                cancel,
                task: Some(tokio::spawn(work)),
            });
        }
        self.changed(Some(project.id));
        Ok(scan)
    }

    async fn work(
        self: Arc<Self>,
        mut scan: Scan,
        job: Arc<Job>,
        mut canceled: watch::Receiver<bool>,
    ) {
        let project = scan.project_id;
        let turn = tokio::select! {
            turn = self.turn.lock() => Some(turn),
            _ = canceled.wait_for(|c| *c) => None,
        };
        if turn.is_some() {
            scan.started_at = now_ms();
            scan.scanners = runs(&scan.categories, ScannerState::Running, "");
            for a in &mut lock(&self.state).active {
                if a.scan.id == scan.id {
                    a.scan = scan.clone();
                }
            }
            self.changed(Some(project));
            let cache = Arc::new(Cache {
                hub: Arc::clone(&self.hub),
                project,
            });
            let result = workspace::run(Arc::clone(&job), cache, canceled.clone()).await;
            if !*canceled.borrow() {
                let this = Arc::clone(&self);
                let ended = scan.clone();
                let saved = tokio::task::spawn_blocking(move || this.save(ended, &job.dir, result));
                if let Err(e) = saved.await {
                    tracing::error!("security scan not saved: {e}");
                }
            }
        }
        drop(turn);
        lock(&self.state).active.retain(|a| a.scan.id != scan.id);
        self.changed(Some(project));
    }

    fn save(&self, mut scan: Scan, dir: &Path, result: io::Result<Outcome>) {
        scan.ended_at = Some(now_ms());
        let store = || lock(&self.hub.store);
        let saved = match result {
            Ok(outcome) => {
                scan.scanners.clone_from(&outcome.scanners);
                scan.base_note.clone_from(&outcome.base_note);
                // Others wait for the store, so not while the disk is asked about files.
                let open = store().open_security_findings(scan.project_id);
                open.and_then(|open| {
                    let fixed = workspace::fixed(dir, &open, &outcome);
                    store().save_security_scan(&scan, &outcome.seen, &fixed)
                })
            }
            // Saved too: an old "No findings" must not stand for a scan that failed.
            Err(e) => {
                tracing::warn!("security scan failed: {e}");
                let note = format!("The scan could not run: {}.", e.kind());
                scan.scanners = runs(&scan.categories, ScannerState::Failed, &note);
                store().save_security_scan(&scan, &[], &[])
            }
        };
        if let Err(e) = saved {
            tracing::error!("security scan not saved: {e}");
        }
    }

    pub fn cancel(&self, target: SecurityTarget) {
        for a in lock(&self.state).active.iter().filter(|a| a.is(target)) {
            let _ = a.cancel.send(true);
        }
    }

    /// Ends the scan of `target` and waits until it has let go of the folder.
    pub async fn stop(&self, target: SecurityTarget) {
        while self.active(target).is_some() {
            // Again each time: another client may start one meanwhile.
            self.cancel(target);
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// Ends every scan and waits until its processes and base checkout are gone.
    pub async fn shutdown(&self) {
        let tasks: Vec<_> = {
            let mut state = lock(&self.state);
            state.stopping = true;
            let end = |a: &mut Active| {
                let _ = a.cancel.send(true);
                a.task.take()
            };
            state.active.iter_mut().filter_map(end).collect()
        };
        for task in tasks {
            let _ = task.await;
        }
    }
}

/// What the user reads about an install that ended; nothing when they stopped it.
fn install_error(done: Result<(), InstallError>) -> Option<String> {
    let error = done.err()?;
    (!matches!(error, InstallError::Canceled)).then(|| error.to_string())
}

fn own_package(scanner: Scanner) -> Option<Package> {
    install::package(scanner, std::env::consts::OS, std::env::consts::ARCH)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stopped_install_is_no_error() {
        assert_eq!(install_error(Ok(())), None);
        assert_eq!(install_error(Err(InstallError::Canceled)), None);
        let broken = InstallError::Unpack("it is missing".into());
        assert!(install_error(Err(broken)).is_some());
    }
}
