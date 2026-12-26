//! Scores Mkrew's own security rules (spec 2026-12-26 security scan, section 8.6).
//!
//! Needs a real Opengrep: set `MKREW_TEST_OPENGREP` to its executable, or the tests only print
//! that they were skipped. Nothing here uses the network.
//!
//! Samples: `security-rules/samples/<set>/**/<category>/{vuln,safe}_*.{py,js,jsx,ts,tsx}`, one
//! problem per file at most. The set `practice` was written with the rules in view and must be
//! perfect. Every set `gate-*` was written without seeing them and must reach the spec's limits.

// The helpers are test code too, but `allow-expect-in-tests` covers only `#[test]` functions.
#![allow(clippy::expect_used)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use serde_json::Value;

const ENV_OPENGREP: &str = "MKREW_TEST_OPENGREP";

const LANGUAGES: [&str; 3] = ["py", "js", "ts"];

/// The sample sets that must stay in the repo as a regression test.
const GATES: [&str; 4] = ["gate-1", "gate-2", "gate-3", "gate-4"];

/// Sample folder and the rule that must find its `vuln_*` files: `mkrew-<name>`, for Python
/// `mkrew-fastapi-<name>`.
const CATEGORIES: [(&str, &str); 7] = [
    ("command", "command-injection"),
    ("path", "path-traversal"),
    ("sql", "sql-injection"),
    ("code", "code-injection"),
    ("ssrf", "server-side-request-forgery"),
    ("xss", "cross-site-scripting"),
    ("redirect", "open-redirect"),
];

#[derive(Default)]
struct Tally {
    vulnerable: usize,
    found: usize,
    safe: usize,
    flagged: usize,
}

struct Score {
    /// By language (`py`, `js` with `jsx`, `ts` with `tsx`) and category.
    tallies: BTreeMap<(&'static str, &'static str), Tally>,
    missed: Vec<String>,
    flagged: Vec<String>,
}

impl Score {
    fn language(&self, language: &str) -> Tally {
        let mut sum = Tally::default();
        for ((of, _), tally) in &self.tallies {
            if *of == language {
                sum.vulnerable += tally.vulnerable;
                sum.found += tally.found;
                sum.safe += tally.safe;
                sum.flagged += tally.flagged;
            }
        }
        sum
    }

    fn report(&self, set: &str) -> String {
        let mut text =
            format!("{set}\n| Language | Category | Found | Safe flagged |\n|---|---|---|---|\n");
        for ((language, category), t) in &self.tallies {
            let _ = writeln!(
                text,
                "| {language} | {category} | {}/{} | {}/{} |",
                t.found, t.vulnerable, t.flagged, t.safe
            );
        }
        for language in LANGUAGES {
            let t = self.language(language);
            if t.vulnerable + t.safe == 0 {
                continue;
            }
            let _ = writeln!(
                text,
                "| {language} | all | {}/{} | {}/{} |",
                t.found, t.vulnerable, t.flagged, t.safe
            );
        }
        let _ = writeln!(
            text,
            "missed: {:?}\nflagged: {:?}",
            self.missed, self.flagged
        );
        text
    }
}

fn rules_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("security-rules")
}

/// The Opengrep to test with; `None` (with a note) when there is none.
fn opengrep() -> Option<PathBuf> {
    let path = std::env::var_os(ENV_OPENGREP).map(PathBuf::from);
    if path.is_none() {
        eprintln!("{ENV_OPENGREP} is not set: skipping the security rule samples");
    }
    path
}

fn files_under(dir: &Path, found: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).expect("a sample folder") {
        let path = entry.expect("a sample entry").path();
        if path.is_dir() {
            files_under(&path, found);
        } else {
            found.push(path);
        }
    }
}

/// Runs the rules over one sample set.
fn score(opengrep: &Path, set: &str) -> Score {
    let root = rules_root().join("samples").join(set);
    let out = std::env::temp_dir().join(format!("mkrew-rules-{}-{set}.json", std::process::id()));
    let run = Command::new(opengrep)
        .args([
            "scan",
            "--json",
            "--no-rewrite-rule-ids",
            "--disable-nosem",
            "--output",
        ])
        .arg(&out)
        .arg("--config")
        .arg(rules_root().join("mkrew"))
        .arg(".")
        .current_dir(&root)
        .output()
        .expect("Opengrep starts");
    assert!(
        run.status.success(),
        "{}",
        String::from_utf8_lossy(&run.stderr)
    );
    let report: Value = serde_json::from_slice(&fs::read(&out).expect("the report")).expect("JSON");
    let _ = fs::remove_file(&out);
    assert_eq!(
        report["errors"],
        Value::Array(Vec::new()),
        "a rule or sample does not parse"
    );

    let mut hits: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    for result in report["results"].as_array().expect("results") {
        let path = result["path"].as_str().expect("path").replace('\\', "/");
        let rule = result["check_id"].as_str().expect("check_id").to_owned();
        hits.entry(path).or_default().insert(rule);
    }

    let mut files = Vec::new();
    files_under(&root, &mut files);
    assert_eq!(
        report["paths"]["scanned"].as_array().map(Vec::len),
        Some(files.len()),
        "Opengrep skipped a sample"
    );
    let mut score = Score {
        tallies: BTreeMap::new(),
        missed: Vec::new(),
        flagged: Vec::new(),
    };
    files.sort();
    for file in files {
        let path = file.strip_prefix(&root).expect("inside the set");
        let path = path.to_str().expect("UTF-8").replace('\\', "/");
        let mut parts = path.rsplit('/');
        let name = parts.next().unwrap_or_default();
        let folder = parts.next().unwrap_or_default();
        let &(category, rule) = CATEGORIES
            .iter()
            .find(|(category, _)| *category == folder)
            .unwrap_or_else(|| panic!("{path}: unknown category"));
        let language = match name.rsplit('.').next() {
            Some("py") => "py",
            Some("js" | "jsx") => "js",
            Some("ts" | "tsx") => "ts",
            _ => panic!("{path}: unknown language"),
        };
        let family = if language == "py" { "fastapi-" } else { "" };
        let rule = format!("mkrew-{family}{rule}");
        let hit = hits.get(&path);
        let tally = score.tallies.entry((language, category)).or_default();
        if name.starts_with("vuln_") {
            tally.vulnerable += 1;
            if hit.is_some_and(|rules| rules.contains(&rule)) {
                tally.found += 1;
            } else {
                score.missed.push(path);
            }
        } else if name.starts_with("safe_") {
            tally.safe += 1;
            if hit.is_some() {
                tally.flagged += 1;
                score.flagged.push(path);
            }
        } else {
            panic!("{path}: a sample starts with vuln_ or safe_");
        }
    }
    score
}

/// An embedded font or image is one very long string; a careless pattern needs minutes for it.
#[test]
fn a_long_constant_does_not_stall_the_scan() {
    let Some(opengrep) = opengrep() else { return };
    let dir = std::env::temp_dir().join(format!("mkrew-rules-{}-long", std::process::id()));
    fs::create_dir_all(&dir).expect("a temporary folder");
    let constant = "QUJDRGVmZ2hpSktMbW5v".repeat(290 * 1024 / 20);
    fs::write(
        dir.join("font.ts"),
        format!("export const FONT = \"{constant}\";\n"),
    )
    .expect("the sample");
    let started = Instant::now();
    let run = Command::new(opengrep)
        .args(["scan", "--json", "--no-git-ignore", "--config"])
        .arg(rules_root().join("mkrew"))
        .arg(".")
        .current_dir(&dir)
        .output()
        .expect("Opengrep starts");
    let took = started.elapsed();
    let _ = fs::remove_dir_all(&dir);
    let report: Value = serde_json::from_slice(&run.stdout).expect("JSON");
    assert_eq!(report["errors"], Value::Array(Vec::new()));
    assert_eq!(report["paths"]["scanned"].as_array().map(Vec::len), Some(1));
    assert!(took < Duration::from_secs(30), "the scan took {took:?}");
}

#[test]
fn practice_samples_are_perfect() {
    let Some(opengrep) = opengrep() else { return };
    let score = score(&opengrep, "practice");
    let report = score.report("practice");
    println!("{report}");
    assert!(
        score.missed.is_empty() && score.flagged.is_empty(),
        "{report}"
    );
}

#[test]
fn gate_samples_reach_the_limits() {
    let Some(opengrep) = opengrep() else { return };
    for set in GATES {
        let score = score(&opengrep, set);
        let report = score.report(set);
        println!("{report}");
        // Rounds 1 and 2 had no Python and half as many files.
        let (languages, each) = match set {
            "gate-1" | "gate-2" => (&LANGUAGES[1..], 4),
            _ => (&LANGUAGES[..], 8),
        };
        for &language in languages {
            for (category, _) in CATEGORIES {
                let tally = score.tallies.get(&(language, category));
                let tally = tally.unwrap_or_else(|| panic!("{set}: no {language} {category}"));
                assert_eq!(
                    (tally.vulnerable, tally.safe),
                    (each, each),
                    "{language} {category}"
                );
                assert!(tally.found * 2 >= each, "{language} {category}\n{report}");
            }
            let all = score.language(language);
            assert!(
                all.found * 100 >= all.vulnerable * 80,
                "{language}\n{report}"
            );
            assert!(all.flagged * 100 <= all.safe * 10, "{language}\n{report}");
        }
    }
}
