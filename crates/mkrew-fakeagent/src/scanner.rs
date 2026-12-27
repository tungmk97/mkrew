//! Stand-ins for Opengrep, OSV-Scanner and Gitleaks, for the daemon's security tests.
//!
//! With `MKREW_FAKE_SCANNER=<folder>` the program acts as the scanner its arguments are for. It
//! reads the files it is told to scan: `BAD` in a `.py` file is a source problem, unless it
//! holds `UNREADABLE`; `TOKEN=` is a secret, and a `package-lock.json` holds nothing but the version of `lodash`. Like the real
//! ones it puts source text into its output.
//!
//! In `<folder>`: `calls` gets one line per run, `advisories` holds the advisory ids, one per
//! line, and `<scanner>.mode` can be `fail`, `broken` or `hang` (writes `hanging`, then waits).

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

pub const ENV: &str = "MKREW_FAKE_SCANNER";

pub fn run(folder: &Path, args: Vec<String>) -> Result<i32> {
    let name = match (
        args.first().map(String::as_str),
        args.get(1).map(String::as_str),
    ) {
        (Some("scan"), Some("source")) => "osv-scanner",
        (Some("scan"), _) => "opengrep",
        (Some("dir"), _) => "gitleaks",
        _ => bail!("not the arguments of a scanner: {args:?}"),
    };
    let mut calls = std::fs::File::options()
        .create(true)
        .append(true)
        .open(folder.join("calls"))?;
    // One write: scanners run side by side, and `writeln!` would write the line in two parts.
    calls.write_all(format!("{name}\n").as_bytes())?;
    let mode = std::fs::read_to_string(folder.join(format!("{name}.mode"))).unwrap_or_default();
    match mode.trim() {
        "fail" => {
            eprintln!("cannot scan this: {args:?}");
            return Ok(2);
        }
        "hang" => {
            std::fs::write(folder.join("hanging"), "")?;
            std::thread::sleep(Duration::from_secs(120));
        }
        _ => {}
    }
    let broken = mode.trim() == "broken";
    let write = |report: Value, to: Option<&str>| -> Result<()> {
        let text = if broken {
            "{".into()
        } else {
            report.to_string()
        };
        match to {
            Some(path) => std::fs::write(path, text)?,
            None => print!("{text}"),
        }
        Ok(())
    };
    match name {
        "opengrep" => {
            // Of the folders, those that are not a `--config`; the first holds the others.
            let target = (1..args.len())
                .find(|&i| args[i - 1] != "--config" && Path::new(&args[i]).is_dir())
                .context("no folder to scan")?;
            write(opengrep(Path::new(&args[target]))?, None)?;
            Ok(0)
        }
        "gitleaks" => {
            write(
                gitleaks(Path::new(&args[1]))?,
                after(&args, "--report-path"),
            )?;
            Ok(0)
        }
        _ => {
            let dir = Path::new(args.last().context("no folder to scan")?);
            let ids = std::fs::read_to_string(folder.join("advisories")).unwrap_or_default();
            let report = osv(dir, &ids.lines().collect::<Vec<_>>())?;
            let Some(report) = report else {
                eprintln!("No package sources found, --help for usage information.");
                return Ok(128);
            };
            let found = !ids.is_empty();
            write(report, after(&args, "--output-file"))?;
            Ok(i32::from(found))
        }
    }
}

fn after<'a>(args: &'a [String], flag: &str) -> Option<&'a str> {
    let at = args.iter().position(|a| a == flag)?;
    args.get(at + 1).map(String::as_str)
}

/// Every file below `dir`, without Git's own.
fn files(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.file_name().is_some_and(|n| n == ".git") {
            continue;
        }
        if path.is_dir() {
            found.append(&mut files(&path)?);
        } else {
            found.push(path);
        }
    }
    found.sort();
    Ok(found)
}

/// Lines of `file` that hold `mark`, counted from 1.
fn lines_with(file: &Path, mark: &str) -> Vec<(usize, String)> {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    let lines = text.lines().enumerate().filter(|(_, l)| l.contains(mark));
    lines.map(|(i, l)| (i + 1, l.to_owned())).collect()
}

fn opengrep(dir: &Path) -> Result<Value> {
    let (mut results, mut scanned, mut errors) = (Vec::new(), Vec::new(), Vec::new());
    for file in files(dir)? {
        if file.extension().is_none_or(|e| e != "py") {
            continue;
        }
        // Like the real one, without a word.
        if std::fs::metadata(&file)?.len() > 300_000 {
            continue;
        }
        if !lines_with(&file, "UNREADABLE").is_empty() {
            errors.push(json!({"path": file, "message": "cannot parse"}));
            scanned.push(file);
            continue;
        }
        for (line, text) in lines_with(&file, "BAD") {
            let at = json!({"line": line, "col": 1, "offset": 0});
            results.push(json!({
                "check_id": "mkrew-fastapi-command-injection",
                "path": file, "start": at, "end": at,
                "extra": {
                    "message": "Data from a request reaches a shell command.",
                    "metadata": {"cwe": "CWE-78", "security-severity": "Critical"},
                    "severity": "ERROR", "lines": text,
                    "metavars": {"$X": {"abstract_content": text}},
                    "dataflow_trace": [{"kind": "source", "content": text,
                        "location": {"path": file, "start": at, "end": at}}],
                },
            }));
        }
        scanned.push(file);
    }
    Ok(json!({"version": "0", "results": results, "errors": errors, "paths": {"scanned": scanned}}))
}

fn gitleaks(dir: &Path) -> Result<Value> {
    let mut results = Vec::new();
    for file in files(dir)? {
        for (line, text) in lines_with(&file, "TOKEN=") {
            results.push(json!({
                "ruleId": "generic-api-key", "message": {"text": text},
                "locations": [{"physicalLocation": {
                    "artifactLocation": {"uri": file},
                    "region": {"startLine": line, "endLine": line, "snippet": {"text": text}},
                }}],
            }));
        }
    }
    Ok(json!({"runs": [{"results": results}]}))
}

/// `None` without a lockfile. Names the lockfiles on stderr, as the real one does.
fn osv(dir: &Path, ids: &[&str]) -> Result<Option<Value>> {
    let mut results = Vec::new();
    for file in files(dir)? {
        if file.file_name().is_none_or(|n| n != "package-lock.json") {
            continue;
        }
        let version = std::fs::read_to_string(&file)?;
        eprintln!("Scanned {} file and found 1 package", file.display());
        let groups = ids
            .iter()
            .map(|id| json!({"ids": [id], "max_severity": "7.2"}));
        let known = ids.iter().map(|id| {
            json!({"id": id, "summary": "about it", "affected": [{
                "package": {"name": "lodash", "ecosystem": "npm"},
                "ranges": [{"events": [{"introduced": "0"}, {"fixed": "4.17.21"}]}]}]})
        });
        results.push(
            json!({"source": {"path": file, "type": "lockfile"}, "packages": [{
                "package": {"name": "lodash", "version": version.trim(), "ecosystem": "npm"},
                "groups": groups.collect::<Vec<_>>(),
                "vulnerabilities": known.collect::<Vec<_>>(),
            }]}),
        );
    }
    Ok((!results.is_empty()).then(|| json!({"results": results})))
}
