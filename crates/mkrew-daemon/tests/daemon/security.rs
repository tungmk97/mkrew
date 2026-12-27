//! Security scans through the daemon, with the fake scanners of `mkrew-fakeagent` (ADR 0137).

use mkrew_protocol::security::*;

use super::*;

/// In every source line and secret; it must never leave the repo.
const MARKER: &str = "pa55-marker";

struct Bench {
    env: Env,
    fake: PathBuf,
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
        let program = built_bin("mkrew-fakeagent");
        let program = program.display();
        env.write_settings(&format!(
            "[security]\nopengrep = '{program}'\nosv_scanner = '{program}'\ngitleaks = '{program}'\n"
        ));
        let repo = env.repo();
        std::fs::create_dir_all(repo.join("api")).unwrap();
        let bench = Self { env, fake, repo };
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
        let (daemon, mut client) = self.env.start_with(&[("MKREW_FAKE_SCANNER", &self.fake)]);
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

fn scan(client: &mut Client, target: SecurityTarget) -> SecurityList {
    let started: Scan = client
        .call(Request::SecurityScan(target))
        .into_result()
        .unwrap();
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
    let ghost = Request::SecurityGet(FindingRef { id: Ulid::new() });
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
        let started = client.call(Request::SecurityScan(target));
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
    let refused = client.call(Request::SecurityScan(SecurityTarget {
        project_id,
        task_id: None,
    }));
    assert_eq!(error_code(refused), ErrorCode::InvalidState);
}
