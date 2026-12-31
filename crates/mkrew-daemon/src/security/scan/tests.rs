use super::*;

fn exited(code: i32, stdout: &str, stderr: &str) -> io::Result<End> {
    Ok(End::Exited {
        code: Some(code),
        stdout: stdout.into(),
        stderr: stderr.into(),
        stderr_cut: false,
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
    // Named alone, `tests` would still hide the `tests` inside it.
    let all = ["apps/web/build", "tests", "tests/unit/tests"].map(str::to_owned);
    assert_eq!(skipped_folders(&files), (all.into(), true));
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
fn source_files_opengrep_left_out_are_named() {
    let dir = tempfile::tempdir().unwrap();
    let files = [
        "api/ok.py",
        "api/big.py",
        "web/app.tsx",
        "web/lib.min.js",
        "node_modules/x/i.js",
        "pkg/a_test.go",
        "README.md",
        "script",
        ".yarn/releases/yarn.cjs",
    ];
    for file in files {
        let path = dir.path().join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, "x").unwrap();
    }
    let mut files: Vec<String> = files.map(str::to_owned).into();
    files.push("api/deleted.py".into());
    let ok = dir.path().join("api/ok.py");
    let json = serde_json::json!({"results": [], "paths": {"scanned": [ok]}, "errors": []});
    let mut part = read_opengrep(exited(0, &json.to_string(), ""), dir.path());
    // With some of the rules, no rule may be for its language.
    add_not_scanned(&mut part, dir.path(), &files, false);
    assert_eq!(part.state, ScannerState::Done);
    let big = dir.path().join("api/big.py");
    std::fs::write(big, "x".repeat(300_001)).unwrap();
    let mut some = part.clone();
    add_not_scanned(&mut some, dir.path(), &files, false);
    assert_eq!(some.unread, ["api/big.py"]);
    add_not_scanned(&mut part, dir.path(), &files, true);
    assert_eq!(part.state, ScannerState::Partial);
    assert_eq!(part.unread, ["api/big.py", "web/app.tsx"]);

    let mut failed = read_opengrep(exited(2, "", ""), dir.path());
    add_not_scanned(&mut failed, dir.path(), &files, true);
    assert_eq!(failed.state, ScannerState::Failed);
    assert!(failed.unread.is_empty());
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
    // The broken ones come last, so they may be in what was cut.
    let cut = Ok(End::Exited {
        code: Some(0),
        stdout: Vec::new(),
        stderr: String::new(),
        stderr_cut: true,
    });
    assert_eq!(read_osv(cut, &report, &repo()).state, ScannerState::Partial);
}

#[test]
fn a_report_over_the_limit_is_not_read() {
    let dir = tempfile::tempdir().unwrap();
    let report = dir.path().join("report");
    let file = std::fs::File::create(&report).unwrap();
    file.set_len(LIMITS.output + 1).unwrap();
    assert_eq!(read_report(&report), Err(TOO_MUCH));
}

/// Gitleaks ends with 0 and an empty report in both cases.
#[test]
fn secrets_that_gitleaks_skipped_or_hid_make_it_partial() {
    let dir = tempfile::tempdir().unwrap();
    let report = dir.path().join("secrets.sarif");
    std::fs::write(&report, r#"{"runs":[{"results":[]}]}"#).unwrap();
    let state = |stderr| read_gitleaks(exited(0, "", stderr), &report, dir.path()).state;
    let normal = "\u{1b}[32mINF\u{1b}[0m scanned ~50 bytes in 2.68ms\n\
        \u{1b}[33mWRN\u{1b}[0m \u{1b}[1mleaks found: 1\u{1b}[0m\n";
    assert_eq!(state(normal), ScannerState::Done);
    for skipped in [
        "11:25AM WRN skipping file: permission denied path=x\n",
        "\u{1b}[33mWRN\u{1b}[0m \u{1b}[1mskipping file: permission denied\u{1b}[0m\n",
        "11:25AM WRN skipping file: permission denied path=\"/r/leaks found: 1/x\"\n",
    ] {
        assert_eq!(state(skipped), ScannerState::Partial, "{skipped}");
    }

    let ignore = dir.path().join(".gitleaksignore");
    std::fs::write(&ignore, "# old\nkeys.txt:generic-api-key:1\n").unwrap();
    assert_eq!(state(normal), ScannerState::Done, "it has no effect");
    let full = dir.path().join("keys.txt");
    std::fs::write(&ignore, format!("{}:generic-api-key:1\n", full.display())).unwrap();
    assert_eq!(state(normal), ScannerState::Partial);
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
