use super::*;

fn exited(code: i32, stdout: &str, stderr: &str) -> io::Result<End> {
    Ok(End::Exited {
        code: Some(code),
        stdout: stdout.into(),
        stderr: stderr.into(),
    })
}

fn repo() -> PathBuf {
    PathBuf::from(if cfg!(windows) {
        r"C:\my repo"
    } else {
        "/my repo"
    })
}

fn at(path: &str) -> String {
    repo().join(path).to_string_lossy().replace('\\', "/")
}

#[test]
fn folders_opengrep_skips_are_named_but_not_those_of_others() {
    let files = [
        "tests/a.py",
        "tests/unit/tests/b.py",
        "apps/web/build/c.ts",
        "node_modules/x/dist/d.js",
        "src/test",
        "contest/e.py",
    ];
    let files: Vec<String> = files.map(str::to_owned).into();
    let all = vec!["apps/web/build".to_owned(), "tests".to_owned()];
    assert_eq!(skipped_folders(&files), (all, true));
    let many: Vec<String> = (0..5_000).map(|n| format!("pkg-{n}/tests/a.py")).collect();
    let (named, complete) = skipped_folders(&many);
    assert!(!complete && !named.is_empty());
}

#[test]
fn a_path_outside_the_folder_is_dropped() {
    let dir = repo();
    assert_eq!(inside(&dir, &at("a b/é.py")).as_deref(), Some("a b/é.py"));
    for outside in ["../x.py", "a/../../x.py", ""] {
        assert_eq!(inside(&dir, &at(outside)), None, "{outside}");
    }
    let sibling = format!("{}-other/x.py", repo().display());
    assert_eq!(inside(&dir, &sibling), None);
    assert_eq!(inside(&dir, "x.py"), None);
}

#[test]
fn opengrep_exit_0_with_an_unread_file_is_partial() {
    let json = serde_json::json!({"results": [], "paths": {"scanned": [at("a.py")]},
        "errors": [{"path": at("a.py"), "message": "secret text"}]});
    let part = read_opengrep(exited(0, &json.to_string(), ""), &repo());
    assert_eq!(part.state, ScannerState::Partial);
    assert_eq!(part.unread, ["a.py"]);
    let broken = read_opengrep(exited(0, "{", ""), &repo());
    assert_eq!(broken.state, ScannerState::Failed);
    let error = read_opengrep(exited(2, &json.to_string(), "secret text"), &repo());
    assert_eq!(error.state, ScannerState::Failed);
    assert!(!format!("{part:?}{error:?}").contains("secret text"));
}

#[test]
fn osv_scanner_without_network_failed_even_with_an_empty_report() {
    let dir = tempfile::tempdir().unwrap();
    let report = dir.path().join("packages.json");
    std::fs::write(&report, r#"{"results":[]}"#).unwrap();
    let state = |code, stderr: &str| read_osv(exited(code, "", stderr), &report, &repo()).state;
    assert_eq!(state(0, ""), ScannerState::Done);
    assert_eq!(state(127, ""), ScannerState::Failed);
    assert_eq!(
        state(128, "No package sources found"),
        ScannerState::NothingToCheck
    );
    let broken = format!(
        "Error running x extractor: {}: could not extract: y",
        at("uv.lock")
    );
    assert_eq!(state(128, &broken), ScannerState::Partial);
    assert_eq!(state(1, &broken), ScannerState::Partial);
}

#[test]
fn a_missing_gitleaks_report_is_not_a_clean_one() {
    let part = read_gitleaks(exited(0, "", ""), Path::new("no-such-report"), &repo());
    assert_eq!(part.state, ScannerState::Failed);
}

#[tokio::test]
async fn a_scanner_that_is_not_installed_fails_alone() {
    let (dir, work) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let (_keep, cancel) = watch::channel(false);
    let tools = Tools::default();
    let report = scan(&tools, dir.path(), &[], work.path(), cancel)
        .await
        .unwrap();
    assert_eq!(report.source.state, ScannerState::Failed);
    assert_eq!(report.secrets.note, NOT_INSTALLED);
}
