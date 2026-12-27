# Security scan, plan 4: UI - Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A Security tab in the right panel lists the problems of the workspace with their severity and the impact of their fix, and a Finding pane shows one of them with its code and its fix.

**Architecture:** `mkrew_ui::security_view` decides everything without GPUI: groups, order, filter, texts, masking and what a scan did not check.
`shell/security.rs` loads the data and draws the tab; `shell/finding_pane.rs` draws the pane, one per workspace, like the diff.
The engine gains three things the tab needs: it names source files that were not read, it says when there was no code for the rules, and a download can be stopped.

**Tech Stack:** Rust, GPUI, the widgets and tokens of `mkrew-ui`. No new dependency.

**Spec:** `docs/superpowers/specs/2026-12-26-security-scan-design.md`, sections 10, 12 and 13.

## Before Task 1

- [ ] **Work on the branch `feat/security-ui`** in `.worktrees/security-probe`. It starts at `master` `0afe57ef`. If `master` moved, run `git merge master` first.
- [ ] **Take the next free numbers.** This plan writes protocol `74` and ADR `0138`; there is no migration. If `master` has them already, use the next free ones in `PROTOCOL_VERSION`, the ADR file, `docs/SPEC.md`, `docs/HUMAN_CHECKS.md` and `docs/PROGRESS.md`.
- [ ] **Check the disk:** `df -h /c`. A full verify needs up to 17 GB.
- [ ] **Know the shared `target`.** Other worktrees build into the same folder and can replace `target/debug/mkrew-daemon.exe`, `mk.exe` and `mkrew-fakeagent.exe` between your build and your test. While this plan was written that gave 13 false failures ("daemon speaks 71", "It ended with code 2."). Before you believe a failed integration test, build the helpers again and look inside them:

````bash
export CARGO_INCREMENTAL=0 CARGO_TARGET_DIR=C:/Users/NguyenTung/Workspace/PersonalProject/mkrew-build-kit/mkrew/target
cargo build -p mkrew-ui -p mkrew-cli -p mkrew-fakeagent -p mkrew-daemon --bins -j 4
grep -ac MKREW_FAKE_SCANNER $CARGO_TARGET_DIR/debug/mkrew-fakeagent.exe      # not 0
grep -ac security.cancel_install $CARGO_TARGET_DIR/debug/mkrew-daemon.exe    # not 0 after Task 2
````

If a running process holds `mkrew-daemon.exe` ("Access is denied"), rename it to `mkrew-daemon.<time>.locked-old.exe` and build again. Never stop the process.

## How this plan was checked

All code below ran as a draft, and the blocks here were made from its commits, one per task.
The blocks were then taken out of this file, applied to `0afe57ef`, and gave the same tree as the draft, but for the four theme snapshots that a command in Task 4 writes.
`cargo fmt --check` and `cargo clippy --workspace --all-targets -- -D warnings` are clean after each of Tasks 1 to 6.
At the end these tests passed: core, protocol, UI and `mk` in full, the daemon's security tests with the fake scanners.
The app ran in a sandbox with the real scanners on Windows: download with progress, Cancel, the scan that starts by itself, new and existing findings, an incomplete scan, "Code changed", ignore with a reason, fixed and ignored lists, a finding that is gone, a folder with nothing to check, a restart, 255 findings, and a panel of 240 px. Dark and light were both looked at, not every state in both.
Opengrep was compared with the file list on 1,694 real source files: none was missing without a reason.
Not run: `scripts/verify.sh`, the other daemon tests, macOS, Linux, a detached window, and a project of the user.

## How the spec is read here

- **The tab covers the workspace folder.** Scans of a task's worktree stay in `mk security scan --task`. The user agreed.
- **No Verify and no Fix button.** An agent cannot do them yet; a dead button would say otherwise. The user agreed.
- **The panel tabs are icons with a tooltip**, as since ADR 0110, so the labels of spec 10.1 do not exist.
- **"View log" is "Show files".** Mkrew keeps no log of a scanner; the names of the files that were not read are what helps.
- **Confidence has no mark in a row.** Every finding is Suspected until an agent verifies it.
- **The reason for Ignore is a field in the pane**, not a dialog: the finding stays readable while the user writes.
- **"Package names are sent to osv.dev." is shown also with `osv_offline = true`.** It errs on the safe side.
- **Minified files and the folders of other people's code** (`node_modules`, `vendor`, virtual environments) do not count as "not read". Otherwise no scan of such a repo would ever be complete.
- **With no scanner installed** the Scan button turns into "Download and scan", also when there are old results. That happens after an update of Mkrew brings newer scanners.

## Not in this plan

- Verify and fix with an agent, verdicts, and the impact an agent reports: the next plan.
- "Code changed" after a restart: it is known only while the app runs.
- Four known limits of the engine: a submodule update shows its problems as old when its new commit is already on its own main; an unreadable file in an ignored folder keeps Secrets incomplete; a file edited between the scan and the naming can reopen an ignored finding for one scan; a refused removal of a worktree has already stopped its scan.
- Export, schedules and the merge gate: part 3.

## Global Constraints

- App texts are English. Colors, spacing, radius and font sizes only from `theme.rs`; `.pressable(..)` and the shared widgets, never `.hover(` or `.cursor_pointer()` on their own.
- Severity always has an icon, a color and the word. Impact is text without color; High adds a warning icon.
- "No findings" never appears after a scan that is not complete.
- A line that holds a secret is never drawn. No source text goes into a log, a toast or the saved layout.
- No test uses the network, a real scanner or a real agent.
- No `unwrap` or `expect` outside tests unless it cannot fail, with a comment. `cargo clippy --workspace --all-targets -- -D warnings` is clean.
- Never pipe a cargo command into `tail` or `head`: it hides the exit code.
- Commit with email `tungnv975@gmail.com`, only the files of the task, no push, no co-author line. No em dash.

## Review Focus

- **A scan that failed or could not read a file finds nothing.** The user must not read "No findings": `a_scan_with_gaps_never_says_no_findings` (Task 3).
- **A `.env` file has several secrets and one is opened.** Its neighbours are masked too: `code_masks_every_secret_line_it_shows` (Task 3).
- **A source file is too large or cannot be opened.** Opengrep says nothing; the scan must name it and close nothing in it: `source_files_opengrep_left_out_are_named`, `a_source_file_that_is_too_large_is_named_and_closes_nothing` (Task 1).
- **The project has no code in a language the rules know.** That is not clean code: `code_without_a_rule_is_nothing_to_check` (Task 1), `what_was_not_there_is_said` (Task 3).
- **The scanners are gone or only some are there.** There is always a way to download or to scan: `the_tab_says_what_the_next_step_is` (Task 3).

## File structure

| File | Job | Task |
|---|---|---|
| `crates/mkrew-daemon/src/security/{scan,workspace}.rs` | Name unread source files; "nothing to check" | 1 |
| `crates/mkrew-cli/src/security.rs` | Say it in `mk security`; sizes as in the app | 1 |
| `crates/mkrew-protocol/src/`, `crates/mkrew-daemon/src/security/hub.rs` | `security.cancel_install` | 2 |
| `crates/mkrew-ui/src/security_view.rs` | Everything the tab and the pane decide | 3 |
| `crates/mkrew-ui/src/theme.rs`, `icons.rs`, `icon/lucide/shield-check.svg` | Severity colors, icon | 4 |
| `crates/mkrew-ui/src/shell/security.rs` | Loading, events, commands, the tab | 5 |
| `crates/mkrew-ui/src/shell/finding_pane.rs`, `split.rs`, `tabs.rs` | The pane and its place in the layout | 6 |
| `docs/` | SPEC, ADR 0138, checks, progress | 7 |

### Task 1: Say what was not checked

Opengrep leaves out files over 300 KB and files it cannot open without a word, and it reports success when no file is in a language of the rules. Both must reach the user.

**Files:**
- Modify: `crates/mkrew-cli/src/security.rs`
- Modify: `crates/mkrew-daemon/src/security/scan.rs`
- Modify: `crates/mkrew-daemon/src/security/scan/tests.rs`
- Modify: `crates/mkrew-daemon/src/security/workspace.rs`
- Modify: `crates/mkrew-daemon/tests/daemon/security.rs`
- Modify: `crates/mkrew-fakeagent/src/scanner.rs`

**Interfaces:**
- Consumes: `scan::{read_opengrep, Part, FOREIGN}`, `workspace::scan_repo`.
- Produces: `ScannerRun.unread` also holds source files; `ScannerState::NothingToCheck` also for `Opengrep` and `Gitleaks`. No type changes.

- [ ] **Step 1: Write the failing tests**

`crates/mkrew-cli/src/security.rs`:

````diff
--- a/crates/mkrew-cli/src/security.rs
+++ b/crates/mkrew-cli/src/security.rs
@@ -342,6 +345,10 @@ mod tests {
     #[test]
     fn only_a_complete_scan_says_no_findings() {
         assert_eq!(report(&list(ScannerState::Done), false), "no findings\n");
+        assert_eq!(
+            report(&list(ScannerState::NothingToCheck), false),
+            "- Opengrep had nothing to check\nno findings\n"
+        );
         let partial = report(&list(ScannerState::Partial), false);
         assert!(partial.contains("not read: api/a.py"), "{partial}");
         assert!(!partial.contains("no findings"), "{partial}");
````

`crates/mkrew-daemon/src/security/scan/tests.rs`:

````diff
--- a/crates/mkrew-daemon/src/security/scan/tests.rs
+++ b/crates/mkrew-daemon/src/security/scan/tests.rs
@@ -66,6 +66,39 @@ fn opengrep_exit_0_with_an_unread_file_is_partial() {
     assert!(!format!("{part:?}{error:?}").contains("secret text"));
 }
 
+#[test]
+fn source_files_opengrep_left_out_are_named() {
+    let dir = tempfile::tempdir().unwrap();
+    let files = [
+        "api/ok.py",
+        "api/big.py",
+        "web/app.tsx",
+        "web/lib.min.js",
+        "node_modules/x/i.js",
+        "pkg/a_test.go",
+        "README.md",
+        "script",
+    ];
+    for file in files {
+        let path = dir.path().join(file);
+        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
+        std::fs::write(path, "x").unwrap();
+    }
+    let mut files: Vec<String> = files.map(str::to_owned).into();
+    files.push("api/deleted.py".into());
+    let ok = dir.path().join("api/ok.py");
+    let json = serde_json::json!({"results": [], "paths": {"scanned": [ok]}, "errors": []});
+    let mut part = read_opengrep(exited(0, &json.to_string(), ""), dir.path());
+    add_not_scanned(&mut part, dir.path(), &files);
+    assert_eq!(part.state, ScannerState::Partial);
+    assert_eq!(part.unread, ["api/big.py", "web/app.tsx"]);
+
+    let mut failed = read_opengrep(exited(2, "", ""), dir.path());
+    add_not_scanned(&mut failed, dir.path(), &files);
+    assert_eq!(failed.state, ScannerState::Failed);
+    assert!(failed.unread.is_empty());
+}
+
 #[test]
 fn osv_scanner_without_network_failed_even_with_an_empty_report() {
     let dir = tempfile::tempdir().unwrap();
````

`crates/mkrew-daemon/tests/daemon/security.rs`:

````diff
--- a/crates/mkrew-daemon/tests/daemon/security.rs
+++ b/crates/mkrew-daemon/tests/daemon/security.rs
@@ -363,6 +363,37 @@ fn a_file_the_base_scan_could_not_read_brings_nothing_new() {
     }
 }
 
+/// A file that grew over the limit is not read any more: its problem is not gone.
+#[test]
+fn a_source_file_that_is_too_large_is_named_and_closes_nothing() {
+    let bench = Bench::new();
+    let (_daemon, mut client, target) = bench.start();
+    scan(&mut client, target);
+    bench.write("api/old.py", &"run(good)\n".repeat(40_000));
+    let list = scan(&mut client, target);
+    let source = &list.last.as_ref().unwrap().scanners[0];
+    assert_eq!(source.state, ScannerState::Partial);
+    assert_eq!(source.unread, ["api/old.py"]);
+    assert_eq!(at(&list, "api/old.py").handling, Handling::Open);
+}
+
+/// No rule reads this language: the scan must not pass for one that found the code clean.
+#[test]
+fn code_without_a_rule_is_nothing_to_check() {
+    let bench = Bench::new();
+    for path in ["api", "ignored"] {
+        std::fs::remove_dir_all(bench.repo.join(path)).unwrap();
+    }
+    bench.write("src/main.rs", "fn main() {}\n");
+    let (_daemon, mut client, target) = bench.start();
+    let list = scan(&mut client, target);
+    let states: Vec<_> = (list.last.unwrap().scanners.iter())
+        .map(|s| s.state)
+        .collect();
+    assert_eq!(states[0], ScannerState::NothingToCheck);
+    assert_eq!(states[2], ScannerState::Done);
+}
+
 #[test]
 fn a_scan_after_a_stop_is_a_new_one() {
     let bench = Bench::new();
````

- [ ] **Step 2: Run them**

````bash
cargo test -p mkrew-daemon -j 4 --lib -- security::scan
````

Expected: it does not compile: `cannot find function add_not_scanned in this scope`.

- [ ] **Step 3: Write it**

`crates/mkrew-cli/src/security.rs`:

````diff
--- a/crates/mkrew-cli/src/security.rs
+++ b/crates/mkrew-cli/src/security.rs
@@ -190,9 +190,10 @@ fn scanner_line(s: &ScannerInfo) -> String {
     let what = match (&s.custom, &s.download) {
         (Some(path), _) => path.clone(),
         (None, Some(d)) => format!(
-            "{}  {} MB  {}  {}",
+            "{}  {:.1} MB  {}  {}",
             d.version,
-            d.size / 1_000_000,
+            // As the app counts them.
+            d.size as f64 / (1024.0 * 1024.0),
             d.license,
             d.url
         ),
@@ -222,10 +223,12 @@ fn report(list: &SecurityList, all: bool) -> String {
             ScannerState::Partial => "did not read everything",
             ScannerState::Failed => "failed",
             ScannerState::Canceled => "was stopped",
-            ScannerState::Queued
-            | ScannerState::Running
-            | ScannerState::Done
-            | ScannerState::NothingToCheck => continue,
+            ScannerState::Queued | ScannerState::Running | ScannerState::Done => continue,
+            ScannerState::NothingToCheck => {
+                let name = scanner_name(s.scanner);
+                out.push_str(&format!("- {name} had nothing to check\n"));
+                continue;
+            }
         };
         complete = false;
         let name = scanner_name(s.scanner);
````

`crates/mkrew-daemon/src/security/scan.rs`:

````diff
--- a/crates/mkrew-daemon/src/security/scan.rs
+++ b/crates/mkrew-daemon/src/security/scan.rs
@@ -1,6 +1,6 @@
 //! One folder, three scanners (spec 8.2, 8.3).
 
-use std::collections::BTreeSet;
+use std::collections::{BTreeSet, HashSet};
 use std::ffi::OsStr;
 use std::io::{self, Read as _};
 use std::path::{Path, PathBuf};
@@ -29,6 +29,12 @@ const RULE_TIMEOUT: &str = "30";
 const SKIPPED: [&str; 4] = ["test", "tests", "build", "dist"];
 /// Code of others: never named as a target.
 const FOREIGN: [&str; 5] = ["node_modules", "vendor", ".venv", "venv", "site-packages"];
+/// Files the rules are for. One of these that Opengrep does not name was not read: it is over
+/// [`MAX_SOURCE_BYTES`], or could not be opened. Opengrep says nothing about either.
+const SOURCE: [&str; 15] = [
+    "py", "pyi", "js", "jsx", "mjs", "cjs", "ts", "tsx", "mts", "cts", "go", "cs", "scala", "java",
+    "swift",
+];
 /// Windows takes 32 767 characters for a whole command line.
 const MAX_TARGET_CHARS: usize = 20_000;
 
@@ -135,7 +141,17 @@ pub async fn scan(
         let command = opengrep(program, &tools.rules, dir, &extra, work);
         let end = process::run(command, LIMITS, None, cancel.clone()).await;
         let at = dir.to_owned();
-        let mut part = off_thread(move || read_opengrep(end, &at)).await;
+        let files = files.to_owned();
+        let read = move || {
+            let mut part = read_opengrep(end, &at);
+            add_not_scanned(&mut part, &at, &files);
+            // No rule is for this code: that is not the same as clean code.
+            if part.state == ScannerState::Done && part.found.scanned.is_empty() {
+                part.state = ScannerState::NothingToCheck;
+            }
+            part
+        };
+        let mut part = off_thread(read).await;
         if !complete && matches!(part.state, ScannerState::Done | ScannerState::Partial) {
             part.state = ScannerState::Partial;
             part.note = "Too many test and build folders to name them all.".into();
@@ -365,6 +381,34 @@ fn read_opengrep(end: io::Result<End>, dir: &Path) -> Part<SourceReport> {
     }
 }
 
+/// Adds the source files of `files` that Opengrep left out without a word. Not the code of others:
+/// a scan would never be complete then.
+fn add_not_scanned(part: &mut Part<SourceReport>, dir: &Path, files: &[String]) {
+    if !matches!(part.state, ScannerState::Done | ScannerState::Partial) {
+        return;
+    }
+    let scanned: HashSet<&str> = part.found.scanned.iter().map(String::as_str).collect();
+    let wanted = |file: &&String| {
+        let name = file.rsplit('/').next().unwrap_or(file);
+        let source = (name.rsplit_once('.')).is_some_and(|(_, end)| SOURCE.contains(&end));
+        source
+            && !scanned.contains(file.as_str())
+            // Opengrep leaves these out by itself.
+            && !name.ends_with(".min.js")
+            && !name.ends_with("_test.go")
+            && !file.split('/').any(|part| FOREIGN.contains(&part))
+            // Not a link, and not a file that is deleted but still in Git's index.
+            && std::fs::symlink_metadata(dir.join(file)).is_ok_and(|m| m.is_file())
+    };
+    let mut missing: Vec<String> = files.iter().filter(wanted).cloned().collect();
+    if missing.is_empty() {
+        return;
+    }
+    missing.sort();
+    part.state = ScannerState::Partial;
+    part.unread.append(&mut missing);
+}
+
 fn replace(dir: &Path, path: &mut String) -> bool {
     match inside(dir, path) {
         Some(relative) => {
````

`crates/mkrew-daemon/src/security/workspace.rs`:

````diff
--- a/crates/mkrew-daemon/src/security/workspace.rs
+++ b/crates/mkrew-daemon/src/security/workspace.rs
@@ -240,6 +240,7 @@ async fn scan_repo(
     let (dir, prefix) = (folder(&job.dir, repo), prefix(repo));
     let before = listed(job, &dir).await?;
     let names: Vec<String> = before.keys().cloned().collect();
+    let empty = names.is_empty();
     let work = WorkFolder::new(&job.work)?;
     let mut report = scan::scan(&job.tools, &dir, &names, &work.0, cancel.clone()).await?;
     let tree_changed = listed(job, &dir).await? != before;
@@ -253,6 +254,10 @@ async fn scan_repo(
 
     let mut covered = coverage(&job.rules, &report, names, &prefix, tree_changed);
     covered.prefix.clone_from(&prefix);
+    // Gitleaks says nothing about it.
+    if empty && report.secrets.state == ScannerState::Done {
+        report.secrets.state = ScannerState::NothingToCheck;
+    }
     for (run, (state, note, unread)) in outcome.scanners.iter_mut().zip(states(&report)) {
         // The state that says most about what may be missing.
         if weight(state) > weight(run.state) {
````

`crates/mkrew-fakeagent/src/scanner.rs`:

````diff
--- a/crates/mkrew-fakeagent/src/scanner.rs
+++ b/crates/mkrew-fakeagent/src/scanner.rs
@@ -125,6 +125,10 @@ fn opengrep(dir: &Path) -> Result<Value> {
         if file.extension().is_none_or(|e| e != "py") {
             continue;
         }
+        // Like the real one, without a word.
+        if std::fs::metadata(&file)?.len() > 300_000 {
+            continue;
+        }
         if !lines_with(&file, "UNREADABLE").is_empty() {
             errors.push(json!({"path": file, "message": "cannot parse"}));
             scanned.push(file);
````

- [ ] **Step 4: Run the tests**

````bash
cargo build -p mkrew-cli -p mkrew-fakeagent -p mkrew-daemon --bins -j 4
cargo test -p mkrew-daemon -j 4 --lib --test daemon -- security
cargo test -p mkrew-cli -j 4 --bins -- security
````

Expected: all pass, 11 of them in the daemon's integration test.

- [ ] **Step 5: Commit**

````bash
cargo fmt --all
git add crates/mkrew-cli/src/security.rs \
  crates/mkrew-daemon/src/security/scan.rs \
  crates/mkrew-daemon/src/security/scan/tests.rs \
  crates/mkrew-daemon/src/security/workspace.rs \
  crates/mkrew-daemon/tests/daemon/security.rs \
  crates/mkrew-fakeagent/src/scanner.rs
git commit -m "feat(daemon): name source files that were not read, and code without a rule"
````

### Task 2: Stop a download

The three scanners are 112 MB. Cancel leaves the ones that are complete and is no error.

**Files:**
- Modify: `crates/mkrew-daemon/src/security/hub.rs`
- Modify: `crates/mkrew-daemon/src/server.rs`
- Modify: `crates/mkrew-protocol/src/lib.rs`
- Modify: `crates/mkrew-protocol/src/message.rs`
- Modify: `crates/mkrew-protocol/src/security/tests.rs`

**Interfaces:**
- Consumes: `hub::Hub::{install, status}`, `InstallError::Canceled`.
- Produces: `Request::SecurityCancelInstall` (`security.cancel_install`, answers `()`), refused by `mk web` like every `security.*`; `PROTOCOL_VERSION` 74.

- [ ] **Step 1: Write the failing tests**

`crates/mkrew-protocol/src/security/tests.rs`:

````diff
--- a/crates/mkrew-protocol/src/security/tests.rs
+++ b/crates/mkrew-protocol/src/security/tests.rs
@@ -18,6 +18,7 @@ fn requests_have_their_names_and_stay_off_the_phone_page() {
     for (request, method) in [
         (Request::SecurityStatus, "security.status"),
         (Request::SecurityInstall, "security.install"),
+        (Request::SecurityCancelInstall, "security.cancel_install"),
         (Request::SecurityScan(target), "security.scan"),
         (Request::SecurityCancel(target), "security.cancel"),
         (Request::SecurityList(target), "security.list"),
````

- [ ] **Step 2: Run them**

````bash
cargo test -p mkrew-protocol -j 4 -- security
````

Expected: it does not compile: `no variant or associated item named SecurityCancelInstall`.

- [ ] **Step 3: Write it**

`crates/mkrew-daemon/src/security/hub.rs`:

````diff
--- a/crates/mkrew-daemon/src/security/hub.rs
+++ b/crates/mkrew-daemon/src/security/hub.rs
@@ -46,6 +46,8 @@ struct State {
     active: Vec<Active>,
     installing: Option<InstallProgress>,
     install_error: Option<String>,
+    /// The user stopped the install.
+    stop_install: bool,
     stopping: bool,
 }
 
@@ -211,6 +213,7 @@ impl Security {
                 return;
             };
             state.install_error = None;
+            state.stop_install = false;
             state.installing = Some(InstallProgress {
                 scanner: first.scanner,
                 done: 0,
@@ -224,12 +227,16 @@ impl Security {
             let done = missing.iter().try_for_each(|p| this.install_one(p));
             let mut state = lock(&this.state);
             state.installing = None;
-            state.install_error = done.err().map(|e| e.to_string());
+            state.install_error = install_error(done);
             drop(state);
             this.changed(None);
         });
     }
 
+    pub fn cancel_install(&self) {
+        lock(&self.state).stop_install = true;
+    }
+
     fn install_one(&self, p: &Package) -> Result<(), InstallError> {
         let last = std::cell::Cell::new(None::<Instant>);
         let stop = AtomicBool::new(false);
@@ -239,7 +246,7 @@ impl Security {
             }
             last.set(Some(Instant::now()));
             let mut state = lock(&self.state);
-            stop.store(state.stopping, Ordering::Relaxed);
+            stop.store(state.stopping || state.stop_install, Ordering::Relaxed);
             state.installing = Some(InstallProgress {
                 scanner: p.scanner,
                 done,
@@ -442,6 +449,25 @@ impl Security {
     }
 }
 
+/// What the user reads about an install that ended; nothing when they stopped it.
+fn install_error(done: Result<(), InstallError>) -> Option<String> {
+    let error = done.err()?;
+    (!matches!(error, InstallError::Canceled)).then(|| error.to_string())
+}
+
 fn own_package(scanner: Scanner) -> Option<Package> {
     install::package(scanner, std::env::consts::OS, std::env::consts::ARCH)
 }
+
+#[cfg(test)]
+mod tests {
+    use super::*;
+
+    #[test]
+    fn a_stopped_install_is_no_error() {
+        assert_eq!(install_error(Ok(())), None);
+        assert_eq!(install_error(Err(InstallError::Canceled)), None);
+        let broken = InstallError::Unpack("it is missing".into());
+        assert!(install_error(Err(broken)).is_some());
+    }
+}
````

`crates/mkrew-daemon/src/server.rs`:

````diff
--- a/crates/mkrew-daemon/src/server.rs
+++ b/crates/mkrew-daemon/src/server.rs
@@ -423,6 +423,10 @@ impl Daemon {
                 self.security.install();
                 (ok(&()), After::Continue)
             }
+            Request::SecurityCancelInstall => {
+                self.security.cancel_install();
+                (ok(&()), After::Continue)
+            }
             Request::SecurityScan(t) => (self.security_scan(t).await, After::Continue),
             Request::SecurityCancel(t) => {
                 self.security.cancel(t);
````

`crates/mkrew-protocol/src/lib.rs`:

````diff
--- a/crates/mkrew-protocol/src/lib.rs
+++ b/crates/mkrew-protocol/src/lib.rs
@@ -22,7 +22,7 @@ pub use message::*;
 pub use schedule::*;
 
 /// Bumped on any incompatible change; `hello` with another value gets `version_mismatch`.
-pub const PROTOCOL_VERSION: u32 = 73;
+pub const PROTOCOL_VERSION: u32 = 74;
 
 /// Errors from encoding or decoding frames.
 #[derive(Debug, thiserror::Error)]
````

`crates/mkrew-protocol/src/message.rs`:

````diff
--- a/crates/mkrew-protocol/src/message.rs
+++ b/crates/mkrew-protocol/src/message.rs
@@ -492,6 +492,9 @@ pub enum Request {
     /// Downloads the missing scanners. Answers at once; `security.changed` events follow.
     #[serde(rename = "security.install")]
     SecurityInstall,
+    /// Stops the download; scanners that are complete stay.
+    #[serde(rename = "security.cancel_install")]
+    SecurityCancelInstall,
     /// Queues a scan and returns it; one that waits or runs already is returned instead.
     #[serde(rename = "security.scan")]
     SecurityScan(SecurityTarget),
@@ -554,6 +557,7 @@ impl Request {
             self,
             Request::SecurityStatus
                 | Request::SecurityInstall
+                | Request::SecurityCancelInstall
                 | Request::SecurityScan(_)
                 | Request::SecurityCancel(_)
                 | Request::SecurityList(_)
````

- [ ] **Step 4: Run the tests**

````bash
cargo test -p mkrew-protocol -p mkrew-daemon -p mkrew-cli -j 4 --lib --bins -- security relay
````

Expected: all pass, also `a_stopped_install_is_no_error`.

- [ ] **Step 5: Commit**

````bash
cargo fmt --all
git add crates/mkrew-daemon/src/security/hub.rs \
  crates/mkrew-daemon/src/server.rs \
  crates/mkrew-protocol/src/lib.rs \
  crates/mkrew-protocol/src/message.rs \
  crates/mkrew-protocol/src/security/tests.rs
git commit -m "feat(protocol): security.cancel_install"
````

### Task 3: Model of the tab and the pane

Pure functions and `SecurityView`, tested without a window. One more test in the daemon keeps the texts of Mkrew's rules in the form this model cuts apart; it passes at once.

**Files:**
- Modify: `crates/mkrew-daemon/src/security/rules.rs`
- Modify: `crates/mkrew-ui/src/lib.rs`
- Create: `crates/mkrew-ui/src/security_view.rs`

**Interfaces:**
- Consumes: `mkrew_protocol::security::*`, `text_box::Input`.
- Produces: `security_view::{SecurityView, Show, Row, Body, Text, CodeLine, missing_scanners, no_scanner, explain, severity_word, impact_word, impact_basis, confidence_word, place_label, place_path, area, state_word, gaps, absent, code, elapsed}`; `SecurityView::{new, loaded, found, finding, git_changed, badge, count, rows, step, body, nothing}`.

- [ ] **Step 1: Write the failing tests**

`crates/mkrew-daemon/src/security/rules.rs`:

````diff
--- a/crates/mkrew-daemon/src/security/rules.rs
+++ b/crates/mkrew-daemon/src/security/rules.rs
@@ -127,6 +127,27 @@ mod tests {
         assert_eq!(rules.folders.len(), 2);
     }
 
+    /// The app splits a message of Mkrew into title, problem and fix (`security_view.rs`).
+    #[test]
+    fn mkrew_messages_say_what_follows_and_how_to_fix_it() {
+        let mut files = Vec::new();
+        collect(&shipped().join("mkrew"), &mut files).unwrap();
+        let mut seen = 0;
+        for file in files {
+            let text = std::fs::read_to_string(&file).unwrap();
+            for rest in text.split("message: >-").skip(1) {
+                let message = rest.split("metadata:").next().unwrap();
+                let words: Vec<&str> = message.split_whitespace().collect();
+                let message = words.join(" ");
+                let (problem, fix) = message.split_once(". ").unwrap();
+                assert!(problem.contains(", so "), "{message}");
+                assert!(fix.ends_with('.'), "{message}");
+                seen += 1;
+            }
+        }
+        assert_eq!(seen, 14);
+    }
+
     /// A message with a metavariable would carry source text, even a password, into the database.
     /// GPL files are not shipped. Mkrew's own rules need no license line.
     #[test]
````

The end of `crates/mkrew-ui/src/security_view.rs`:

````rust
#[cfg(test)]
mod tests {
    use mkrew_protocol::security::{Download, ImpactReport, ScannerInfo};

    use super::*;

    fn source(path: &str, line: u32, severity: Severity, new: Option<bool>) -> Finding {
        Finding {
            id: Ulid::new(),
            project_id: Ulid::nil(),
            detail: Detail::Source {
                rules: vec!["mkrew-fastapi-sql-injection".into()],
                cwe: Some(89),
                message: "Data from a request is part of the SQL text, so a caller can change the \
                          query. Keep the SQL text fixed and pass the value as a bound parameter."
                    .into(),
                flow: vec![],
            },
            severity,
            rated: true,
            impact: ImpactReport::estimated(Impact::NotAssessed),
            handling: Handling::Open,
            ignore_reason: None,
            confidence: Confidence::Suspected,
            place: Place {
                path: path.into(),
                start_line: line,
                end_line: line,
            },
            new_in_branch: new,
            first_seen: 0,
            last_seen: 0,
        }
    }

    fn scan(states: [ScannerState; 3]) -> Scan {
        let scanners = [Scanner::Opengrep, Scanner::OsvScanner, Scanner::Gitleaks];
        Scan {
            id: Ulid::new(),
            project_id: Ulid::nil(),
            task_id: None,
            started_at: 0,
            ended_at: Some(1),
            scanners: (scanners.into_iter().zip(states))
                .map(|(scanner, state)| ScannerRun {
                    scanner,
                    state,
                    note: String::new(),
                    unread: vec![],
                })
                .collect(),
            base_note: None,
        }
    }

    fn view(findings: Vec<Finding>) -> SecurityView {
        let mut view = SecurityView::new(Ulid::nil());
        let list = SecurityList {
            active: None,
            last: Some(scan([ScannerState::Done; 3])),
            findings,
        };
        view.loaded(Ok(list)).unwrap();
        view
    }

    fn paths(view: &SecurityView) -> Vec<String> {
        let findings = &view.found().unwrap().findings;
        (view.rows().iter())
            .map(|row| match row {
                Row::Heading(title, n) => format!("{title} {n}"),
                Row::Finding(at) => place_label(&findings[*at]),
            })
            .collect()
    }

    #[test]
    fn new_ones_come_first_and_then_the_worst() {
        let mut ignored = source("z.py", 1, Severity::Critical, Some(true));
        ignored.handling = Handling::Ignored;
        let mut view = view(vec![
            source("old.py", 1, Severity::Critical, Some(false)),
            source("b.py", 9, Severity::High, Some(true)),
            source("b.py", 2, Severity::High, Some(true)),
            source("a.py", 1, Severity::Critical, Some(true)),
            ignored,
        ]);
        assert_eq!(
            paths(&view),
            [
                "New in this branch 3",
                "a.py:1",
                "b.py:2",
                "b.py:9",
                "Existing 1",
                "old.py:1"
            ]
        );
        assert_eq!(view.badge(), 3);
        view.filter.insert("OLD");
        assert_eq!(paths(&view), ["Existing 1", "old.py:1"]);
        view.filter = Input::default();
        view.show = Show::Ignored;
        assert_eq!(paths(&view), ["Ignored 1", "z.py:1"]);
    }

    #[test]
    fn the_selection_stays_on_its_finding_and_skips_headings() {
        let first = source("b.py", 1, Severity::High, Some(true));
        let last = source("c.py", 1, Severity::High, Some(false));
        let mut view = view(vec![first.clone(), last.clone()]);
        assert_eq!((view.step(true), view.selected), (Some(1), Some(first.id)));
        assert_eq!((view.step(true), view.selected), (Some(3), Some(last.id)));
        assert_eq!(view.step(true), Some(3));
        // Another scan puts one before it.
        let worse = source("a.py", 1, Severity::Critical, Some(true));
        let list = SecurityList {
            active: None,
            last: Some(scan([ScannerState::Done; 3])),
            findings: vec![worse, first.clone(), last.clone()],
        };
        view.loaded(Ok(list)).unwrap();
        assert_eq!((view.step(false), view.selected), (Some(2), Some(first.id)));
        view.filter.insert("no such");
        assert_eq!(view.step(true), None);
    }

    #[test]
    fn a_scan_with_gaps_never_says_no_findings() {
        let mut view = view(vec![]);
        assert_eq!(view.nothing(), "No findings");
        for state in [
            ScannerState::Partial,
            ScannerState::Failed,
            ScannerState::Canceled,
        ] {
            let last = scan([state, ScannerState::Done, ScannerState::NothingToCheck]);
            assert_eq!(gaps(&last).len(), 1, "{state:?}");
            let list = SecurityList {
                active: None,
                last: Some(last),
                findings: vec![],
            };
            view.loaded(Ok(list)).unwrap();
            assert_eq!(view.nothing(), "Nothing found in what was checked.");
            assert_eq!(view.body(None), Body::List);
        }
        let mut last = scan([
            ScannerState::Partial,
            ScannerState::Done,
            ScannerState::Done,
        ]);
        last.scanners[0].unread = vec!["big.py".into()];
        assert_eq!(
            gaps(&last),
            ["Code: 1 file not read (over 300 KB, or not readable)."]
        );
    }

    #[test]
    fn what_was_not_there_is_said() {
        let last = scan([
            ScannerState::NothingToCheck,
            ScannerState::Done,
            ScannerState::Done,
        ]);
        assert!(gaps(&last).is_empty());
        assert_eq!(absent(&last), ["No code in a language the rules know."]);
    }

    #[test]
    fn the_tab_says_what_the_next_step_is() {
        let mut view = SecurityView::new(Ulid::nil());
        assert_eq!(view.body(None), Body::Loading);
        assert_eq!(view.loaded(Err("gone".into())), Ok(()));
        assert_eq!(view.body(None), Body::Failed("gone"));
        view.loaded(Ok(SecurityList::default())).unwrap();
        assert_eq!(view.body(None), Body::NeverScanned);
        let mut status = SecurityStatus {
            scanners: vec![ScannerInfo {
                scanner: Scanner::Gitleaks,
                installed: false,
                custom: None,
                download: Some(Download {
                    version: "1".into(),
                    license: "MIT".into(),
                    url: String::new(),
                    size: 1,
                }),
            }],
            ..Default::default()
        };
        assert_eq!(view.body(Some(&status)), Body::Install);
        assert!(no_scanner(&status));
        // With one of them a scan can start, but the other one is still offered.
        let mut other = status.scanners[0].clone();
        other.installed = true;
        status.scanners.push(other);
        assert_eq!(view.body(Some(&status)), Body::Install);
        assert!(!no_scanner(&status));
        status.scanners[0].installed = true;
        assert_eq!(view.body(Some(&status)), Body::NeverScanned);
        assert!(!no_scanner(&status));
        let first = scan([ScannerState::Queued; 3]);
        let list = SecurityList {
            active: Some(first.clone()),
            ..Default::default()
        };
        view.loaded(Ok(list)).unwrap();
        assert_eq!(view.body(None), Body::FirstScan(&first));
        let list = SecurityList {
            last: Some(scan([ScannerState::NothingToCheck; 3])),
            ..Default::default()
        };
        view.loaded(Ok(list)).unwrap();
        assert_eq!(view.body(None), Body::NothingToCheck);
        // A list that is on screen stays when a refresh fails.
        assert_eq!(view.loaded(Err("gone".into())), Err("gone".into()));
        assert_eq!(view.body(None), Body::NothingToCheck);
    }

    #[test]
    fn code_changed_counts_from_the_end_of_a_scan_to_the_next_one() {
        let mut view = view(vec![]);
        let mut list = view.found().unwrap().clone();
        list.active = Some(scan([ScannerState::Running; 3]));
        view.loaded(Ok(list.clone())).unwrap();
        view.git_changed();
        assert!(!view.code_changed);
        list.active = None;
        view.loaded(Ok(list.clone())).unwrap();
        view.git_changed();
        // The same scan again, for example after an ignore.
        view.loaded(Ok(list.clone())).unwrap();
        assert!(view.code_changed);
        list.last = Some(scan([ScannerState::Done; 3]));
        view.loaded(Ok(list)).unwrap();
        assert!(!view.code_changed);
    }

    #[test]
    fn a_message_is_split_only_when_mkrew_wrote_it() {
        let mut f = source("a.py", 1, Severity::High, None);
        assert_eq!(
            explain(&f),
            Text {
                title: "Data from a request is part of the SQL text".into(),
                problem: "Data from a request is part of the SQL text, so a caller can change the \
                          query."
                    .into(),
                fix: Some(
                    "Keep the SQL text fixed and pass the value as a bound parameter.".into()
                ),
            }
        );
        let message = "Weak hash, so it breaks. Use another one.";
        let wrapped = "Weak hash,\n  so it breaks. Use\nanother one.\n";
        f.detail = Detail::Source {
            rules: vec!["python_md5".into()],
            cwe: None,
            message: wrapped.into(),
            flow: vec![],
        };
        let text = explain(&f);
        assert_eq!(text.title, "Weak hash, so it breaks");
        assert_eq!((text.problem.as_str(), text.fix), (message, None));
    }

    #[test]
    fn code_masks_every_secret_line_it_shows() {
        let mut f = source("app.env", 5, Severity::High, None);
        let mut other = source("app.env", 3, Severity::High, None);
        other.detail = Detail::Secret { rule: "key".into() };
        let elsewhere = Finding {
            place: Place {
                path: "b.env".into(),
                start_line: 4,
                end_line: 4,
            },
            ..other.clone()
        };
        let text = "1\n2\n3\n4\n5\n6\n7\n8\n9\n";
        let all = [f.clone(), other, elsewhere];
        let lines = code(text, &f, &all).unwrap();
        let shown: Vec<&str> = lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(shown, ["2", MASK, "4", "5", "6", "7", "8"]);
        assert_eq!(lines.iter().find(|l| l.marked).unwrap().number, 5);
        for cwe in SECRET_CWES {
            f.detail = Detail::Source {
                rules: vec![],
                cwe: Some(cwe),
                message: String::new(),
                flow: vec![],
            };
            let lines = code(text, &f, std::slice::from_ref(&f)).unwrap();
            assert!(lines.iter().all(|l| l.marked == (l.text == MASK)), "{cwe}");
        }
        assert_eq!(code("1\n2\n3\n", &f, &all), None);
    }
}
````

- [ ] **Step 2: Run them**

````bash
cargo test -p mkrew-ui -j 4 --lib -- security_view
````

Expected: it does not compile: the names of the model do not exist. (Add `pub mod security_view;` to `lib.rs` first, else the file is not built and 0 tests run.)

- [ ] **Step 3: Write it**

`crates/mkrew-ui/src/lib.rs`:

````diff
--- a/crates/mkrew-ui/src/lib.rs
+++ b/crates/mkrew-ui/src/lib.rs
@@ -106,6 +106,7 @@ pub mod run_setup;
 pub mod schedule_dialog;
 pub mod schedules;
 pub mod scrollbar;
+pub mod security_view;
 pub mod settings_dialog;
 pub mod sidebar;
 pub mod slash_picker;
````

Create, above its tests, `crates/mkrew-ui/src/security_view.rs`:

````rust
//! The Security tab and the Finding pane (SPEC §20Q): the parts without GPUI.

use mkrew_protocol::security::{
    Confidence, Detail, Finding, Handling, Impact, ImpactBasis, Place, Scan, Scanner, ScannerRun,
    ScannerState, SecurityList, SecurityStatus, Severity,
};
use ulid::Ulid;

use crate::text_box::Input;

/// Lines shown before and after the marked ones.
const CONTEXT: u32 = 3;
/// A finding may span a whole file.
const MAX_MARKED: u32 = 30;
const MASK: &str = "••••••••";
/// Weaknesses whose line holds a password or a key.
const SECRET_CWES: [u32; 4] = [259, 321, 522, 798];

/// Which findings the list shows.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Show {
    #[default]
    Open,
    Fixed,
    Ignored,
}

pub struct SecurityView {
    pub project_id: Ulid,
    /// `None` = loading.
    pub list: Option<Result<SecurityList, String>>,
    pub filter: Input,
    pub show: Show,
    /// The row under the keyboard; it follows the finding, not the position.
    pub selected: Option<Ulid>,
    /// The names of the files that were not read are open.
    pub details: bool,
    /// Git reported a change after the last scan ended.
    // ponytail: only seen while the app runs; compare tree hashes in the daemon if that is not enough.
    pub code_changed: bool,
}

/// One line of the list: a heading with its count, or an index into the findings.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Row {
    Heading(&'static str, usize),
    Finding(usize),
}

/// What the tab shows under its header.
#[derive(Debug, PartialEq, Eq)]
pub enum Body<'a> {
    Loading,
    Failed(&'a str),
    /// Never scanned, and there are scanners to download.
    Install,
    NeverScanned,
    /// The first scan: nothing to show yet.
    FirstScan(&'a Scan),
    /// The last scan found no file for any scanner.
    NothingToCheck,
    /// Rows to show, or a word on why there are none.
    List,
}

impl SecurityView {
    pub fn new(project_id: Ulid) -> Self {
        Self {
            project_id,
            list: None,
            filter: Input::default(),
            show: Show::Open,
            selected: None,
            details: false,
            code_changed: false,
        }
    }

    /// A failed refresh keeps the list that is on screen: `Err` gives the error back for a toast.
    pub fn loaded(&mut self, list: Result<SecurityList, String>) -> Result<(), String> {
        if let (Err(error), Some(Ok(_))) = (&list, &self.list) {
            return Err(error.clone());
        }
        let last = |list: &SecurityList| list.last.as_ref().map(|scan| scan.id);
        let before = self.found().and_then(last);
        if list.as_ref().ok().and_then(last) != before {
            self.code_changed = false;
            self.details = false;
        }
        self.list = Some(list);
        Ok(())
    }

    pub fn found(&self) -> Option<&SecurityList> {
        self.list.as_ref()?.as_ref().ok()
    }

    pub fn finding(&self, id: Ulid) -> Option<&Finding> {
        self.found()?.findings.iter().find(|f| f.id == id)
    }

    /// `git.changed`. During a scan it says nothing: the scan itself makes and removes a worktree.
    pub fn git_changed(&mut self) {
        let ended = (self.found()).is_some_and(|list| list.active.is_none() && list.last.is_some());
        self.code_changed |= ended;
    }

    /// Open findings that are new in this branch: the count on the tab.
    pub fn badge(&self) -> usize {
        let new = |f: &&Finding| f.handling == Handling::Open && f.new_in_branch == Some(true);
        (self.found()).map_or(0, |list| list.findings.iter().filter(new).count())
    }

    pub fn count(&self, show: Show) -> usize {
        (self.found()).map_or(0, |list| {
            list.findings.iter().filter(|f| shows(show, f)).count()
        })
    }

    /// The findings under the filter, the worst first, in groups.
    pub fn rows(&self) -> Vec<Row> {
        let Some(list) = self.found() else {
            return Vec::new();
        };
        let words = self.filter.as_str().trim().to_lowercase();
        let mut shown: Vec<usize> = (0..list.findings.len())
            .filter(|&at| shows(self.show, &list.findings[at]))
            .filter(|&at| words.is_empty() || matches(&list.findings[at], &words))
            .collect();
        shown.sort_by(|&a, &b| {
            let (a, b) = (&list.findings[a], &list.findings[b]);
            (group(self.show, a).0.cmp(&group(self.show, b).0))
                .then(b.severity.cmp(&a.severity))
                .then_with(|| a.place.path.cmp(&b.place.path))
                .then(a.place.start_line.cmp(&b.place.start_line))
        });
        let mut rows = Vec::with_capacity(shown.len() + 2);
        for part in shown.chunk_by(|&a, &b| {
            group(self.show, &list.findings[a]) == group(self.show, &list.findings[b])
        }) {
            let title = group(self.show, &list.findings[part[0]]).1;
            rows.push(Row::Heading(title, part.len()));
            rows.extend(part.iter().map(|&at| Row::Finding(at)));
        }
        rows
    }

    /// Moves the selection by one finding; returns its row. Headings are passed over.
    pub fn step(&mut self, down: bool) -> Option<usize> {
        let rows = self.rows();
        let list = self.found()?;
        let at: Vec<(usize, Ulid)> = (rows.iter().enumerate())
            .filter_map(|(row, kind)| match kind {
                Row::Finding(at) => Some((row, list.findings[*at].id)),
                Row::Heading(..) => None,
            })
            .collect();
        let now = at.iter().position(|(_, id)| Some(*id) == self.selected);
        let next = match (now, down) {
            (None, _) => 0,
            (Some(now), true) => (now + 1).min(at.len() - 1),
            (Some(now), false) => now.saturating_sub(1),
        };
        let &(row, id) = at.get(next)?;
        self.selected = Some(id);
        Some(row)
    }

    pub fn body(&self, status: Option<&SecurityStatus>) -> Body<'_> {
        let list = match &self.list {
            None => return Body::Loading,
            Some(Err(error)) => return Body::Failed(error),
            Some(Ok(list)) => list,
        };
        match (&list.last, &list.active) {
            (None, Some(scan)) => Body::FirstScan(scan),
            (None, None) if status.is_some_and(missing_scanners) => Body::Install,
            (None, None) => Body::NeverScanned,
            (Some(last), _)
                if list.findings.is_empty()
                    && (last.scanners.iter()).all(|s| s.state == ScannerState::NothingToCheck) =>
            {
                Body::NothingToCheck
            }
            (Some(_), _) => Body::List,
        }
    }

    /// Why the list has no rows. "No findings" only after a complete scan.
    pub fn nothing(&self) -> &'static str {
        let complete = (self.found())
            .and_then(|list| list.last.as_ref())
            .is_some_and(|scan| gaps(scan).is_empty());
        match self.show {
            _ if !self.filter.as_str().trim().is_empty() => "No matching findings",
            Show::Fixed => "No fixed findings",
            Show::Ignored => "No ignored findings",
            Show::Open if !complete => "Nothing found in what was checked.",
            Show::Open if self.found().is_some_and(|l| !l.findings.is_empty()) => {
                "No open findings"
            }
            Show::Open => "No findings",
        }
    }
}

fn shows(show: Show, f: &Finding) -> bool {
    match show {
        Show::Open => f.handling == Handling::Open,
        Show::Fixed => f.handling == Handling::Fixed,
        Show::Ignored => f.handling == Handling::Ignored,
    }
}

/// The order and the title of the group of `f`.
fn group(show: Show, f: &Finding) -> (u8, &'static str) {
    match (show, f.new_in_branch) {
        (Show::Fixed, _) => (0, "Fixed"),
        (Show::Ignored, _) => (0, "Ignored"),
        (Show::Open, Some(true)) => (0, "New in this branch"),
        (Show::Open, Some(false)) => (1, "Existing"),
        (Show::Open, None) => (2, "Findings"),
    }
}

fn matches(f: &Finding, words: &str) -> bool {
    let has = |text: &str| text.to_lowercase().contains(words);
    has(&explain(f).title) || has(&f.place.path) || has(severity_word(f))
}

/// A scanner is missing that Mkrew can download.
pub fn missing_scanners(status: &SecurityStatus) -> bool {
    (status.scanners.iter()).any(|s| !s.installed && s.download.is_some())
}

/// Not one scanner is there: a scan cannot start before a download.
pub fn no_scanner(status: &SecurityStatus) -> bool {
    missing_scanners(status) && !status.scanners.iter().any(|s| s.installed)
}

/// What a finding says, in parts.
#[derive(Debug, PartialEq, Eq)]
pub struct Text {
    pub title: String,
    pub problem: String,
    pub fix: Option<String>,
}

pub fn explain(f: &Finding) -> Text {
    match &f.detail {
        Detail::Source { rules, message, .. } => {
            // Rule files wrap their messages.
            let words: Vec<&str> = message.split_whitespace().collect();
            let message = words.join(" ");
            let (first, rest) = match message.split_once(". ") {
                Some((first, rest)) => (first, rest.trim()),
                None => (message.trim_end_matches('.'), ""),
            };
            // Mkrew's own rules read "<what happens>, so <what follows>. <how to fix it>."; a test
            // in the daemon's `security/rules.rs` keeps them so.
            if rules.iter().any(|rule| rule.starts_with("mkrew-")) && !rest.is_empty() {
                return Text {
                    title: first.split(", so ").next().unwrap_or(first).to_owned(),
                    problem: format!("{first}."),
                    fix: Some(rest.to_owned()),
                };
            }
            let title = match first {
                "" => rules.first().map_or("Source problem", String::as_str),
                first => first,
            };
            Text {
                title: title.to_owned(),
                problem: message,
                fix: None,
            }
        }
        Detail::Secret { rule } => Text {
            title: format!("Secret in the code: {}", rule.replace(['-', '_'], " ")),
            problem: "This line looks like a password, a key or a token. Anyone who can read the \
                      repository, or its history, can use it."
                .to_owned(),
            fix: Some(
                "Revoke it and make a new one: removing the line does not remove it from the \
                 history. Keep the new one outside the repository, for example in an environment \
                 variable."
                    .to_owned(),
            ),
        },
        Detail::Dependency {
            name,
            versions,
            advisories,
            target,
            ..
        } => {
            let versions = versions.join(", ");
            let problems = match advisories.len() {
                1 => "1 known problem".to_owned(),
                n => format!("{n} known problems"),
            };
            Text {
                title: format!("{name} {versions}: {problems}"),
                problem: format!("{name} {versions} has {problems}."),
                fix: Some(match target {
                    Some(target) => format!("Update {name} to {target}."),
                    None => "No version without these problems is known.".to_owned(),
                }),
            }
        }
    }
}

pub fn severity_word(f: &Finding) -> &'static str {
    match f.severity {
        _ if !f.rated => "Not rated",
        Severity::Low => "Low",
        Severity::Medium => "Medium",
        Severity::High => "High",
        Severity::Critical => "Critical",
    }
}

pub fn impact_word(impact: Impact) -> &'static str {
    match impact {
        Impact::NotAssessed => "Not assessed",
        Impact::None => "None",
        Impact::Low => "Low",
        Impact::Medium => "Medium",
        Impact::High => "High",
    }
}

/// How anybody knows the impact of the fix.
pub fn impact_basis(basis: Option<ImpactBasis>) -> &'static str {
    match basis {
        None => "Nobody has checked yet what this fix may break.",
        Some(ImpactBasis::Estimated) => "Estimated from the version numbers, not from your code.",
        Some(ImpactBasis::Assessed) => "An agent read the code that uses it.",
        Some(ImpactBasis::Tested) => "An agent ran tests with the fix applied.",
    }
}

pub fn confidence_word(confidence: Confidence) -> &'static str {
    match confidence {
        Confidence::Suspected => "Suspected",
        Confidence::Confirmed => "Confirmed",
        Confidence::LikelyFalsePositive => "Likely a false alarm",
    }
}

/// `export.py:42`; a package has only its lockfile.
pub fn place_label(f: &Finding) -> String {
    let name = f.place.path.rsplit('/').next().unwrap_or(&f.place.path);
    match f.detail {
        Detail::Dependency { .. } => name.to_owned(),
        _ => format!("{name}:{}", f.place.start_line),
    }
}

/// `api/export.py:42`, from the workspace folder.
pub fn place_path(f: &Finding) -> String {
    match f.detail {
        Detail::Dependency { .. } => f.place.path.clone(),
        _ => format!("{}:{}", f.place.path, f.place.start_line),
    }
}

/// What a scanner looks at.
pub fn area(scanner: Scanner) -> &'static str {
    match scanner {
        Scanner::Opengrep => "Code",
        Scanner::OsvScanner => "Dependencies",
        Scanner::Gitleaks => "Secrets",
    }
}

pub fn state_word(state: ScannerState) -> &'static str {
    match state {
        ScannerState::Queued => "Waiting",
        ScannerState::Running => "Checking…",
        ScannerState::Done => "Done",
        ScannerState::Partial => "Not complete",
        ScannerState::NothingToCheck => "Nothing to check",
        ScannerState::Failed => "Failed",
        ScannerState::Canceled => "Stopped",
    }
}

/// What the scan did not check, one line for each scanner; empty = it is complete.
pub fn gaps(scan: &Scan) -> Vec<String> {
    let line = |run: &ScannerRun| {
        let area = area(run.scanner);
        let note = run.note.trim();
        let text = match (run.state, run.unread.len()) {
            (ScannerState::Done | ScannerState::NothingToCheck, _) => return None,
            (ScannerState::Canceled, _) => format!("{area}: stopped."),
            (ScannerState::Queued | ScannerState::Running, _) => format!("{area}: did not end."),
            (ScannerState::Failed, _) if note.is_empty() => format!("{area}: failed."),
            (ScannerState::Partial, 0) if note.is_empty() => format!("{area}: not complete."),
            (_, 0) | (ScannerState::Failed, _) => format!("{area}: {note}"),
            (_, n) => {
                let files = if n == 1 { "file" } else { "files" };
                let why = match run.scanner {
                    Scanner::Opengrep => " (over 300 KB, or not readable)",
                    _ => "",
                };
                format!("{area}: {n} {files} not read{why}.")
            }
        };
        Some(text)
    };
    scan.scanners.iter().filter_map(line).collect()
}

/// What was not there to check, in words: "No findings" says nothing about it.
pub fn absent(scan: &Scan) -> Vec<&'static str> {
    (scan.scanners.iter())
        .filter(|run| run.state == ScannerState::NothingToCheck)
        .map(|run| match run.scanner {
            Scanner::Opengrep => "No code in a language the rules know.",
            Scanner::OsvScanner => "No package list to check.",
            Scanner::Gitleaks => "No files to search for secrets.",
        })
        .collect()
}

/// A line of the code around a finding. `text` is masked where it may hold a secret.
#[derive(Debug, PartialEq, Eq)]
pub struct CodeLine {
    pub number: u32,
    pub text: String,
    pub marked: bool,
}

/// The lines around `f` in `text`, the file as it is now; `None`: the file ends before them.
/// Every line of `all` in this file that may hold a secret is masked, not only that of `f`.
pub fn code(text: &str, f: &Finding, all: &[Finding]) -> Option<Vec<CodeLine>> {
    let (start, end) = (f.place.start_line.max(1), f.place.end_line);
    let end = end.clamp(start, start.saturating_add(MAX_MARKED - 1));
    let covers = |place: &Place, line| (place.start_line..=place.end_line).contains(&line);
    let secret: Vec<&Place> = (all.iter())
        .filter(|other| other.place.path == f.place.path && holds_secret(&other.detail))
        .map(|other| &other.place)
        .collect();
    let first = start.saturating_sub(CONTEXT).max(1);
    let lines: Vec<CodeLine> = (first..=end.saturating_add(CONTEXT))
        .zip(text.lines().skip(first as usize - 1))
        .map(|(number, line)| CodeLine {
            number,
            text: match secret.iter().any(|place| covers(place, number)) {
                true => MASK.to_owned(),
                false => line.to_owned(),
            },
            marked: (start..=end).contains(&number),
        })
        .collect();
    lines.iter().any(|line| line.marked).then_some(lines)
}

fn holds_secret(detail: &Detail) -> bool {
    match detail {
        Detail::Secret { .. } => true,
        Detail::Source { cwe, .. } => cwe.is_some_and(|cwe| SECRET_CWES.contains(&cwe)),
        Detail::Dependency { .. } => false,
    }
}

/// `0:42`, `3:05`.
pub fn elapsed(from: i64, now: i64) -> String {
    let seconds = (now - from).max(0) / 1000;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}
````

- [ ] **Step 4: Run the tests**

````bash
cargo test -p mkrew-ui -j 4 --lib -- security_view
cargo test -p mkrew-daemon -j 4 --lib -- security::rules
````

Expected: 8 passed; 4 passed.

- [ ] **Step 5: Commit**

````bash
cargo fmt --all
git add crates/mkrew-daemon/src/security/rules.rs \
  crates/mkrew-ui/src/lib.rs \
  crates/mkrew-ui/src/security_view.rs
git commit -m "feat(ui): model of the security findings"
````

### Task 4: Severity colors and the icon

Four tokens, apart from the colors of an agent's state. The existing test `every_built_in_theme_meets_every_contrast_rule` gets a rule for them, so it is the test of this task.

**Files:**
- Modify: `crates/mkrew-ui/src/icons.rs`
- Modify: `crates/mkrew-ui/src/snapshots/mkrew_ui__theme__tests__mkrew_dark.snap`
- Modify: `crates/mkrew-ui/src/snapshots/mkrew_ui__theme__tests__mkrew_light.snap`
- Modify: `crates/mkrew-ui/src/snapshots/mkrew_ui__theme__tests__tern_dark.snap`
- Modify: `crates/mkrew-ui/src/snapshots/mkrew_ui__theme__tests__tern_light.snap`
- Modify: `crates/mkrew-ui/src/theme.rs`
- Create: `icon/lucide/shield-check.svg`

**Interfaces:**
- Consumes: `theme::{problems, mix}`, the `icons!` macro.
- Produces: `Theme::severity: [u32; 4]`, indexed by `Severity as usize`; `Icon::ShieldCheck`.

- [ ] **Step 1: Write it**

`crates/mkrew-ui/src/icons.rs`:

````diff
--- a/crates/mkrew-ui/src/icons.rs
+++ b/crates/mkrew-ui/src/icons.rs
@@ -127,6 +127,7 @@ icons! {
         Share2 => "share-2",
         Server => "server",
         Settings => "settings",
+        ShieldCheck => "shield-check",
         Smartphone => "smartphone",
         Sparkles => "sparkles",
         Square => "square",
````

`crates/mkrew-ui/src/theme.rs`:

````diff
--- a/crates/mkrew-ui/src/theme.rs
+++ b/crates/mkrew-ui/src/theme.rs
@@ -1334,6 +1334,9 @@ pub struct Theme {
     pub danger_text: u32,
     /// Added-line numbers.
     pub success_text: u32,
+    /// How bad a security finding is, Low to Critical: text and icons. Not the colors of an
+    /// agent's state.
+    pub severity: [u32; 4],
     /// Dotfiles in the Files tree; a primary button's text while it cannot be used.
     pub text_disabled: u32,
     /// The changed token inside a removed / added diff line.
@@ -1527,6 +1530,7 @@ impl Theme {
             row_hover: 0x252528,
             well: 0x1D1D20,
             danger_text: 0xEF8F82,
+            severity: [0x8DB9F5, 0xDDC25E, 0xF0A05F, 0xF58A80],
             success_text: 0x6FD39B,
             text_disabled: 0x707077,
             layer: layers(0xFFFFFF, true),
@@ -1634,6 +1638,7 @@ impl Theme {
             row_hover: 0xEDEEEE,
             well: 0xF4F4F2,
             danger_text: 0xB4382A,
+            severity: [0x2D62AE, 0x765C00, 0x9C4708, 0xB3261E],
             success_text: 0x1E6B3A,
             text_disabled: 0x8F9198,
             layer: layers(LAYER_INK_LIGHT, false),
@@ -1840,6 +1845,7 @@ impl Theme {
             row_hover: 0,
             well: 0,
             danger_text: 0,
+            severity: [0; 4],
             success_text: 0,
             text_disabled: 0,
             diff_del_word_bg: 0,
@@ -2238,6 +2244,12 @@ impl Theme {
             success_text: text(p.green),
             diff_del_text: text(p.red),
             danger_text: text(p.red),
+            severity: [
+                text(p.blue),
+                text(p.yellow),
+                text(mix(p.yellow, p.red, 0.5)),
+                text(p.red),
+            ],
             diff_mod_text: text(p.yellow),
             git_modified: text(p.yellow),
             git_untracked: text(p.yellow),
@@ -3117,6 +3129,12 @@ pub fn problems(theme: &Theme) -> Vec<Problem> {
     }
     // The taskbar badge numeral on the needs-input amber (WCAG 1.4.11, 3:1).
     check("badge ink", t.badge_ink(), t.status_needs_input, 3.0);
+    // A row of the Security tab, also under the pointer and picked.
+    for fg in t.severity {
+        for bg in [t.bg, t.surface, t.hover, t.selected] {
+            check("severity", fg, bg, 4.5);
+        }
+    }
     // The limits chip (ADR 0106) sits on the title bar (`pane_gap`) in body text: 4.5:1 for the
     // amber (80 to 94%) and the red (95% and more).
     for fg in [t.status_needs_input, t.danger_text] {
````

Create `icon/lucide/shield-check.svg`:

````xml
<!-- @license lucide-static v1.55.0 - ISC -->
<svg
  class="lucide lucide-shield-check"
  xmlns="http://www.w3.org/2000/svg"
  width="24"
  height="24"
  viewBox="0 0 24 24"
  fill="none"
  stroke="currentColor"
  stroke-width="2"
  stroke-linecap="round"
  stroke-linejoin="round"
>
  <path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z" />
  <path d="m9 12 2 2 4-4" />
</svg>
````

- [ ] **Step 2: Run the tests**

````bash
INSTA_UPDATE=always cargo test -p mkrew-ui -j 4 --lib -- theme icons
git diff --stat -- '*.snap'
````

Expected: all pass, and each of the 4 theme snapshots has 6 added lines (`severity`) and nothing else.

- [ ] **Step 3: Commit**

````bash
cargo fmt --all
git add crates/mkrew-ui/src/icons.rs \
  crates/mkrew-ui/src/snapshots/mkrew_ui__theme__tests__mkrew_dark.snap \
  crates/mkrew-ui/src/snapshots/mkrew_ui__theme__tests__mkrew_light.snap \
  crates/mkrew-ui/src/snapshots/mkrew_ui__theme__tests__tern_dark.snap \
  crates/mkrew-ui/src/snapshots/mkrew_ui__theme__tests__tern_light.snap \
  crates/mkrew-ui/src/theme.rs \
  icon/lucide/shield-check.svg
git commit -m "feat(ui): severity colors and a shield icon"
````

### Task 5: Security tab

A click only selects a row here; Task 6 makes it open the finding.

**Files:**
- Modify: `crates/mkrew-core/src/settings.rs`
- Modify: `crates/mkrew-ui/src/inspector.rs`
- Modify: `crates/mkrew-ui/src/keymap.rs`
- Modify: `crates/mkrew-ui/src/main.rs`
- Modify: `crates/mkrew-ui/src/palette.rs`
- Modify: `crates/mkrew-ui/src/redraw.rs`
- Modify: `crates/mkrew-ui/src/shell.rs`
- Modify: `crates/mkrew-ui/src/shell/connection.rs`
- Modify: `crates/mkrew-ui/src/shell/focus.rs`
- Modify: `crates/mkrew-ui/src/shell/inspector.rs`
- Create: `crates/mkrew-ui/src/shell/security.rs`
- Modify: `crates/mkrew-ui/src/shell/sessions.rs`
- Modify: `crates/mkrew-ui/src/theme.rs`

**Interfaces:**
- Consumes: Task 2's request, Task 3's model, Task 4's colors.
- Produces: `Shell::{show_security_panel, security_command, sync_security, security_event, security_request, scan_security, scan_on_screen, render_security_panel, security_shown}`, `shell::security::{SecurityUi, severity_look}`, `PanelTab::Security`, `RightPanelMode::Security`, `Command::{ShowSecurity, SecurityScan, SecurityStop}`, `theme::FINDING_ROW_HEIGHT`; the fields `security`, `security_status`, `security_focus`, `scan_after_install` of `Shell`.

- [ ] **Step 1: Write the failing tests**

`crates/mkrew-core/src/settings.rs`:

````diff
--- a/crates/mkrew-core/src/settings.rs
+++ b/crates/mkrew-core/src/settings.rs
@@ -1581,6 +1584,10 @@ push = true
             ui("[ui]\nright_panel = \"schedules\"").right_panel,
             RightPanelMode::Schedules
         );
+        assert_eq!(
+            ui("[ui]\nright_panel = \"security\"").right_panel,
+            RightPanelMode::Security
+        );
         assert!(parse_err("[ui]\nright_panel = \"left\"").contains("unknown variant `left`"));
         let dir = tempfile::tempdir().unwrap();
         let path = dir.path().join("settings.toml");
@@ -1590,6 +1597,7 @@ push = true
             RightPanelMode::Session,
             RightPanelMode::Git,
             RightPanelMode::Schedules,
+            RightPanelMode::Security,
             RightPanelMode::Hidden,
         ] {
             write_ui_value(&path, "right_panel", &format!("\"{}\"", mode.name())).unwrap();
````

`crates/mkrew-ui/src/inspector.rs`:

````diff
--- a/crates/mkrew-ui/src/inspector.rs
+++ b/crates/mkrew-ui/src/inspector.rs
@@ -223,6 +229,7 @@ mod tests {
             RightPanelMode::Session,
             RightPanelMode::Git,
             RightPanelMode::Schedules,
+            RightPanelMode::Security,
             RightPanelMode::Hidden,
         ] {
             assert_eq!(RightPanel::from_mode(mode).mode(), mode);
````

`crates/mkrew-ui/src/keymap.rs`:

````diff
--- a/crates/mkrew-ui/src/keymap.rs
+++ b/crates/mkrew-ui/src/keymap.rs
@@ -1891,6 +1906,7 @@ mod tests {
         }
         assert_eq!(bound("ctrl-shift-4"), Some(Command::ShowGitPanel));
         assert_eq!(bound("ctrl-shift-6"), Some(Command::ShowSchedules));
+        assert_eq!(bound("ctrl-shift-8"), Some(Command::ShowSecurity));
         assert_eq!(bound("ctrl-shift-7"), Some(Command::ShowDiff));
         assert_eq!(bound("ctrl-shift-o"), Some(Command::QuickOpen));
         assert_eq!(bound("ctrl-alt-shift-f"), Some(Command::SearchInFiles));
````

- [ ] **Step 2: Run them**

````bash
cargo test -p mkrew-core -p mkrew-ui -j 4 --lib -- right_panel inspector keymap
````

Expected: it does not compile: `no variant or associated item named Security`.

- [ ] **Step 3: Write it**

`crates/mkrew-core/src/settings.rs`:

````diff
--- a/crates/mkrew-core/src/settings.rs
+++ b/crates/mkrew-core/src/settings.rs
@@ -423,6 +423,8 @@ pub enum RightPanelMode {
     Git,
     /// Open on the workspace's schedules.
     Schedules,
+    /// Open on the workspace's security findings.
+    Security,
     #[default]
     Hidden,
 }
@@ -434,6 +436,7 @@ impl RightPanelMode {
             RightPanelMode::Session => "session",
             RightPanelMode::Git => "git",
             RightPanelMode::Schedules => "schedules",
+            RightPanelMode::Security => "security",
             RightPanelMode::Hidden => "hidden",
         }
     }
````

`crates/mkrew-ui/src/inspector.rs`:

````diff
--- a/crates/mkrew-ui/src/inspector.rs
+++ b/crates/mkrew-ui/src/inspector.rs
@@ -37,6 +37,7 @@ pub enum PanelTab {
     Session,
     Git,
     Schedules,
+    Security,
 }
 
 /// The right panel next to Terminals: open or not, and its tab (kept while hidden).
@@ -67,6 +68,10 @@ impl RightPanel {
                 open: true,
                 tab: PanelTab::Schedules,
             },
+            RightPanelMode::Security => Self {
+                open: true,
+                tab: PanelTab::Security,
+            },
         }
     }
 
@@ -78,6 +83,7 @@ impl RightPanel {
             (true, PanelTab::Session) => RightPanelMode::Session,
             (true, PanelTab::Git) => RightPanelMode::Git,
             (true, PanelTab::Schedules) => RightPanelMode::Schedules,
+            (true, PanelTab::Security) => RightPanelMode::Security,
         }
     }
 
````

`crates/mkrew-ui/src/keymap.rs`:

````diff
--- a/crates/mkrew-ui/src/keymap.rs
+++ b/crates/mkrew-ui/src/keymap.rs
@@ -113,6 +113,9 @@ pub enum Command {
     /// Run the failed cases of the shown run again.
     E2eRerunFailed,
     E2eStop,
+    /// Look for security problems in the shown workspace.
+    SecurityScan,
+    SecurityStop,
     /// Lay the active tab out as a preset (SPEC §10), starting the panes it lacks.
     Layout(Preset),
     /// Give every pane of the active tab an equal share.
@@ -199,6 +202,8 @@ pub enum Command {
     ShowGitPanel,
     /// Open the right panel on the Schedules tab.
     ShowSchedules,
+    /// Open the right panel on the Security tab.
+    ShowSecurity,
     /// Open the diff in a new tab, or focus its pane while it is open.
     ShowDiff,
     /// Git only: switch between Working changes and Against base.
@@ -436,6 +441,7 @@ impl Command {
             Command::MediaOpenAsPane,
             Command::ShowGitPanel,
             Command::ShowSchedules,
+            Command::ShowSecurity,
             Command::ShowDiff,
             Command::GitToggleMode,
             Command::GitToggleHistory,
@@ -501,6 +507,8 @@ impl Command {
             Command::E2eSmoke,
             Command::E2eRerunFailed,
             Command::E2eStop,
+            Command::SecurityScan,
+            Command::SecurityStop,
         ]);
         all.extend(CardKey::ALL.map(Command::Card));
         all
@@ -549,6 +557,8 @@ impl Command {
             Command::E2eSmoke => "e2e_smoke".into(),
             Command::E2eRerunFailed => "e2e_rerun_failed".into(),
             Command::E2eStop => "e2e_stop".into(),
+            Command::SecurityScan => "security_scan".into(),
+            Command::SecurityStop => "security_stop".into(),
             Command::Layout(preset) => format!("layout_{}", preset.name()),
             Command::EqualizePanes => "equalize_panes".into(),
             Command::Focus(Direction::Left) => "focus_left".into(),
@@ -599,6 +609,7 @@ impl Command {
             Command::MediaOpenAsPane => "media_open_as_pane".into(),
             Command::ShowGitPanel => "show_git_panel".into(),
             Command::ShowSchedules => "show_schedules".into(),
+            Command::ShowSecurity => "show_security".into(),
             Command::ShowDiff => "show_diff".into(),
             Command::GitToggleMode => "git_toggle_mode".into(),
             Command::GitToggleHistory => "git_toggle_history".into(),
@@ -730,6 +741,7 @@ impl Command {
             Command::ShowFileTree => "ctrl-cmd-3",
             Command::ShowGitPanel => "ctrl-cmd-4",
             Command::ShowSchedules => "ctrl-cmd-6",
+            Command::ShowSecurity => "ctrl-cmd-8",
             Command::ShowDocs => "ctrl-cmd-5",
             Command::ShowDiff => "ctrl-cmd-7",
             Command::ToggleDocSource => "cmd-shift-e",
@@ -816,6 +828,8 @@ impl Command {
             | Command::E2eSmoke
             | Command::E2eRerunFailed
             | Command::E2eStop
+            | Command::SecurityScan
+            | Command::SecurityStop
             | Command::TogglePanelSide
             | Command::SplitWindows
             | Command::CombineWindows => String::new(),
@@ -877,6 +891,7 @@ impl Command {
             Command::ToggleFileSplit => "ctrl-alt-v".into(),
             Command::ShowGitPanel => "ctrl-shift-4".into(),
             Command::ShowSchedules => "ctrl-shift-6".into(),
+            Command::ShowSecurity => "ctrl-shift-8".into(),
             Command::ShowDiff => "ctrl-shift-7".into(),
             Command::GitToggleMode => "b".into(),
             Command::GitToggleHistory => "h".into(),
````

`crates/mkrew-ui/src/main.rs`:

````diff
--- a/crates/mkrew-ui/src/main.rs
+++ b/crates/mkrew-ui/src/main.rs
@@ -1066,6 +1066,14 @@ struct Shell {
     git_summaries: HashMap<Ulid, GitSummary>,
     /// The Schedules tab of each workspace it was shown for.
     schedules: HashMap<Ulid, SchedulesView>,
+    /// The Security tab of each workspace on screen: its count shows on the tab button.
+    security: HashMap<Ulid, shell::security::SecurityUi>,
+    /// The scanners, and the download that runs.
+    security_status: Option<mkrew_protocol::security::SecurityStatus>,
+    /// Focused while the Security tab's list or filter has the keyboard.
+    security_focus: FocusHandle,
+    /// "Download and scan": the workspace to scan when the download ends.
+    scan_after_install: Option<Ulid>,
     /// The rows that just came into a list: they fade in.
     arrivals: Arrivals,
     /// The edits shown before the daemon answered them.
````

`crates/mkrew-ui/src/palette.rs`:

````diff
--- a/crates/mkrew-ui/src/palette.rs
+++ b/crates/mkrew-ui/src/palette.rs
@@ -719,6 +719,9 @@ pub fn title(command: Command) -> String {
         Command::ShowFileTree => "View: File tree".into(),
         Command::ShowGitPanel => "View: Git panel".into(),
         Command::ShowSchedules => "Workspace: Schedules".into(),
+        Command::ShowSecurity => "Workspace: Security".into(),
+        Command::SecurityScan => "Security: Scan".into(),
+        Command::SecurityStop => "Security: Stop the scan".into(),
         Command::ShowDiff => "View: Diff".into(),
         Command::ToggleDocSource => "Docs: Toggle preview / source".into(),
         Command::AddComment => "Comments: Comment on selected lines".into(),
@@ -824,6 +827,9 @@ pub fn available(command: Command, context: &Context) -> bool {
         | Command::ShowFileTree
         | Command::ShowGitPanel
         | Command::ShowSchedules
+        | Command::ShowSecurity
+        | Command::SecurityScan
+        | Command::SecurityStop
         | Command::SearchInFiles
         | Command::QuickOpen
         | Command::ToggleInspector
````

`crates/mkrew-ui/src/redraw.rs`:

````diff
--- a/crates/mkrew-ui/src/redraw.rs
+++ b/crates/mkrew-ui/src/redraw.rs
@@ -124,7 +124,7 @@ pub fn event_needs_redraw(event: &Event, shown: &Shown, sessions: &[Session]) ->
         | Event::MeetingSummary(_)
         // The E2E pane notifies itself.
         | Event::E2eChanged(_)
-        // Nothing shows findings yet.
+        // The Security tab notifies itself.
         | Event::SecurityChanged(_) => false,
     }
 }
````

`crates/mkrew-ui/src/shell.rs`:

````diff
--- a/crates/mkrew-ui/src/shell.rs
+++ b/crates/mkrew-ui/src/shell.rs
@@ -89,6 +89,7 @@ mod prompts_render;
 mod run;
 mod schedule_dialog;
 mod schedules;
+pub(crate) mod security;
 mod sessions;
 mod settings;
 mod slash;
````

`crates/mkrew-ui/src/shell/connection.rs`:

````diff
--- a/crates/mkrew-ui/src/shell/connection.rs
+++ b/crates/mkrew-ui/src/shell/connection.rs
@@ -189,12 +189,18 @@ impl Shell {
                     // The Schedules tab's "in 5m" and "started 2h" move once a minute.
                     let minute_due = now / 60_000 != last / 60_000
                         && (shell.spaces_shown())
-                            .any(|(key, _)| shell.schedules_shown(HostId::Space(key)));
+                            .any(|(key, _)| {
+                                let host = HostId::Space(key);
+                                shell.schedules_shown(host) || shell.security_shown(host)
+                            });
+                    // A scan's running time.
+                    let scan_due = now / 1_000 != last / 1_000 && shell.scan_on_screen();
                     // The live meeting's running time, in the pane and the title bar.
                     let meeting_due = now / 1_000 != last / 1_000 && shell.live.live().is_some();
                     let due = board_due
                         || meeting_due
                         || minute_due
+                        || scan_due
                         || shell.starting_pane.is_some()
                         || transcribing
                         || jira_busy
@@ -581,6 +587,10 @@ impl Shell {
             no_view: shell::hosts::HostView::default(),
             git_summaries: HashMap::new(),
             schedules: HashMap::new(),
+            security: HashMap::new(),
+            security_status: None,
+            security_focus: cx.focus_handle(),
+            scan_after_install: None,
             arrivals: Arrivals::default(),
             edits: Edits::default(),
             git_summary_busy: HashSet::new(),
@@ -987,6 +997,9 @@ impl Shell {
             .collect();
         self.git_summaries.clear();
         self.schedules.clear();
+        self.security.clear();
+        self.security_status = None;
+        self.scan_after_install = None;
         self.edits.clear();
         self.arrivals.clear();
         self.limits.clear();
@@ -1097,6 +1110,7 @@ impl Shell {
                             shell.resend_meeting_notes(cx);
                             shell.meetings.retain(|_, ui| known(&ui.project));
                             shell.e2es.retain(|_, ui| known(&ui.project));
+                            shell.security.retain(|id, _| known(id));
                         }
                         shell.sync_attention(cx);
                         shell.refresh_db_connections(window, cx);
@@ -1570,6 +1584,9 @@ impl Shell {
                 if event.is_meeting() {
                     self.meeting_event(event, window, cx);
                 }
+                if matches!(event, Event::SecurityChanged(_) | Event::GitChanged(_)) {
+                    self.security_event(event, window, cx);
+                }
                 if let Event::ScheduleChanged(changed) = event {
                     self.schedules_event(changed.project_id, window, cx);
                 }
````

`crates/mkrew-ui/src/shell/focus.rs`:

````diff
--- a/crates/mkrew-ui/src/shell/focus.rs
+++ b/crates/mkrew-ui/src/shell/focus.rs
@@ -219,6 +219,11 @@ impl Shell {
         self.panel_shown(host) && self.panel(host).tab == PanelTab::Git
     }
 
+    /// The right panel of `host` shows the Security tab.
+    pub(crate) fn security_shown(&self, host: HostId) -> bool {
+        self.panel_shown(host) && self.panel(host).tab == PanelTab::Security
+    }
+
     /// The right panel of `host` shows the Schedules tab.
     pub(crate) fn schedules_shown(&self, host: HostId) -> bool {
         self.panel_shown(host) && self.panel(host).tab == PanelTab::Schedules
@@ -409,6 +414,7 @@ impl Shell {
         self.sync_dbs(window, cx);
         self.sync_meetings(window, cx);
         self.sync_e2es(window, cx);
+        self.sync_security(window, cx);
         self.start_db_loads(window, cx);
         let hosted = self.hosted_sessions();
         let here = self.host_of(window);
````

`crates/mkrew-ui/src/shell/inspector.rs`:

````diff
--- a/crates/mkrew-ui/src/shell/inspector.rs
+++ b/crates/mkrew-ui/src/shell/inspector.rs
@@ -139,6 +139,9 @@ impl Shell {
         {
             self.focus_center(window, cx);
         }
+        if !self.security_shown(host) && self.security_focus.is_focused(window) {
+            self.focus_center(window, cx);
+        }
         // A new Space window starts with the panel changed last.
         self.panel_default = panel;
         let value = format!("\"{}\"", panel.mode().name());
@@ -339,6 +342,7 @@ impl Shell {
             );
         let tab = self.panel_tab(self.space_host(window));
         let changed = self.git_summary(project_id).map_or(0, GitSummary::changed);
+        let problems = (self.security.get(&project_id)).map_or(0, |ui| ui.view.badge());
         // The tab row has the height of the title bar's tab chips and the sidebar's filter
         // row on its left: same height, same bottom divider. Icon tabs on the left, Tern style
         // (ADR 0110); the title is in the tooltip.
@@ -357,6 +361,7 @@ impl Shell {
                     PanelTab::Session,
                     PanelTab::Git,
                     PanelTab::Schedules,
+                    PanelTab::Security,
                 ]
                 .into_iter()
                 .filter(|&each| each != PanelTab::Session || self.features.session)
@@ -378,6 +383,11 @@ impl Shell {
                             Icon::Clock,
                             self.keymap.label(Command::ShowSchedules),
                         ),
+                        PanelTab::Security => (
+                            "Security",
+                            Icon::ShieldCheck,
+                            self.keymap.label(Command::ShowSecurity),
+                        ),
                     };
                     panel_tab(
                         SharedString::from(format!("panel-{title}")),
@@ -393,6 +403,10 @@ impl Shell {
                     .when(each == PanelTab::Git && changed > 0, |el| {
                         el.child(tinted_chip(changed.to_string(), theme.accent_text, theme))
                     })
+                    // Open findings that are new in this branch, hidden at 0.
+                    .when(each == PanelTab::Security && problems > 0, |el| {
+                        el.child(tinted_chip(problems.to_string(), theme.accent_text, theme))
+                    })
                 }),
             );
         let body = match tab {
@@ -446,6 +460,7 @@ impl Shell {
             }
             PanelTab::Git => self.render_git_panel(project_id, theme, window, cx),
             PanelTab::Schedules => self.render_schedules_panel(project_id, now, theme, window, cx),
+            PanelTab::Security => self.render_security_panel(project_id, now, theme, window, cx),
         };
         div()
             .flex_none()
````

Create `crates/mkrew-ui/src/shell/security.rs`:

````rust
//! The right panel's Security tab: loading, scans, the scanner download and rendering (SPEC §20Q,
//! ADR 0138).

use gpui::{ScrollStrategy, uniform_list};
use mkrew_protocol::security::{
    Finding, Impact, InstallProgress, Scan, SecurityList, SecurityStatus, SecurityTarget, Severity,
};
use mkrew_ui::security_view::{self, Body, Row, SecurityView, Show};
use serde::de::{DeserializeOwned, IgnoredAny};

use super::widgets::DialogControl;
use crate::*;

/// File names listed under a scan that is not complete.
const UNREAD_SHOWN: usize = 50;

pub(crate) struct SecurityUi {
    pub(crate) view: SecurityView,
    /// The filter has the keyboard; it shares `security_focus` with the list.
    typing: bool,
    scroll: UniformListScrollHandle,
}

/// The icon and color of how bad a finding is; the word is always drawn too.
pub(crate) fn severity_look(f: &Finding, theme: &Theme) -> (Icon, u32) {
    let icon = match f.severity {
        _ if !f.rated => return (Icon::CircleHelp, theme.text_muted),
        Severity::Low => Icon::Info,
        Severity::Medium => Icon::CircleAlert,
        Severity::High => Icon::TriangleAlert,
        Severity::Critical => Icon::OctagonAlert,
    };
    (icon, theme.severity[f.severity as usize])
}

fn target(project_id: Ulid) -> SecurityTarget {
    SecurityTarget {
        project_id,
        task_id: None,
    }
}

impl Shell {
    /// Ctrl+Shift+8: the right panel on the Security tab, whose list gets the keyboard; from a
    /// view without the panel, Terminals first.
    pub(crate) fn show_security_panel(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(project_id) = self.workspace_in(window) else {
            return;
        };
        if !self.panel_view(self.space_host(window)) {
            self.show_view(View::Terminals, window, cx);
        }
        self.show_panel_tab(PanelTab::Security, window, cx);
        // Without loaded tabs the Terminals view draws no panel: nothing to focus.
        if self.tabs.contains_key(&project_id) {
            window.focus(&self.security_focus, cx);
        }
    }

    pub(crate) fn security_command(
        &mut self,
        scan: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(project_id) = self.workspace_in(window) else {
            return;
        };
        self.show_security_panel(window, cx);
        if scan {
            self.scan_security(project_id, window, cx);
        } else {
            self.stop_security_scan(project_id, window, cx);
        }
    }

    /// Workspaces whose findings something on screen shows: the count on the panel's tab button
    /// needs them also while the tab is not open.
    fn security_workspaces(&self) -> Vec<Ulid> {
        let mut shown = self.on_screen_workspaces();
        shown.extend(
            (self.detached.visible_tabs().into_iter())
                .map(|DockTab::Terminal { project, .. }| project),
        );
        shown
    }

    /// With every change of what is on screen (`sync_panes`): workspaces that came on screen are
    /// asked once.
    pub(crate) fn sync_security(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.connection.is_some() {
            if self.security_status.is_none() {
                self.security_status = Some(SecurityStatus::default());
                self.refresh_security_status(window, cx);
            }
            for project_id in self.security_workspaces() {
                if !self.security.contains_key(&project_id) {
                    self.refresh_security(project_id, window, cx);
                }
            }
        }
    }

    fn refresh_security(
        &mut self,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        // Before the answer, so nothing asks twice.
        self.security
            .entry(project_id)
            .or_insert_with(|| SecurityUi {
                view: SecurityView::new(project_id),
                typing: false,
                scroll: UniformListScrollHandle::new(),
            });
        let call = connection.call::<SecurityList>(Request::SecurityList(target(project_id)));
        cx.spawn_in(window, async move |this, cx| {
            let list = call.await.map_err(|error| format!("{error:#}"));
            let _ = Shell::answer(&this, cx, |shell, _, cx| {
                let Some(ui) = shell.security.get_mut(&project_id) else {
                    return;
                };
                if let Err(error) = ui.view.loaded(list) {
                    shell.toast_error(format!("Cannot read the findings: {error}"), cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks about the scanners; the scan of "Download and scan" starts when they are all there.
    fn refresh_security_status(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let call = connection.call::<SecurityStatus>(Request::SecurityStatus);
        cx.spawn_in(window, async move |this, cx| {
            let status = call.await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                match status {
                    Ok(status) => {
                        let ended = status.installing.is_none();
                        let complete = !security_view::missing_scanners(&status);
                        shell.security_status = Some(status);
                        if ended
                            && let Some(project_id) = shell.scan_after_install.take()
                            && complete
                        {
                            shell.scan_security(project_id, window, cx);
                        }
                    }
                    Err(error) => tracing::warn!("security.status failed: {error:#}"),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn security_event(
        &mut self,
        event: &Event,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match event {
            Event::SecurityChanged(changed) => match changed.project_id {
                None => self.refresh_security_status(window, cx),
                Some(project_id) if self.security_workspaces().contains(&project_id) => {
                    self.refresh_security(project_id, window, cx);
                }
                // Asked again when it comes on screen.
                Some(project_id) => {
                    self.security.remove(&project_id);
                }
            },
            Event::GitChanged(changed) if changed.worktree_task_id.is_none() && changed.files => {
                if let Some(ui) = self.security.get_mut(&changed.project_id) {
                    ui.view.git_changed();
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    /// Sends a `security.*` request; an error is a toast. What it changes comes back as
    /// `security.changed`.
    pub(crate) fn security_request<T: DeserializeOwned + 'static>(
        &mut self,
        request: Request,
        failed: &'static str,
        done: impl FnOnce(&mut Shell, &mut Window, &mut Context<'_, Shell>) + 'static,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        let call = connection.call::<T>(request);
        cx.spawn_in(window, async move |this, cx| {
            let reply = call.await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| match reply {
                Ok(_) => done(shell, window, cx),
                Err(error) => shell.toast_error(format!("{failed}: {error:#}"), cx),
            });
        })
        .detach();
    }

    fn no_scanner(&self) -> bool {
        (self.security_status.as_ref()).is_some_and(security_view::no_scanner)
    }

    /// Starts a scan; without a scanner it shows the tab, which offers the download.
    pub(crate) fn scan_security(
        &mut self,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.no_scanner() {
            return self.show_security_panel(window, cx);
        }
        self.security_request::<Scan>(
            Request::SecurityScan(target(project_id)),
            "Cannot start the scan",
            |_, _, _| {},
            window,
            cx,
        );
    }

    fn stop_security_scan(
        &mut self,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.security_request::<IgnoredAny>(
            Request::SecurityCancel(target(project_id)),
            "Cannot stop the scan",
            |_, _, _| {},
            window,
            cx,
        );
    }

    /// Downloads the missing scanners, then scans `project_id`.
    fn download_and_scan(
        &mut self,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.security_request::<IgnoredAny>(
            Request::SecurityInstall,
            "Cannot download the scanners",
            move |shell, window, cx| {
                // Only now: a status asked before the download must not start the scan.
                shell.scan_after_install = Some(project_id);
                shell.refresh_security_status(window, cx);
            },
            window,
            cx,
        );
    }

    fn cancel_scanner_download(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.security_request::<IgnoredAny>(
            Request::SecurityCancelInstall,
            "Cannot stop the download",
            |_, _, _| {},
            window,
            cx,
        );
    }

    /// The Security tab of a workspace that is scanned now is on screen.
    pub(crate) fn scan_on_screen(&self) -> bool {
        self.spaces_shown().any(|(key, project)| {
            self.security_shown(HostId::Space(key))
                && project
                    .and_then(|id| self.security.get(&id)?.view.found())
                    .is_some_and(|list| list.active.is_some())
        })
    }

    /// Text input (IME) for the filter.
    fn security_field_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(project_id) = self.workspace_in(window) {
            self.security_key_down(project_id, event, window, cx);
        }
    }

    /// ↑ ↓ move, `/` goes to the filter, Tab walks the buttons.
    fn security_key_down(
        &mut self,
        project_id: Ulid,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.security.get_mut(&project_id) else {
            return;
        };
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        let plain = !modifiers.modified();
        // Keys also bubble up from the tab's buttons: those keep Enter and Space.
        let on_root = self.security_focus.is_focused(window);
        let typing = ui.typing && on_root;
        match key {
            "tab" if !(modifiers.control || modifiers.alt || modifiers.platform) => {
                ui.typing = false;
                if modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
            }
            "up" | "down" if plain => {
                if let Some(row) = ui.view.step(key == "down") {
                    ui.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
                }
            }
            "escape" if plain && typing => ui.typing = false,
            "/" if plain && on_root && !typing => ui.typing = true,
            _ if typing => match field_edit(&event.keystroke, cx) {
                Some(edit) => edit.apply(&mut ui.view.filter, cx),
                None => return,
            },
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(crate) fn render_security_panel(
        &self,
        project_id: Ulid,
        now: i64,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let panel = div()
            .id("security-panel")
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.security_focus)
            .on_key_down(cx.listener(move |shell, event: &KeyDownEvent, window, cx| {
                shell.security_key_down(project_id, event, window, cx);
            }));
        let Some(ui) = self.security.get(&project_id) else {
            return panel
                .child(message(theme, None, "Loading…".into(), None))
                .into_any_element();
        };
        let status = self.security_status.as_ref();
        let installing = status.and_then(|status| status.installing);
        let install_error = status.and_then(|status| status.install_error.clone());
        let title = Some(Icon::ShieldCheck);
        let scan_button = |id, label| {
            primary_button(id, label, None, theme)
                .mt(px(space::XS))
                .focus_stop_filled(theme)
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.scan_security(project_id, window, cx);
                }))
        };
        let body = match ui.view.body(status) {
            Body::Loading => message(theme, None, "Loading…".into(), None).into_any_element(),
            Body::Failed(error) => empty_state(
                theme,
                title,
                Some("Cannot read the findings"),
                error.to_owned().into(),
                None,
            )
            .child(
                primary_button("security-reload", "Try again", None, theme)
                    .mt(px(space::XS))
                    .focus_stop_filled(theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.refresh_security(project_id, window, cx);
                    })),
            )
            .into_any_element(),
            Body::Install => empty_state(
                theme,
                title,
                Some("Find security problems"),
                "Checks code, packages and secrets.".into(),
                None,
            )
            .child(self.scanner_list(theme))
            .map(|el| match installing {
                Some(progress) => el.child(self.download_block(progress, theme, cx)),
                None => el
                    .children(install_error.map(|error| error_note(error, theme)))
                    .child(self.download_button(project_id, theme, cx))
                    // One download that fails does not keep the others from working.
                    .when(!self.no_scanner(), |el| {
                        el.child(
                            button("security-without", "Scan without them", theme, false)
                                .focus_stop(theme)
                                .on_click(cx.listener(move |shell, _, window, cx| {
                                    shell.scan_security(project_id, window, cx);
                                })),
                        )
                    }),
            })
            .child(
                meta_line(theme, "Package names are sent to osv.dev.".into())
                    .text_center()
                    .text_color(rgb(theme.text_subtle)),
            )
            .into_any_element(),
            Body::NeverScanned => empty_state(
                theme,
                title,
                Some("Find security problems"),
                "Checks code, packages and secrets.".into(),
                Some("Package names are sent to osv.dev.".into()),
            )
            .child(scan_button("security-first", "Scan"))
            .into_any_element(),
            Body::FirstScan(scan) => div()
                .flex()
                .flex_col()
                .child(self.security_header(project_id, ui, now, theme, cx))
                .child(scan_progress(scan, theme))
                .into_any_element(),
            Body::NothingToCheck => empty_state(
                theme,
                title,
                Some("Nothing to check"),
                "This folder has no code, package list or text that the scanners read.".into(),
                None,
            )
            .child(scan_button("security-again", "Scan again"))
            .into_any_element(),
            Body::List => self
                .security_list(project_id, ui, installing, now, theme, window, cx)
                .into_any_element(),
        };
        panel.child(body).into_any_element()
    }

    fn download_button(
        &self,
        project_id: Ulid,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        primary_button("security-download", "Download and scan", None, theme)
            .focus_stop_filled(theme)
            .on_click(cx.listener(move |shell, _, window, cx| {
                shell.download_and_scan(project_id, window, cx);
            }))
    }

    /// The scanners to download, with version and size.
    fn scanner_list(&self, theme: &Theme) -> gpui::Div {
        let scanners = (self.security_status.iter()).flat_map(|status| &status.scanners);
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(space::XS))
            .children(scanners.map(|info| {
                let state = match (&info.download, info.installed) {
                    (_, true) => "Installed".to_owned(),
                    (Some(file), false) => format!("{} · {}", file.version, size_label(file.size)),
                    (None, false) => "Not available".to_owned(),
                };
                pair(security_view::area(info.scanner), state, theme)
            }))
    }

    fn download_block(
        &self,
        progress: InstallProgress,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let done = progress.done as f32 / progress.total.max(1) as f32;
        let text = format!(
            "{} of {}",
            size_label(progress.done),
            size_label(progress.total)
        );
        div()
            .w_full()
            .flex()
            .flex_col()
            .gap(px(space::S))
            .child(pair(
                &format!("Downloading: {}", security_view::area(progress.scanner)),
                text,
                theme,
            ))
            .child(progress_bar(done.min(1.0), space::XS, theme))
            .child(
                div().flex().justify_center().child(
                    button("security-cancel-download", "Cancel", theme, false)
                        .focus_stop(theme)
                        .on_click(cx.listener(|shell, _, window, cx| {
                            shell.cancel_scanner_download(window, cx);
                        })),
                ),
            )
    }

    /// Scan or Stop, and how old the findings are.
    fn security_header(
        &self,
        project_id: Ulid,
        ui: &SecurityUi,
        now: i64,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let list = ui.view.found();
        let active = list.and_then(|list| list.active.as_ref());
        let ended = list.and_then(|list| list.last.as_ref()?.ended_at);
        let words = match (active, ended) {
            (Some(scan), _) => format!(
                "Scanning · {}",
                security_view::elapsed(scan.started_at, now)
            ),
            (None, Some(at)) => match git_history::age(at, now).as_str() {
                "now" => "Scanned just now".to_owned(),
                age => format!("Scanned {age} ago"),
            },
            (None, None) => String::new(),
        };
        let action = if active.is_some() {
            secondary_button("security-stop", "Stop", theme)
                .tooltip(tooltip(
                    theme,
                    "Stop the scan",
                    self.keymap.label(Command::SecurityStop),
                ))
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.stop_security_scan(project_id, window, cx);
                }))
        } else if (self.security_status.as_ref()).is_some_and(|s| s.installing.is_some()) {
            disabled_button("security-downloading", "Downloading…", theme, false)
        } else if self.no_scanner() {
            secondary_button("security-get", "Download and scan", theme)
                .tooltip(tooltip(theme, "The scanners are not installed", ""))
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.download_and_scan(project_id, window, cx);
                }))
        } else {
            secondary_button("security-scan", "Scan", theme)
                .tooltip(tooltip(
                    theme,
                    "Scan this workspace",
                    self.keymap.label(Command::SecurityScan),
                ))
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.scan_security(project_id, window, cx);
                }))
        };
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::S))
            .px(px(space::M))
            .pt(px(space::S))
            .child(action.focusable_bordered(theme))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(meta_line(theme, words.into()).truncate())
                    .when(active.is_none() && ui.view.code_changed, |el| {
                        el.child(notice(theme.status_needs_input, "Code changed".into()))
                    }),
            )
    }

    #[allow(clippy::too_many_arguments)] // The panel's, with its state.
    fn security_list(
        &self,
        project_id: Ulid,
        ui: &SecurityUi,
        installing: Option<InstallProgress>,
        now: i64,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let view = &ui.view;
        let list = view.found();
        let typing = ui.typing && self.security_focus.is_focused(window);
        let field = caret_field_bare(
            "security-filter",
            &view.filter,
            "Filter",
            typing,
            theme,
            cx,
            move |shell, caret| {
                if let Some(ui) = shell.security.get_mut(&project_id) {
                    ui.typing = true;
                    ui.view.filter.click(caret.at, caret.extend, caret.clicks);
                }
            },
        )
        .when(typing, |el| {
            el.child(self.typing(&self.security_focus, Self::security_field_key, cx))
        });
        let rows = Rc::new(view.rows());
        let content = if rows.is_empty() {
            message(theme, None, view.nothing().into(), None)
                .flex_1()
                .into_any_element()
        } else {
            uniform_list(
                "security-list",
                rows.len(),
                cx.processor(move |shell, range: std::ops::Range<usize>, _, cx| {
                    let theme = cx.theme();
                    let Some(view) = shell.security.get(&project_id).map(|ui| &ui.view) else {
                        return Vec::new();
                    };
                    let found = view.found().map_or(&[][..], |list| &list.findings);
                    range
                        .filter_map(|at| match *rows.get(at)? {
                            Row::Heading(title, n) => Some(group_row(title, n, theme)),
                            Row::Finding(f) => {
                                let f = found.get(f)?;
                                let picked = view.selected == Some(f.id);
                                Some(finding_row(project_id, f, picked, theme, cx))
                            }
                        })
                        .collect()
                }),
            )
            .track_scroll(&ui.scroll)
            .flex_1()
            .min_h_0()
            .into_any_element()
        };
        let gaps = (list.and_then(|list| list.last.as_ref()))
            .filter(|_| list.is_some_and(|list| list.active.is_none()))
            .map(|scan| (scan, security_view::gaps(scan)))
            .filter(|(_, gaps)| !gaps.is_empty());
        let last = list.and_then(|list| list.last.as_ref());
        // Also why the findings are not split into new and existing ones.
        let notes = last.into_iter().flat_map(|scan| {
            let absent = security_view::absent(scan).into_iter().map(str::to_owned);
            absent.chain(scan.base_note.clone())
        });
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .gap(px(space::S))
            .child(self.security_header(project_id, ui, now, theme, cx))
            .children(notes.map(|line| meta_line(theme, line.into()).px(px(space::M))))
            .children(
                (list.and_then(|list| list.active.as_ref())).map(|scan| scan_progress(scan, theme)),
            )
            .children(installing.map(|progress| {
                div()
                    .px(px(space::M))
                    .child(self.download_block(progress, theme, cx))
            }))
            .children(
                gaps.map(|(scan, gaps)| self.gaps_note(project_id, view, scan, gaps, theme, cx)),
            )
            .child(
                div()
                    .flex_none()
                    .px(px(space::M))
                    .child(search_box(field, None, typing, theme)),
            )
            .child(content)
            .children(self.security_footer(project_id, view, theme, cx))
    }

    /// The last scan did not check everything: what, and Retry.
    fn gaps_note(
        &self,
        project_id: Ulid,
        view: &SecurityView,
        scan: &Scan,
        gaps: Vec<String>,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let unread: Vec<&String> = scan.scanners.iter().flat_map(|run| &run.unread).collect();
        let missing = (self.security_status.as_ref()).is_some_and(security_view::missing_scanners);
        let names = (view.details && !unread.is_empty()).then(|| {
            let more = unread.len().saturating_sub(UNREAD_SHOWN);
            div()
                .id("security-unread")
                .max_h(px(theme::E2E_MONO_MAX_HEIGHT))
                .overflow_y_scroll()
                .children(
                    (unread.iter().take(UNREAD_SHOWN))
                        .map(|path| meta_line(theme, (*path).clone().into())),
                )
                .when(more > 0, |el| {
                    el.child(meta_line(theme, format!("and {more} more").into()))
                })
        });
        let open = view.details;
        div()
            .flex_none()
            .mx(px(space::M))
            .p(px(space::M))
            .flex()
            .flex_col()
            .gap(px(space::XS))
            .rounded(px(radius::MEDIUM))
            .bg(rgb(theme.warning_bg))
            .child(icon_text(
                Icon::TriangleAlert,
                "The scan is not complete",
                theme.status_needs_input,
            ))
            .children(gaps.into_iter().map(|gap| meta_line(theme, gap.into())))
            .children(names)
            .child(
                div()
                    // The labels start where the text above starts.
                    .ml(px(-space::M))
                    .flex()
                    .flex_wrap()
                    .gap(px(space::XS))
                    .child(if missing {
                        button("security-gap-download", "Download and scan", theme, false)
                            .focus_stop(theme)
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                shell.download_and_scan(project_id, window, cx);
                            }))
                    } else {
                        button("security-retry", "Retry", theme, false)
                            .focus_stop(theme)
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                shell.scan_security(project_id, window, cx);
                            }))
                    })
                    .when(!unread.is_empty(), |el| {
                        let label = if open { "Hide files" } else { "Show files" };
                        el.child(
                            button("security-details", label, theme, false)
                                .focus_stop(theme)
                                .on_click(cx.listener(move |shell, _, _, cx| {
                                    if let Some(ui) = shell.security.get_mut(&project_id) {
                                        ui.view.details = !open;
                                    }
                                    cx.notify();
                                })),
                        )
                    }),
            )
    }

    /// "4 fixed", "1 ignored": a click lists them; then the way back.
    fn security_footer(
        &self,
        project_id: Ulid,
        view: &SecurityView,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Option<gpui::Div> {
        let link = |id: &'static str, label: String, show: Show| {
            quiet_button(id, label, theme)
                .focus_stop(theme)
                .on_click(cx.listener(move |shell, _, _, cx| {
                    if let Some(ui) = shell.security.get_mut(&project_id) {
                        ui.view.show = show;
                        ui.view.selected = None;
                        ui.scroll.scroll_to_item(0, ScrollStrategy::Top);
                    }
                    cx.notify();
                }))
        };
        let (fixed, ignored) = (view.count(Show::Fixed), view.count(Show::Ignored));
        let row = div()
            .flex_none()
            .flex()
            .px(px(space::S))
            .py(px(space::XS))
            .border_t(px(theme::BORDER_WIDTH))
            .border_color(rgb(theme.divider));
        match view.show {
            Show::Open if fixed + ignored == 0 => None,
            Show::Open => Some(
                row.when(fixed > 0, |el| {
                    el.child(link(
                        "security-fixed",
                        format!("{fixed} fixed"),
                        Show::Fixed,
                    ))
                })
                .when(ignored > 0, |el| {
                    el.child(link(
                        "security-ignored",
                        format!("{ignored} ignored"),
                        Show::Ignored,
                    ))
                }),
            ),
            Show::Fixed | Show::Ignored => {
                let back = format!("Back to open findings ({})", view.count(Show::Open));
                Some(row.child(link("security-open", back, Show::Open)))
            }
        }
    }
}

/// A name on the left and its value on the right.
fn pair(name: &str, value: String, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .justify_between()
        .gap(px(space::S))
        .text_size(font_size::META)
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_color(rgb(theme.text))
                .child(name.to_owned()),
        )
        .child(
            div()
                .flex_none()
                .text_color(rgb(theme.text_muted))
                .child(value),
        )
}

/// What each scanner of the running scan does.
fn scan_progress(scan: &Scan, theme: &Theme) -> gpui::Div {
    div()
        .flex_none()
        .px(px(space::M))
        .py(px(space::XS))
        .flex()
        .flex_col()
        .gap(px(space::XS))
        .children(scan.scanners.iter().map(|run| {
            pair(
                security_view::area(run.scanner),
                security_view::state_word(run.state).to_owned(),
                theme,
            )
        }))
}

/// A heading of the list. As tall as a finding (`uniform_list`), so the room above it parts the
/// groups.
fn group_row(title: &'static str, n: usize, theme: &Theme) -> gpui::AnyElement {
    div()
        .h(theme::rems_px(theme::FINDING_ROW_HEIGHT))
        .flex()
        .items_end()
        .px(px(space::M))
        .pb(px(space::XS))
        .child(
            div()
                .text_size(font_size::META)
                .font_weight(FontWeight(weight::MEDIUM))
                .text_color(rgb(theme.text_subtle))
                .child(format!("{title} · {n}")),
        )
        .into_any_element()
}

fn finding_row(
    project_id: Ulid,
    f: &Finding,
    picked: bool,
    theme: &Theme,
    cx: &Context<'_, Shell>,
) -> gpui::AnyElement {
    let id = f.id;
    let (icon, color) = severity_look(f, theme);
    let title = security_view::explain(f).title;
    let impact = security_view::impact_word(f.impact.impact);
    let place = security_view::place_label(f);
    let part = |text: String| div().flex_none().child(text);
    let row = list_row(SharedString::from(format!("finding-{id}")), picked, theme)
        .size_full()
        // Room for the line number at the panel's default width.
        .pl(px(space::S))
        .pr(px(space::XS))
        .child(icon_svg(icon, theme::ICON_SIZE_SMALL, color))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().truncate().child(title.clone()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::XS))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_size(font_size::META)
                        .text_color(rgb(theme.text_muted))
                        .child(
                            part(security_view::severity_word(f).to_owned()).text_color(rgb(color)),
                        )
                        .child(part("·".to_owned()))
                        .when(f.impact.impact == Impact::High, |el| {
                            el.child(icon_svg(
                                Icon::TriangleAlert,
                                theme::ICON_SIZE_SMALL,
                                theme.status_needs_input,
                            ))
                        })
                        .child(part(format!("Impact: {impact}")))
                        .child(part("·".to_owned()))
                        .child(div().min_w_0().truncate().child(place)),
                ),
        )
        .tooltip(tooltip(
            theme,
            &format!("{title}\n{}", security_view::place_path(f)),
            "",
        ))
        .on_click(cx.listener(move |shell, _, _, cx| {
            if let Some(ui) = shell.security.get_mut(&project_id) {
                ui.view.selected = Some(id);
            }
            cx.notify();
        }));
    // As wide as the panel, not as its text: a long title ends in "…".
    div()
        .w_full()
        .h(theme::rems_px(theme::FINDING_ROW_HEIGHT))
        .px(px(space::XS))
        .child(row)
        .into_any_element()
}
````

`crates/mkrew-ui/src/shell/sessions.rs`:

````diff
--- a/crates/mkrew-ui/src/shell/sessions.rs
+++ b/crates/mkrew-ui/src/shell/sessions.rs
@@ -555,6 +555,9 @@ impl Shell {
             Command::ShowFileTree => self.show_file_tree(window, cx),
             Command::ShowGitPanel => self.show_git_panel(window, cx),
             Command::ShowSchedules => self.show_schedules_panel(window, cx),
+            Command::ShowSecurity => self.show_security_panel(window, cx),
+            Command::SecurityScan => self.security_command(true, window, cx),
+            Command::SecurityStop => self.security_command(false, window, cx),
             Command::ShowDiff => {
                 if let Some(project_id) = self.workspace_in(window) {
                     self.open_diff(project_id, documents::Place::NewTab, window, cx);
````

`crates/mkrew-ui/src/theme.rs`:

````diff
--- a/crates/mkrew-ui/src/theme.rs
+++ b/crates/mkrew-ui/src/theme.rs
@@ -1020,6 +1020,8 @@ pub const PLUS_ROW_COLLAPSE_DELAY: Duration = Duration::from_millis(150);
 
 /// Max width of free-running text blocks (messages, details) so lines stay readable.
 pub const READABLE_WIDTH: f32 = 560.0;
+/// A row of the Security tab: two lines; a heading is as tall.
+pub const FINDING_ROW_HEIGHT: f32 = 44.0;
 
 /// Terminal and code font families by preference; the first one installed is used (SPEC §14).
 #[cfg(windows)]
````

- [ ] **Step 4: Run the tests**

````bash
cargo test -p mkrew-core -p mkrew-ui -j 4 --lib --bins
cargo clippy --workspace --all-targets -j 4 -- -D warnings
````

Expected: all pass, clippy clean.

- [ ] **Step 5: Commit**

````bash
cargo fmt --all
git add crates/mkrew-core/src/settings.rs \
  crates/mkrew-ui/src/inspector.rs \
  crates/mkrew-ui/src/keymap.rs \
  crates/mkrew-ui/src/main.rs \
  crates/mkrew-ui/src/palette.rs \
  crates/mkrew-ui/src/redraw.rs \
  crates/mkrew-ui/src/shell.rs \
  crates/mkrew-ui/src/shell/connection.rs \
  crates/mkrew-ui/src/shell/focus.rs \
  crates/mkrew-ui/src/shell/inspector.rs \
  crates/mkrew-ui/src/shell/security.rs \
  crates/mkrew-ui/src/shell/sessions.rs \
  crates/mkrew-ui/src/theme.rs
git commit -m "feat(ui): Security tab"
````

### Task 6: Finding pane

One per workspace: another finding changes the leaf in place, so the layout never holds two.

**Files:**
- Modify: `crates/mkrew-ui/src/main.rs`
- Modify: `crates/mkrew-ui/src/redraw.rs`
- Modify: `crates/mkrew-ui/src/shell.rs`
- Modify: `crates/mkrew-ui/src/shell/connection.rs`
- Create: `crates/mkrew-ui/src/shell/finding_pane.rs`
- Modify: `crates/mkrew-ui/src/shell/focus.rs`
- Modify: `crates/mkrew-ui/src/shell/pane_drop.rs`
- Modify: `crates/mkrew-ui/src/shell/pane_render.rs`
- Modify: `crates/mkrew-ui/src/shell/places.rs`
- Modify: `crates/mkrew-ui/src/shell/security.rs`
- Modify: `crates/mkrew-ui/src/shell/tabs.rs`
- Modify: `crates/mkrew-ui/src/split.rs`
- Modify: `crates/mkrew-ui/src/tabs.rs`
- Modify: `crates/mkrew-ui/src/theme.rs`

**Interfaces:**
- Consumes: Task 5's `security_request`, `scan_security`, `severity_look`; `Tabs::update_leaf`, `Shell::{place_leaf, open_file_at, remove_leaf}`.
- Produces: `Leaf::Finding { finding: Ulid }`, `PaneKey::Finding`, `PaneIcon::Finding`, `tabs::finding_label`, `Shell::{open_finding, sync_findings, read_finding_code, render_finding_pane}`, `shell::finding_pane::FindingUi`, `theme::{FINDING_MAX_WIDTH, FINDING_FACT_WIDTH, FINDING_LINE_WIDTH}`.

- [ ] **Step 1: Write the failing tests**

`crates/mkrew-ui/src/split.rs`:

````diff
--- a/crates/mkrew-ui/src/split.rs
+++ b/crates/mkrew-ui/src/split.rs
@@ -1631,6 +1640,20 @@ mod tests {
         ));
     }
 
+    #[test]
+    fn a_finding_leaf_keeps_its_finding_and_changes_in_place() {
+        let (a, b) = (Ulid::new(), Ulid::new());
+        let json = serde_json::to_value(Leaf::Finding { finding: a }).unwrap();
+        assert_eq!(json, serde_json::json!({"finding": a.to_string()}));
+        let mut node = Node::Leaf(serde_json::from_value(json).unwrap());
+        *node.leaf_mut(&PaneKey::Finding).unwrap() = Leaf::Finding { finding: b };
+        assert_eq!(node.keys(), [PaneKey::Finding]);
+        assert_eq!(
+            node.leaf_of(&PaneKey::Finding),
+            Some(&Leaf::Finding { finding: b })
+        );
+    }
+
     #[test]
     fn a_db_leaf_is_never_a_web_leaf_and_the_other_way_round() {
         let (connection, id) = (Ulid::new(), Ulid::new());
````

- [ ] **Step 2: Run them**

````bash
cargo test -p mkrew-ui -j 4 --lib -- split
````

Expected: it does not compile: `no variant named Finding`.

- [ ] **Step 3: Write it**

`crates/mkrew-ui/src/main.rs`:

````diff
--- a/crates/mkrew-ui/src/main.rs
+++ b/crates/mkrew-ui/src/main.rs
@@ -119,8 +119,8 @@ use mkrew_ui::status;
 use mkrew_ui::stt;
 use mkrew_ui::tabs::{
     FIRST_TAB_TITLE, PaneIcon, Tab, TabStatus, Tabs, WebPlace, db_ids, db_label, diff_label,
-    double_click_renames, e2e_label, file_label, meeting_label, newest_unplaced, on_screen,
-    rename_params, session_label, tab_icons, web_label, web_place,
+    double_click_renames, e2e_label, file_label, finding_label, meeting_label, newest_unplaced,
+    on_screen, rename_params, session_label, tab_icons, web_label, web_place,
 };
 use mkrew_ui::task_dialog::{self, DialogKey, Field, TaskDialog};
 use mkrew_ui::terminal::find::{FindKey, find_key};
@@ -1074,6 +1074,8 @@ struct Shell {
     security_focus: FocusHandle,
     /// "Download and scan": the workspace to scan when the download ends.
     scan_after_install: Option<Ulid>,
+    /// The Finding pane of each workspace that has one.
+    findings: HashMap<Ulid, shell::finding_pane::FindingUi>,
     /// The rows that just came into a list: they fade in.
     arrivals: Arrivals,
     /// The edits shown before the daemon answered them.
````

`crates/mkrew-ui/src/redraw.rs`:

````diff
--- a/crates/mkrew-ui/src/redraw.rs
+++ b/crates/mkrew-ui/src/redraw.rs
@@ -124,7 +124,7 @@ pub fn event_needs_redraw(event: &Event, shown: &Shown, sessions: &[Session]) ->
         | Event::MeetingSummary(_)
         // The E2E pane notifies itself.
         | Event::E2eChanged(_)
-        // The Security tab notifies itself.
+        // The Security tab and the Finding pane notify themselves.
         | Event::SecurityChanged(_) => false,
     }
 }
````

`crates/mkrew-ui/src/shell.rs`:

````diff
--- a/crates/mkrew-ui/src/shell.rs
+++ b/crates/mkrew-ui/src/shell.rs
@@ -37,6 +37,7 @@ mod files;
 mod files_preview;
 pub(crate) mod files_render;
 pub(crate) mod files_split;
+pub(crate) mod finding_pane;
 pub(crate) mod git;
 mod git_dialogs;
 pub(crate) mod git_diff;
````

`crates/mkrew-ui/src/shell/connection.rs`:

````diff
--- a/crates/mkrew-ui/src/shell/connection.rs
+++ b/crates/mkrew-ui/src/shell/connection.rs
@@ -591,6 +591,7 @@ impl Shell {
             security_status: None,
             security_focus: cx.focus_handle(),
             scan_after_install: None,
+            findings: HashMap::new(),
             arrivals: Arrivals::default(),
             edits: Edits::default(),
             git_summary_busy: HashSet::new(),
@@ -1111,6 +1112,7 @@ impl Shell {
                             shell.meetings.retain(|_, ui| known(&ui.project));
                             shell.e2es.retain(|_, ui| known(&ui.project));
                             shell.security.retain(|id, _| known(id));
+                            shell.findings.retain(|id, _| known(id));
                         }
                         shell.sync_attention(cx);
                         shell.refresh_db_connections(window, cx);
````

Create `crates/mkrew-ui/src/shell/finding_pane.rs`:

````rust
//! The Finding pane: one security finding with its code, its fix and what the fix may break
//! (SPEC §20Q, ADR 0138). One per workspace, like the diff.

use chrono::TimeZone as _;
use mkrew_protocol::security::{
    Advisory, Detail, Finding, FindingIgnoreParams, FindingRef, Handling, Impact, Place,
};
use mkrew_ui::security_view::{self, CodeLine};
use mkrew_ui::text_box::Input;

use super::security::severity_look;
use super::widgets::DialogControl;
use crate::*;

/// The code of the finding, as the file is now.
enum FindingCode {
    Loading,
    /// `None`: the file ends before the place.
    Lines(Option<Vec<CodeLine>>),
    Failed(String),
}

pub(crate) struct FindingUi {
    finding: Ulid,
    pub(crate) focus: FocusHandle,
    scroll: ScrollHandle,
    code: FindingCode,
    /// The reason typed for Ignore, while it is asked.
    reason: Option<Input>,
}

fn date(at: i64) -> String {
    (chrono::Local.timestamp_millis_opt(at).single())
        .map_or_else(String::new, |at| at.format("%d %b %Y, %H:%M").to_string())
}

impl Shell {
    /// Shows finding `id` in the workspace's Finding pane, which opens in a new tab if there is
    /// none.
    pub(crate) fn open_finding(
        &mut self,
        project_id: Ulid,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.acts_here(project_id, window) {
            return self.in_workspace(project_id, window, cx, move |shell, window, cx| {
                shell.open_finding(project_id, id, window, cx);
            });
        }
        if let Some(ui) = self.security.get_mut(&project_id) {
            ui.view.selected = Some(id);
        }
        let write = (self.tabs.get_mut(&project_id)).and_then(|tabs| {
            tabs.update_leaf(&PaneKey::Finding, |leaf| {
                *leaf = Leaf::Finding { finding: id };
            })
        });
        if let Some(write) = write {
            self.save_layout(project_id, write, window, cx);
        }
        let leaf = Leaf::Finding { finding: id };
        self.place_leaf(project_id, leaf, documents::Place::NewTab, window, cx);
    }

    /// Every Finding leaf has its state and only those.
    pub(crate) fn sync_findings(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let shown: Vec<(Ulid, Option<Ulid>)> = (self.tabs.iter())
            .filter(|(project, _)| !self.loading_tabs.contains(project))
            .map(|(project, tabs)| {
                let leaf = tabs
                    .tab_with(&PaneKey::Finding)
                    .and_then(|tab| tab.layout()?.leaf_of(&PaneKey::Finding));
                let finding = match leaf {
                    Some(Leaf::Finding { finding }) => Some(*finding),
                    _ => None,
                };
                (*project, finding)
            })
            .collect();
        for (project_id, finding) in shown {
            let Some(finding) = finding else {
                self.findings.remove(&project_id);
                continue;
            };
            let old = self.findings.remove(&project_id);
            match old {
                Some(ui) if ui.finding == finding => {
                    self.findings.insert(project_id, ui);
                }
                old => {
                    let ui = FindingUi {
                        finding,
                        focus: old.map_or_else(|| cx.focus_handle(), |old| old.focus),
                        scroll: ScrollHandle::new(),
                        code: FindingCode::Loading,
                        reason: None,
                    };
                    self.findings.insert(project_id, ui);
                    self.read_finding_code(project_id, window, cx);
                }
            }
        }
    }

    /// Reads the file of the shown finding again. Not for a package: its place is the lockfile.
    pub(crate) fn read_finding_code(
        &mut self,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let Some(id) = self.findings.get(&project_id).map(|ui| ui.finding) else {
            return;
        };
        let finding = (self.security.get(&project_id)).and_then(|ui| ui.view.finding(id));
        let Some(path) = finding
            .filter(|f| !matches!(f.detail, Detail::Dependency { .. }))
            .map(|f| f.place.path.clone())
        else {
            return;
        };
        let file = FileKey::project(&path);
        let call = connection
            .call::<FsContent>(Request::FsRead(documents::read_params(project_id, &file)));
        cx.spawn_in(window, async move |this, cx| {
            let read = call.await;
            let _ = Shell::answer(&this, cx, |shell, _, cx| {
                let Some(ui) = shell.findings.get_mut(&project_id) else {
                    return;
                };
                let view = shell.security.get(&project_id).map(|ui| &ui.view);
                // Another finding was opened meanwhile, or a new scan moved this one.
                let Some((finding, list)) = view
                    .filter(|_| ui.finding == id)
                    .and_then(|view| Some((view.finding(id)?, view.found()?)))
                    .filter(|(f, _)| f.place.path == path)
                else {
                    return;
                };
                ui.code = match read {
                    Ok(FsContent {
                        content: Some(text),
                        ..
                    }) => FindingCode::Lines(security_view::code(&text, finding, &list.findings)),
                    Ok(_) => FindingCode::Failed("This file is not text, or is too large.".into()),
                    Err(error) => FindingCode::Failed(format!("Cannot read the file: {error:#}")),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn ignore_finding(
        &mut self,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.findings.get(&project_id) else {
            return;
        };
        let reason = (ui.reason.as_ref()).map_or("", |reason| reason.as_str().trim());
        if reason.is_empty() {
            return;
        }
        let id = ui.finding;
        let request = Request::SecurityIgnore(FindingIgnoreParams {
            id,
            task_id: None,
            reason: reason.to_owned(),
        });
        self.security_request::<Finding>(
            request,
            "Cannot ignore the finding",
            move |shell, _, cx| {
                // The reason stays when the request fails.
                if let Some(ui) = shell.findings.get_mut(&project_id)
                    && ui.finding == id
                {
                    ui.reason = None;
                }
                cx.notify();
            },
            window,
            cx,
        );
    }

    fn reopen_finding(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.security_request::<Finding>(
            Request::SecurityReopen(FindingRef { id, task_id: None }),
            "Cannot reopen the finding",
            |_, _, _| {},
            window,
            cx,
        );
    }

    fn open_place(
        &mut self,
        project_id: Ulid,
        place: &Place,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let line = Some(place.start_line);
        self.open_file_at(project_id, None, place.path.clone(), line, window, cx);
    }

    /// Text input (IME) for the reason.
    fn finding_field_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some((project_id, _)) = self.tab_scope(window) {
            self.finding_key_down(project_id, event, window, cx);
        }
    }

    fn finding_key_down(
        &mut self,
        project_id: Ulid,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.findings.get_mut(&project_id) else {
            return;
        };
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        let plain = !modifiers.modified();
        // Keys also bubble up from the pane's buttons: those keep Enter and Space.
        let on_root = ui.focus.is_focused(window);
        match (key, &mut ui.reason) {
            ("tab", _) if !(modifiers.control || modifiers.alt || modifiers.platform) => {
                if modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
                if !ui.focus.contains_focused(window, cx) {
                    window.focus(&ui.focus, cx);
                }
            }
            ("escape", Some(_)) if plain => {
                ui.reason = None;
                window.focus(&ui.focus, cx);
            }
            ("enter", Some(_)) if plain && on_root => self.ignore_finding(project_id, window, cx),
            (_, Some(reason)) if on_root => match field_edit(&event.keystroke, cx) {
                Some(edit) => edit.apply(reason, cx),
                None => return,
            },
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    pub(crate) fn render_finding_pane(
        &self,
        project_id: Ulid,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let Some(ui) = self.findings.get(&project_id) else {
            return message(theme, None, "Opening the finding…".into(), None)
                .size_full()
                .into_any_element();
        };
        let pane = div()
            .id("finding-pane")
            .size_full()
            .font_family(theme.ui_font_family.clone())
            .text_size(font_size::BODY)
            .text_color(rgb(theme.text))
            .bg(rgb(theme.surface))
            .track_focus(&ui.focus)
            .on_key_down(cx.listener(move |shell, event: &KeyDownEvent, window, cx| {
                shell.finding_key_down(project_id, event, window, cx);
            }));
        let view = self.security.get(&project_id).map(|ui| &ui.view);
        let Some(finding) = view.and_then(|view| view.finding(ui.finding)) else {
            if view.is_none_or(|view| view.list.is_none()) {
                return pane
                    .child(message(theme, None, "Loading…".into(), None).size_full())
                    .into_any_element();
            }
            return pane
                .child(
                    empty_state(
                        theme,
                        Some(Icon::ShieldCheck),
                        Some("This finding is gone"),
                        "The last scan does not list it any more.".into(),
                        None,
                    )
                    .size_full()
                    .child(
                        primary_button("finding-close", "Close", None, theme)
                            .mt(px(space::XS))
                            .focus_stop_filled(theme)
                            .on_click(cx.listener(move |shell, _, window, cx| {
                                shell.remove_leaf(project_id, PaneKey::Finding, window, cx);
                            })),
                    ),
                )
                .into_any_element();
        };
        let scanning = (view.and_then(|view| view.found())).is_some_and(|l| l.active.is_some());
        let changed = view.is_some_and(|view| view.code_changed);
        pane.child(
            div()
                .id("finding-body")
                .size_full()
                .overflow_y_scroll()
                .track_scroll(&ui.scroll)
                .child(
                    div()
                        .w_full()
                        .max_w(px(theme::FINDING_MAX_WIDTH))
                        .p(px(space::XL))
                        .flex()
                        .flex_col()
                        .gap(px(space::L))
                        .child(finding_head(finding, theme))
                        .child(self.finding_actions(project_id, finding, ui, scanning, theme, cx))
                        .children(
                            (ui.reason.as_ref())
                                .map(|r| self.reason_form(project_id, ui, r, theme, window, cx)),
                        )
                        .children(
                            self.finding_sections(project_id, finding, ui, changed, theme, cx),
                        ),
                ),
        )
        .into_any_element()
    }

    fn finding_actions(
        &self,
        project_id: Ulid,
        f: &Finding,
        ui: &FindingUi,
        scanning: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let (id, place) = (f.id, f.place.clone());
        let row = div()
            .flex()
            .flex_wrap()
            .gap(px(space::S))
            .child(
                button("finding-open-file", "Open file", theme, true)
                    .focus_stop_filled(theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.open_place(project_id, &place, window, cx);
                    })),
            )
            .child(if scanning {
                disabled_button("finding-rescan", "Scanning…", theme, false)
            } else {
                secondary_button("finding-rescan", "Rescan", theme)
                    .tooltip(tooltip(
                        theme,
                        "Scan the workspace again",
                        self.keymap.label(Command::SecurityScan),
                    ))
                    .focusable_bordered(theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.scan_security(project_id, window, cx);
                    }))
            });
        match f.handling {
            Handling::Open if ui.reason.is_none() => row.child(
                secondary_button("finding-ignore", "Ignore…", theme)
                    .focusable_bordered(theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        if let Some(ui) = shell.findings.get_mut(&project_id) {
                            ui.reason = Some(Input::default());
                            window.focus(&ui.focus, cx);
                        }
                        cx.notify();
                    })),
            ),
            Handling::Ignored => row.child(
                secondary_button("finding-reopen", "Reopen", theme)
                    .focusable_bordered(theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.reopen_finding(id, window, cx);
                    })),
            ),
            Handling::Open | Handling::Fixed => row,
        }
    }

    /// Why the finding is ignored: Mkrew needs a reason, so the next reader knows it.
    fn reason_form(
        &self,
        project_id: Ulid,
        ui: &FindingUi,
        reason: &Input,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let typing = ui.focus.is_focused(window);
        let field = caret_field(
            "finding-reason",
            reason,
            "For example: only an admin can reach this",
            typing,
            theme,
            cx,
            move |shell, caret| {
                if let Some(reason) =
                    (shell.findings.get_mut(&project_id)).and_then(|ui| ui.reason.as_mut())
                {
                    reason.click(caret.at, caret.extend, caret.clicks);
                }
            },
        )
        .when(typing, |el| {
            el.child(self.typing(&ui.focus, Self::finding_field_key, cx))
        });
        let ignore = if reason.as_str().trim().is_empty() {
            disabled_button("finding-ignore-now", "Ignore", theme, true).tooltip(tooltip(
                theme,
                "Write a reason first",
                "",
            ))
        } else {
            button("finding-ignore-now", "Ignore", theme, true)
                .focus_stop_filled(theme)
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.ignore_finding(project_id, window, cx);
                }))
        };
        section("Why is this not a problem?", theme)
            .child(field)
            .child(
                div().flex().gap(px(space::S)).child(ignore).child(
                    button("finding-ignore-cancel", "Cancel", theme, false)
                        .focus_stop(theme)
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            if let Some(ui) = shell.findings.get_mut(&project_id) {
                                ui.reason = None;
                                window.focus(&ui.focus, cx);
                            }
                            cx.notify();
                        })),
                ),
            )
    }

    fn finding_sections(
        &self,
        project_id: Ulid,
        f: &Finding,
        ui: &FindingUi,
        changed: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Vec<gpui::Div> {
        let text = security_view::explain(f);
        let mut problem = section("Problem", theme).child(text.problem);
        let mut code = None;
        match &f.detail {
            Detail::Source {
                flow, rules, cwe, ..
            } => {
                if !flow.is_empty() {
                    let mut steps: Vec<&Place> = flow.iter().collect();
                    // Two steps in one line are one link.
                    steps.dedup_by(|a, b| (&a.path, a.start_line) == (&b.path, b.start_line));
                    let links = (steps.into_iter().enumerate())
                        .map(|(at, place)| self.place_link(project_id, at, place, theme, cx));
                    problem = problem.child(meta_line(theme, "Data path".into())).child(
                        div()
                            .ml(px(-space::XS))
                            .flex()
                            .flex_col()
                            .items_start()
                            .children(links),
                    );
                }
                let cwe = cwe.map(|cwe| format!("CWE-{cwe}"));
                let source: Vec<String> = cwe.into_iter().chain(rules.iter().cloned()).collect();
                problem = problem.child(meta_line(theme, source.join(" · ").into()));
                code = Some(code_section(f, &ui.code, changed, theme));
            }
            Detail::Secret { .. } => code = Some(code_section(f, &ui.code, changed, theme)),
            Detail::Dependency { advisories, .. } => {
                problem = problem.children(advisories.iter().map(|a| advisory(a, theme)));
            }
        }
        let report = &f.impact;
        let mut impact = section("Impact on functionality", theme)
            .child(impact_line(report.impact, theme))
            .child(meta_line(
                theme,
                security_view::impact_basis(report.basis).into(),
            ));
        if !report.reason.is_empty() {
            impact = impact.child(report.reason.clone());
        }
        for (name, items) in [("Affected", &report.affected), ("Tests", &report.tests)] {
            if !items.is_empty() {
                impact = impact
                    .child(meta_line(theme, name.into()))
                    .children(items.iter().cloned());
            }
        }
        let mut history = section("History", theme)
            .child(meta_line(
                theme,
                format!("First seen {}", date(f.first_seen)).into(),
            ))
            .child(meta_line(
                theme,
                format!("Last seen {}", date(f.last_seen)).into(),
            ));
        if let Some(reason) = &f.ignore_reason {
            history = history.child(format!("Ignored: {reason}"));
        }
        let mut sections = vec![problem];
        sections.extend(code);
        sections.extend(text.fix.map(|fix| section("Fix", theme).child(fix)));
        sections.extend([impact, history]);
        sections
    }

    /// One step of a data path: opens the file there.
    fn place_link(
        &self,
        project_id: Ulid,
        at: usize,
        place: &Place,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let label = format!("{}. {}:{}", at + 1, place.path, place.start_line);
        let place = place.clone();
        row_action(
            SharedString::from(format!("finding-flow-{at}")),
            label,
            theme,
        )
        .focus_stop(theme)
        .on_click(cx.listener(move |shell, _, window, cx| {
            shell.open_place(project_id, &place, window, cx);
        }))
    }
}

fn section(title: &'static str, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(space::S))
        .child(section_title(title, theme))
}

/// Title, then severity, impact, confidence and place, each with its name.
fn finding_head(f: &Finding, theme: &Theme) -> gpui::Div {
    let (icon, color) = severity_look(f, theme);
    let fact = |name: &'static str, value: gpui::AnyElement| {
        div()
            .flex()
            .gap(px(space::S))
            .child(
                div()
                    .flex_none()
                    .w(px(theme::FINDING_FACT_WIDTH))
                    .text_color(rgb(theme.text_muted))
                    .child(name),
            )
            .child(div().flex_1().min_w_0().child(value))
    };
    let state = match f.handling {
        Handling::Open => None,
        Handling::Fixed => Some("Fixed"),
        Handling::Ignored => Some("Ignored"),
    };
    div()
        .flex()
        .flex_col()
        .gap(px(space::S))
        .child(
            div()
                .text_size(font_size::EMPTY_TITLE)
                .font_weight(FontWeight(weight::SEMIBOLD))
                .child(security_view::explain(f).title),
        )
        .children(state.map(|state| fact("State", state.into_any_element())))
        .child(fact(
            "Severity",
            icon_text(
                icon,
                div()
                    .text_color(rgb(color))
                    .child(security_view::severity_word(f)),
                color,
            )
            .into_any_element(),
        ))
        .child(fact(
            "Impact of the fix",
            impact_line(f.impact.impact, theme).into_any_element(),
        ))
        .child(fact(
            "Confidence",
            security_view::confidence_word(f.confidence).into_any_element(),
        ))
        .child(fact(
            "Place",
            security_view::place_path(f).into_any_element(),
        ))
}

fn impact_line(impact: Impact, theme: &Theme) -> gpui::Div {
    let word = security_view::impact_word(impact);
    if impact == Impact::High {
        return icon_text(Icon::TriangleAlert, word, theme.status_needs_input);
    }
    div().child(word)
}

fn advisory(a: &Advisory, theme: &Theme) -> gpui::Div {
    let fixed = match &a.fixed {
        Some(version) => format!("fixed in {version}"),
        None => "no fixed version".to_owned(),
    };
    div()
        .flex()
        .flex_col()
        .child(meta_line(theme, format!("{} · {fixed}", a.id).into()))
        .when(!a.summary.is_empty(), |el| el.child(a.summary.clone()))
}

/// The marked lines and those around them, read from the file now.
fn code_section(f: &Finding, code: &FindingCode, changed: bool, theme: &Theme) -> gpui::Div {
    let block = section("Code", theme);
    let lines = match code {
        FindingCode::Loading => return block.child(meta_line(theme, "Loading…".into())),
        FindingCode::Failed(error) => return block.child(meta_line(theme, error.clone().into())),
        FindingCode::Lines(None) => {
            let text = format!("Line {} is not in the file any more.", f.place.start_line);
            return block.child(meta_line(theme, text.into()));
        }
        FindingCode::Lines(Some(lines)) => lines,
    };
    let color = severity_look(f, theme).1;
    block
        .when(changed, |el| {
            el.child(notice(
                theme.status_needs_input,
                "The code changed after the scan: the marked line may be another one.".into(),
            ))
        })
        .child(
            div()
                .id("finding-code")
                .overflow_x_scroll()
                .rounded(px(radius::MEDIUM))
                .bg(rgb(theme.code_bg))
                .py(px(space::S))
                .font_family(theme.terminal_font_family.clone())
                .text_size(font_size::META)
                .children(lines.iter().map(|line| {
                    div()
                        .flex()
                        .gap(px(space::M))
                        .px(px(space::S))
                        .whitespace_nowrap()
                        .border_l(px(theme::PANE_ACCENT_WIDTH))
                        .border_color(match line.marked {
                            true => rgb(color).into(),
                            false => gpui::transparent_black(),
                        })
                        .when(line.marked, |el| el.bg(theme.tint(color)))
                        .child(
                            div()
                                .flex_none()
                                .w(px(theme::FINDING_LINE_WIDTH))
                                .text_right()
                                .text_color(rgb(theme.text_subtle))
                                .child(line.number.to_string()),
                        )
                        .child(div().flex_none().child(line.text.replace('\t', "    ")))
                })),
        )
}
````

`crates/mkrew-ui/src/shell/focus.rs`:

````diff
--- a/crates/mkrew-ui/src/shell/focus.rs
+++ b/crates/mkrew-ui/src/shell/focus.rs
@@ -586,6 +586,13 @@ impl Shell {
             window.focus(&ui.focus, cx);
             return;
         }
+        if self.focused_key(window) == Some(PaneKey::Finding)
+            && let Some((project, _)) = self.tab_scope(window)
+            && let Some(ui) = self.findings.get(&project)
+        {
+            window.focus(&ui.focus, cx);
+            return;
+        }
         if let Some(PaneKey::Meeting(id)) = self.focused_key(window)
             && let Some(ui) = self.meetings.get(&id)
         {
````

`crates/mkrew-ui/src/shell/pane_drop.rs`:

````diff
--- a/crates/mkrew-ui/src/shell/pane_drop.rs
+++ b/crates/mkrew-ui/src/shell/pane_drop.rs
@@ -153,6 +153,7 @@ impl Shell {
             PaneKey::Db(id) => self.db_title(*id).to_owned().into(),
             PaneKey::Meeting(id) => self.meeting_title(*id).to_owned().into(),
             PaneKey::E2e(_) => "E2E".into(),
+            PaneKey::Finding => "Finding".into(),
         }
     }
 
@@ -509,7 +510,9 @@ impl Shell {
                 let leaf = Leaf::Meeting { meeting, id };
                 self.place_leaf(project_id, leaf, place, window, cx);
             }
-            leaf @ Leaf::E2e { .. } => self.place_leaf(project_id, leaf, place, window, cx),
+            leaf @ (Leaf::E2e { .. } | Leaf::Finding { .. }) => {
+                self.place_leaf(project_id, leaf, place, window, cx)
+            }
             Leaf::Db { db, id } => {
                 self.place_leaf(project_id, Leaf::Db { db, id }, place, window, cx);
             }
````

`crates/mkrew-ui/src/shell/pane_render.rs`:

````diff
--- a/crates/mkrew-ui/src/shell/pane_render.rs
+++ b/crates/mkrew-ui/src/shell/pane_render.rs
@@ -51,6 +51,7 @@ impl Shell {
                         .or_else(|| db_label(tab).map(|id| self.db_title(id)))
                         .or_else(|| meeting_label(tab).map(|id| self.meeting_title(id)))
                         .or_else(|| e2e_label(tab).map(|_| "E2E"))
+                        .or_else(|| finding_label(tab))
                         .or_else(|| session_label(tab, self.sidebar.sessions()));
                     let item = DraggedItem {
                         list: ReorderList::Tabs(project_id, tab.pinned),
@@ -225,6 +226,7 @@ impl Shell {
             .or_else(|| db_label(tab).map(|id| self.db_title(id)))
             .or_else(|| meeting_label(tab).map(|id| self.meeting_title(id)))
             .or_else(|| e2e_label(tab).map(|_| "E2E"))
+            .or_else(|| finding_label(tab))
             .or_else(|| session_label(tab, self.sidebar.sessions()));
         // A double-click renames that pane while the tab keeps its default name, else the tab.
         let rename_pane = double_click_renames(tab, self.sidebar.sessions());
@@ -278,6 +280,9 @@ impl Shell {
                 icon_svg(Icon::FileDiff, theme::TAB_ICON_SIZE, color).into_any_element()
             }
             PaneIcon::Web => icon_svg(Icon::Globe, theme::TAB_ICON_SIZE, color).into_any_element(),
+            PaneIcon::Finding => {
+                icon_svg(Icon::ShieldCheck, theme::TAB_ICON_SIZE, color).into_any_element()
+            }
             PaneIcon::E2e => {
                 icon_svg(Icon::ListChecks, theme::TAB_ICON_SIZE, color).into_any_element()
             }
@@ -728,6 +733,7 @@ impl Shell {
             PaneKey::Db(id) => self.render_db_pane(project_id, *id, is_focused, theme, window, cx),
             PaneKey::Meeting(id) => self.render_meeting_pane(*id, width, theme, window, cx),
             PaneKey::E2e(id) => self.render_e2e_pane(*id, width, theme, window, cx),
+            PaneKey::Finding => self.render_finding_pane(project_id, theme, window, cx),
         };
         // Reading width caps the terminal grid (and the Chat list); a surface lays out its own
         // columns (`page_column`), so the cap would only narrow its scroll area.
````

`crates/mkrew-ui/src/shell/places.rs`:

````diff
--- a/crates/mkrew-ui/src/shell/places.rs
+++ b/crates/mkrew-ui/src/shell/places.rs
@@ -246,6 +246,7 @@ impl Shell {
             let focus = match &key {
                 PaneKey::Meeting(id) => self.meetings.get(id).map(|ui| &ui.focus),
                 PaneKey::E2e(id) => self.e2es.get(id).map(|ui| &ui.focus),
+                PaneKey::Finding => self.findings.get(&project_id).map(|ui| &ui.focus),
                 _ => None,
             };
             if let Some(focus) = focus {
````

`crates/mkrew-ui/src/shell/security.rs`:

````diff
--- a/crates/mkrew-ui/src/shell/security.rs
+++ b/crates/mkrew-ui/src/shell/security.rs
@@ -1,5 +1,5 @@
 //! The right panel's Security tab: loading, scans, the scanner download and rendering (SPEC §20Q,
-//! ADR 0138).
+//! ADR 0138). The open finding is in `finding_pane.rs`.
 
 use gpui::{ScrollStrategy, uniform_list};
 use mkrew_protocol::security::{
@@ -86,7 +86,7 @@ impl Shell {
     }
 
     /// With every change of what is on screen (`sync_panes`): workspaces that came on screen are
-    /// asked once.
+    /// asked once, and the Finding panes follow the layouts.
     pub(crate) fn sync_security(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
         if self.connection.is_some() {
             if self.security_status.is_none() {
@@ -99,6 +99,7 @@ impl Shell {
                 }
             }
         }
+        self.sync_findings(window, cx);
     }
 
     fn refresh_security(
@@ -121,13 +122,14 @@ impl Shell {
         let call = connection.call::<SecurityList>(Request::SecurityList(target(project_id)));
         cx.spawn_in(window, async move |this, cx| {
             let list = call.await.map_err(|error| format!("{error:#}"));
-            let _ = Shell::answer(&this, cx, |shell, _, cx| {
+            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                 let Some(ui) = shell.security.get_mut(&project_id) else {
                     return;
                 };
                 if let Err(error) = ui.view.loaded(list) {
                     shell.toast_error(format!("Cannot read the findings: {error}"), cx);
                 }
+                shell.read_finding_code(project_id, window, cx);
                 cx.notify();
             });
         })
@@ -183,6 +185,7 @@ impl Shell {
             Event::GitChanged(changed) if changed.worktree_task_id.is_none() && changed.files => {
                 if let Some(ui) = self.security.get_mut(&changed.project_id) {
                     ui.view.git_changed();
+                    self.read_finding_code(changed.project_id, window, cx);
                     cx.notify();
                 }
             }
@@ -304,7 +307,7 @@ impl Shell {
         }
     }
 
-    /// ↑ ↓ move, `/` goes to the filter, Tab walks the buttons.
+    /// ↑ ↓ move, Enter opens, `/` goes to the filter, Tab walks the buttons.
     fn security_key_down(
         &mut self,
         project_id: Ulid,
@@ -335,6 +338,10 @@ impl Shell {
                     ui.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
                 }
             }
+            "enter" if plain && on_root => {
+                let Some(id) = ui.view.selected else { return };
+                self.open_finding(project_id, id, window, cx);
+            }
             "escape" if plain && typing => ui.typing = false,
             "/" if plain && on_root && !typing => ui.typing = true,
             _ if typing => match field_edit(&event.keystroke, cx) {
@@ -944,11 +951,8 @@ fn finding_row(
             &format!("{title}\n{}", security_view::place_path(f)),
             "",
         ))
-        .on_click(cx.listener(move |shell, _, _, cx| {
-            if let Some(ui) = shell.security.get_mut(&project_id) {
-                ui.view.selected = Some(id);
-            }
-            cx.notify();
+        .on_click(cx.listener(move |shell, _, window, cx| {
+            shell.open_finding(project_id, id, window, cx);
         }));
     // As wide as the panel, not as its text: a long title ends in "…".
     div()
````

`crates/mkrew-ui/src/shell/tabs.rs`:

````diff
--- a/crates/mkrew-ui/src/shell/tabs.rs
+++ b/crates/mkrew-ui/src/shell/tabs.rs
@@ -951,6 +951,11 @@ impl Shell {
             Some(PaneKey::Db(id)) => self.close_db_pane(id, window, cx),
             Some(PaneKey::Meeting(id)) => self.close_meeting_pane(id, window, cx),
             Some(key @ PaneKey::E2e(_)) => self.close_e2e_pane(&key, window, cx),
+            Some(PaneKey::Finding) => {
+                if let Some((project_id, _)) = self.tab_scope(window) {
+                    self.remove_leaf(project_id, PaneKey::Finding, window, cx);
+                }
+            }
             None => {}
         }
     }
````

`crates/mkrew-ui/src/split.rs`:

````diff
--- a/crates/mkrew-ui/src/split.rs
+++ b/crates/mkrew-ui/src/split.rs
@@ -65,6 +65,8 @@ pub enum PaneKey {
     Meeting(Ulid),
     /// An E2E pane, by its leaf's own id.
     E2e(Ulid),
+    /// The security finding of the workspace that is open; one per workspace, like `Diff`.
+    Finding,
 }
 
 impl PaneKey {
@@ -77,7 +79,8 @@ impl PaneKey {
             | PaneKey::Web(_)
             | PaneKey::Db(_)
             | PaneKey::Meeting(_)
-            | PaneKey::E2e(_) => None,
+            | PaneKey::E2e(_)
+            | PaneKey::Finding => None,
         }
     }
 }
@@ -127,6 +130,8 @@ pub enum Leaf {
         e2e: Option<Ulid>,
         id: Ulid,
     },
+    /// A security finding (ADR 0138), by its id. Another one replaces it in place.
+    Finding { finding: Ulid },
     /// A Meeting pane (ADR 0132): the meeting it shows, empty for the list. The key is always
     /// written: without it a broken leaf of another kind would read as this one.
     Meeting {
@@ -224,6 +229,7 @@ impl Leaf {
             Leaf::Web { id, .. } => PaneKey::Web(*id),
             Leaf::Db { id, .. } => PaneKey::Db(*id),
             Leaf::E2e { id, .. } => PaneKey::E2e(*id),
+            Leaf::Finding { .. } => PaneKey::Finding,
             Leaf::Meeting { id, .. } => PaneKey::Meeting(*id),
         }
     }
@@ -240,6 +246,7 @@ impl Leaf {
             (Leaf::Db { id, .. }, PaneKey::Db(key)) => id == key,
             (Leaf::Meeting { id, .. }, PaneKey::Meeting(key)) => id == key,
             (Leaf::E2e { id, .. }, PaneKey::E2e(key)) => id == key,
+            (Leaf::Finding { .. }, PaneKey::Finding) => true,
             _ => false,
         }
     }
@@ -598,7 +605,8 @@ impl Node {
             | Leaf::Web { .. }
             | Leaf::Db { .. }
             | Leaf::Meeting { .. }
-            | Leaf::E2e { .. } => None,
+            | Leaf::E2e { .. }
+            | Leaf::Finding { .. } => None,
         }
     }
 
@@ -611,7 +619,8 @@ impl Node {
             | Leaf::Web { .. }
             | Leaf::Db { .. }
             | Leaf::Meeting { .. }
-            | Leaf::E2e { .. } => None,
+            | Leaf::E2e { .. }
+            | Leaf::Finding { .. } => None,
         }
     }
 
````

`crates/mkrew-ui/src/tabs.rs`:

````diff
--- a/crates/mkrew-ui/src/tabs.rs
+++ b/crates/mkrew-ui/src/tabs.rs
@@ -980,6 +980,8 @@ pub enum PaneIcon {
     Meeting,
     /// An E2E pane.
     E2e,
+    /// A security finding.
+    Finding,
 }
 
 /// What a tab chip shows in front of its title.
@@ -1020,6 +1022,7 @@ pub fn tab_icons(tab: &Tab, sessions: &[Session], viewed: &Viewed) -> TabIcons {
         PaneKey::Db(_) => Some(PaneIcon::Db),
         PaneKey::Meeting(_) => Some(PaneIcon::Meeting),
         PaneKey::E2e(_) => Some(PaneIcon::E2e),
+        PaneKey::Finding => Some(PaneIcon::Finding),
     });
     TabIcons { status, pane }
 }
@@ -1090,6 +1093,11 @@ pub fn e2e_label(tab: &Tab) -> Option<Ulid> {
     }
 }
 
+/// `Finding` when the finding pane names the tab, like [`diff_label`].
+pub fn finding_label(tab: &Tab) -> Option<&'static str> {
+    (tab.focused() == Some(&PaneKey::Finding) && has_default_title(tab)).then_some("Finding")
+}
+
 /// The ids of the database panes among `keys` (the keys of tabs about to close).
 pub fn db_ids(keys: &[PaneKey]) -> Vec<Ulid> {
     keys.iter()
````

`crates/mkrew-ui/src/theme.rs`:

````diff
--- a/crates/mkrew-ui/src/theme.rs
+++ b/crates/mkrew-ui/src/theme.rs
@@ -1022,6 +1022,10 @@ pub const PLUS_ROW_COLLAPSE_DELAY: Duration = Duration::from_millis(150);
 pub const READABLE_WIDTH: f32 = 560.0;
 /// A row of the Security tab: two lines; a heading is as tall.
 pub const FINDING_ROW_HEIGHT: f32 = 44.0;
+/// The Finding pane's column, the names of its facts and its line numbers.
+pub const FINDING_MAX_WIDTH: f32 = 760.0;
+pub const FINDING_FACT_WIDTH: f32 = 128.0;
+pub const FINDING_LINE_WIDTH: f32 = 40.0;
 
 /// Terminal and code font families by preference; the first one installed is used (SPEC §14).
 #[cfg(windows)]
````

- [ ] **Step 4: Run the tests**

````bash
cargo test -p mkrew-ui -j 4 --lib --bins
cargo clippy --workspace --all-targets -j 4 -- -D warnings
````

Expected: all pass, clippy clean.

- [ ] **Step 5: Commit**

````bash
cargo fmt --all
git add crates/mkrew-ui/src/main.rs \
  crates/mkrew-ui/src/redraw.rs \
  crates/mkrew-ui/src/shell.rs \
  crates/mkrew-ui/src/shell/connection.rs \
  crates/mkrew-ui/src/shell/finding_pane.rs \
  crates/mkrew-ui/src/shell/focus.rs \
  crates/mkrew-ui/src/shell/pane_drop.rs \
  crates/mkrew-ui/src/shell/pane_render.rs \
  crates/mkrew-ui/src/shell/places.rs \
  crates/mkrew-ui/src/shell/security.rs \
  crates/mkrew-ui/src/shell/tabs.rs \
  crates/mkrew-ui/src/split.rs \
  crates/mkrew-ui/src/tabs.rs \
  crates/mkrew-ui/src/theme.rs
git commit -m "feat(ui): Finding pane"
````

### Task 7: Documents, screenshots and full verify

**Files:**
- Modify: `docs/HUMAN_CHECKS.md`
- Modify: `docs/PROGRESS.md`
- Modify: `docs/SPEC.md`
- Create: `docs/decisions/0138-security-tab.md`
- Create: `docs/screenshots/security-*.png`

**Interfaces:**
- Consumes: everything above.
- Produces: nothing for other tasks.

- [ ] **Step 1: Write the documents**

`docs/HUMAN_CHECKS.md`:

````diff
--- a/docs/HUMAN_CHECKS.md
+++ b/docs/HUMAN_CHECKS.md
@@ -51,5 +51,15 @@ The loop keeps going; report problems by adding a task line to PROGRESS.md or wr
 
+### To verify - 2026-12-27 Security tab (ADR 0138)
+
+Restart the daemon and the UI together after installing (protocol 74).
+
+- [ ] **Your projects:** Ctrl+Shift+8, Download and scan in a FastAPI and in a Next.js project; the titles, problems and fixes read well, and the colors tell Critical, High, Medium and Low apart in your theme.
+- [ ] **Work through a few:** open findings with ↓ and Enter, Open file goes to the line, Ignore with a reason, and the ignored one is under "ignored" in the footer.
+- [ ] **After a real fix:** the tab says "Code changed"; after Scan the finding is under "fixed".
+- [ ] **Two windows:** a Finding tab torn off to its own window still opens files in the workspace's window.
+- [ ] **macOS:** Ctrl+Cmd+8 opens the tab.
+
 ### To verify - 2026-12-27 Security scan engine (ADR 0137)
 
-There is no pane yet; use `mk security`.
+`mk security` in a terminal, or the Security tab.
 Restart the daemon and the UI together after installing (protocol 73).
````

`docs/PROGRESS.md`:

````diff
--- a/docs/PROGRESS.md
+++ b/docs/PROGRESS.md
@@ -32,2 +32,3 @@ SPEC §18), set `status: RUNNING` and restart the loop.
 
+- 2026-12-27 Security tab (plan docs/superpowers/plans/2026-12-27-security-scan-4-ui.md, ADR 0138, protocol 74 `security.cancel_install`, no migration, SPEC §10, §20Q items 9 and 10): `mkrew_ui::security_view` (pure), `shell/security.rs` (tab), `shell/finding_pane.rs`, `Leaf::Finding` / `PaneKey::Finding`, `Theme::severity`, `Icon::ShieldCheck`; the engine names source files that were not read and code without a rule. Verify and fix with an agent are the next plan. Checks in HUMAN_CHECKS "2026-12-27 Security tab". Outside the milestone loop.
 - 2026-12-27 security scan engine (spec docs/superpowers/specs/2026-12-26-security-scan-design.md, plan docs/superpowers/plans/2026-12-27-security-scan-3-engine.md, ADR 0137, protocol 73, migration 0028, SPEC §20Q): `mkrew_core::security` (parsers, severity, impact, fingerprints, `close::is_fixed`), daemon `security/` (`install`, `process`, `scan`, `workspace`, `hub`), `mk security`, rules in `crates/mkrew-daemon/security-rules`. Verify, fix and the pane are later plans. Checks in HUMAN_CHECKS "2026-12-27 Security scan engine". Outside the milestone loop.
````

`docs/SPEC.md`:

````diff
--- a/docs/SPEC.md
+++ b/docs/SPEC.md
@@ -1167,6 +1167,6 @@ Its tab row is `[Files│Session│Git]`; files and the diff open as tabs and pa
 - **Right panel** (ADR 0038, ADR 0081, ADR 0084): a column right of the Terminals view (the tab's panes) with
-  tabs `Files │ Session │ Git │ Schedules` (icon tabs on the left of its tab row with the title in the tooltip, Tern style, ADR 0110; a click switches the tab; the `Git` tab shows the changed count). The title bar's `◨` and `Ctrl+Shift+Y` hide
+  tabs `Files │ Session │ Git │ Schedules │ Security` (icon tabs on the left of its tab row with the title in the tooltip, Tern style, ADR 0110; a click switches the tab; the `Git` tab shows the changed count, the `Security` tab the open findings that are new in the branch). The title bar's `◨` and `Ctrl+Shift+Y` hide
   and show it and keep the tab; from the Board or Docs view the key shows Terminals with the
-  panel open. `[ui] right_panel` (`"files"`, `"session"`, `"git"`, `"schedules"` or `"hidden"`, default hidden) remembers
-  it across restarts. Drag its left edge to resize (240–560 px, one width for all four tabs, saved as
+  panel open. `[ui] right_panel` (`"files"`, `"session"`, `"git"`, `"schedules"`, `"security"` or `"hidden"`, default hidden) remembers
+  it across restarts. Drag its left edge to resize (240–560 px, one width for all tabs, saved as
   `[ui] inspector_width` when the button is released); the terminals lose that width, so an agent
@@ -1184,2 +1184,3 @@ Its tab row is `[Files│Session│Git]`; files and the diff open as tabs and pa
   It shows the next 3 runs and, folded, the grace minutes; Create and Save stay disabled while a field is invalid.
+  **Security tab** (icon ShieldCheck, ADR 0138): the findings of the shown workspace, §20Q item 9.
   **Session card:** agent, title, state + time, the usage of §20E.3 (context
@@ -1836,2 +1837,3 @@ Shortcut text on macOS uses ⌃ ⌥ ⇧ ⌘ in Apple's order with no separator (
 | Workspace | Schedules (palette "Workspace: Schedules"; right panel, the Schedules tab; ADR 0127) | Ctrl+Shift+6 |
+| Workspace | Security (palette "Workspace: Security"; right panel, the Security tab; ADR 0138); "Security: Scan" and "Security: Stop the scan" have no key | Ctrl+Shift+8 |
 | Inbox | Jump to next / previous item needing attention (sessions asking for input first, then newest first) | Ctrl+Shift+I / Ctrl+Alt+I |
@@ -2702,3 +2704,3 @@ diff_mode = "unified"       # §12B; "unified" | "split"; the Git diff header to
 inspector_width = 300       # §10; px, the right panel's width (dragging its edge writes it; kept 240–560)
-right_panel = "hidden"      # §10; "files" | "session" | "git" | "schedules" | "hidden"; the right panel's toggle and tabs write it
+right_panel = "hidden"      # §10; "files" | "session" | "git" | "schedules" | "security" | "hidden"; the right panel's toggle and tabs write it
 sidebar_width = 280         # §10; px, the workspace sidebar's width (dragging its edge writes it; kept 200–480)
@@ -3637,3 +3639,3 @@ Spec: `docs/superpowers/specs/2026-12-26-e2e-pane-design.md` (its section 15 lis
 
-### §20Q Security scan (outside the milestones, ADR 0137)
+### §20Q Security scan (outside the milestones, ADR 0137, ADR 0138)
 
@@ -3648,5 +3650,6 @@ Finds problems in the source, packages and secrets of a workspace; design: `docs
    Stop, a timeout and the end of the daemon end the whole process tree.
-   Source files over 300 KB are not scanned.
+   Source files over 300 KB are not scanned; they and files that cannot be opened are named, and the scan is Partial.
+   Minified files and the folders of other people's code are left out without a word.
 3. **States.** Done, Partial (something was not read, even with exit code 0, or the repo's `.gitleaksignore` hides secrets), Nothing to check, Failed.
-   "No findings" is said only when no scanner is Partial or Failed.
+   "No findings" is said only when no scanner is Partial or Failed, and what was not there to check is named: code in a language without a rule is not clean code.
 4. **Findings.** Source: one place and CWE. Package: one per lockfile with all its advisories. Secret: one match.
@@ -3665 +3668,10 @@ Finds problems in the source, packages and secrets of a workspace; design: `docs
    `MKREW_SECURITY_RULES` names another folder, and `MKREW_FAKE_SCANNER` turns `mkrew-fakeagent` into the scanners.
+9. **Security tab.** It covers the workspace folder; a task's worktree is scanned with `mk security scan --task`.
+   Before the first scan it lists the scanners with version and size, says that package names go to osv.dev, and **Download and scan** starts a scan when the download ends; **Cancel** stops the download.
+   Then: Scan or Stop, the age of the results, "Code changed" when Git reported a change after the scan while the app ran, a filter, and the open findings, new in this branch first, then the worst.
+   A row has the severity (icon, color and word), the impact of the fix and the place; the footer opens the fixed and the ignored ones.
+   Old results stay during a scan. A scan that is not complete says what was not read and offers Retry, or the download when a scanner is missing.
+   Keys: ↑ ↓ move, Enter opens, `/` filters.
+10. **Finding pane.** One per workspace (`{ "finding": id }` in the layout); another finding replaces it.
+   It shows severity, impact, confidence and place, then Problem with the data path, Code, Fix, Impact on functionality and History; Open file, Rescan, and Ignore with a reason or Reopen.
+   The code is read from the file when it is shown; the daemon does not send it. Lines of secrets and hard-coded credentials are masked.
````

Create `docs/decisions/0138-security-tab.md`:

````markdown
# 0138 - Security tab and Finding pane

- Date: 2026-12-27
- Status: accepted (SPEC §10, §13, §20Q)
- Protocol: 73 to 74 (`security.cancel_install`). Migration: none.

## Context

The scan engine (ADR 0137) had only `mk security`.
The user wants to see how bad each problem is and what its fix may break, without leaving the app.

## Decision

- The list is a tab of the right panel, and one finding opens as a pane, like Git and its diff.
  One Finding pane per workspace: the next finding replaces the shown one, so reading ten findings leaves no ten tabs.
- Severity has four colors of its own in every theme, not those of an agent's state, and always an icon and the word.
- Title, problem and fix are cut from the text of Mkrew's own rules, which all read "what happens, so what follows. How to fix it.".
  A test in the daemon keeps them so. Other rules show their text whole and no Fix section.
- Source files that Opengrep left out without a word are named by comparing the listed files with those it reports.
- A scan of code without a rule for its language says so instead of "No findings".
- The code is read from the file when the pane shows it. Every line in it that a finding calls a secret is masked.
- The reason for Ignore is a field in the pane, not a dialog.
- There is no Verify and no Fix button until an agent can do it.

## Consequences

- "Code changed" is known only while the app runs. After a restart the tab shows the age of the scan only.
- The marked line can be wrong after an edit; the pane says so when it knows of one.
- The findings of every workspace on screen are loaded also while the tab is hidden, because its button shows the count.
- At the narrowest panel (240 px) a row cuts the place; the tooltip has it.
````

- [ ] **Step 2: Verify everything**

The run takes more than 10 minutes: start it as a named service and wait for its last line.

````bash
"C:/Program Files/Git/bin/bash.exe" scripts/verify.sh
````

Expected: exit code 0 and 0 failed. If only integration tests fail, check the helpers first (see "Before Task 1").

- [ ] **Step 3: Look at it in the app**

Copy the four programs out of `target/debug` right after the build, so no other session replaces them, and start the sandbox from the copy:

````bash
mkdir -p $CARGO_TARGET_DIR/security-ui/bin
cp $CARGO_TARGET_DIR/debug/{mkrew,mkrew-daemon,mk,mkrew-fakeagent}.exe $CARGO_TARGET_DIR/security-ui/bin/
export MKREW_SECURITY_RULES="$PWD/crates/mkrew-daemon/security-rules" MKREW_SECRETS=memory
powershell -File scripts/smoke.ps1 start -Theme dark -Target ../../target/security-ui/bin
````

Give the test workspace `api` a FastAPI file with an SQL query built from text, a React page with `dangerouslySetInnerHTML`, a `package-lock.json` with lodash 4.17.15 and an `.env` with a made-up token; commit one part on `main` and the rest on a branch. Then take each picture, in dark, and those marked * also in light:

| File | What it must show |
|---|---|
| `security-install.png` | Scanners with version and size, "Download and scan" |
| `security-download.png` | Progress and Cancel |
| `security-list.png` * | New and Existing, the count on the tab button |
| `security-finding.png` * | Severity, impact, data path, marked line, fix |
| `security-secret.png` | The masked line |
| `security-incomplete.png` * | A `.py` file over 300 KB is named |
| `security-narrow.png` | `[ui] inspector_width = 240`, severity and impact readable |

Press Cancel once during a download, ignore one finding with a typed reason, and close the sandbox with `powershell -File scripts/smoke.ps1 stop`.
Expected: no row is cut without "...", nothing overlaps, no secret is readable in any picture.

- [ ] **Step 4: Commit**

````bash
git add docs/SPEC.md docs/decisions/0138-security-tab.md docs/HUMAN_CHECKS.md docs/PROGRESS.md docs/screenshots/security-*.png
git commit -m "docs: Security tab (ADR 0138)"
````

## Spec coverage

| Spec | Where |
|---|---|
| 10.1 count, header, groups, footer, rows | Tasks 3 and 5 |
| 10.2 tab states | Tasks 1 (nothing to check), 2 (Cancel), 3 (`body`, `gaps`, `absent`), 5 |
| 10.3 pane | Tasks 3 (`explain`, `code`) and 6; verdicts, fixes and the agent buttons are the next plan |
| 10.4 colors and keys | Tasks 4 and 5 |
| 11 requests | Task 2; the rest exists since plan 3 |
| 12 privacy | Task 3 (masking); Task 6 reads the file and stores nothing |
| 13 UI check | Task 7 |
