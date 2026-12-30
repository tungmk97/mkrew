//! Security scans through the daemon, with the fake scanners of `mkrew-fakeagent` (ADR 0137).

use mkrew_protocol::security::*;

use super::*;

/// In every source line and secret; it must never leave the repo.
const MARKER: &str = "pa55-marker";

/// The rules the fake Opengrep knows, and one that reads no Python. The shipped set would make
/// every scan read hundreds of files; `security/rules.rs` tests it.
const RULES: [(&str, &str, &str, &str); 3] = [
    (
        "mkrew/command.yml",
        "mkrew-fastapi-command-injection",
        "python",
        "CWE-78",
    ),
    (
        "mkrew/xss.yml",
        "mkrew-fastapi-cross-site-scripting",
        "python",
        "CWE-79",
    ),
    (
        "third-party/jwt.yml",
        "hardcoded-jwt-secret",
        "javascript",
        "CWE-798",
    ),
];

struct Bench {
    env: Env,
    fake: PathBuf,
    rules: PathBuf,
    repo: PathBuf,
}

impl Bench {
    /// A repo on the branch `work`, one commit after `main` nothing changed yet: a source problem,
    /// a secret and an old package, all in `main`.
    fn new() -> Self {
        let env = Env::new();
        let fake = env.dir.path().join("fake");
        std::fs::create_dir_all(&fake).unwrap();
        std::fs::write(fake.join("advisories"), "G-1").unwrap();
        let rules = env.dir.path().join("rules");
        for (file, id, language, cwe) in RULES {
            let path = rules.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            let text = format!(
                "rules:\n- id: {id}\n  languages: [{language}]\n  metadata:\n    cwe: {cwe}\n"
            );
            std::fs::write(path, text).unwrap();
        }
        let program = built_bin("mkrew-fakeagent");
        let program = program.display();
        env.write_settings(&format!(
            "[security]\nopengrep = '{program}'\nosv_scanner = '{program}'\ngitleaks = '{program}'\n"
        ));
        let repo = env.repo();
        std::fs::create_dir_all(repo.join("api")).unwrap();
        let bench = Self {
            env,
            fake,
            rules,
            repo,
        };
        bench.write("api/old.py", &format!("run(BAD, '{MARKER}')\n"));
        bench.write("keys.txt", &format!("TOKEN={MARKER}\n"));
        bench.write("package-lock.json", "4.17.15");
        bench.write(".gitignore", "ignored/\n");
        bench.write("ignored/x.py", "run(BAD)\n");
        git(&bench.repo, &["init", "-q", "-b", "main"]);
        git(&bench.repo, &["add", "-A"]);
        git(&bench.repo, &["commit", "-qm", "one"]);
        git(&bench.repo, &["checkout", "-qb", "work"]);
        bench
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.repo.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn mode(&self, scanner: &str, mode: &str) {
        std::fs::write(self.fake.join(format!("{scanner}.mode")), mode).unwrap();
    }

    /// How often `scanner` ran.
    fn calls(&self, scanner: &str) -> usize {
        let calls = std::fs::read_to_string(self.fake.join("calls")).unwrap_or_default();
        calls.lines().filter(|l| *l == scanner).count()
    }

    fn start(&self) -> (Daemon, Client, SecurityTarget) {
        let (daemon, mut client) = self.env.start_with(&[
            ("MKREW_FAKE_SCANNER", &self.fake),
            ("MKREW_SECURITY_RULES", &self.rules),
        ]);
        let target = SecurityTarget {
            project_id: client.add_project(&self.repo).id,
            task_id: None,
        };
        (daemon, client, target)
    }

    fn worktrees(&self) -> usize {
        git(&self.repo, &["worktree", "list"]).lines().count()
    }

    /// Nothing of a scan is left behind.
    fn assert_clean(&self) {
        assert_eq!(self.worktrees(), 1);
        let left = std::fs::read_dir(self.env.data_dir().join("security"));
        assert_eq!(left.into_iter().flatten().count(), 0);
    }
}

fn list(client: &mut Client, target: SecurityTarget) -> SecurityList {
    client
        .call(Request::SecurityList(target))
        .into_result()
        .unwrap()
}

fn wait_idle(client: &mut Client, target: SecurityTarget) -> SecurityList {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let list = list(client, target);
        if list.active.is_none() {
            return list;
        }
        assert!(Instant::now() < deadline, "still scanning: {list:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn all_of(target: SecurityTarget) -> Request {
    only(target, &[])
}

fn only(target: SecurityTarget, categories: &[Category]) -> Request {
    Request::SecurityScan(ScanParams {
        target,
        categories: categories.to_vec(),
    })
}

fn scan(client: &mut Client, target: SecurityTarget) -> SecurityList {
    scan_only(client, target, &[])
}

fn scan_only(client: &mut Client, target: SecurityTarget, categories: &[Category]) -> SecurityList {
    let started: Scan = client.call(only(target, categories)).into_result().unwrap();
    let list = wait_idle(client, target);
    assert_eq!(list.last.as_ref().map(|s| s.id), Some(started.id));
    list
}

fn at<'a>(list: &'a SecurityList, path: &str) -> &'a Finding {
    let found = list.findings.iter().find(|f| f.place.path == path);
    found.unwrap_or_else(|| panic!("nothing at {path}: {list:?}"))
}

fn states(list: &SecurityList) -> Vec<ScannerState> {
    let scan = list.last.as_ref().unwrap();
    scan.scanners.iter().map(|s| s.state).collect()
}

/// Whether any file below `dir` holds `text`.
fn holds(dir: &Path, text: &str) -> bool {
    std::fs::read_dir(dir).unwrap().any(|entry| {
        let path = entry.unwrap().path();
        if path.is_dir() {
            return holds(&path, text);
        }
        let bytes = std::fs::read(&path).unwrap_or_default();
        bytes.windows(text.len()).any(|w| w == text.as_bytes())
    })
}

#[test]
fn a_scan_tells_new_from_old_and_fixed_is_a_fact() {
    let bench = Bench::new();
    bench.write("api/new.py", "run(BAD)\n");
    let (_daemon, mut client, target) = bench.start();

    let first = scan(&mut client, target);
    assert_eq!(states(&first), [ScannerState::Done; 3]);
    assert_eq!(first.findings.len(), 4, "{first:?}");
    assert_eq!(at(&first, "api/new.py").new_in_branch, Some(true));
    for old in ["api/old.py", "keys.txt", "package-lock.json"] {
        assert_eq!(at(&first, old).new_in_branch, Some(false), "{old}");
    }
    assert_eq!(at(&first, "api/new.py").severity, Severity::Critical);
    assert_eq!(at(&first, "package-lock.json").impact.impact, Impact::Low);
    client.wait_event(&Event::SecurityChanged(SecurityChangedEvent {
        project_id: Some(target.project_id),
    }));

    // The base is scanned once; only its packages are looked up again.
    let ignore = |id, reason: &str| {
        Request::SecurityIgnore(FindingIgnoreParams {
            id,
            task_id: None,
            reason: reason.into(),
        })
    };
    let old = at(&first, "api/old.py").id;
    let blank = client.call(ignore(old, "  "));
    assert_eq!(error_code(blank), ErrorCode::InvalidRequest);
    let _: Finding = client.call(ignore(old, "known")).into_result().unwrap();
    bench.write("api/new.py", "run(good)\n");
    std::fs::write(bench.fake.join("advisories"), "G-1\nG-2").unwrap();
    let second = scan(&mut client, target);
    assert_eq!(at(&second, "api/new.py").handling, Handling::Fixed);
    assert_eq!(at(&second, "api/old.py").handling, Handling::Ignored);
    assert_eq!(states(&second), [ScannerState::Done; 3]);
    // A new advisory for a package of the base is not the branch's fault.
    assert_eq!(at(&second, "package-lock.json").new_in_branch, Some(false));
    let calls = std::fs::read_to_string(bench.fake.join("calls")).unwrap();
    assert_eq!(bench.calls("opengrep"), 3, "{calls:?}");
    assert_eq!(bench.calls("osv-scanner"), 4, "{calls:?}");

    bench.write("api/new.py", "run(BAD)\n");
    let third = scan(&mut client, target);
    assert_eq!(at(&third, "api/new.py").handling, Handling::Open);
    let ghost = Request::SecurityGet(FindingRef {
        id: Ulid::new(),
        task_id: None,
    });
    assert_eq!(error_code(client.call(ghost)), ErrorCode::NotFound);

    let shown = serde_json::to_string(&third).unwrap() + &format!("{:?}", client.events);
    assert!(!shown.contains(MARKER));
    client.stop();
    assert!(
        !holds(&bench.env.data_dir(), MARKER),
        "source text was saved"
    );
    bench.assert_clean();
}

/// A task's worktree is scanned there, and what it holds says nothing about the workspace.
#[test]
fn a_task_scan_reads_its_worktree_and_leaves_the_workspace_alone() {
    let bench = Bench::new();
    let scenario = bench.env.dir.path().join("wt.toml");
    std::fs::write(&scenario, "[[step]]\naction = \"ask\"\n").unwrap();
    let args = format!("['--scenario', '{}']", scenario.display());
    bench.env.write_fake_profile_as("wt", &args);
    let (_daemon, mut client, target) = bench.start();
    let before = scan(&mut client, target);

    let created = client.call(Request::TaskCreate(TaskCreateParams {
        project_id: target.project_id,
        title: "Scan me".into(),
        prompt: String::new(),
        agent_profile: Some("wt".into()),
        position: None,
        worktree: true,
    }));
    let task: Task = created.into_result().unwrap();
    let run: SessionSpawnResult = client.call(run_task(task.id)).into_result().unwrap();
    let task = wait_task(&mut client, task.id, |t| t.worktree_path.is_some());
    let root = PathBuf::from(task.worktree_path.clone().unwrap());
    std::fs::write(root.join("api/task.py"), "run(BAD)\n").unwrap();
    std::fs::write(root.join("api/old.py"), "run(good)\n").unwrap();

    let of_task = SecurityTarget {
        task_id: Some(task.id),
        ..target
    };
    let seen = scan(&mut client, of_task);
    assert_eq!(states(&seen), [ScannerState::Done; 3]);
    assert_eq!(at(&seen, "api/task.py").new_in_branch, Some(true));
    assert_eq!(at(&seen, "keys.txt").new_in_branch, Some(false));
    assert!(seen.findings.iter().all(|f| f.place.path != "api/old.py"));
    // Fixed in the task is not fixed in the workspace.
    assert_eq!(list(&mut client, target), before);

    // Its scan ends before the folder goes.
    git(&root, &["add", "-A"]);
    git(&root, &["commit", "-qm", "work"]);
    let kill = Request::SessionKill(SessionKillParams {
        session_id: run.session_id,
        force: true,
    });
    client.call(kill).into_result::<()>().unwrap();
    client.wait_state(run.session_id, SessionState::Exited);
    bench.mode("opengrep", "hang");
    let _: Scan = client.call(all_of(of_task)).into_result().unwrap();
    wait_file(&bench.fake.join("hanging"));
    let removed = client.call(Request::TaskRemoveWorktree(TaskConfirmParams {
        task_id: task.id,
        confirm: true,
    }));
    let _: RemoveWorktreeResult = removed.into_result().unwrap();
    assert!(!root.exists());
    assert!(list(&mut client, of_task).active.is_none());
    client.stop();
}

/// Only the chosen categories are looked for, and nothing is said about the others.
#[test]
fn a_scan_of_some_categories_leaves_the_others_as_they_are() {
    let bench = Bench::new();
    bench.write("api/page.py", "show(XSS)\n");
    let (_daemon, mut client, target) = bench.start();
    let everything = scan(&mut client, target);
    assert_eq!(everything.findings.len(), 4, "{everything:?}");
    assert!(everything.last.unwrap().categories.is_empty());

    // All problems go, but only one kind is looked for.
    bench.write("api/old.py", "run(good)\n");
    bench.write("api/page.py", "show(good)\n");
    bench.write("keys.txt", "nothing\n");
    let secrets = bench.calls("gitleaks");
    let packages = bench.calls("osv-scanner");
    let list = scan_only(&mut client, target, &[Category::Xss]);
    let last = list.last.as_ref().unwrap();
    assert_eq!(last.categories, [Category::Xss]);
    let ran: Vec<Scanner> = last.scanners.iter().map(|s| s.scanner).collect();
    assert_eq!(ran, [Scanner::Opengrep]);
    assert_eq!(states(&list), [ScannerState::Done]);
    assert_eq!(last.base_note, None);
    assert_eq!(bench.calls("gitleaks"), secrets);
    assert_eq!(bench.calls("osv-scanner"), packages);
    assert_eq!(at(&list, "api/page.py").handling, Handling::Fixed);
    for path in ["api/old.py", "keys.txt", "package-lock.json"] {
        assert_eq!(at(&list, path).handling, Handling::Open, "{path}");
    }

    let list = scan_only(&mut client, target, &[Category::Secrets]);
    assert_eq!(states(&list), [ScannerState::Done]);
    assert_eq!(at(&list, "keys.txt").handling, Handling::Fixed);
    assert_eq!(at(&list, "api/old.py").handling, Handling::Open);
}

/// No rule about sign-in reads Python: that is not clean code.
#[test]
fn code_that_no_chosen_rule_reads_is_said() {
    let bench = Bench::new();
    let (_daemon, mut client, target) = bench.start();
    let list = scan_only(&mut client, target, &[Category::Auth]);
    let source = &list.last.as_ref().unwrap().scanners[0];
    assert_eq!(source.state, ScannerState::NothingToCheck);
    assert_eq!(
        source.note,
        "Some code has no rule in the chosen categories."
    );
    let list = scan_only(&mut client, target, &[Category::Injection]);
    assert_eq!(list.last.unwrap().scanners[0].note, "");
}

/// Its list is what the newest scan saw, so a limited one would hide the rest.
#[test]
fn a_task_is_never_scanned_for_some_categories() {
    let bench = Bench::new();
    let (_daemon, mut client, target) = bench.start();
    let of_task = SecurityTarget {
        task_id: Some(Ulid::new()),
        ..target
    };
    let refused = client.call(only(of_task, &[Category::Xss]));
    assert_eq!(error_code(refused), ErrorCode::InvalidRequest);
}

/// A scan of one kind must not make old problems of another kind look new, or the reverse.
#[test]
fn the_base_of_one_choice_is_not_the_base_of_another() {
    let bench = Bench::new();
    bench.write("api/new.py", "run(BAD)\nshow(XSS)\n");
    let (_daemon, mut client, target) = bench.start();
    let list = scan_only(&mut client, target, &[Category::Xss]);
    assert_eq!(list.findings.len(), 1, "{list:?}");
    assert_eq!(list.findings[0].new_in_branch, Some(true));
    let list = scan(&mut client, target);
    assert_eq!(at(&list, "api/old.py").new_in_branch, Some(false));
    assert_eq!(at(&list, "keys.txt").new_in_branch, Some(false));
    // The same choice again: its base is known, and there are no packages to look up.
    let calls = bench.calls("opengrep");
    scan_only(&mut client, target, &[Category::Xss]);
    assert_eq!(bench.calls("opengrep"), calls + 1);
    bench.assert_clean();
}

/// The dangerous mistake: a scanner that did not look makes a problem "fixed".
#[test]
fn a_failed_or_broken_scanner_closes_nothing() {
    let bench = Bench::new();
    let (_daemon, mut client, target) = bench.start();
    scan(&mut client, target);
    bench.write("api/old.py", "run(good)\n");
    for mode in ["fail", "broken"] {
        bench.mode("opengrep", mode);
        let list = scan(&mut client, target);
        assert_eq!(states(&list)[0], ScannerState::Failed, "{mode}");
        assert_eq!(states(&list)[2], ScannerState::Done, "{mode}");
        assert_eq!(at(&list, "api/old.py").handling, Handling::Open, "{mode}");
    }
    bench.mode("opengrep", "");
    let list = scan(&mut client, target);
    assert_eq!(at(&list, "api/old.py").handling, Handling::Fixed);
}

#[test]
fn cancel_and_a_daemon_stop_end_a_scan_that_hangs() {
    let bench = Bench::new();
    let (mut daemon, mut client, target) = bench.start();
    let good = scan(&mut client, target);
    bench.mode("opengrep", "hang");
    let hanging = bench.fake.join("hanging");

    let start = |client: &mut Client| -> Scan {
        let started = client.call(all_of(target));
        started.into_result().unwrap()
    };
    let one = start(&mut client);
    // A second click gets the same scan.
    assert_eq!(start(&mut client).id, one.id);
    wait_file(&hanging);
    client.call(Request::SecurityCancel(target));
    let after = wait_idle(&mut client, target);
    assert_eq!(after.last, good.last, "a canceled scan is not saved");
    assert_eq!(after.findings, good.findings);
    bench.assert_clean();

    std::fs::remove_file(&hanging).unwrap();
    start(&mut client);
    wait_file(&hanging);
    client.stop();
    daemon.wait_exit();
    bench.assert_clean();
}

/// Git refuses to say what it ignores below a submodule, at any depth.
#[test]
fn a_submodule_is_scanned_as_a_repo_of_its_own() {
    let bench = Bench::new();
    let lib = bench.repo.join("libs/deep");
    bench.write("libs/deep/pkg/in.py", "run(BAD)\n");
    bench.write("libs/deep/.gitignore", "gen/\n");
    bench.write("libs/deep/gen/x.py", "run(BAD)\n");
    git(&lib, &["init", "-q", "-b", "main"]);
    git(&lib, &["add", "-A"]);
    git(&lib, &["commit", "-qm", "lib"]);
    git(&bench.repo, &["add", "libs/deep"]);
    git(&bench.repo, &["commit", "-qm", "with a submodule"]);
    let (_daemon, mut client, target) = bench.start();
    let list = scan(&mut client, target);
    assert_eq!(states(&list), [ScannerState::Done; 3], "{list:?}");
    assert_eq!(list.findings.len(), 4, "{list:?}");
    assert_eq!(at(&list, "libs/deep/pkg/in.py").handling, Handling::Open);
    // A new worktree leaves the folder of a submodule empty: that is not a fix.
    let check: FixCheck = client
        .call(Request::SecurityFixCheck(FixCheckParams {
            project_id: target.project_id,
            finding_ids: vec![at(&list, "libs/deep/pkg/in.py").id],
        }))
        .into_result()
        .unwrap();
    assert_eq!(check.missing, ["libs/deep/pkg/in.py"]);
    bench.write("libs/deep/pkg/in.py", "run(good)\n");
    let list = scan(&mut client, target);
    assert_eq!(at(&list, "libs/deep/pkg/in.py").handling, Handling::Fixed);
}

/// The entry of a submodule that is not checked out, with files somebody left in its folder.
#[test]
fn a_submodule_folder_without_its_repo_does_not_stop_the_scan() {
    let bench = Bench::new();
    let head = git(&bench.repo, &["rev-parse", "HEAD"]);
    let entry = format!("160000,{},libs/gone", head.trim());
    git(
        &bench.repo,
        &["update-index", "--add", "--cacheinfo", &entry],
    );
    git(&bench.repo, &["commit", "-qm", "with a submodule"]);
    bench.write("libs/gone/in.py", "run(BAD)\n");
    let (_daemon, mut client, target) = bench.start();
    let list = scan(&mut client, target);
    assert_eq!(states(&list), [ScannerState::Done; 3], "{list:?}");
    assert_eq!(at(&list, "libs/gone/in.py").handling, Handling::Open);
    assert_eq!(list.findings.len(), 4);
}

/// What the base scan could not read is neither old nor new, also from the cache.
#[test]
fn a_file_the_base_scan_could_not_read_brings_nothing_new() {
    let bench = Bench::new();
    bench.write("api/old.py", "UNREADABLE\nrun(BAD)\n");
    git(&bench.repo, &["commit", "-qam", "two"]);
    git(&bench.repo, &["branch", "-f", "main"]);
    bench.write("api/old.py", "run(BAD)\n");
    bench.write("api/new.py", "run(BAD)\n");
    let (_daemon, mut client, target) = bench.start();
    for round in 1..=2 {
        let list = scan(&mut client, target);
        assert_eq!(at(&list, "api/old.py").new_in_branch, None, "{round}");
        assert_eq!(at(&list, "api/new.py").new_in_branch, Some(true));
        assert_eq!(bench.calls("opengrep"), 2 + round - 1);
    }
}

/// A file that grew over the limit is not read any more: its problem is not gone.
#[test]
fn a_source_file_that_is_too_large_is_named_and_closes_nothing() {
    let bench = Bench::new();
    let (_daemon, mut client, target) = bench.start();
    scan(&mut client, target);
    bench.write("api/old.py", &"run(good)\n".repeat(40_000));
    let list = scan(&mut client, target);
    let source = &list.last.as_ref().unwrap().scanners[0];
    assert_eq!(source.state, ScannerState::Partial);
    assert_eq!(source.unread, ["api/old.py"]);
    assert_eq!(at(&list, "api/old.py").handling, Handling::Open);
}

/// No rule reads this language: the scan must not pass for one that found the code clean.
#[test]
fn code_without_a_rule_is_nothing_to_check() {
    let bench = Bench::new();
    for path in ["api", "ignored"] {
        std::fs::remove_dir_all(bench.repo.join(path)).unwrap();
    }
    bench.write("src/main.rs", "fn main() {}\n");
    let (_daemon, mut client, target) = bench.start();
    let list = scan(&mut client, target);
    let states: Vec<_> = (list.last.unwrap().scanners.iter())
        .map(|s| s.state)
        .collect();
    assert_eq!(states[0], ScannerState::NothingToCheck);
    assert_eq!(states[2], ScannerState::Done);
}

#[test]
fn a_scan_after_a_stop_is_a_new_one() {
    let bench = Bench::new();
    let (_daemon, mut client, target) = bench.start();
    bench.mode("opengrep", "hang");
    let start = |client: &mut Client| -> Scan {
        let started = client.call(all_of(target));
        started.into_result().unwrap()
    };
    let stopped = start(&mut client);
    wait_file(&bench.fake.join("hanging"));
    bench.mode("opengrep", "");
    client.call(Request::SecurityCancel(target));
    let wanted = start(&mut client);
    assert_ne!(wanted.id, stopped.id);
    let list = wait_idle(&mut client, target);
    assert_eq!(list.last.map(|s| s.id), Some(wanted.id));
}

/// One download failed, or an update of Mkrew brought one newer scanner: the others still work.
#[test]
fn a_scan_runs_with_the_scanners_that_are_there() {
    let bench = Bench::new();
    let program = built_bin("mkrew-fakeagent");
    let program = program.display();
    (bench.env).write_settings(&format!("[security]\nopengrep = '{program}'\n"));
    let (_daemon, mut client, target) = bench.start();
    let list = scan(&mut client, target);
    let last = list.last.as_ref().unwrap();
    let states: Vec<_> = last.scanners.iter().map(|s| s.state).collect();
    use ScannerState::{Done, Failed};
    assert_eq!(states, [Done, Failed, Failed]);
    assert_eq!(last.scanners[1].note, "It is not installed.");
    assert_eq!(at(&list, "api/old.py").handling, Handling::Open);
    // Saved as failed, so the app can offer the download.
    let list = scan_only(&mut client, target, &[Category::Secrets]);
    let scanners = list.last.unwrap().scanners;
    assert_eq!(scanners.len(), 1);
    assert_eq!(scanners[0].state, Failed);
}

#[test]
fn without_scanners_a_scan_says_so() {
    let env = Env::new();
    let (_daemon, mut client) = env.start();
    let project_id = client.add_project(&env.repo()).id;
    let status: SecurityStatus = client.call(Request::SecurityStatus).into_result().unwrap();
    assert_eq!(status.scanners.len(), 3);
    assert!(
        status
            .scanners
            .iter()
            .all(|s| !s.installed && s.download.is_some())
    );
    let refused = client.call(all_of(SecurityTarget {
        project_id,
        task_id: None,
    }));
    assert_eq!(error_code(refused), ErrorCode::InvalidState);
}

impl Bench {
    /// An agent that repairs `api/old.py`, ends its turn and waits.
    fn fixer(&self, id: &str, steps: &str) {
        let scenario = self.env.dir.path().join(format!("{id}.toml"));
        std::fs::write(&scenario, steps).unwrap();
        let args = format!("['--scenario', '{}']", scenario.display());
        self.env.write_fake_profile_as(id, &args);
        let path = self.env.dir.path().join(format!("config/agents/{id}.toml"));
        let text = std::fs::read_to_string(&path).unwrap();
        let text = text
            .replace("prompt_mode = \"none\"", "prompt_mode = \"arg\"")
            .replace("mode = \"screen\"", "mode = \"hook+screen\"");
        std::fs::write(path, text).unwrap();
    }
}

const REPAIR: &str = r#"
[[step]]
action = "hook"
event = "busy"
[[step]]
action = "write_file"
path = "api/old.py"
content = "run(good)\n"
[[step]]
action = "hook"
event = "done"
[[step]]
action = "ask"
"#;

const WORK: &str = "[[step]]\naction = \"hook\"\nevent = \"busy\"\n\
                    [[step]]\naction = \"sleep\"\nms = 60000\n";

fn fix(target: SecurityTarget, ids: &[Ulid], agent: &str, worktree: bool) -> FixParams {
    FixParams {
        project_id: target.project_id,
        finding_ids: ids.to_vec(),
        agent_profile: Some(agent.into()),
        worktree,
        allow_secrets: false,
    }
}

/// Lists until the fix of `path` has a state other than `Unchecked`.
fn wait_judged(client: &mut Client, target: SecurityTarget, path: &str) -> SecurityList {
    let deadline = Instant::now() + TIMEOUT;
    loop {
        let list = list(client, target);
        let fix = at(&list, path).fix.as_ref();
        if fix.is_some_and(|fix| fix.state != FixState::Unchecked) {
            return list;
        }
        assert!(Instant::now() < deadline, "not judged: {list:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn one_agent_fixes_several_findings_and_a_scan_says_which() {
    let bench = Bench::new();
    bench.fixer("fixer", REPAIR);
    let (_daemon, mut client, target) = bench.start();
    let found = scan(&mut client, target);
    let ids = [
        at(&found, "api/old.py").id,
        at(&found, "package-lock.json").id,
    ];
    let params = fix(target, &ids, "fixer", true);
    let started: FixStarted = client
        .call(Request::SecurityFix(params))
        .into_result()
        .unwrap();

    let task = wait_task(&mut client, started.task_id, |t| t.worktree_path.is_some());
    assert_eq!(task.title, "Fix 2 security findings");
    assert!(task.prompt.contains("api/old.py:1"), "{}", task.prompt);
    assert!(task.prompt.contains("lodash"), "{}", task.prompt);
    assert!(!task.prompt.contains(MARKER));

    let list = wait_judged(&mut client, target, "api/old.py");
    let state = |path| at(&list, path).fix.as_ref().unwrap().state;
    assert_eq!(state("api/old.py"), FixState::Fixed);
    assert_eq!(state("package-lock.json"), FixState::StillThere);
    // The workspace keeps the problem until the merge.
    assert_eq!(at(&list, "api/old.py").handling, Handling::Open);
    let text = std::fs::read_to_string(bench.repo.join("api/old.py")).unwrap();
    assert!(text.contains("BAD"));
    client.stop();
}

#[test]
fn a_worktree_is_refused_for_code_it_would_not_hold() {
    let bench = Bench::new();
    bench.fixer("fixer", REPAIR);
    bench.write("api/new.py", "run(BAD)\n");
    let (_daemon, mut client, target) = bench.start();
    let found = scan(&mut client, target);
    let (old, new) = (at(&found, "api/old.py").id, at(&found, "api/new.py").id);
    let check: FixCheck = client
        .call(Request::SecurityFixCheck(FixCheckParams {
            project_id: target.project_id,
            finding_ids: vec![old, new],
        }))
        .into_result()
        .unwrap();
    assert!(check.worktree);
    assert_eq!(check.missing, ["api/new.py"]);
    let refused = client.call(Request::SecurityFix(fix(
        target,
        &[old, new],
        "fixer",
        true,
    )));
    assert_eq!(error_code(refused), ErrorCode::InvalidState);

    // In the workspace it works, and its scan sets Fixed.
    let params = fix(target, &[old, new], "fixer", false);
    let _: FixStarted = client
        .call(Request::SecurityFix(params))
        .into_result()
        .unwrap();
    let deadline = Instant::now() + TIMEOUT;
    while at(&list(&mut client, target), "api/old.py").handling != Handling::Fixed {
        assert!(Instant::now() < deadline, "not scanned after the turn");
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(bench.worktrees(), 1);
    client.stop();
}

#[test]
fn a_finding_is_fixed_by_one_agent_at_a_time() {
    let bench = Bench::new();
    bench.fixer("worker", WORK);
    let (_daemon, mut client, target) = bench.start();
    let found = scan(&mut client, target);
    let (code, secret) = (at(&found, "api/old.py").id, at(&found, "keys.txt").id);
    let call = |client: &mut Client, params| client.call(Request::SecurityFix(params));

    let none = call(&mut client, fix(target, &[], "worker", true));
    assert_eq!(error_code(none), ErrorCode::InvalidRequest);
    let asked = call(&mut client, fix(target, &[secret], "worker", true));
    assert_eq!(error_code(asked), ErrorCode::InvalidRequest);
    let gone = call(&mut client, fix(target, &[Ulid::new()], "worker", true));
    assert_eq!(error_code(gone), ErrorCode::NotFound);

    let started = call(&mut client, fix(target, &[code, code], "worker", true));
    let started: FixStarted = started.into_result().unwrap();
    client.wait_state(started.session_id, SessionState::Working);
    let twice = call(&mut client, fix(target, &[code], "worker", true));
    assert_eq!(error_code(twice), ErrorCode::InvalidState);
    let project_id = Some(target.project_id);
    let listed = Request::TaskList(TaskListParams {
        project_id,
        status: None,
    });
    let tasks: Vec<Task> = client.call(listed).into_result().unwrap();
    assert_eq!(tasks.len(), 1, "a refused fix leaves no card");
    client.stop();
}
