//! One scan of a workspace or of a task's worktree: every repo in it, what the branch adds, and what
//! is gone (spec 8.2, 8.4, 8.5).

use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use mkrew_core::security::close::{Coverage, is_fixed};
use mkrew_core::security::finding;
use mkrew_core::security::osv::Dependency;
use mkrew_core::security::severity::Rating;
use mkrew_protocol::security::{
    Advisory, Category, Detail, Finding, Impact, Place, Scanner, ScannerRun, ScannerState,
};
use mkrew_store::SeenFinding;
use tokio::sync::watch;
use ulid::Ulid;

use super::process::{self, End};
use super::rules::Rules;
use super::scan::{self, Part, Report, Tools};
use crate::git::{self, GitBackend};
use crate::{files, git_view, worktree};

/// What to scan and with what.
pub struct Job {
    pub git: Arc<dyn GitBackend>,
    /// The workspace folder, or its folder in a task's worktree.
    pub dir: PathBuf,
    /// `project.base_ref`.
    pub base_ref: Option<String>,
    pub tools: Tools,
    pub rules: Rules,
    /// Versions of the source and secret scanners, for the cache of base scans.
    pub versions: String,
    /// `<data>/security`: work folders and base checkouts.
    pub work: PathBuf,
}

/// Fingerprints of earlier base scans.
pub trait BaseCache: Send + Sync {
    fn get(&self, key: &str) -> Option<Vec<String>>;
    fn put(&self, key: &str, fingerprints: &[String]);
}

#[derive(Debug)]
pub struct Outcome {
    pub scanners: Vec<ScannerRun>,
    pub seen: Vec<SeenFinding>,
    pub base_note: Option<String>,
    /// What was looked for; empty = everything.
    categories: Vec<Category>,
    repos: Vec<Covered>,
}

/// How far each scanner looked in one repo. Paths are relative to the workspace.
#[derive(Debug)]
struct Covered {
    prefix: String,
    source: Coverage,
    dependencies: Coverage,
    secrets: Coverage,
}

/// A folder that must not outlive the scan.
struct WorkFolder(PathBuf);

impl WorkFolder {
    fn new(parent: &Path) -> io::Result<Self> {
        let path = parent.join(Ulid::new().to_string());
        std::fs::create_dir_all(&path)?;
        Ok(Self(path))
    }
}

impl Drop for WorkFolder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A base checkout; Git forgets it with the folder.
struct Checkout {
    git: Arc<dyn GitBackend>,
    repo: PathBuf,
    path: PathBuf,
}

impl Drop for Checkout {
    fn drop(&mut self) {
        if (self.git.base_worktree_remove(&self.repo, &self.path)).is_ok() {
            return;
        }
        // Without the folder Git forgets the entry. No `worktree prune`: that would also drop the
        // user's own worktrees on a drive that is not there now.
        let _ = std::fs::remove_dir_all(&self.path);
        if let Err(e) = self.git.base_worktree_remove(&self.repo, &self.path) {
            tracing::debug!("base checkout not known to Git: {e}");
        }
    }
}

async fn blocking<T: Send + 'static>(
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
) -> io::Result<T> {
    tokio::task::spawn_blocking(work)
        .await
        .unwrap_or_else(|e| Err(io::Error::other(e)))
}

/// Runs the job. A canceled scan gives scanners in the state `Canceled` and must not be saved.
pub async fn run(
    job: Arc<Job>,
    cache: Arc<dyn BaseCache>,
    cancel: watch::Receiver<bool>,
) -> io::Result<Outcome> {
    let this = Arc::clone(&job);
    let repos = blocking(move || {
        let dir = &this.dir;
        // Gitleaks calls a missing folder clean.
        if !dir.is_dir() {
            let message = format!("{} is missing", dir.display());
            return Err(io::Error::new(io::ErrorKind::NotFound, message));
        }
        let mut repos = files::child_repos(dir);
        if repos.is_empty() || matches!(this.git.repo(dir), Ok(Some(_))) {
            repos.insert(0, String::new());
        }
        let mut next = 0;
        while let Some(repo) = repos.get(next).cloned() {
            for name in submodules(&this, &folder(dir, &repo))? {
                let path = format!("{}{name}", prefix(&repo));
                if !repos.contains(&path) {
                    repos.push(path);
                }
            }
            next += 1;
        }
        Ok(repos)
    })
    .await?;
    let mut outcome = Outcome {
        scanners: (Scanner::ALL.into_iter())
            .filter(|s| s.is_for(&job.tools.categories))
            .map(|scanner| ScannerRun {
                scanner,
                state: ScannerState::NothingToCheck,
                note: String::new(),
                unread: Vec::new(),
            })
            .collect(),
        seen: Vec::new(),
        base_note: None,
        categories: job.tools.categories.clone(),
        repos: Vec::new(),
    };
    for repo in &repos {
        // Those inside this one are scanned on their own.
        let others: Vec<String> = (repos.iter())
            .filter(|o| *o != repo)
            .filter_map(|o| Some(o.strip_prefix(&prefix(repo))?.to_owned()))
            .collect();
        scan_repo(&job, repo, &others, &*cache, &cancel, &mut outcome).await?;
        if *cancel.borrow() {
            break;
        }
    }
    Ok(outcome)
}

fn folder(dir: &Path, repo: &str) -> PathBuf {
    if repo.is_empty() {
        dir.to_owned()
    } else {
        dir.join(repo)
    }
}

/// What the paths of `repo` get in front to be relative to the workspace.
fn prefix(repo: &str) -> String {
    if repo.is_empty() {
        String::new()
    } else {
        format!("{repo}/")
    }
}

/// Whether Git can be asked about `dir`, the workspace or a repo in it. The folder of a submodule
/// that is not checked out has no `.git`, and Git would answer for the repo around it.
fn has_git(job: &Job, dir: &Path) -> io::Result<bool> {
    if dir != job.dir && dir.starts_with(&job.dir) && !dir.join(".git").exists() {
        return Ok(false);
    }
    Ok(job.git.repo(dir)?.is_some())
}

/// The submodules of the repo at `dir`. Git lists them like files, and answers no question about
/// paths below them, checked out or not.
fn submodules(job: &Job, dir: &Path) -> io::Result<Vec<String>> {
    if !has_git(job, dir)? {
        return Ok(Vec::new());
    }
    let mut names = job.git.tracked_files(dir)?;
    names.retain(|name| std::fs::symlink_metadata(dir.join(name)).is_ok_and(|m| m.is_dir()));
    Ok(names)
}

/// The findings of `open` (with their fingerprints) that `outcome` proves gone.
pub fn fixed(dir: &Path, open: &[(String, Finding)], outcome: &Outcome) -> Vec<Ulid> {
    let seen: HashSet<&str> = outcome
        .seen
        .iter()
        .map(|s| s.fingerprint.as_str())
        .collect();
    let gone = open.iter().filter(|(fingerprint, f)| {
        if !Category::of(&f.detail).is_in(&outcome.categories) {
            return false;
        }
        let path = f.place.path.as_str();
        // The longest prefix: `be/x.py` belongs to the repo `be`, not to the workspace's own.
        let covered = (outcome.repos.iter())
            .filter(|r| path.starts_with(&r.prefix))
            .max_by_key(|r| r.prefix.len());
        let Some(covered) = covered else { return false };
        let (rules, coverage) = match &f.detail {
            Detail::Source { rules, .. } => (rules.as_slice(), &covered.source),
            Detail::Secret { .. } => (&[][..], &covered.secrets),
            Detail::Dependency { .. } => (&[][..], &covered.dependencies),
        };
        !seen.contains(fingerprint.as_str())
            // No access is not gone.
            && is_fixed(rules, path, dir.join(path).try_exists().unwrap_or(true), coverage)
    });
    gone.map(|(_, f)| f.id).collect()
}

async fn scan_repo(
    job: &Arc<Job>,
    repo: &str,
    others: &[String],
    cache: &dyn BaseCache,
    cancel: &watch::Receiver<bool>,
    outcome: &mut Outcome,
) -> io::Result<()> {
    let (dir, prefix) = (folder(&job.dir, repo), prefix(repo));
    let before = listed(job, &dir).await?;
    let names: Vec<String> = before.keys().cloned().collect();
    let empty = names.is_empty();
    let work = WorkFolder::new(&job.work)?;
    let mut report = scan::scan(&job.tools, &dir, &names, &work.0, cancel.clone()).await?;
    let tree_changed = listed(job, &dir).await? != before;
    drop_foreign(job, &dir, others, &mut report).await?;
    // Opengrep fills the matched text into a message; Mkrew's rules are tested not to ask for it.
    for m in &mut report.source.found.matches {
        if !job.rules.shipped.contains(&m.rule) {
            m.message.clone_from(&m.rule);
        }
    }

    let chosen = &job.tools.categories;
    // Code that nobody checked must not pass for clean.
    if !chosen.is_empty()
        && matches!(
            report.source.state,
            ScannerState::Done | ScannerState::NothingToCheck
        )
        && Scanner::Opengrep.is_for(chosen)
        && scan::has_code_without_rule(&report.source, &dir, &names)
    {
        report.source.note = scan::NO_RULE.into();
    }
    let mut covered = coverage(&job.rules, chosen, &report, names, &prefix, tree_changed);
    covered.prefix.clone_from(&prefix);
    // Gitleaks says nothing about it.
    if empty && report.secrets.state == ScannerState::Done {
        report.secrets.state = ScannerState::NothingToCheck;
    }
    for run in &mut outcome.scanners {
        let (state, note, unread) = state_of(&report, run.scanner);
        // The state that says most about what may be missing.
        if weight(state) > weight(run.state) {
            run.state = state;
        }
        if run.note.is_empty() {
            note.clone_into(&mut run.note);
        }
        run.unread
            .extend(unread.iter().map(|p| format!("{prefix}{p}")));
    }
    let mut seen = findings(&dir, &prefix, report).await?;
    if !*cancel.borrow() {
        match base(job, repo, &dir, &prefix, cache, cancel).await {
            Ok((base, note)) => {
                mark_new(&mut seen, &base);
                outcome.base_note = outcome.base_note.take().or(note);
            }
            Err(why) => outcome.base_note = Some(why),
        }
    }
    outcome.seen.append(&mut seen);
    outcome.repos.push(covered);
    Ok(())
}

fn weight(state: ScannerState) -> u8 {
    match state {
        ScannerState::NothingToCheck => 0,
        ScannerState::Queued | ScannerState::Running | ScannerState::Done => 1,
        ScannerState::Partial => 2,
        ScannerState::Failed => 3,
        ScannerState::Canceled => 4,
    }
}

type State<'a> = (ScannerState, &'a str, &'a [String]);

fn state_of(r: &Report, scanner: Scanner) -> State<'_> {
    fn of<T>(p: &Part<T>) -> State<'_> {
        (p.state, &p.note, &p.unread)
    }
    match scanner {
        Scanner::Opengrep => of(&r.source),
        Scanner::OsvScanner => of(&r.dependencies),
        Scanner::Gitleaks => of(&r.secrets),
    }
}

/// The files Git does not ignore (all files that are not hidden or ignored without Git), with what
/// changes when somebody writes one.
async fn listed(
    job: &Arc<Job>,
    dir: &Path,
) -> io::Result<HashMap<String, Option<(SystemTime, u64)>>> {
    let (job, dir) = (Arc::clone(job), dir.to_owned());
    blocking(move || {
        let names = if has_git(&job, &dir)? {
            let mut names = job.git.tracked_files(&dir)?;
            names.extend(job.git.untracked_files(&dir)?);
            names
        } else {
            let walk = ignore::WalkBuilder::new(&dir)
                .build()
                .filter_map(Result::ok);
            walk.filter(|e| e.file_type().is_some_and(|t| t.is_file()))
                .filter_map(|e| {
                    let path = e.path().strip_prefix(&dir).ok()?;
                    Some(path.to_string_lossy().replace('\\', "/"))
                })
                .collect()
        };
        let stamp = |name: &String| {
            let meta = std::fs::metadata(dir.join(name)).ok()?;
            Some((meta.modified().ok()?, meta.len()))
        };
        Ok(names.into_iter().map(|n| (n.clone(), stamp(&n))).collect())
    })
    .await
}

/// Drops results in files Git ignores and in the child repos, which are scanned on their own.
async fn drop_foreign(
    job: &Arc<Job>,
    dir: &Path,
    others: &[String],
    report: &mut Report,
) -> io::Result<()> {
    let mut paths: Vec<String> = Vec::new();
    paths.extend(
        report
            .source
            .found
            .matches
            .iter()
            .map(|m| m.place.path.clone()),
    );
    paths.extend(report.secrets.found.iter().map(|m| m.place.path.clone()));
    let lockfiles = &report.dependencies.found.lockfiles;
    paths.extend(report.dependencies.unread.iter().chain(lockfiles).cloned());
    let foreign = |path: &str| {
        let below = |rest: &str| rest.is_empty() || rest.starts_with('/');
        others
            .iter()
            .any(|o| path.strip_prefix(o.as_str()).is_some_and(below))
    };
    // First, because Git fails on a path below a submodule.
    paths.retain(|p| !foreign(p));
    paths.sort();
    paths.dedup();
    let (job, dir) = (Arc::clone(job), dir.to_owned());
    let ignored: HashSet<String> = blocking(move || {
        Ok(if has_git(&job, &dir)? {
            job.git.ignored(&dir, &paths)?.into_iter().collect()
        } else {
            HashSet::new()
        })
    })
    .await?;
    let keep = |path: &str| !ignored.contains(path) && !foreign(path);
    (report.source.found.matches).retain(|m| keep(&m.place.path));
    report.secrets.found.retain(|m| keep(&m.place.path));
    let dependencies = &mut report.dependencies;
    dependencies.found.found.retain(|d| keep(&d.lockfile));
    dependencies.found.lockfiles.retain(|p| keep(p));
    dependencies.unread.retain(|p| keep(p));
    // A broken lockfile in an ignored folder does not make the scan incomplete.
    let only_those = dependencies.unread.is_empty() && dependencies.note.is_empty();
    if dependencies.state == ScannerState::Partial && only_those {
        dependencies.state = ScannerState::Done;
    }
    Ok(())
}

fn coverage(
    rules: &Rules,
    chosen: &[Category],
    r: &Report,
    names: Vec<String>,
    prefix: &str,
    tree_changed: bool,
) -> Covered {
    let all = |paths: &[String]| paths.iter().map(|p| format!("{prefix}{p}")).collect();
    let of = |state, read: &[String], unread: &[String]| Coverage {
        finished: matches!(
            state,
            ScannerState::Done | ScannerState::Partial | ScannerState::NothingToCheck
        ),
        tree_changed,
        rules: None,
        read: all(read),
        unread: all(unread),
    };
    Covered {
        prefix: String::new(),
        source: Coverage {
            rules: Some(rules.proving(chosen)),
            ..of(r.source.state, &r.source.found.scanned, &r.source.unread)
        },
        dependencies: of(
            r.dependencies.state,
            &r.dependencies.found.lockfiles,
            &r.dependencies.unread,
        ),
        // Gitleaks names neither the files it read nor those it skipped.
        secrets: Coverage {
            finished: r.secrets.state == ScannerState::Done,
            ..of(r.secrets.state, &names, &[])
        },
    }
}

/// Names the matches. Paths get `prefix` first, so equal files of two repos stay apart.
async fn findings(dir: &Path, prefix: &str, report: Report) -> io::Result<Vec<SeenFinding>> {
    let (dir, prefix) = (dir.to_owned(), prefix.to_owned());
    blocking(move || {
        let Report {
            source,
            dependencies,
            secrets,
        } = report;
        let add = |place: &mut Place| place.path.insert_str(0, &prefix);
        let mut matches = source.found.matches;
        for m in &mut matches {
            add(&mut m.place);
            m.flow.iter_mut().for_each(add);
        }
        let mut secrets = secrets.found;
        secrets.iter_mut().for_each(|m| add(&mut m.place));
        let texts: HashMap<String, String> = (matches.iter())
            .map(|m| m.place.path.clone())
            .collect::<HashSet<_>>()
            .into_iter()
            .filter_map(|path| {
                let bytes = std::fs::read(dir.join(&path[prefix.len()..])).ok()?;
                Some((path, String::from_utf8_lossy(&bytes).into_owned()))
            })
            .collect();
        let lines = |p: &Place| {
            let count = p.end_line.checked_sub(p.start_line)? as usize + 1;
            let first = p.start_line.checked_sub(1)? as usize;
            let lines: Vec<&str> = texts
                .get(&p.path)?
                .lines()
                .skip(first)
                .take(count)
                .collect();
            Some(lines.join("\n"))
        };
        let mut seen: Vec<SeenFinding> = Vec::new();
        for f in finding::of_source(matches, lines) {
            seen.push(SeenFinding {
                fingerprint: f.fingerprint,
                detail: Detail::Source {
                    rules: f.rules,
                    cwe: f.cwe,
                    message: f.message,
                    flow: f.flow,
                },
                severity: f.rating.severity,
                rated: f.rating.rated,
                impact: Impact::NotAssessed,
                code: f.code,
                place: f.place,
                new_in_branch: None,
            });
        }
        for f in finding::of_secrets(secrets) {
            seen.push(SeenFinding {
                fingerprint: f.fingerprint,
                detail: Detail::Secret { rule: f.rule },
                severity: SECRET.severity,
                rated: SECRET.rated,
                impact: Impact::NotAssessed,
                code: None,
                place: f.place,
                new_in_branch: None,
            });
        }
        seen.extend((dependencies.found.found.into_iter()).map(|d| dependency(d, &prefix)));
        Ok(seen)
    })
    .await
}

/// Gitleaks gives no severity; a secret is always High (spec 6.2).
const SECRET: Rating = Rating {
    severity: mkrew_protocol::security::Severity::High,
    rated: true,
};

fn dependency(d: Dependency, prefix: &str) -> SeenFinding {
    let lockfile = format!("{prefix}{}", d.lockfile);
    let rating = d.rating();
    let advisories = d.advisories.iter().map(|a| Advisory {
        id: a.id.clone(),
        aliases: a.aliases.clone(),
        summary: a.summary.clone(),
        severity: a.rating.severity,
        rated: a.rating.rated,
        fixed: a.fixed.clone(),
    });
    SeenFinding {
        fingerprint: finding::dependency_fingerprint(&d, &lockfile),
        detail: Detail::Dependency {
            advisories: advisories.collect(),
            ecosystem: d.ecosystem,
            name: d.name,
            versions: d.versions,
            target: d.target,
        },
        severity: rating.severity,
        rated: rating.rated,
        impact: d.impact,
        code: None,
        place: Place {
            path: lockfile,
            start_line: 1,
            end_line: 1,
        },
        new_in_branch: None,
    }
}

/// What the merge base holds already.
enum Base {
    /// The working tree is the base.
    Same,
    Known {
        fingerprints: HashSet<String>,
        /// Packages of the base with their advisories.
        dependencies: HashMap<String, HashSet<String>>,
        /// Files of the base that were not read completely.
        unread: HashSet<String>,
    },
}

/// In the cache an unread file stands among the fingerprints, with this in front.
const UNREAD: &str = "unread:";

fn mark_new(seen: &mut [SeenFinding], base: &Base) {
    for s in seen {
        let new = match (base, &s.detail) {
            (Base::Same, _) => false,
            // The branch is at fault for an advisory its version brings, also in an old package.
            (Base::Known { dependencies, .. }, Detail::Dependency { advisories, .. }) => {
                let known = dependencies.get(&s.fingerprint);
                advisories
                    .iter()
                    .any(|a| known.is_none_or(|k| !k.contains(&a.id)))
            }
            (Base::Known { fingerprints, .. }, _) => !fingerprints.contains(&s.fingerprint),
        };
        // Gitleaks names no unread file, so these are not its.
        let unread_file = match (base, &s.detail) {
            (Base::Same, _) | (_, Detail::Secret { .. }) => false,
            (Base::Known { unread, .. }, _) => unread.contains(&s.place.path),
        };
        s.new_in_branch = (!new || !unread_file).then_some(new);
    }
}

/// With a note when the comparison may be wrong. `Err`: why there is nothing to compare with. Both
/// are for the user.
async fn base(
    job: &Arc<Job>,
    repo: &str,
    dir: &Path,
    prefix: &str,
    cache: &dyn BaseCache,
    cancel: &watch::Receiver<bool>,
) -> Result<(Base, Option<String>), String> {
    let name = if repo.is_empty() {
        String::new()
    } else {
        format!("{repo}: ")
    };
    let failed = |e: io::Error| {
        tracing::warn!("base scan failed: {e}");
        format!("{name}The base could not be scanned.")
    };
    let (this, at) = (Arc::clone(job), dir.to_owned());
    let found = blocking(move || {
        let git = &this.git;
        if !has_git(&this, &at)? {
            return Ok(Err("This folder is not in a Git repository."));
        }
        let Some(head) = git.head(&at)? else {
            return Ok(Err("There is no commit yet."));
        };
        let configured = this.base_ref.as_deref();
        let Some((_, base)) = git_view::resolve_base(&**git, &at, configured)? else {
            return Ok(Err("There is no base branch to compare with."));
        };
        let Some(base) = git.merge_base(&at, &head, &base)? else {
            return Ok(Err("The branch shares no commit with its base."));
        };
        let same = base == head && git.uncommitted(&at, true)?.is_empty();
        Ok(Ok((base, same)))
    });
    let commit = match found.await.map_err(failed)? {
        Err(why) => return Err(format!("{name}{why}")),
        Ok((_, true)) => return Ok((Base::Same, None)),
        Ok((commit, false)) => commit,
    };

    let work = WorkFolder::new(&job.work).map_err(failed)?;
    let (tree, hooks) = (work.0.join("base"), work.0.join("no-hooks"));
    std::fs::create_dir_all(&hooks).map_err(failed)?;
    let mut key = format!("{repo}|{commit}|{}|{}", job.versions, job.rules.hash);
    if !job.tools.categories.is_empty() {
        key.push_str(&format!("|{:?}", job.tools.categories));
    }
    let known = cache.get(&key);
    let mut tools = job.tools.clone();
    if known.is_some() {
        // Packages are always looked up again: an advisory may be newer than the last look.
        (tools.opengrep, tools.gitleaks) = (None, None);
    }
    // Before Git starts: a checkout that is stopped halfway has to go, too.
    let checkout = Checkout {
        git: Arc::clone(&job.git),
        repo: dir.to_owned(),
        path: tree.clone(),
    };
    let asked = |scanner: Scanner| scanner.is_for(&job.tools.categories);
    let result = async {
        if known.is_some() && !asked(Scanner::OsvScanner) {
            return Ok((Vec::new(), Vec::new(), true));
        }
        let command = git::base_checkout(dir, &tree, &commit, &hooks);
        match process::run(command, scan::LIMITS, None, cancel.clone()).await? {
            End::Exited { code: Some(0), .. } => {}
            _ => return Err(io::Error::other("no checkout of the base")),
        }
        let (git, at) = (Arc::clone(&job.git), dir.to_owned());
        let folder =
            blocking(move || Ok(worktree::project_dir(&*git, &at, &tree)?.unwrap_or(tree))).await?;
        // The branch may have added the folder.
        if !folder.is_dir() {
            return Ok((Vec::new(), Vec::new(), true));
        }
        let names: Vec<String> = listed(job, &folder).await?.into_keys().collect();
        let mut report = scan::scan(&tools, &folder, &names, &work.0, cancel.clone()).await?;
        drop_foreign(job, &folder, &[], &mut report).await?;
        let bad = |s| matches!(s, ScannerState::Failed | ScannerState::Canceled);
        let source = known.is_none() && (bad(report.source.state) || bad(report.secrets.state));
        if source || bad(report.dependencies.state) {
            return Err(io::Error::other("a scanner did not finish"));
        }
        // A note stands for something missed that has no name.
        let whole = report.dependencies.note.is_empty()
            && (known.is_some()
                || (report.source.note.is_empty()
                    && (!asked(Scanner::Gitleaks) || report.secrets.state == ScannerState::Done)));
        let unread = report
            .source
            .unread
            .iter()
            .chain(&report.dependencies.unread);
        let unread: Vec<String> = unread.map(|p| format!("{prefix}{p}")).collect();
        Ok((findings(&folder, prefix, report).await?, unread, whole))
    }
    .await;
    // Git runs here, so not on this thread; before the work folder goes.
    let _ = tokio::task::spawn_blocking(move || drop(checkout)).await;
    let (found, unread, whole) = result.map_err(failed)?;
    let (mut entries, mut dependencies) = (Vec::new(), HashMap::new());
    for s in found {
        match s.detail {
            Detail::Dependency { advisories, .. } => {
                let ids = advisories.into_iter().map(|a| a.id).collect();
                dependencies.insert(s.fingerprint, ids);
            }
            _ => entries.push(s.fingerprint),
        }
    }
    let entries = known.unwrap_or_else(|| {
        entries.extend(unread.iter().map(|p| format!("{UNREAD}{p}")));
        if whole {
            cache.put(&key, &entries);
        }
        entries
    });
    let mut unread: HashSet<String> = unread.into_iter().collect();
    unread.extend(
        entries
            .iter()
            .filter_map(|e| Some(e.strip_prefix(UNREAD)?.to_owned())),
    );
    let note = format!("{name}The base was not read completely, so old findings may show as new.");
    let base = Base::Known {
        fingerprints: entries.into_iter().collect(),
        dependencies,
        unread,
    };
    Ok((base, (!whole).then_some(note)))
}
