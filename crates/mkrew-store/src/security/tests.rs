use mkrew_protocol::security::{Advisory, ImpactBasis};

use super::*;

struct Db {
    dir: tempfile::TempDir,
    store: Store,
    project: Ulid,
}

fn db() -> Db {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("mkrew.db")).unwrap();
    let project = store.add_project(dir.path(), None).unwrap().id;
    Db {
        dir,
        store,
        project,
    }
}

fn source(name: &str) -> Seen {
    Seen {
        fingerprint: name.into(),
        detail: Detail::Source {
            rules: vec!["r".into()],
            cwe: Some(78),
            message: "text".into(),
            flow: Vec::new(),
        },
        severity: Severity::High,
        rated: true,
        impact: Impact::NotAssessed,
        code: Some("code-1".into()),
        place: Place {
            path: "api/run.py".into(),
            start_line: 3,
            end_line: 4,
        },
        new_in_branch: Some(true),
    }
}

fn dependency(ids: &[&str], target: &str) -> Seen {
    let advisory = |id: &&str| Advisory {
        id: (*id).into(),
        aliases: Vec::new(),
        summary: String::new(),
        severity: Severity::High,
        rated: true,
        fixed: Some(target.into()),
    };
    Seen {
        detail: Detail::Dependency {
            ecosystem: "npm".into(),
            name: "lodash".into(),
            versions: vec!["4.17.15".into()],
            advisories: ids.iter().map(advisory).collect(),
            target: Some(target.into()),
        },
        impact: Impact::Low,
        code: None,
        ..source("dep")
    }
}

impl Db {
    fn scan(&self, task: Option<Ulid>, at: i64, seen: &[Seen], fixed: &[Ulid]) -> Scan {
        let scan = Scan {
            id: Ulid::new(),
            project_id: self.project,
            task_id: task,
            started_at: at,
            ended_at: Some(at),
            scanners: Vec::new(),
            categories: Vec::new(),
            base_note: None,
        };
        self.store.save_security_scan(&scan, seen, fixed).unwrap();
        scan
    }

    fn only(&self) -> Finding {
        let mut found = self.store.security_findings(self.project, None).unwrap();
        assert_eq!(found.len(), 1, "{found:?}");
        found.remove(0)
    }

    fn set(&self, column: &str, value: &str) {
        let sql = format!("UPDATE security_finding SET {column} = ?1");
        self.store.conn.execute(&sql, [value]).unwrap();
    }
}

#[test]
fn a_finding_survives_a_restart_and_keeps_its_first_date() {
    let mut db = db();
    db.scan(None, 10, &[source("a")], &[]);
    let first = db.only();
    let mut moved = source("a");
    moved.place.start_line = 30;
    db.scan(None, 20, &[moved], &[]);
    db.store = Store::open(&db.dir.path().join("mkrew.db")).unwrap();
    let now = db.only();
    assert_eq!((now.id, now.first_seen, now.last_seen), (first.id, 10, 20));
    assert_eq!(now.place.start_line, 30);
    assert_eq!(now.new_in_branch, Some(true));
    assert_eq!(db.store.security_finding(now.id).unwrap(), now);
}

#[test]
fn a_fixed_finding_that_comes_back_opens_again() {
    let db = db();
    db.scan(None, 1, &[source("a")], &[]);
    let id = db.only().id;
    db.scan(None, 2, &[], &[]);
    assert_eq!(db.only().handling, Handling::Open, "not proven gone");
    db.scan(None, 3, &[], &[id]);
    assert_eq!(db.only().handling, Handling::Fixed);
    db.scan(None, 4, &[source("a")], &[]);
    assert_eq!(db.only().handling, Handling::Open);
}

#[test]
fn an_ignored_finding_stays_ignored_until_it_gets_a_new_advisory() {
    let db = db();
    db.scan(None, 1, &[dependency(&["G-1"], "4.17.21")], &[]);
    let id = db.only().id;
    let ignored = db.store.ignore_finding(id, None, "dev only").unwrap();
    assert_eq!(ignored.ignore_reason.as_deref(), Some("dev only"));
    db.scan(None, 2, &[dependency(&["G-1"], "4.17.21")], &[id]);
    assert_eq!(db.only().handling, Handling::Ignored);
    db.scan(None, 3, &[dependency(&["G-1", "G-2"], "4.17.21")], &[]);
    let open = db.only();
    assert_eq!((open.handling, open.ignore_reason), (Handling::Open, None));
}

/// A verdict and an impact report are about the code an agent read.
#[test]
fn changed_code_drops_the_verdict_and_the_report() {
    let db = db();
    db.scan(None, 1, &[source("a")], &[]);
    let report = ImpactReport {
        impact: Impact::Medium,
        basis: Some(ImpactBasis::Assessed),
        reason: "two callers".into(),
        affected: vec!["api/x.py:3".into()],
        tests: Vec::new(),
    };
    db.set("confidence", "confirmed");
    db.set("impact", &json(&report));
    db.scan(None, 2, &[source("a")], &[]);
    assert_eq!(db.only().impact, report);
    assert_eq!(db.only().confidence, Confidence::Confirmed);
    let mut changed = source("a");
    changed.code = Some("code-2".into());
    db.scan(None, 3, &[changed], &[]);
    assert_eq!(
        db.only().impact,
        ImpactReport::estimated(Impact::NotAssessed)
    );
    assert_eq!(db.only().confidence, Confidence::Suspected);
}

#[test]
fn another_target_version_brings_a_new_estimate() {
    let db = db();
    db.scan(None, 1, &[dependency(&["G-1"], "4.17.21")], &[]);
    assert_eq!(db.only().impact, ImpactReport::estimated(Impact::Low));
    let mut major = dependency(&["G-1"], "5.0.0");
    major.impact = Impact::High;
    db.scan(None, 2, &[major], &[]);
    assert_eq!(db.only().impact, ImpactReport::estimated(Impact::High));
}

#[test]
fn a_task_scan_leaves_the_workspace_alone() {
    let db = db();
    let task = Ulid::new();
    db.scan(None, 1, &[source("a")], &[]);
    let before = db.only();
    let mut elsewhere = source("a");
    elsewhere.place.start_line = 99;
    db.scan(
        Some(task),
        2,
        &[elsewhere, source("task-only")],
        &[before.id],
    );
    assert_eq!(db.only(), before);
    let in_task = db.store.security_findings(db.project, Some(task)).unwrap();
    let lines: Vec<u32> = in_task.iter().map(|f| f.place.start_line).collect();
    assert_eq!(lines, [3, 99]);
    db.scan(None, 3, &[source("a"), source("task-only")], &[]);
    let all = db.store.security_findings(db.project, None).unwrap();
    assert_eq!(all.len(), 2);
}

/// Fixed or ignored in the workspace says nothing about the code of a task.
#[test]
fn a_task_shows_what_its_own_scan_saw() {
    let db = db();
    let task = Some(Ulid::new());
    let is_package = |f: &Finding| matches!(f.detail, Detail::Dependency { .. });
    let of = |task| -> [Finding; 2] {
        let mut found = db.store.security_findings(db.project, task).unwrap();
        found.sort_by_key(is_package);
        found.try_into().unwrap()
    };
    db.scan(
        None,
        1,
        &[source("a"), dependency(&["G-1"], "4.17.21")],
        &[],
    );
    let [code, package] = of(None);
    db.scan(None, 2, &[], &[code.id]);
    db.store
        .ignore_finding(package.id, None, "dev only")
        .unwrap();

    db.scan(
        task,
        3,
        &[source("a"), dependency(&["G-1"], "4.17.21")],
        &[],
    );
    let [code, package] = of(task);
    assert_eq!(code.handling, Handling::Open);
    assert_eq!(package.handling, Handling::Ignored);

    let mut worse = source("a");
    worse.severity = Severity::Critical;
    let mut major = dependency(&["G-1", "G-2"], "5.0.0");
    major.impact = Impact::High;
    db.scan(task, 4, &[worse, major], &[]);
    let [code, package] = of(task);
    assert_eq!(code.severity, Severity::Critical);
    assert_eq!(package.handling, Handling::Open);
    assert_eq!(package.impact, ImpactReport::estimated(Impact::High));
    assert_eq!(target(&package.detail), Some("5.0.0"));
    assert_eq!(db.store.listed_finding(code.id, task).unwrap(), code);
    let [code, package] = of(None);
    assert_eq!(code.handling, Handling::Fixed);
    assert_eq!(package.handling, Handling::Ignored);

    // Ignored where the user sees both advisories.
    let ignored = db.store.ignore_finding(package.id, task, "both").unwrap();
    assert_eq!(ignored.handling, Handling::Ignored);
    assert_eq!(of(task)[1].handling, Handling::Ignored);
    assert!(matches!(
        db.store.listed_finding(package.id, Some(Ulid::new())),
        Err(StoreError::FindingNotFound(_))
    ));
}

#[test]
fn a_deleted_task_takes_its_scans_with_it() {
    let db = db();
    let task = db
        .store
        .create_task(db.project, "t", "", None, None, true)
        .unwrap();
    db.scan(Some(task.id), 1, &[source("a")], &[]);
    db.scan(None, 2, &[source("a")], &[]);
    db.store.delete_task(task.id).unwrap();
    let rows = |table: &str| -> u32 {
        let sql = format!("SELECT COUNT(*) FROM {table}");
        db.store.conn.query_row(&sql, [], |r| r.get(0)).unwrap()
    };
    assert_eq!((rows("security_scan"), rows("security_occurrence")), (1, 0));
    assert_eq!(db.only().handling, Handling::Open);
}

#[test]
fn old_scans_and_bases_go_but_findings_stay() {
    let db = db();
    let task = Some(Ulid::new());
    db.scan(task, 0, &[source("t")], &[]);
    db.scan(None, 1, &[source("a")], &[]);
    let last = (2..40).map(|at| db.scan(None, at, &[], &[])).last();
    let count = |table: &str| -> u32 {
        let sql = format!("SELECT COUNT(*) FROM {table}");
        db.store.conn.query_row(&sql, [], |r| r.get(0)).unwrap()
    };
    assert_eq!(
        count("security_scan"),
        KEEP_SCANS + 1,
        "the task keeps its own"
    );
    assert_eq!(db.store.last_security_scan(db.project, None).unwrap(), last);
    assert_eq!(db.only().place.path, "api/run.py");
    for n in 0..30 {
        let key = format!("commit-{n}");
        db.store
            .save_security_base(db.project, &key, &["x".into()], n)
            .unwrap();
    }
    assert_eq!(count("security_base"), KEEP_BASES);
    let base = |key| db.store.security_base(db.project, key).unwrap();
    assert_eq!(
        (base("commit-0"), base("commit-29")),
        (None, Some(vec!["x".into()]))
    );
}

#[test]
fn only_a_scan_changes_the_state_of_a_fix() {
    let db = db();
    let task = db
        .store
        .create_task(db.project, "t", "", None, None, true)
        .unwrap()
        .id;
    db.store
        .set_task_worktree(task, Some(("C:/wt", "mkrew/t")))
        .unwrap();
    let state = || db.only().fix.map(|fix| (fix.task_id, fix.state));
    db.scan(None, 1, &[source("a")], &[]);
    let id = db.only().id;
    assert_eq!(state(), None);
    assert!(!db.store.is_security_fix(task).unwrap());

    db.store.start_security_fix(task, &[id], 2).unwrap();
    assert!(db.store.is_security_fix(task).unwrap());
    assert_eq!(state(), Some((task, FixState::Unchecked)));
    // Neither seen nor proven gone: the scan could not read the file.
    db.scan(Some(task), 3, &[], &[]);
    assert_eq!(state(), Some((task, FixState::Unchecked)));
    db.scan(Some(task), 4, &[source("a")], &[]);
    assert_eq!(state(), Some((task, FixState::StillThere)));

    let mut added = source("b");
    added.place.path = "api/new.py".into();
    db.scan(Some(task), 5, &[added], &[id]);
    let f = db.only();
    let fix = f.fix.unwrap();
    assert_eq!((fix.state, f.handling), (FixState::Fixed, Handling::Open));
    assert_eq!(fix.added.len(), 1);
    assert_eq!(fix.added[0].path, "api/new.py");
    // The workspace has it until the merge.
    db.scan(None, 6, &[source("a")], &[]);
    assert_eq!(state(), Some((task, FixState::Fixed)));

    db.store.uncheck_security_fix(task).unwrap();
    assert_eq!(state(), Some((task, FixState::Unchecked)));

    db.store.delete_task(task).unwrap();
    assert_eq!(state(), None);
}

#[test]
fn a_fix_in_the_workspace_is_judged_by_its_scan() {
    let db = db();
    let task = db
        .store
        .create_task(db.project, "t", "", None, None, false)
        .unwrap()
        .id;
    db.scan(None, 1, &[source("a")], &[]);
    let id = db.only().id;
    db.store.start_security_fix(task, &[id], 5).unwrap();
    // Started before the fix.
    db.scan(None, 4, &[source("a")], &[]);
    assert_eq!(db.only().fix.unwrap().state, FixState::Unchecked);
    db.scan(None, 6, &[source("a")], &[]);
    assert_eq!(db.only().fix.unwrap().state, FixState::StillThere);
    db.scan(None, 7, &[], &[id]);
    assert_eq!(db.only().handling, Handling::Fixed);
    // It came back: the old fix says nothing about it.
    db.scan(None, 8, &[source("a")], &[]);
    assert_eq!(db.only().fix, None);
}
