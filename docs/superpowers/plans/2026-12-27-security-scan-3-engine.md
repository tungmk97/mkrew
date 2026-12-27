# Security scan, plan 3: engine - Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** `mk security scan` finds problems in the source, packages and secrets of a workspace, says how bad each is, what its fix may break, and whether the current branch brought it.

**Architecture:** `mkrew-core::security` decides everything without I/O.
The daemon downloads the scanners, runs them as child processes over every repo of the workspace and over a temporary checkout of the merge base, and saves findings in SQLite.
`mk security` is the only user of it until the pane exists.

**Tech Stack:** Rust, `tokio`, `rusqlite`, `serde_json`; `sha2` and `ureq` become direct dependencies (both in the tree). Opengrep 2.2.0, OSV-Scanner 2.8.1, Gitleaks 8.30.1.

**Spec:** `docs/superpowers/specs/2026-12-26-security-scan-design.md`, sections 5 to 8, 11 to 13.

## Before Task 1

- [ ] **Work on the branch `feat/security-probe`** in `.worktrees/security-probe`, after `git merge master`. The rules of plan 2 are there.
- [ ] **Take the next free numbers.** This plan writes protocol `71`, migration `0028`, ADR `0135` and SPEC `§20P`. `master` at `3f0b68da` has protocol 72, `0027_meeting_summary_recording.sql`, `0136-e2e-pane.md` and `§20P`. The branches `feat/pull-requests` and `feat/agent-review-engine` also claim `0028` and `71`. Use the next free ones everywhere: file names, `include_str!`, `PROTOCOL_VERSION`, comments, SPEC, ADR and `docs/PROGRESS.md`. A migration that is on `master` is never renumbered.
- [ ] **Check the disk:** `df -h /c`. A full verify needs about 17 GB.

In a trial merge these files conflicted, and each time both sides stay: `crates/mkrew-cli/src/web/relay.rs`, `crates/mkrew-protocol/src/{lib,message}.rs`, `crates/mkrew-store/{Cargo.toml,src/lib.rs}`, `crates/mkrew-daemon/{Cargo.toml,src/server.rs}`, `crates/mkrew-ui/src/{redraw,sidebar}.rs`, `docs/PROGRESS.md`, `docs/SPEC.md`. `feat/pull-requests` adds the same `ureq` line: keep one.

## How this plan was checked

All code below ran in a scratch worktree on `master` at `e722e055` plus `feat/security-probe`, one commit per task, and the blocks here were made from those commits.
After Tasks 1 to 5 the tests of the task passed and clippy was clean for the crates it touches; Tasks 6 and 7 were checked together.
At the end all 582 tests of the daemon passed, also those of the protocol, core, store, `mk` and the fake agent, and clippy was clean for the whole workspace.
The four daemon tests of this feature passed five more times in a row.
With the real scanners on Windows: the install took 7 s; a scan of a clone of Mkrew took 42 s, and 24 s with a known base, with the same result.
Not run: `scripts/verify.sh`, the changed package scripts (only the syntax of `package.sh`), macOS, Linux, a scan of a task's worktree through the daemon, and a project of the user.

## How the spec is read here

- **Verify and fix are the next plan**, the pane the one after it. The fields for verdict, confidence and an agent's impact are stored already.
- **Results come at the end of a scan**, in one transaction. A canceled scan leaves the old results as they were.
- **`Coverage` for secrets** is every file Git does not ignore, because Gitleaks does not name what it read.
- **A new advisory in a package of the base is not new in the branch.** So the packages of the base are looked up on every scan, which needs a checkout every time.
- **An update below 0.1** (0.0.3 to 0.0.4) counts as High: npm treats each as breaking.
- **`docs::hash` is not used for fingerprints.** It is stable for one build only, and an ignore must survive an update of Mkrew.
- **The last rename of an install is retried for 30 s.** On the first real try Windows refused it once; the likely cause is a virus scanner that opens new programs.

## Not in this plan

- **Source files over 300 KB are skipped without a word.** Their findings are never closed, but `mk security` can say "no findings" while such a file exists. The pane plan adds the count to the scan and to the list of `mk`.
- Naming a `.gitleaksignore` in the repo, and "Code changed" since the last scan: the pane plan.
- Verify, fix, verdicts and the impact an agent reports: the next plan.
- Flask and Django sources, NestJS, C and C++: no rules (spec 8.6 and 8.7).

## What changed while building

The code blocks below are the first version; the final review found defects, so the branch is the truth where they differ.
The numbers became protocol 73, ADR 0137 and SPEC §20Q; the migration stayed 0028.

- A task lists what the scan of its own worktree saw, and `show`, `ignore` and `reopen` take `--task`.
- `mk security scan` fails when its scan was stopped or not saved, instead of printing the result before it.
- A submodule is scanned as a repo of its own.
- Files a scanner could not read, a log that was cut and a `.gitleaksignore` with full paths make the scan Partial, and close nothing.
- The base checkout runs no content filter, and Stop ends it. A file the base scan could not read makes nothing "new".
- Removing a task's worktree stops its scan first.
- The message of a rule from `rules_dir` is not kept, because it can quote source.

Left for the pane plan:

- Say which source files were not scanned: compare the listed files with `paths.scanned`, not only their size, because an unreadable file is silent too.
- After an update of a submodule its problems show as old when its new commit is already on its own main branch.
- An unreadable file in an ignored folder keeps the secrets Partial.
- A file edited between the scan and the naming can bring an ignored finding back as Open for one scan.
- A removal of a worktree that is then refused for uncommitted files has already stopped its scan.

## Global Constraints

- No test uses the network, a real scanner or a real agent. `security_rules` runs only with `MKREW_TEST_OPENGREP`.
- No source text and no secret in the database, a log line, an event or an error message. Scanner output is never logged.
- Scanners get an argument list, never a shell, and Mkrew's own configs.
- A download is used only when its SHA-256 matches. There is no way around it.
- Mkrew never writes into the scanned repo; the base checkout runs no hook.
- "Fixed" comes from a scan only.
- `mkrew-core` and `mkrew-protocol` keep no tokio, GPUI or SQLite.
- No `unwrap` or `expect` outside tests unless it cannot fail, with a comment. `cargo clippy --workspace --all-targets -- -D warnings` is clean.
- Rule files are MIT, Apache-2.0 or LGPL-3.0 and keep their license lines.
- Never pipe a cargo command into `tail` or `head`: it hides the exit code.
- Commit with email `tungnv975@gmail.com`, only the files of the task, no push, no co-author line. No em dash.

## Review Focus

- **A scanner fails, is broken or is stopped after the user fixed something.** Nothing may turn to Fixed: `a_failed_or_broken_scanner_closes_nothing` (Task 6).
- **The daemon stops, or the user stops a scan that hangs.** No process, checkout or work folder stays: `cancel_and_a_daemon_stop_end_a_scan_that_hangs` (Task 6), `a_dropped_run_ends_the_grandchildren_too` (Task 3).
- **One lockfile of several is broken.** OSV-Scanner still ends normally; the scan must say Partial: `osv_scanner_without_network_failed_even_with_an_empty_report` (Task 5).
- **A secret or password is in the matched line.** It must not be found anywhere in the data folder: `a_scan_tells_new_from_old_and_fixed_is_a_fact` (Task 6), `a_credential_leaves_no_trace_of_its_text` (Task 1).
- **Code moves or is reformatted after the user ignored a finding.** It stays ignored: `moved_and_reformatted_code_keeps_its_name_and_changed_code_does_not` (Task 1).

## File structure

| File | Job | Task |
|---|---|---|
| `crates/mkrew-protocol/src/security.rs` | Every type of the feature | 1 |
| `crates/mkrew-core/src/security/{parse,osv}.rs` | Read the scanners' output, keep places only | 1 |
| `crates/mkrew-core/src/security/{severity,version,impact}.rs` | How bad, and what an update may break | 1 |
| `crates/mkrew-core/src/security/{finding,close}.rs` | One finding per change, its name, and when it is fixed | 1 |
| `crates/mkrew-store/src/security.rs`, migration | Findings, scans, base commits | 2 |
| `crates/mkrew-daemon/src/security/{install,process}.rs` | Download; child processes with limits | 3 |
| `crates/mkrew-daemon/src/security/rules.rs`, `security-rules/third-party` | Rule sets | 4 |
| `crates/mkrew-daemon/src/security/{scan,workspace}.rs` | One folder; every repo and its base | 5 |
| `crates/mkrew-daemon/src/security/hub.rs`, `server/security.rs` | Queue, install, saving; requests | 6 |
| `crates/mkrew-cli/src/security.rs` | `mk security` | 6 |
| `crates/mkrew-fakeagent/src/scanner.rs` | Fake scanners | 6 |
| `packaging/`, `scripts/package*`, `docs/` | Packages and documents | 7 |

### Task 1: What the scanners' output means

Everything that decides something without I/O: severity, impact, fingerprints, merging, and when a finding is fixed.

**Files:**
- Modify: `crates/mkrew-core/Cargo.toml`
- Modify: `crates/mkrew-core/src/lib.rs`
- Create: `crates/mkrew-core/src/security.rs`
- Create: `crates/mkrew-core/src/security/close.rs`
- Create: `crates/mkrew-core/src/security/finding.rs`
- Create: `crates/mkrew-core/src/security/impact.rs`
- Create: `crates/mkrew-core/src/security/osv.rs`
- Create: `crates/mkrew-core/src/security/parse.rs`
- Create: `crates/mkrew-core/src/security/severity.rs`
- Create: `crates/mkrew-core/src/security/version.rs`
- Modify: `crates/mkrew-protocol/src/lib.rs`
- Create: `crates/mkrew-protocol/src/security.rs`

**Interfaces:**
- Consumes: nothing.
- Produces: `mkrew_protocol::security::{Severity, Impact, ImpactReport, ImpactBasis, Handling, Confidence, Advisory, Detail, Finding, Place, Scanner, ScannerState, ScannerRun, Scan, SecurityTarget, FindingRef, FindingIgnoreParams, ScannerInfo, Download, InstallProgress, SecurityStatus, SecurityList, SecurityChangedEvent}`; `mkrew_core::security::{parse::{opengrep, gitleaks}, osv::{read, lockfiles}, finding::{of_source, of_secrets, dependency_fingerprint}, close::{Coverage, is_fixed}, severity::Rating}`.

- [ ] **Step 1: Write the failing tests**

The end of `crates/mkrew-core/src/security/close.rs`:

````rust
#[cfg(test)]
mod tests {
    use super::*;

    fn set(items: &[&str]) -> HashSet<String> {
        items.iter().map(|&i| i.to_owned()).collect()
    }

    fn full() -> Coverage {
        Coverage {
            finished: true,
            tree_changed: false,
            rules: Some(set(&["r", "s"])),
            read: set(&["a.py", "b.py"]),
            unread: set(&["b.py"]),
        }
    }

    #[test]
    fn a_read_or_deleted_file_closes_its_finding() {
        assert!(is_fixed(&["r".into()], "a.py", true, &full()));
        assert!(is_fixed(&["r".into()], "gone.py", false, &full()));
    }

    #[test]
    fn anything_not_proven_leaves_the_finding_open() {
        let rules = ["r".to_owned()];
        let closes = |c: &Coverage, path| is_fixed(&rules, path, true, c);
        assert!(!closes(&full(), "b.py"), "a file read in part");
        assert!(!closes(&full(), "big.py"), "a file that was skipped");
        let failed = Coverage {
            finished: false,
            ..full()
        };
        assert!(!closes(&failed, "a.py"));
        assert!(!is_fixed(&rules, "gone.py", false, &failed));
        let changed = Coverage {
            tree_changed: true,
            ..full()
        };
        assert!(!closes(&changed, "a.py"));
        let removed = ["r".to_owned(), "old-rule".to_owned()];
        assert!(!is_fixed(&removed, "a.py", true, &full()));
    }
}
````

The end of `crates/mkrew-core/src/security/finding.rs`:

````rust
#[cfg(test)]
mod tests {
    use mkrew_protocol::security::Severity;

    use super::*;

    fn found(rule: &str, cwe: Option<u32>, line: u32, severity: Severity) -> SourceMatch {
        SourceMatch {
            rule: rule.into(),
            cwe,
            message: format!("text of {rule}"),
            rating: Rating {
                severity,
                rated: true,
            },
            place: Place {
                path: "api/run.py".into(),
                start_line: line,
                end_line: line,
            },
            flow: Vec::new(),
        }
    }

    fn of(file: &str, matches: Vec<SourceMatch>) -> Vec<SourceFinding> {
        let all: Vec<&str> = file.lines().collect();
        of_source(matches, |p| {
            let lines = all.get(p.start_line as usize - 1..p.end_line as usize)?;
            Some(lines.join("\n"))
        })
    }

    #[test]
    fn rules_at_one_line_with_one_cwe_are_one_finding() {
        let found = of(
            "run(x)",
            vec![
                found("free-shell", Some(78), 1, Severity::Critical),
                found("mkrew-command", Some(78), 1, Severity::High),
                found("other", Some(95), 1, Severity::Low),
            ],
        );
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].rules, ["free-shell", "mkrew-command"]);
        assert_eq!(found[0].message, "text of mkrew-command");
        assert_eq!(found[0].rating.severity, Severity::Critical);
    }

    #[test]
    fn moved_and_reformatted_code_keeps_its_name_and_changed_code_does_not() {
        let at = |line| vec![found("r", Some(78), line, Severity::High)];
        let before = of("run(a,  b)", at(1));
        let moved = of("import x\n\n    run(a, b)", at(3));
        assert_eq!(before[0].fingerprint, moved[0].fingerprint);
        let changed = of("run(a, c)", at(1));
        assert_ne!(before[0].fingerprint, changed[0].fingerprint);
    }

    #[test]
    fn a_rule_update_keeps_the_name() {
        let old = of("run(a)", vec![found("free", Some(78), 1, Severity::High)]);
        let new = of(
            "run(a)",
            vec![found("mkrew-command", Some(78), 1, Severity::Low)],
        );
        assert_eq!(old[0].fingerprint, new[0].fingerprint);
    }

    #[test]
    fn equal_lines_stay_apart_in_any_scanner_order() {
        let file = "run(a)\nrun(a)";
        let m = |line| found("r", Some(78), line, Severity::High);
        let up = of(file, vec![m(1), m(2)]);
        assert_ne!(up[0].fingerprint, up[1].fingerprint);
        assert_eq!(up, of(file, vec![m(2), m(1)]));
    }

    #[test]
    fn another_matched_line_changes_the_code_but_not_the_name() {
        let mut m = found("r", Some(78), 1, Severity::High);
        m.place.end_line = 2;
        let a = of("run(\n a)", vec![m.clone()]);
        let b = of("run(\n b)", vec![m]);
        assert_eq!(a[0].fingerprint, b[0].fingerprint);
        assert_ne!(a[0].code, b[0].code);
    }

    /// A hash of a short password can be guessed, so the line must not have any influence.
    #[test]
    fn a_credential_leaves_no_trace_of_its_text() {
        let m = || vec![found("free-password", Some(798), 1, Severity::High)];
        let a = of("password = 'one'", m());
        assert_eq!(a, of("password = 'two'", m()));
        assert_eq!(a[0].code, None);
    }

    #[test]
    fn secrets_of_one_rule_in_one_file_stay_apart() {
        let secret = |line| SecretMatch {
            rule: "aws".into(),
            place: Place {
                path: "key.py".into(),
                start_line: line,
                end_line: line,
            },
        };
        let both = of_secrets(vec![secret(9), secret(2)]);
        assert_ne!(both[0].fingerprint, both[1].fingerprint);
        assert_eq!(
            both[0].fingerprint,
            of_secrets(vec![secret(5)])[0].fingerprint
        );
    }

    /// The names are stored: this value must never change.
    #[test]
    fn the_hash_is_the_same_in_every_build() {
        assert_eq!(hash(&["ab", "c"]).len(), 64);
        assert_ne!(hash(&["ab", "c"]), hash(&["a", "bc"]));
        assert_eq!(
            hash(&[]),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
    }
}
````

The end of `crates/mkrew-core/src/security/impact.rs`:

````rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_of_the_leading_number_is_high() {
        for (from, to, impact) in [
            ("4.17.15", "4.17.21", Impact::Low),
            ("4.17.15", "4.18.0", Impact::Low),
            ("1.9.0", "2.0.0", Impact::High),
            ("0.21.0", "0.21.4", Impact::Low),
            ("0.21.0", "0.22.0", Impact::High),
            ("0.9.0", "1.0.0", Impact::High),
            ("0.0.3", "0.0.4", Impact::High),
            ("2.0.0", "2.0.0", Impact::NotAssessed),
            ("2.0.0", "1.9.0", Impact::NotAssessed),
            ("main", "1.0.0", Impact::NotAssessed),
        ] {
            assert_eq!(of_update(from, to), impact, "{from} -> {to}");
        }
    }
}
````

The end of `crates/mkrew-core/src/security/osv.rs`:

````rust
#[cfg(test)]
mod tests {
    use mkrew_protocol::security::Severity;
    use serde_json::{Value, json};

    use super::*;

    fn vulnerability(id: &str, name: &str, events: Value) -> Value {
        json!({"id": id, "summary": format!("about {id}"), "affected": [
            {"package": {"name": "lodash-es", "ecosystem": "npm"},
             "ranges": [{"type": "SEMVER", "events": [{"introduced": "0"}, {"fixed": "99.0.0"}]}]},
            {"package": {"name": name, "ecosystem": "npm"},
             "ranges": [{"type": "SEMVER", "events": events}]}]})
    }

    fn package(version: &str, groups: Value, vulnerabilities: Value) -> Value {
        json!({"package": {"name": "lodash", "version": version, "ecosystem": "npm"},
            "groups": groups, "vulnerabilities": vulnerabilities})
    }

    fn report(packages: Value) -> Vec<Dependency> {
        let json = json!({"results": [{"source": {"path": "C:/r/package-lock.json"}, "packages": packages}]});
        read(json.to_string().as_bytes()).unwrap()
    }

    #[test]
    fn one_package_is_one_update_that_closes_all_its_advisories() {
        let found = report(json!([package(
            "4.17.15",
            json!([{"ids": ["G-1"], "aliases": ["G-1", "CVE-1"], "max_severity": "5.3"},
                   {"ids": ["G-2"], "aliases": [], "max_severity": "7.2"}]),
            json!([
                vulnerability(
                    "G-1",
                    "lodash",
                    json!([{"introduced": "4.0.0"}, {"fixed": "4.17.21"}])
                ),
                vulnerability(
                    "G-2",
                    "lodash",
                    json!([{"introduced": "0"}, {"fixed": "4.17.9"},
                       {"introduced": "4.17.10"}, {"fixed": "4.17.19"}])
                )
            ]),
        )]));
        let [d] = found.as_slice() else {
            panic!("{found:?}")
        };
        assert_eq!(d.rating().severity, Severity::High);
        assert_eq!(d.advisories[0].aliases, ["CVE-1"]);
        assert_eq!(d.advisories[1].fixed.as_deref(), Some("4.17.19"));
        assert_eq!(d.target.as_deref(), Some("4.17.21"));
        assert_eq!(d.impact, Impact::Low);
    }

    #[test]
    fn without_a_fix_there_is_no_target_and_no_estimate() {
        let found = report(json!([package(
            "4.17.15",
            json!([{"ids": ["G-1"], "max_severity": ""}]),
            json!([vulnerability("G-1", "lodash", json!([{"introduced": "0"}]))]),
        )]));
        assert_eq!(found[0].rating(), Rating::NOT_RATED);
        assert_eq!(
            (found[0].target.as_ref(), found[0].impact),
            (None, Impact::NotAssessed)
        );
    }

    #[test]
    fn two_versions_in_one_lockfile_are_one_finding_with_the_worse_impact() {
        let groups = json!([{"ids": ["G-1"], "max_severity": "9.8"}]);
        let known = json!([vulnerability(
            "G-1",
            "lodash",
            json!([{"introduced": "0"}, {"fixed": "4.17.21"}])
        )]);
        let found = report(json!([
            package("4.17.15", groups.clone(), known.clone()),
            package("3.10.1", groups, known),
        ]));
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].versions, ["4.17.15", "3.10.1"]);
        assert_eq!(found[0].advisories.len(), 1);
        assert_eq!(found[0].impact, Impact::High);
    }

    #[test]
    fn a_report_that_cannot_be_read_is_an_error() {
        assert!(read(b"{}").is_err());
        assert_eq!(read(br#"{"results":[]}"#).unwrap(), []);
    }

    #[test]
    fn stderr_names_the_lockfiles_that_were_read_and_those_that_were_not() {
        let stderr = "Scanning dir C:\\my repo\n\
            Starting filesystem walk for root: C:\\\n\
            Scanned C:\\my repo\\b\\package-lock.json file and found 1 package\n\
            End status: 5 dirs visited, 4 Extract calls\n\
            Error running python/uvlock extractor: my repo/c/uv.lock: could not extract: toml: line 1\n";
        let found = lockfiles(stderr);
        assert_eq!(found.read, [r"C:\my repo\b\package-lock.json"]);
        assert_eq!(found.unread, [r"C:\my repo/c/uv.lock"]);
        assert_eq!(lockfiles("No package sources found"), Lockfiles::default());
    }
}
````

The end of `crates/mkrew-core/src/security/parse.rs`:

````rust
#[cfg(test)]
mod tests {
    use mkrew_protocol::security::Severity;
    use serde_json::json;

    use super::*;

    const MARKER: &str = "s0urce-text";

    /// The fields and shapes Opengrep 2.2.0 wrote for a small FastAPI file.
    fn opengrep_output() -> Vec<u8> {
        let at = |line: u32| json!({"line": line, "col": 5, "offset": 9});
        json!({
            "version": "2.2.0",
            "results": [{
                "check_id": "mkrew-fastapi-command-injection",
                "path": "C:\\repo\\api\\run.py", "start": at(7), "end": at(8),
                "extra": {
                    "metavars": {"$X": {"abstract_content": MARKER}},
                    "message": "Data from a request reaches a shell command",
                    "metadata": {"cwe": "CWE-78", "security-severity": "Critical"},
                    "severity": "ERROR", "lines": MARKER, "fingerprint": MARKER,
                    "dataflow_trace": [{"kind": "source", "content": MARKER, "children": [],
                        "location": {"path": "C:\\repo\\api\\run.py", "start": at(5), "end": at(5)}}],
                },
            }],
            "errors": [
                {"type": "Syntax error", "level": "warn", "code": 3, "path": "a.py", "message": MARKER},
                {"type": ["PartialParsing", [{"path": "b.ts"}]], "level": "warn", "path": "b.ts", "message": MARKER},
                {"type": "Syntax error", "level": "warn", "path": "a.py", "message": MARKER},
                {"type": "Rule parse error", "level": "error", "message": MARKER},
            ],
            "paths": {"scanned": ["C:\\repo\\api\\run.py", "a.py", "b.ts"]},
        })
        .to_string()
        .into_bytes()
    }

    #[test]
    fn opengrep_keeps_places_and_drops_source_text() {
        let report = opengrep(&opengrep_output()).unwrap();
        let [found] = report.matches.as_slice() else {
            panic!("{report:?}")
        };
        assert_eq!(found.cwe, Some(78));
        assert_eq!(found.rating.severity, Severity::Critical);
        assert_eq!((found.place.start_line, found.place.end_line), (7, 8));
        assert_eq!(found.flow[0].start_line, 5);
        assert!(!format!("{report:?}").contains(MARKER));
    }

    /// Exit code 0 with these errors must not look like a complete scan.
    #[test]
    fn opengrep_names_each_file_it_could_not_read_once() {
        let report = opengrep(&opengrep_output()).unwrap();
        assert_eq!(report.unread, ["a.py", "b.ts"]);
        assert_eq!(report.other_errors, 1);
    }

    #[test]
    fn output_without_the_expected_fields_is_an_error_not_an_empty_report() {
        assert!(opengrep(b"{}").is_err());
        assert!(opengrep(b"").is_err());
        assert!(gitleaks(b"{}").is_err());
    }

    #[test]
    fn cwe_is_read_from_text_and_lists() {
        assert_eq!(first_cwe(&json!("CWE-89: SQL")), Some(89));
        assert_eq!(first_cwe(&json!(["CWE-79", "CWE-80"])), Some(79));
        assert_eq!(first_cwe(&json!(null)), None);
    }

    #[test]
    fn gitleaks_keeps_rule_and_place_only() {
        let sarif = json!({"runs": [{"results": [{
            "ruleId": "aws-access-token", "message": {"text": MARKER},
            "locations": [{"physicalLocation": {
                "artifactLocation": {"uri": "C:/repo/a%20b/key.py"},
                "region": {"startLine": 1, "startColumn": 8, "endLine": 1, "endColumn": 27,
                    "snippet": {"text": MARKER}}}}],
            "partialFingerprints": {"author": MARKER, "email": MARKER},
        }]}]});
        let found = gitleaks(sarif.to_string().as_bytes()).unwrap();
        assert_eq!(found[0].rule, "aws-access-token");
        assert_eq!(found[0].place.path, "C:/repo/a%20b/key.py");
        assert!(!format!("{found:?}").contains(MARKER));
        assert_eq!(gitleaks(br#"{"runs":[{"results":[]}]}"#).unwrap(), []);
    }
}
````

The end of `crates/mkrew-core/src/security/severity.rs`:

````rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_word_of_a_rule_wins_over_its_level_in_any_case() {
        assert_eq!(
            of_rule(Some("CRITICAL"), Some("INFO")).severity,
            Severity::Critical
        );
        assert_eq!(of_rule(Some("Info"), Some("ERROR")).severity, Severity::Low);
        assert_eq!(of_rule(None, Some("ERROR")).severity, Severity::High);
        assert_eq!(
            of_rule(Some("odd"), Some("WARNING")).severity,
            Severity::Medium
        );
        assert_eq!(of_rule(None, None), Rating::NOT_RATED);
    }

    #[test]
    fn cvss_limits_belong_to_the_higher_level() {
        let level = |s| of_cvss(s).severity;
        assert_eq!(level("9.0"), Severity::Critical);
        assert_eq!(level("8.9"), Severity::High);
        assert_eq!(level("7.0"), Severity::High);
        assert_eq!(level("6.9"), Severity::Medium);
        assert_eq!(level("4.0"), Severity::Medium);
        assert_eq!(level("3.9"), Severity::Low);
        for unknown in ["", "NaN", "11", "-1", "high"] {
            assert_eq!(of_cvss(unknown), Rating::NOT_RATED, "{unknown}");
        }
    }
}
````

The end of `crates/mkrew-core/src/security/version.rs`:

````rust
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number_and_a_pre_release_comes_first() {
        let v = |t| Version::parse(t).unwrap();
        assert!(v("4.17.9").compare(&v("4.17.21")).is_lt());
        assert!(v("1.0").compare(&v("v1.0.0")).is_eq());
        assert!(v("2.0.0-rc.1").compare(&v("2.0.0")).is_lt());
        assert!(v("2.0rc1").compare(&v("2.0")).is_lt());
        assert!(v("1.2.post1").compare(&v("1.2")).is_eq());
        assert!(v("1.0.0+build").compare(&v("1.0.0")).is_eq());
    }

    #[test]
    fn other_text_is_not_a_version() {
        for text in ["", "latest", "file:../x", "1.x", "1.2.3 beta", "9f2c1ab"] {
            assert_eq!(Version::parse(text), None, "{text}");
        }
    }
}
````

- [ ] **Step 2: Run them**

Declare the new modules first (the module lines are in the next step).
Run: `cargo test -p mkrew-core --lib security`
Expected: it does not compile, because the types and functions are missing.

- [ ] **Step 3: Write it**

Create `crates/mkrew-core/src/security.rs`:

````rust
//! Pure rules of the security scan (SPEC §20P): what the scanners' output means. No I/O.
//!
//! Scanner output holds source text in many fields. The types here name only the fields that are
//! kept, so the rest is dropped while reading.

pub mod close;
pub mod finding;
pub mod impact;
pub mod osv;
pub mod parse;
pub mod severity;
pub mod version;
````

Create `crates/mkrew-core/src/security/close.rs` (the tests of the first step follow at its end):

````rust
//! When a finding that a scan did not report counts as fixed (spec 8.5).

use std::collections::HashSet;

/// What one scanner covered in one scan.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Coverage {
    /// The scanner ended as Done or Partial.
    pub finished: bool,
    /// A file changed while the scan ran.
    pub tree_changed: bool,
    /// Rules of this run. `None` when the scanner does not report by rule.
    pub rules: Option<HashSet<String>>,
    pub read: HashSet<String>,
    /// Files it could not read completely; they may be in `read`, too.
    pub unread: HashSet<String>,
}

/// `exists`: the file is still on disk.
pub fn is_fixed(rules: &[String], path: &str, exists: bool, c: &Coverage) -> bool {
    let rules_ran = |known: &HashSet<String>| rules.iter().all(|r| known.contains(r));
    c.finished
        && !c.tree_changed
        && c.rules.as_ref().is_none_or(rules_ran)
        && !c.unread.contains(path)
        && (!exists || c.read.contains(path))
}
````

Create `crates/mkrew-core/src/security/finding.rs` (the tests of the first step follow at its end):

````rust
//! From matches to findings: one finding is one change to make (spec 6.1, 6.4).
//!
//! Paths are relative to the scanned folder here, with `/`.

use std::collections::HashMap;

use mkrew_protocol::security::Place;
use sha2::{Digest, Sha256};

use super::osv::Dependency;
use super::parse::{SecretMatch, SourceMatch};
use super::severity::Rating;

/// Rule ids of Mkrew's own rules start with this.
const OWN_RULE: &str = "mkrew-";
/// Hard-coded credentials: the matched line holds the secret, so it is never hashed.
const CREDENTIAL_CWES: [u32; 4] = [259, 321, 522, 798];

/// A source problem: every match at one line with one CWE.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceFinding {
    pub fingerprint: String,
    pub rules: Vec<String>,
    pub cwe: Option<u32>,
    pub message: String,
    pub rating: Rating,
    pub place: Place,
    pub flow: Vec<Place>,
    /// Hash of all matched lines: a verdict holds only while it is the same. `None` for a
    /// credential.
    pub code: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretFinding {
    pub fingerprint: String,
    pub rule: String,
    pub place: Place,
}

/// Merges `matches` and names them. `lines` gives the text of a place; `None` when the file cannot
/// be read any more.
pub fn of_source(
    mut matches: Vec<SourceMatch>,
    lines: impl Fn(&Place) -> Option<String>,
) -> Vec<SourceFinding> {
    // Equal lines are counted from the top of the file, so the order must not depend on the scanner.
    matches.sort_by(|a, b| order(&a.place, &a.rule).cmp(&order(&b.place, &b.rule)));
    let mut found: Vec<SourceFinding> = Vec::new();
    let mut index: HashMap<(String, u32, String), usize> = HashMap::new();
    for m in matches {
        let key = (m.place.path.clone(), m.place.start_line, class(&m));
        match index.get(&key) {
            Some(&i) => add(&mut found[i], m),
            None => {
                index.insert(key, found.len());
                found.push(SourceFinding {
                    fingerprint: String::new(),
                    rules: vec![m.rule],
                    cwe: m.cwe,
                    message: m.message,
                    rating: m.rating,
                    place: m.place,
                    flow: m.flow,
                    code: None,
                });
            }
        }
    }
    let mut seen = Counter::default();
    for f in &mut found {
        let class = f.cwe.map_or_else(|| f.rules[0].clone(), |c| c.to_string());
        let secret = f.cwe.is_some_and(|c| CREDENTIAL_CWES.contains(&c));
        let text = if secret { None } else { lines(&f.place) };
        let first = text.as_deref().and_then(|t| t.lines().next());
        let first = first.map(|line| hash(&[&normal(line)])).unwrap_or_default();
        f.code = text.map(|t| hash(&[&normal(&t)]));
        f.fingerprint = seen.name(&["source", &class, &f.place.path, &first]);
    }
    found
}

pub fn of_secrets(mut matches: Vec<SecretMatch>) -> Vec<SecretFinding> {
    matches.sort_by(|a, b| order(&a.place, &a.rule).cmp(&order(&b.place, &b.rule)));
    let mut seen = Counter::default();
    let named = matches.into_iter().map(|m| SecretFinding {
        fingerprint: seen.name(&["secret", &m.rule, &m.place.path]),
        rule: m.rule,
        place: m.place,
    });
    named.collect()
}

/// `lockfile` is relative to the scanned folder. The versions are not part of the name: an update
/// that does not help keeps the finding.
pub fn dependency_fingerprint(d: &Dependency, lockfile: &str) -> String {
    hash(&["dependency", &d.ecosystem, &d.name, lockfile])
}

fn order<'a>(place: &'a Place, rule: &'a str) -> (&'a str, u32, &'a str) {
    (&place.path, place.start_line, rule)
}

/// What makes two matches the same problem: the CWE, or the rule when it names none.
fn class(m: &SourceMatch) -> String {
    m.cwe.map_or_else(|| m.rule.clone(), |c| c.to_string())
}

fn add(into: &mut SourceFinding, m: SourceMatch) {
    let own = |rule: &str| rule.starts_with(OWN_RULE);
    if own(&m.rule) && !into.rules.iter().any(|r| own(r)) {
        into.message = m.message;
        into.flow.clone_from(&m.flow);
    }
    if into.flow.is_empty() {
        into.flow = m.flow;
    }
    into.place.end_line = into.place.end_line.max(m.place.end_line);
    if (m.rating.severity, m.rating.rated) > (into.rating.severity, into.rating.rated) {
        into.rating = m.rating;
    }
    if !into.rules.contains(&m.rule) {
        into.rules.push(m.rule);
    }
}

/// Formatting alone does not make a new finding.
fn normal(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// SHA-256 over the parts, each with its length, so `["ab", "c"]` and `["a", "bc"]` differ.
fn hash(parts: &[&str]) -> String {
    let mut sha = Sha256::new();
    for part in parts {
        sha.update((part.len() as u64).to_le_bytes());
        sha.update(part.as_bytes());
    }
    sha.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// Tells equal findings of one file apart: the first, the second, ...
#[derive(Default)]
struct Counter(HashMap<String, u32>);

impl Counter {
    fn name(&mut self, parts: &[&str]) -> String {
        let base = hash(parts);
        let n = self.0.entry(base.clone()).or_insert(0);
        *n += 1;
        hash(&[&base, &n.to_string()])
    }
}
````

Create `crates/mkrew-core/src/security/impact.rs` (the tests of the first step follow at its end):

````rust
//! What an update may break, judged from version numbers alone (spec 7).

use mkrew_protocol::security::Impact;

use super::version::Version;

/// Never `None`: a version number cannot promise that nothing changes.
pub fn of_update(from: &str, to: &str) -> Impact {
    let (Some(from), Some(to)) = (Version::parse(from), Version::parse(to)) else {
        return Impact::NotAssessed;
    };
    if to.compare(&from).is_le() {
        return Impact::NotAssessed;
    }
    // Below 1.0 the first number that is not 0 plays the part of the major version.
    let part = (0..2).find(|&i| from.number(i) != 0).unwrap_or(2);
    if (0..=part).all(|i| from.number(i) == to.number(i)) {
        Impact::Low
    } else {
        Impact::High
    }
}
````

Create `crates/mkrew-core/src/security/osv.rs` (the tests of the first step follow at its end):

````rust
//! Reader of OSV-Scanner's JSON: one entry per package and lockfile (spec 6.1).

use mkrew_protocol::security::Impact;
use serde::Deserialize;

use super::impact;
use super::severity::{self, Rating};
use super::version::Version;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Advisory {
    pub id: String,
    /// Other names, such as the CVE number.
    pub aliases: Vec<String>,
    pub summary: String,
    pub rating: Rating,
    /// The first fixed version after the installed one; `None` = no fix is known.
    pub fixed: Option<String>,
}

/// A package with known problems. A lockfile may hold several versions of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Dependency {
    pub lockfile: String,
    pub ecosystem: String,
    pub name: String,
    pub versions: Vec<String>,
    pub advisories: Vec<Advisory>,
    /// The lowest version that closes every advisory that has a fix.
    pub target: Option<String>,
    pub impact: Impact,
}

impl Dependency {
    /// The worst advisory; an unrated one counts only when no other is rated.
    pub fn rating(&self) -> Rating {
        let rated = self.advisories.iter().map(|a| a.rating);
        rated
            .filter(|r| r.rated)
            .max_by_key(|r| r.severity)
            .unwrap_or(Rating::NOT_RATED)
    }
}

/// The lockfiles of one run. OSV-Scanner names them only on stderr, and a broken one changes
/// neither its exit code nor its report.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Lockfiles {
    pub read: Vec<String>,
    pub unread: Vec<String>,
}

/// Reads OSV-Scanner's stderr. Paths come back absolute.
pub fn lockfiles(stderr: &str) -> Lockfiles {
    let mut found = Lockfiles::default();
    let mut root = "";
    for line in stderr.lines().map(str::trim) {
        if let Some(r) = line.strip_prefix("Starting filesystem walk for root: ") {
            root = r;
        } else if let Some((path, _)) =
            (line.strip_prefix("Scanned ")).and_then(|rest| rest.rsplit_once(" file and found "))
        {
            found.read.push(path.to_owned());
        } else if let Some((path, _)) = (line.strip_prefix("Error running "))
            .and_then(|rest| rest.split_once(" extractor: "))
            .and_then(|(_, rest)| rest.split_once(": could not extract"))
        {
            // This one is relative to the root of the walk, such as `C:\\`.
            found.unread.push(format!("{root}{path}"));
        }
    }
    found
}

#[derive(Deserialize)]
struct Output {
    results: Vec<SourceResult>,
}

#[derive(Deserialize)]
struct SourceResult {
    source: Source,
    #[serde(default)]
    packages: Vec<PackageResult>,
}

#[derive(Deserialize)]
struct Source {
    path: String,
}

#[derive(Deserialize)]
struct PackageResult {
    package: Package,
    #[serde(default)]
    groups: Vec<Group>,
    #[serde(default)]
    vulnerabilities: Vec<Vulnerability>,
}

#[derive(Deserialize)]
struct Package {
    name: String,
    #[serde(default)]
    version: String,
    ecosystem: String,
}

#[derive(Deserialize)]
struct Group {
    ids: Vec<String>,
    #[serde(default)]
    aliases: Vec<String>,
    #[serde(default)]
    max_severity: String,
}

#[derive(Deserialize)]
struct Vulnerability {
    id: String,
    #[serde(default)]
    summary: String,
    #[serde(default)]
    affected: Vec<Affected>,
}

#[derive(Deserialize)]
struct Affected {
    #[serde(default)]
    package: Option<AffectedPackage>,
    #[serde(default)]
    ranges: Vec<Range>,
}

#[derive(Deserialize)]
struct AffectedPackage {
    name: String,
    ecosystem: String,
}

#[derive(Deserialize)]
struct Range {
    #[serde(default)]
    events: Vec<Event>,
}

#[derive(Deserialize)]
struct Event {
    introduced: Option<String>,
    fixed: Option<String>,
}

/// OSV-Scanner's report. The caller checks the exit code first: without network the report is
/// empty, too.
pub fn read(json: &[u8]) -> serde_json::Result<Vec<Dependency>> {
    let output: Output = serde_json::from_slice(json)?;
    let mut found: Vec<Dependency> = Vec::new();
    for result in output.results {
        for p in result.packages {
            let advisories = p.groups.iter().filter_map(|g| advisory(g, &p)).collect();
            let same = found.iter_mut().find(|d| {
                d.lockfile == result.source.path
                    && d.ecosystem == p.package.ecosystem
                    && d.name == p.package.name
            });
            match same {
                Some(d) => merge(d, p.package.version, advisories),
                None => found.push(Dependency {
                    lockfile: result.source.path.clone(),
                    ecosystem: p.package.ecosystem,
                    name: p.package.name,
                    versions: vec![p.package.version],
                    advisories,
                    target: None,
                    impact: Impact::NotAssessed,
                }),
            }
        }
    }
    found.retain(|d| !d.advisories.is_empty());
    for d in &mut found {
        d.target = highest(d.advisories.iter().filter_map(|a| a.fixed.as_deref()));
        if let Some(target) = &d.target {
            d.impact = worst(d.versions.iter().map(|v| impact::of_update(v, target)));
        }
    }
    Ok(found)
}

fn advisory(group: &Group, p: &PackageResult) -> Option<Advisory> {
    let id = group.ids.first()?;
    let known = || {
        p.vulnerabilities
            .iter()
            .filter(|v| group.ids.contains(&v.id))
    };
    let fixes: Vec<String> = known().filter_map(|v| fixed_in(v, &p.package)).collect();
    Some(Advisory {
        id: id.clone(),
        aliases: (group.aliases.iter())
            .filter(|a| *a != id)
            .cloned()
            .collect(),
        summary: known()
            .next()
            .map(|v| v.summary.clone())
            .unwrap_or_default(),
        rating: severity::of_cvss(&group.max_severity),
        fixed: highest(fixes.iter().map(String::as_str)),
    })
}

/// `affected` also lists sibling packages (`lodash-es`), so the name must match, and only the
/// range that holds the installed version counts.
fn fixed_in(v: &Vulnerability, package: &Package) -> Option<String> {
    let installed = Version::parse(&package.version)?;
    let own = v.affected.iter().filter(|a| {
        (a.package.as_ref())
            .is_some_and(|p| p.name == package.name && p.ecosystem == package.ecosystem)
    });
    for range in own.flat_map(|a| &a.ranges) {
        let mut inside = false;
        for event in &range.events {
            if let Some(from) = event.introduced.as_deref().and_then(Version::parse) {
                inside = from.compare(&installed).is_le();
            }
            if let Some(fixed) = &event.fixed
                && inside
                && Version::parse(fixed).is_some_and(|f| f.compare(&installed).is_gt())
            {
                return Some(fixed.clone());
            }
        }
    }
    None
}

/// Another version of the same package. An advisory both have keeps the higher fix.
fn merge(into: &mut Dependency, version: String, advisories: Vec<Advisory>) {
    if !into.versions.contains(&version) {
        into.versions.push(version);
    }
    for a in advisories {
        match into.advisories.iter_mut().find(|b| b.id == a.id) {
            Some(b) => {
                b.fixed = highest(
                    [&a.fixed, &b.fixed]
                        .into_iter()
                        .flatten()
                        .map(String::as_str),
                )
            }
            None => into.advisories.push(a),
        }
    }
}

fn highest<'a>(versions: impl Iterator<Item = &'a str>) -> Option<String> {
    versions
        .filter_map(|text| Some((Version::parse(text)?, text)))
        .max_by(|(a, _), (b, _)| a.compare(b))
        .map(|(_, text)| text.to_owned())
}

/// `NotAssessed` for one version means nobody can say for the whole update.
fn worst(impacts: impl Iterator<Item = Impact>) -> Impact {
    let all: Vec<Impact> = impacts.collect();
    [Impact::High, Impact::NotAssessed, Impact::Low]
        .into_iter()
        .find(|i| all.contains(i))
        .unwrap_or(Impact::NotAssessed)
}
````

Create `crates/mkrew-core/src/security/parse.rs` (the tests of the first step follow at its end):

````rust
//! Readers of the scanners' output. Paths stay as the scanner wrote them.

use mkrew_protocol::security::Place;
use serde::Deserialize;
use serde_json::Value;

use super::severity::{self, Rating};

/// One match of a source rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceMatch {
    pub rule: String,
    /// The first CWE number of the rule, for example `78`.
    pub cwe: Option<u32>,
    pub message: String,
    pub rating: Rating,
    pub place: Place,
    /// Where the data comes from, when the rule follows data.
    pub flow: Vec<Place>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SourceReport {
    pub matches: Vec<SourceMatch>,
    pub scanned: Vec<String>,
    /// Files that were not read completely. They are in `scanned` too.
    pub unread: Vec<String>,
    /// A problem that names no file, such as a rule that does not parse.
    pub other_errors: usize,
}

/// One secret. The matched text is never read from the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretMatch {
    pub rule: String,
    pub place: Place,
}

#[derive(Deserialize)]
struct Opengrep {
    results: Vec<OpengrepResult>,
    errors: Vec<OpengrepError>,
    paths: OpengrepPaths,
}

#[derive(Deserialize)]
struct OpengrepPaths {
    scanned: Vec<String>,
}

/// `message` holds source text and `type` is a string or a list, so neither is read.
#[derive(Deserialize)]
struct OpengrepError {
    #[serde(default)]
    path: Option<String>,
}

#[derive(Deserialize)]
struct Line {
    line: u32,
}

#[derive(Deserialize)]
struct Location {
    path: String,
    start: Line,
    end: Line,
}

impl From<Location> for Place {
    fn from(l: Location) -> Self {
        Self {
            path: l.path,
            start_line: l.start.line,
            end_line: l.end.line,
        }
    }
}

#[derive(Deserialize)]
struct OpengrepResult {
    check_id: String,
    #[serde(flatten)]
    location: Location,
    extra: OpengrepExtra,
}

#[derive(Deserialize)]
struct OpengrepExtra {
    #[serde(default)]
    message: String,
    #[serde(default)]
    severity: Option<String>,
    #[serde(default)]
    metadata: Value,
    #[serde(default)]
    dataflow_trace: Vec<Step>,
}

#[derive(Deserialize)]
struct Step {
    location: Location,
}

/// Opengrep's `--json`.
pub fn opengrep(json: &[u8]) -> serde_json::Result<SourceReport> {
    let output: Opengrep = serde_json::from_slice(json)?;
    let mut unread: Vec<String> = Vec::new();
    let mut other_errors = 0;
    for error in output.errors {
        match error.path {
            Some(path) if !unread.contains(&path) => unread.push(path),
            Some(_) => {}
            None => other_errors += 1,
        }
    }
    let matches = output.results.into_iter().map(|r| {
        let meta = &r.extra.metadata;
        SourceMatch {
            cwe: first_cwe(&meta["cwe"]),
            rating: severity::of_rule(
                meta["security-severity"].as_str(),
                r.extra.severity.as_deref(),
            ),
            rule: r.check_id,
            message: r.extra.message,
            place: r.location.into(),
            flow: (r.extra.dataflow_trace.into_iter())
                .map(|s| s.location.into())
                .collect(),
        }
    });
    Ok(SourceReport {
        matches: matches.collect(),
        scanned: output.paths.scanned,
        unread,
        other_errors,
    })
}

/// `"CWE-78"`, `"CWE-78: text"` or a list of these.
fn first_cwe(value: &Value) -> Option<u32> {
    let text = value.as_str().or_else(|| value.get(0)?.as_str())?;
    let rest = text.trim().strip_prefix("CWE-")?;
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

#[derive(Deserialize)]
struct Sarif {
    runs: Vec<SarifRun>,
}

#[derive(Deserialize)]
struct SarifRun {
    #[serde(default)]
    results: Vec<SarifResult>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SarifResult {
    rule_id: String,
    locations: Vec<SarifLocation>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SarifLocation {
    physical_location: Physical,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Physical {
    artifact_location: Artifact,
    region: Region,
}

/// The path is not percent-encoded, although the field is called `uri`.
#[derive(Deserialize)]
struct Artifact {
    uri: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Region {
    start_line: u32,
    end_line: u32,
}

/// Gitleaks' SARIF report.
pub fn gitleaks(json: &[u8]) -> serde_json::Result<Vec<SecretMatch>> {
    let sarif: Sarif = serde_json::from_slice(json)?;
    let results = sarif.runs.into_iter().flat_map(|run| run.results);
    Ok(results
        .filter_map(|r| {
            let at = r.locations.into_iter().next()?.physical_location;
            Some(SecretMatch {
                rule: r.rule_id,
                place: Place {
                    path: at.artifact_location.uri,
                    start_line: at.region.start_line,
                    end_line: at.region.end_line,
                },
            })
        })
        .collect())
}
````

Create `crates/mkrew-core/src/security/severity.rs` (the tests of the first step follow at its end):

````rust
//! Severity of a finding (spec 6.2).

use mkrew_protocol::security::Severity;

/// A severity and whether the scanner gave one; `Medium, not rated` when it did not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rating {
    pub severity: Severity,
    pub rated: bool,
}

impl Rating {
    pub const NOT_RATED: Self = Self {
        severity: Severity::Medium,
        rated: false,
    };

    fn rated(severity: Severity) -> Self {
        Self {
            severity,
            rated: true,
        }
    }
}

/// A source rule: its `security-severity` word wins over its level.
pub fn of_rule(word: Option<&str>, level: Option<&str>) -> Rating {
    let by_word = word.and_then(|w| match w.trim().to_ascii_lowercase().as_str() {
        "critical" => Some(Severity::Critical),
        "high" => Some(Severity::High),
        "medium" => Some(Severity::Medium),
        "low" | "info" => Some(Severity::Low),
        _ => None,
    });
    let by_level = || match level?.trim().to_ascii_uppercase().as_str() {
        "ERROR" => Some(Severity::High),
        "WARNING" => Some(Severity::Medium),
        "INFO" => Some(Severity::Low),
        _ => None,
    };
    by_word
        .or_else(by_level)
        .map_or(Rating::NOT_RATED, Rating::rated)
}

/// An advisory's CVSS score as OSV-Scanner writes it, for example `"7.2"`; empty = no score.
pub fn of_cvss(score: &str) -> Rating {
    match score.trim().parse::<f32>() {
        Ok(s) if (0.0..=10.0).contains(&s) => Rating::rated(match s {
            s if s >= 9.0 => Severity::Critical,
            s if s >= 7.0 => Severity::High,
            s if s >= 4.0 => Severity::Medium,
            _ => Severity::Low,
        }),
        _ => Rating::NOT_RATED,
    }
}
````

Create `crates/mkrew-core/src/security/version.rs` (the tests of the first step follow at its end):

````rust
//! Versions of packages, as far as npm and PyPI agree on them.

use std::cmp::Ordering;

/// `1.2.3`, `v1.2`, `2.0.0-rc.1`, `2.0rc1`, `1.2.post1`; anything else is not a version.
// ponytail: two pre-releases of one version compare as equal; compare their parts if a fix ever
// lands in a pre-release.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Version {
    numbers: Vec<u64>,
    pre_release: bool,
}

impl Version {
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let mut rest = text.strip_prefix(['v', 'V']).unwrap_or(text);
        let mut numbers = Vec::new();
        loop {
            let end = rest
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(rest.len());
            numbers.push(rest[..end].parse().ok()?);
            rest = &rest[end..];
            match rest.strip_prefix('.') {
                Some(next) if next.starts_with(|c: char| c.is_ascii_digit()) => rest = next,
                _ => break,
            }
        }
        let tail = rest
            .trim_start_matches(['.', '-', '_'])
            .to_ascii_lowercase();
        let pre_release = if tail.is_empty() || tail.starts_with('+') || tail.starts_with("post") {
            false
        } else if rest.starts_with('-')
            || ["a", "b", "c", "rc", "dev", "pre"]
                .iter()
                .any(|p| tail.starts_with(p))
        {
            true
        } else {
            return None;
        };
        Some(Self {
            numbers,
            pre_release,
        })
    }

    /// The `i`-th number; a missing one counts as 0.
    pub fn number(&self, i: usize) -> u64 {
        self.numbers.get(i).copied().unwrap_or(0)
    }

    pub fn compare(&self, other: &Self) -> Ordering {
        let len = self.numbers.len().max(other.numbers.len());
        (0..len)
            .map(|i| self.number(i).cmp(&other.number(i)))
            .find(|o| o.is_ne())
            .unwrap_or_else(|| other.pre_release.cmp(&self.pre_release))
    }
}
````

Create `crates/mkrew-protocol/src/security.rs`:

````rust
//! Security findings (SPEC §20P). Not re-exported at the crate root: the names are too general.

use serde::{Deserialize, Serialize};
use ulid::Ulid;

/// How bad a problem is. The order counts: the worst is the greatest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Low,
    Medium,
    High,
    Critical,
}

/// A place in a file. Lines count from 1. It never holds source text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub path: String,
    pub start_line: u32,
    pub end_line: u32,
}

/// What the fix may break. It says nothing about how bad the problem is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Impact {
    NotAssessed,
    None,
    Low,
    Medium,
    High,
}

/// Where an [`Impact`] comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImpactBasis {
    /// From version numbers.
    Estimated,
    /// An agent read the callers or the changelog.
    Assessed,
    /// An agent reports the tests it ran with the fix applied.
    Tested,
}

/// What the fix may break, and how anybody knows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImpactReport {
    pub impact: Impact,
    /// `None` exactly when the impact is `NotAssessed`.
    #[serde(default)]
    pub basis: Option<ImpactBasis>,
    #[serde(default)]
    pub reason: String,
    /// Flows or callers, as `file:line` where possible.
    #[serde(default)]
    pub affected: Vec<String>,
    #[serde(default)]
    pub tests: Vec<String>,
}

impl ImpactReport {
    /// The report of an estimate; `NotAssessed` has no basis.
    pub fn estimated(impact: Impact) -> Self {
        Self {
            impact,
            basis: (impact != Impact::NotAssessed).then_some(ImpactBasis::Estimated),
            reason: String::new(),
            affected: Vec::new(),
            tests: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Handling {
    Open,
    Fixed,
    Ignored,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    Suspected,
    Confirmed,
    LikelyFalsePositive,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Advisory {
    pub id: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub summary: String,
    pub severity: Severity,
    pub rated: bool,
    /// The first fixed version after the installed one.
    #[serde(default)]
    pub fixed: Option<String>,
}

/// What was found, by kind.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Detail {
    Source {
        rules: Vec<String>,
        #[serde(default)]
        cwe: Option<u32>,
        message: String,
        #[serde(default)]
        flow: Vec<Place>,
    },
    Secret {
        rule: String,
    },
    Dependency {
        ecosystem: String,
        name: String,
        versions: Vec<String>,
        advisories: Vec<Advisory>,
        #[serde(default)]
        target: Option<String>,
    },
}

/// One change to make. Paths are relative to the workspace folder, with `/`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Finding {
    pub id: Ulid,
    pub project_id: Ulid,
    pub detail: Detail,
    pub severity: Severity,
    /// `false`: the scanner gave no severity.
    pub rated: bool,
    pub impact: ImpactReport,
    pub handling: Handling,
    #[serde(default)]
    pub ignore_reason: Option<String>,
    pub confidence: Confidence,
    /// For a dependency the lockfile, line 1.
    pub place: Place,
    /// `None`: there is no base to compare with.
    #[serde(default)]
    pub new_in_branch: Option<bool>,
    pub first_seen: i64,
    pub last_seen: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scanner {
    Opengrep,
    OsvScanner,
    Gitleaks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScannerState {
    Queued,
    Running,
    Done,
    /// It finished, but could not read everything.
    Partial,
    NothingToCheck,
    Failed,
    Canceled,
}

/// One scanner in one scan.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScannerRun {
    pub scanner: Scanner,
    pub state: ScannerState,
    /// Mkrew's own words, never scanner output.
    #[serde(default)]
    pub note: String,
    /// Files that were not read completely.
    #[serde(default)]
    pub unread: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scan {
    pub id: Ulid,
    pub project_id: Ulid,
    /// The task whose worktree was scanned; `None` = the workspace folder.
    #[serde(default)]
    pub task_id: Option<Ulid>,
    pub started_at: i64,
    #[serde(default)]
    pub ended_at: Option<i64>,
    pub scanners: Vec<ScannerRun>,
    /// Why findings are not split into new and existing ones.
    #[serde(default)]
    pub base_note: Option<String>,
}

/// The workspace folder, or the worktree of one of its tasks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityTarget {
    pub project_id: Ulid,
    #[serde(default)]
    pub task_id: Option<Ulid>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingRef {
    pub id: Ulid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FindingIgnoreParams {
    pub id: Ulid,
    /// Must not be blank.
    pub reason: String,
}

/// One scanner as `security.status` shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScannerInfo {
    pub scanner: Scanner,
    pub installed: bool,
    /// The user's own program from `settings.toml`.
    #[serde(default)]
    pub custom: Option<String>,
    /// What Mkrew would download; `None` = nothing for this system.
    #[serde(default)]
    pub download: Option<Download>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Download {
    pub version: String,
    pub license: String,
    pub url: String,
    pub size: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct InstallProgress {
    pub scanner: Scanner,
    pub done: u64,
    pub total: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityStatus {
    pub scanners: Vec<ScannerInfo>,
    #[serde(default)]
    pub installing: Option<InstallProgress>,
    /// Why the last install stopped.
    #[serde(default)]
    pub install_error: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityList {
    /// The scan that waits or runs now.
    #[serde(default)]
    pub active: Option<Scan>,
    #[serde(default)]
    pub last: Option<Scan>,
    /// In any handling state, by path.
    pub findings: Vec<Finding>,
}

/// Scans or findings of a workspace changed; `None` = the install did.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecurityChangedEvent {
    #[serde(default)]
    pub project_id: Option<Ulid>,
}
````

Change `crates/mkrew-core/Cargo.toml`:

````diff
--- a/crates/mkrew-core/Cargo.toml
+++ b/crates/mkrew-core/Cargo.toml
@@ -21,4 +21,7 @@ regex = "1.13"
 serde = { version = "1.0", features = ["derive"] }
 serde_json = "1"
+# Fingerprints of security findings (SPEC §20P): they are stored, so the hash must stay the same in
+# every build, and a repo must not be able to forge one. Already in the tree through tokio-postgres.
+sha2 = "0.11"
 thiserror = "2"
 toml = "1.1"
````

Change `crates/mkrew-core/src/lib.rs`:

````diff
--- a/crates/mkrew-core/src/lib.rs
+++ b/crates/mkrew-core/src/lib.rs
@@ -8,4 +8,5 @@
 //! skill, command and prompt files of an agent CLI in [`slash`].
 
+pub mod security;
 pub mod agent_review;
 pub mod conflict;
````

Change `crates/mkrew-protocol/src/lib.rs`:

````diff
--- a/crates/mkrew-protocol/src/lib.rs
+++ b/crates/mkrew-protocol/src/lib.rs
@@ -4,4 +4,5 @@
 //! No async runtime here: the codec works on byte slices so any transport can drive it.
 
+pub mod security;
 pub mod db;
 pub mod files;
````

- [ ] **Step 4: Run the tests**

```bash
cargo fmt --all
cargo test -p mkrew-core --lib security
cargo clippy -p mkrew-core -p mkrew-protocol --all-targets -- -D warnings
```

Expected: 25 passed, clippy exit 0.

- [ ] **Step 5: Commit**

```bash
git add \
  crates/mkrew-core/Cargo.toml \
  crates/mkrew-core/src/lib.rs \
  crates/mkrew-core/src/security.rs \
  crates/mkrew-core/src/security/close.rs \
  crates/mkrew-core/src/security/finding.rs \
  crates/mkrew-core/src/security/impact.rs \
  crates/mkrew-core/src/security/osv.rs \
  crates/mkrew-core/src/security/parse.rs \
  crates/mkrew-core/src/security/severity.rs \
  crates/mkrew-core/src/security/version.rs \
  crates/mkrew-protocol/src/lib.rs \
  crates/mkrew-protocol/src/security.rs \
  Cargo.lock
git commit -m "feat(core): what security scanners report, how bad it is and when it is fixed"
```

### Task 2: Store

Four tables, and what a new scan makes of a known finding.

**Files:**
- Modify: `crates/mkrew-daemon/src/server.rs`
- Modify: `crates/mkrew-store/Cargo.toml`
- Create: `crates/mkrew-store/migrations/0028_security.sql`
- Modify: `crates/mkrew-store/src/lib.rs`
- Create: `crates/mkrew-store/src/security.rs`
- Create: `crates/mkrew-store/src/security/tests.rs`

**Interfaces:**
- Consumes: the types of Task 1.
- Produces: `mkrew_store::SeenFinding`; `Store::{save_security_scan, last_security_scan, security_findings, open_security_findings, security_finding, ignore_finding, reopen_finding, security_base, save_security_base}`; `StoreError::FindingNotFound`.

- [ ] **Step 1: Write the failing tests**

Create `crates/mkrew-store/src/security/tests.rs`:

````rust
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
    let ignored = db.store.ignore_finding(id, "dev only").unwrap();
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
````

- [ ] **Step 2: Run them**

Declare the new modules first (the module lines are in the next step).
Run: `cargo test -p mkrew-store --lib`
Expected: it does not compile, because the types and functions are missing.

- [ ] **Step 3: Write it**

Create `crates/mkrew-store/migrations/0028_security.sql`:

````sql
-- SPEC §5, §20P, ADR 0135. Never edit: schema changes go in a new numbered migration.
CREATE TABLE security_finding (
  id                 TEXT PRIMARY KEY,       -- ulid
  project_id         TEXT NOT NULL REFERENCES project(id),
  fingerprint        TEXT NOT NULL,
  workspace          INTEGER NOT NULL,       -- 0: only seen in a task's worktree so far
  detail             TEXT NOT NULL,          -- JSON, never source text or a secret
  severity           TEXT NOT NULL,          -- low | medium | high | critical
  rated              INTEGER NOT NULL,
  impact             TEXT NOT NULL,          -- JSON
  handling           TEXT NOT NULL,          -- open | fixed | ignored
  ignore_reason      TEXT,
  ignored_advisories TEXT NOT NULL DEFAULT '[]',
  confidence         TEXT NOT NULL,          -- suspected | confirmed | likely_false_positive
  code               TEXT,                   -- hash of the matched lines
  path               TEXT NOT NULL,
  start_line         INTEGER NOT NULL,
  end_line           INTEGER NOT NULL,
  is_new             INTEGER,                -- NULL = no base
  first_seen         INTEGER NOT NULL,
  last_seen          INTEGER NOT NULL,
  UNIQUE (project_id, fingerprint)
);
CREATE TABLE security_scan (
  id         TEXT PRIMARY KEY,               -- ulid
  project_id TEXT NOT NULL REFERENCES project(id),
  task_id    TEXT,                           -- no FK: tasks are deleted on their own
  started_at INTEGER NOT NULL,
  detail     TEXT NOT NULL                   -- JSON
);
CREATE INDEX security_scan_project ON security_scan(project_id, task_id, started_at);
-- Findings of a task's worktree. Those of the workspace have their place in security_finding.
CREATE TABLE security_occurrence (
  scan_id    TEXT NOT NULL REFERENCES security_scan(id) ON DELETE CASCADE,
  finding_id TEXT NOT NULL REFERENCES security_finding(id),
  path       TEXT NOT NULL,
  start_line INTEGER NOT NULL,
  end_line   INTEGER NOT NULL,
  is_new     INTEGER,
  PRIMARY KEY (scan_id, finding_id)
);
CREATE TABLE security_base (
  project_id   TEXT NOT NULL REFERENCES project(id),
  key          TEXT NOT NULL,                -- repo, commit, scanner version and rules hash
  fingerprints TEXT NOT NULL,                -- JSON
  used_at      INTEGER NOT NULL,
  PRIMARY KEY (project_id, key)
);
````

Create `crates/mkrew-store/src/security.rs`:

````rust
//! Security scans and their findings (SPEC §20P, ADR 0135).

use mkrew_protocol::security::{
    Confidence, Detail, Finding, Handling, Impact, ImpactReport, Place, Scan, Severity,
};
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use ulid::Ulid;

use crate::{Result, Store, StoreError, corrupt, parse_ulid};

/// Scans kept for the workspace folder and for each task.
const KEEP_SCANS: u32 = 20;
/// Base commits remembered per workspace.
const KEEP_BASES: u32 = 20;

const COLUMNS: &str = "f.id, f.project_id, f.detail, f.severity, f.rated, f.impact, f.handling,
    f.ignore_reason, f.confidence, f.first_seen, f.last_seen, f.code, f.ignored_advisories, f.workspace";

/// A finding as one scan saw it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    pub fingerprint: String,
    pub detail: Detail,
    pub severity: Severity,
    pub rated: bool,
    /// The estimate from version numbers; `NotAssessed` without one.
    pub impact: Impact,
    pub code: Option<String>,
    pub place: Place,
    pub new_in_branch: Option<bool>,
}

struct Stored {
    finding: Finding,
    code: Option<String>,
    ignored_advisories: Vec<String>,
    workspace: bool,
}

// Strings, numbers and enums always serialize.
#[allow(clippy::expect_used)]
fn json<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).expect("plain data serializes")
}

fn from_json<T: DeserializeOwned>(column: &'static str, text: String) -> Result<T> {
    serde_json::from_str(&text).map_err(|_| corrupt(column, text))
}

/// The word of a unit enum, as on the wire.
fn word<T: Serialize>(value: &T) -> String {
    json(value).trim_matches('"').to_owned()
}

fn from_word<T: DeserializeOwned>(column: &'static str, text: String) -> Result<T> {
    serde_json::from_value(text.clone().into()).map_err(|_| corrupt(column, text))
}

/// Reads [`COLUMNS`], then `path, start_line, end_line, is_new`.
fn stored(row: &Row<'_>) -> Result<Stored> {
    let text = |i: usize| row.get::<_, String>(i);
    Ok(Stored {
        finding: Finding {
            id: parse_ulid("security_finding.id", text(0)?)?,
            project_id: parse_ulid("security_finding.project_id", text(1)?)?,
            detail: from_json("security_finding.detail", text(2)?)?,
            severity: from_word("security_finding.severity", text(3)?)?,
            rated: row.get(4)?,
            impact: from_json("security_finding.impact", text(5)?)?,
            handling: from_word("security_finding.handling", text(6)?)?,
            ignore_reason: row.get(7)?,
            confidence: from_word("security_finding.confidence", text(8)?)?,
            first_seen: row.get(9)?,
            last_seen: row.get(10)?,
            place: Place {
                path: row.get(14)?,
                start_line: row.get(15)?,
                end_line: row.get(16)?,
            },
            new_in_branch: row.get(17)?,
        },
        code: row.get(11)?,
        ignored_advisories: from_json("security_finding.ignored_advisories", text(12)?)?,
        workspace: row.get(13)?,
    })
}

fn all(conn: &Connection, sql: &str, args: impl rusqlite::Params) -> Result<Vec<Stored>> {
    let mut stmt = conn.prepare(sql)?;
    let mut rows = stmt.query(args)?;
    let mut found = Vec::new();
    while let Some(row) = rows.next()? {
        found.push(stored(row)?);
    }
    Ok(found)
}

fn one(conn: &Connection, filter: &str, args: impl rusqlite::Params) -> Result<Option<Stored>> {
    let sql = format!(
        "SELECT {COLUMNS}, f.path, f.start_line, f.end_line, f.is_new
         FROM security_finding f WHERE {filter}"
    );
    Ok(all(conn, &sql, args)?.pop())
}

fn advisories(detail: &Detail) -> Vec<&str> {
    match detail {
        Detail::Dependency { advisories, .. } => advisories.iter().map(|a| a.id.as_str()).collect(),
        Detail::Source { .. } | Detail::Secret { .. } => Vec::new(),
    }
}

fn target(detail: &Detail) -> Option<&str> {
    match detail {
        Detail::Dependency { target, .. } => target.as_deref(),
        Detail::Source { .. } | Detail::Secret { .. } => None,
    }
}

/// What a new scan of the workspace makes of a known finding.
fn seen_again(old: Stored, seen: &Seen, now: i64) -> Finding {
    let mut f = old.finding;
    let new_advisory = || {
        advisories(&seen.detail)
            .iter()
            .any(|id| !old.ignored_advisories.iter().any(|known| known == id))
    };
    if f.handling == Handling::Fixed || (f.handling == Handling::Ignored && new_advisory()) {
        f.handling = Handling::Open;
        f.ignore_reason = None;
    }
    let code_changed = old.workspace && old.code != seen.code;
    if code_changed {
        f.confidence = Confidence::Suspected;
    }
    // A report about other code or another version says nothing about this fix.
    if code_changed
        || target(&f.detail) != target(&seen.detail)
        || f.impact.impact == Impact::NotAssessed
    {
        f.impact = ImpactReport::estimated(seen.impact);
    }
    f.detail = seen.detail.clone();
    f.severity = seen.severity;
    f.rated = seen.rated;
    f.place = seen.place.clone();
    f.new_in_branch = seen.new_in_branch;
    f.last_seen = now;
    f
}

fn first_seen(project_id: Ulid, seen: &Seen, now: i64) -> Finding {
    Finding {
        id: Ulid::new(),
        project_id,
        detail: seen.detail.clone(),
        severity: seen.severity,
        rated: seen.rated,
        impact: ImpactReport::estimated(seen.impact),
        handling: Handling::Open,
        ignore_reason: None,
        confidence: Confidence::Suspected,
        place: seen.place.clone(),
        new_in_branch: seen.new_in_branch,
        first_seen: now,
        last_seen: now,
    }
}

impl Store {
    /// Saves a finished scan in one transaction. `fixed` are the open findings it proves gone.
    /// A scan of a task's worktree never changes the findings of the workspace.
    pub fn save_security_scan(&self, scan: &Scan, seen: &[Seen], fixed: &[Ulid]) -> Result<()> {
        let now = scan.ended_at.unwrap_or(scan.started_at);
        let project = scan.project_id.to_string();
        let task = scan.task_id.map(|id| id.to_string());
        let workspace = task.is_none();
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "INSERT INTO security_scan (id, project_id, task_id, started_at, detail)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                scan.id.to_string(),
                project,
                task,
                scan.started_at,
                json(scan)
            ],
        )?;
        for s in seen {
            let known = one(
                &tx,
                "f.project_id = ?1 AND f.fingerprint = ?2",
                params![project, s.fingerprint],
            )?;
            let id = match known {
                Some(old) if !workspace => old.finding.id,
                Some(old) => {
                    let f = seen_again(old, s, now);
                    write(&tx, &f, s, true)?;
                    f.id
                }
                None => {
                    let f = first_seen(scan.project_id, s, now);
                    write(&tx, &f, s, workspace)?;
                    f.id
                }
            };
            if !workspace {
                tx.execute(
                    "INSERT OR REPLACE INTO security_occurrence
                        (scan_id, finding_id, path, start_line, end_line, is_new)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![
                        scan.id.to_string(),
                        id.to_string(),
                        s.place.path,
                        s.place.start_line,
                        s.place.end_line,
                        s.new_in_branch
                    ],
                )?;
            }
        }
        if workspace {
            for id in fixed {
                tx.execute(
                    "UPDATE security_finding SET handling = 'fixed'
                     WHERE id = ?1 AND project_id = ?2 AND handling = 'open'",
                    params![id.to_string(), project],
                )?;
            }
        }
        tx.execute(
            "DELETE FROM security_scan WHERE project_id = ?1 AND task_id IS ?2 AND id NOT IN (
                SELECT id FROM security_scan WHERE project_id = ?1 AND task_id IS ?2
                ORDER BY started_at DESC, id DESC LIMIT ?3)",
            params![project, task, KEEP_SCANS],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// The newest scan of the workspace folder, or of a task's worktree.
    pub fn last_security_scan(&self, project: Ulid, task: Option<Ulid>) -> Result<Option<Scan>> {
        let text = (self.conn)
            .query_row(
                "SELECT detail FROM security_scan WHERE project_id = ?1 AND task_id IS ?2
                 ORDER BY started_at DESC, id DESC LIMIT 1",
                params![project.to_string(), task.map(|id| id.to_string())],
                |r| r.get(0),
            )
            .optional()?;
        text.map(|t| from_json("security_scan.detail", t))
            .transpose()
    }

    /// Every finding of the workspace in any state, or what the task's newest scan saw.
    pub fn security_findings(&self, project: Ulid, task: Option<Ulid>) -> Result<Vec<Finding>> {
        let found = match task {
            None => {
                let sql = format!(
                    "SELECT {COLUMNS}, f.path, f.start_line, f.end_line, f.is_new
                     FROM security_finding f WHERE f.project_id = ?1 AND f.workspace
                     ORDER BY f.path, f.start_line, f.id"
                );
                all(&self.conn, &sql, [project.to_string()])?
            }
            Some(task) => {
                let Some(scan) = self.last_security_scan(project, Some(task))? else {
                    return Ok(Vec::new());
                };
                let sql = format!(
                    "SELECT {COLUMNS}, o.path, o.start_line, o.end_line, o.is_new
                     FROM security_occurrence o JOIN security_finding f ON f.id = o.finding_id
                     WHERE o.scan_id = ?1 ORDER BY o.path, o.start_line, f.id"
                );
                all(&self.conn, &sql, [scan.id.to_string()])?
            }
        };
        Ok(found.into_iter().map(|s| s.finding).collect())
    }

    /// The open findings of the workspace with their fingerprints.
    pub fn open_security_findings(&self, project: Ulid) -> Result<Vec<(String, Finding)>> {
        let mut stmt = self.conn.prepare(
            "SELECT fingerprint, id FROM security_finding
             WHERE project_id = ?1 AND workspace AND handling = 'open'",
        )?;
        let rows = stmt.query_map([project.to_string()], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.map(|row| {
            let (fingerprint, id): (String, String) = row?;
            let id = parse_ulid("security_finding.id", id)?;
            Ok((fingerprint, self.security_finding(id)?))
        })
        .collect()
    }

    pub fn security_finding(&self, id: Ulid) -> Result<Finding> {
        let found = one(&self.conn, "f.id = ?1", [id.to_string()])?;
        Ok(found.ok_or(StoreError::FindingNotFound(id))?.finding)
    }

    /// `reason` is the user's; the advisories known now are what the user accepts.
    pub fn ignore_finding(&self, id: Ulid, reason: &str) -> Result<Finding> {
        let f = self.security_finding(id)?;
        self.conn.execute(
            "UPDATE security_finding SET handling = 'ignored', ignore_reason = ?2,
                ignored_advisories = ?3 WHERE id = ?1",
            params![id.to_string(), reason, json(&advisories(&f.detail))],
        )?;
        self.security_finding(id)
    }

    pub fn reopen_finding(&self, id: Ulid) -> Result<Finding> {
        self.conn.execute(
            "UPDATE security_finding SET handling = 'open', ignore_reason = NULL WHERE id = ?1",
            [id.to_string()],
        )?;
        self.security_finding(id)
    }

    /// The fingerprints of a base commit; `key` names repo, commit, scanner and rules.
    pub fn security_base(&self, project: Ulid, key: &str) -> Result<Option<Vec<String>>> {
        let text = (self.conn)
            .query_row(
                "SELECT fingerprints FROM security_base WHERE project_id = ?1 AND key = ?2",
                params![project.to_string(), key],
                |r| r.get(0),
            )
            .optional()?;
        text.map(|t| from_json("security_base.fingerprints", t))
            .transpose()
    }

    pub fn save_security_base(
        &self,
        project: Ulid,
        key: &str,
        fingerprints: &[String],
        now: i64,
    ) -> Result<()> {
        let project = project.to_string();
        self.conn.execute(
            "INSERT OR REPLACE INTO security_base (project_id, key, fingerprints, used_at)
             VALUES (?1, ?2, ?3, ?4)",
            params![project, key, json(&fingerprints), now],
        )?;
        self.conn.execute(
            "DELETE FROM security_base WHERE project_id = ?1 AND key NOT IN (
                SELECT key FROM security_base WHERE project_id = ?1
                ORDER BY used_at DESC, key LIMIT ?2)",
            params![project, KEEP_BASES],
        )?;
        Ok(())
    }
}

/// Inserts or updates the row of `f`. `ignored_advisories` keeps its value.
fn write(conn: &Connection, f: &Finding, seen: &Seen, workspace: bool) -> Result<()> {
    conn.execute(
        "INSERT INTO security_finding (id, project_id, fingerprint, workspace, detail, severity,
            rated, impact, handling, ignore_reason, confidence, code, path, start_line, end_line,
            is_new, first_seen, last_seen)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18)
         ON CONFLICT (id) DO UPDATE SET workspace = ?4, detail = ?5, severity = ?6, rated = ?7,
            impact = ?8, handling = ?9, ignore_reason = ?10, confidence = ?11, code = ?12,
            path = ?13, start_line = ?14, end_line = ?15, is_new = ?16, last_seen = ?18",
        params![
            f.id.to_string(),
            f.project_id.to_string(),
            seen.fingerprint,
            workspace,
            json(&f.detail),
            word(&f.severity),
            f.rated,
            json(&f.impact),
            word(&f.handling),
            f.ignore_reason,
            word(&f.confidence),
            seen.code,
            f.place.path,
            f.place.start_line,
            f.place.end_line,
            f.new_in_branch,
            f.first_seen,
            f.last_seen
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
````

Change `crates/mkrew-daemon/src/server.rs`:

````diff
--- a/crates/mkrew-daemon/src/server.rs
+++ b/crates/mkrew-daemon/src/server.rs
@@ -1964,4 +1964,5 @@ fn store_outcome<T: Serialize>(result: Result<T, StoreError>) -> Outcome {
                 | StoreError::ScheduleNotFound(_)
                 | StoreError::MeetingNotFound(_)
+                | StoreError::FindingNotFound(_)
                 | StoreError::TurnNotFound { .. } => ErrorCode::NotFound,
                 StoreError::TaskHasLiveSession(_) | StoreError::MeetingLive(_) => {
````

Change `crates/mkrew-store/Cargo.toml`:

````diff
--- a/crates/mkrew-store/Cargo.toml
+++ b/crates/mkrew-store/Cargo.toml
@@ -13,4 +13,5 @@ dunce = "1.0.5"
 mkrew-protocol = { version = "0.14.0", path = "../mkrew-protocol" }
 rusqlite = { version = "0.40.2", features = ["bundled", "functions"] }
+serde = "1"
 serde_json = "1.0.151"
 thiserror = "2.0.21"
````

Change `crates/mkrew-store/src/lib.rs`:

````diff
--- a/crates/mkrew-store/src/lib.rs
+++ b/crates/mkrew-store/src/lib.rs
@@ -17,4 +17,7 @@ use ulid::Ulid;
 
 mod meeting;
+mod security;
+
+pub use security::Seen as SeenFinding;
 
 /// Numbered migrations; `PRAGMA user_version` records how many have run. Append only.
@@ -47,4 +50,5 @@ const MIGRATIONS: &[&str] = &[
     include_str!("../migrations/0026_meeting.sql"),
     include_str!("../migrations/0027_meeting_summary_recording.sql"),
+    include_str!("../migrations/0028_security.sql"),
 ];
 
@@ -90,4 +94,6 @@ pub enum StoreError {
     #[error("schedule not found: {0}")]
     ScheduleNotFound(Ulid),
+    #[error("security finding not found: {0}")]
+    FindingNotFound(Ulid),
     #[error("meeting not found: {0}")]
     MeetingNotFound(Ulid),
````

- [ ] **Step 4: Run the tests**

```bash
cargo fmt --all
cargo test -p mkrew-store --lib
cargo clippy -p mkrew-store -p mkrew-daemon --all-targets -- -D warnings
```

Expected: 78 passed, clippy exit 0.

- [ ] **Step 5: Commit**

```bash
git add \
  crates/mkrew-daemon/src/server.rs \
  crates/mkrew-store/Cargo.toml \
  crates/mkrew-store/migrations/0028_security.sql \
  crates/mkrew-store/src/lib.rs \
  crates/mkrew-store/src/security.rs \
  crates/mkrew-store/src/security/tests.rs \
  Cargo.lock
git commit -m "feat(store): security findings, scans and base commits"
```

### Task 3: Install and run a scanner

Downloads with a fixed SHA-256, and child processes that end with everything they started.

**Files:**
- Modify: `crates/mkrew-daemon/Cargo.toml`
- Modify: `crates/mkrew-daemon/src/lib.rs`
- Create: `crates/mkrew-daemon/src/security.rs`
- Create: `crates/mkrew-daemon/src/security/install.rs`
- Create: `crates/mkrew-daemon/src/security/process.rs`

**Interfaces:**
- Consumes: `Scanner`.
- Produces: `security::install::{Package, package, installed, install, InstallError}`; `security::process::{run, Limits, End}`.

- [ ] **Step 1: Write the failing tests**

The end of `crates/mkrew-daemon/src/security/install.rs`:

````rust
#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::net::TcpListener;

    use super::*;

    static GO: AtomicBool = AtomicBool::new(false);

    /// Serves `body` once.
    fn served(body: Vec<u8>, program: &'static str, archive: bool) -> Package {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/file", listener.local_addr().unwrap());
        let (size, sha256) = (body.len() as u64, Sha256::digest(&body));
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 4096]);
            let head =
                format!("HTTP/1.1 200 OK\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n");
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
        });
        Package {
            scanner: Scanner::Gitleaks,
            version: "1.0.0",
            license: "MIT",
            url,
            size,
            sha256: sha256.iter().map(|b| format!("{b:02x}")).collect(),
            program,
            archive,
        }
    }

    /// `<temp>/thử nghiệm có dấu/scanners`, and what is in it afterwards.
    fn root(dir: &tempfile::TempDir) -> PathBuf {
        dir.path().join("thử nghiệm có dấu").join("scanners")
    }

    fn names(root: &Path) -> Vec<String> {
        let entries = fs::read_dir(root).into_iter().flatten();
        entries
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    #[test]
    fn a_checked_download_is_installed_once() {
        let dir = tempfile::tempdir().unwrap();
        let p = served(b"program".repeat(20_000), "scan", false);
        let seen = Cell::new(0);
        let program = install(&p, &root(&dir), &|n| seen.set(n), &GO).unwrap();
        assert_eq!(fs::read(&program).unwrap().len() as u64, p.size);
        assert_eq!(seen.get(), p.size);
        assert_eq!(names(&root(&dir)), ["gitleaks"]);
        // The server is gone: a second install must not need it.
        assert_eq!(install(&p, &root(&dir), &|_| {}, &GO).unwrap(), program);
    }

    #[test]
    fn a_wrong_file_is_refused_and_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = served(b"changed on the way".to_vec(), "scan", false);
        p.sha256 = "0".repeat(64);
        let error = install(&p, &root(&dir), &|_| {}, &GO).unwrap_err();
        assert!(matches!(error, InstallError::WrongHash { .. }), "{error}");
        assert_eq!(names(&root(&dir)), Vec::<String>::new());
        assert_eq!(installed(&p, &root(&dir)), None);
    }

    #[test]
    fn a_short_download_and_a_cancel_leave_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let mut p = served(b"half".to_vec(), "scan", false);
        p.size = 8;
        let error = install(&p, &root(&dir), &|_| {}, &GO).unwrap_err();
        assert!(matches!(error, InstallError::Download { .. }), "{error}");
        let p = served(b"whole".to_vec(), "scan", false);
        let error = install(&p, &root(&dir), &|_| {}, &AtomicBool::new(true)).unwrap_err();
        assert!(matches!(error, InstallError::Canceled), "{error}");
        assert_eq!(names(&root(&dir)), Vec::<String>::new());
    }

    #[test]
    fn an_archive_without_the_program_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let p = served(b"not an archive".to_vec(), "scan", true);
        let error = install(&p, &root(&dir), &|_| {}, &GO).unwrap_err();
        assert!(matches!(error, InstallError::Unpack(_)), "{error}");
        assert_eq!(names(&root(&dir)), Vec::<String>::new());
    }

    #[test]
    fn every_supported_system_has_all_scanners() {
        let scanners = [Scanner::Opengrep, Scanner::OsvScanner, Scanner::Gitleaks];
        for os in ["windows", "macos", "linux"] {
            for arch in ["x86_64", "aarch64"] {
                for scanner in scanners {
                    let p = package(scanner, os, arch).unwrap();
                    assert_eq!(p.sha256.len(), 64);
                    assert!(p.url.contains(p.version), "{}", p.url);
                }
            }
        }
        assert_eq!(package(Scanner::Opengrep, "freebsd", "x86_64"), None);
    }

    /// What a virus scanner does to a new program on Windows.
    #[test]
    fn a_file_that_is_open_for_a_moment_does_not_fail_the_install() {
        let dir = tempfile::tempdir().unwrap();
        let (from, to) = (dir.path().join("ready"), dir.path().join("final"));
        fs::create_dir(&from).unwrap();
        fs::write(from.join("scan"), "program").unwrap();
        let held = File::open(from.join("scan")).unwrap();
        let holder = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            drop(held);
        });
        rename_when_free(&from, &to).unwrap();
        holder.join().unwrap();
        assert!(to.join("scan").is_file());
    }
}
````

The end of `crates/mkrew-daemon/src/security/process.rs`:

````rust
#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    const LIMITS: Limits = Limits {
        time: Duration::from_secs(30),
        output: 1024,
    };

    /// The shell of the system runs `windows` or `unix`; what it starts is a grandchild.
    fn shell(windows: &str, unix: &str) -> Command {
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            let _ = unix;
            let mut command = Command::new("cmd.exe");
            command.raw_arg(format!("/d /s /c \"{windows}\""));
            command
        }
        #[cfg(unix)]
        {
            let _ = windows;
            let mut command = Command::new("sh");
            command.args(["-c", unix]);
            command
        }
    }

    /// Writes a line to `file` twice a second for a minute, from a grandchild.
    fn ticking(file: &std::path::Path) -> Command {
        let file = file.display();
        shell(
            &format!(
                "powershell -NoProfile -Command \"1..120 | % {{ Add-Content -LiteralPath '{file}' x; Start-Sleep -Milliseconds 500 }}\" & rem"
            ),
            &format!("(for i in $(seq 120); do echo x >> '{file}'; sleep 0.5; done); true"),
        )
    }

    fn size(file: &std::path::Path) -> u64 {
        std::fs::metadata(file).map_or(0, |m| m.len())
    }

    async fn wait_for_ticks(file: &std::path::Path) {
        let start = Instant::now();
        while size(file) == 0 {
            assert!(start.elapsed() < Duration::from_secs(25), "never started");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    async fn assert_stopped(file: &std::path::Path) {
        let before = size(file);
        tokio::time::sleep(Duration::from_millis(1500)).await;
        assert_eq!(size(file), before, "a grandchild still runs");
    }

    #[tokio::test]
    async fn exit_code_and_both_streams_are_kept_apart() {
        let (_keep, cancel) = watch::channel(false);
        let command = shell(
            "echo out& echo err>&2& exit 3",
            "echo out; echo err >&2; exit 3",
        );
        let End::Exited {
            code,
            stdout,
            stderr,
        } = run(command, LIMITS, cancel).await.unwrap()
        else {
            panic!("no exit")
        };
        assert_eq!(code, Some(3));
        assert_eq!(String::from_utf8_lossy(&stdout).trim(), "out");
        assert_eq!(stderr.trim(), "err");
    }

    #[tokio::test]
    async fn cancel_ends_the_grandchildren_too() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("ticks");
        let (stop, cancel) = watch::channel(false);
        let running = tokio::spawn(run(ticking(&file), LIMITS, cancel));
        wait_for_ticks(&file).await;
        stop.send(true).unwrap();
        assert_eq!(running.await.unwrap().unwrap(), End::Canceled);
        assert_stopped(&file).await;
    }

    /// The daemon stops, or the task that waits is dropped.
    #[tokio::test]
    async fn a_dropped_run_ends_the_grandchildren_too() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("ticks");
        let (_keep, cancel) = watch::channel(false);
        let running = tokio::spawn(run(ticking(&file), LIMITS, cancel));
        wait_for_ticks(&file).await;
        running.abort();
        let _ = running.await;
        assert_stopped(&file).await;
    }

    #[tokio::test]
    async fn time_and_output_are_limited() {
        let (_keep, cancel) = watch::channel(false);
        let sleep = shell("ping -n 60 127.0.0.1 >nul", "sleep 60");
        let short = Limits {
            time: Duration::from_millis(300),
            ..LIMITS
        };
        let start = Instant::now();
        assert_eq!(
            run(sleep, short, cancel.clone()).await.unwrap(),
            End::TimedOut
        );
        // Endless output: only the limit can end this.
        let flood = shell("for /l %i in (0,0,1) do @echo xxxxxxxxxxxxxxxx", "yes");
        assert_eq!(
            run(flood, LIMITS, cancel).await.unwrap(),
            End::TooMuchOutput
        );
        assert!(start.elapsed() < Duration::from_secs(20));
    }

    #[tokio::test]
    async fn a_missing_program_is_an_error() {
        let (_keep, cancel) = watch::channel(false);
        assert!(
            run(Command::new("mkrew-no-such-scanner"), LIMITS, cancel)
                .await
                .is_err()
        );
    }
}
````

- [ ] **Step 2: Run them**

Declare the new modules first (the module lines are in the next step).
Run: `cargo test -p mkrew-daemon --lib security`
Expected: it does not compile, because the types and functions are missing.

- [ ] **Step 3: Write it**

Create `crates/mkrew-daemon/src/security.rs`:

````rust
//! The security scan (SPEC §20P, ADR 0135): scanners as child processes, and what they found.

pub mod install;
pub mod process;
````

Create `crates/mkrew-daemon/src/security/install.rs` (the tests of the first step follow at its end):

````rust
//! Downloads the scanners Mkrew was built for (spec 8.1). Blocking: call it off the async threads.
//!
//! A file is unpacked only after its SHA-256 matched, and appears in its final folder only when
//! it is complete.

use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use mkrew_protocol::security::Scanner;
use sha2::{Digest, Sha256};
use ulid::Ulid;

/// The largest file is 176 MB; a slow link gets time, a dead one still ends.
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(30 * 60);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// How long a virus scanner may hold a new file.
const RENAME_TIMEOUT: Duration = Duration::from_secs(30);
const USER_AGENT: &str = concat!("mkrew/", env!("CARGO_PKG_VERSION"));

/// One scanner for one system. The versions change only with Mkrew.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Package {
    pub scanner: Scanner,
    pub version: &'static str,
    pub license: &'static str,
    pub url: String,
    pub size: u64,
    pub sha256: String,
    /// The file to start, inside the scanner's folder.
    pub program: &'static str,
    /// `.zip` or `.tar.gz`; else the download is the program itself.
    pub archive: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    #[error("cannot download {url}: {why}")]
    Download { url: String, why: String },
    #[error("the download of {url} is not the expected file (wrong SHA-256); it was deleted")]
    WrongHash { url: String },
    #[error("canceled")]
    Canceled,
    #[error("cannot unpack the download: {0}")]
    Unpack(String),
    #[error("cannot save the scanner: {0}")]
    Io(#[from] io::Error),
}

/// The package of `scanner` for `os` and `arch` (`std::env::consts`); `None` = there is none.
pub fn package(scanner: Scanner, os: &str, arch: &str) -> Option<Package> {
    let windows = os == "windows";
    // On ARM Windows runs the x64 build; Opengrep has no other.
    let (file, size, sha256) = match (scanner, os, arch) {
        (Scanner::Opengrep, "windows", "x86_64" | "aarch64") => (
            "opengrep_windows_x86.zip",
            44_306_041,
            "2e48572b683226f2ee4aa76dfc00e58118499e133a595c8bd2dd86c7aeac940c",
        ),
        (Scanner::Opengrep, "macos", "aarch64") => (
            "opengrep_osx_arm64",
            176_067_752,
            "d7883ca87e3f6370cf3c86719ac478c688bbc91a6a959b52ed513b4e55f26618",
        ),
        (Scanner::Opengrep, "macos", "x86_64") => (
            "opengrep_osx_x86",
            167_484_288,
            "764387bef0eab6ce0ce211c4e7c515530a772c1bd08c28e6863963bbe77035fc",
        ),
        (Scanner::Opengrep, "linux", "aarch64") => (
            "opengrep_linux_aarch64",
            166_232_568,
            "135a399a546e555f386dec49fd66ccd4a569245d0e304b0109974c98d97470ca",
        ),
        (Scanner::Opengrep, "linux", "x86_64") => (
            "opengrep_linux_x86",
            162_012_064,
            "c5c4eaa125fb86348107e90faedee4fb8dfcd69b02eede3d035a7dd798e73a74",
        ),
        (Scanner::OsvScanner, "windows", "x86_64") => (
            "osv-scanner_windows_amd64.exe",
            64_193_024,
            "aa70d283726977941ff7a0f227601f763b359b68d81f24e8514e7fe7b90809af",
        ),
        (Scanner::OsvScanner, "windows", "aarch64") => (
            "osv-scanner_windows_arm64.exe",
            59_163_136,
            "b69ad6146847a06e01047dd1f67512745fd725289b67394235608943f6a087d9",
        ),
        (Scanner::OsvScanner, "macos", "aarch64") => (
            "osv-scanner_darwin_arm64",
            60_378_802,
            "93c32a5854767fe0d99a5065ee082d9d9f62a20499b3dae2d0d7d21e62d84fe5",
        ),
        (Scanner::OsvScanner, "macos", "x86_64") => (
            "osv-scanner_darwin_amd64",
            64_232_496,
            "a4c9f489224ef5e0696fb7bb4d85bacdf24b668107af0c072f91298d68662c45",
        ),
        (Scanner::OsvScanner, "linux", "aarch64") => (
            "osv-scanner_linux_arm64",
            58_654_880,
            "883a9bd165b837e92a745ec87d7a307d663420009f553d1a78415a399a7d63fc",
        ),
        (Scanner::OsvScanner, "linux", "x86_64") => (
            "osv-scanner_linux_amd64",
            62_931_104,
            "57f5f728d1d2e5fe74c38e9e900d3ce707316b206360cfc3a798eb997d183b1f",
        ),
        (Scanner::Gitleaks, "windows", "x86_64") => (
            "gitleaks_8.30.1_windows_x64.zip",
            8_438_883,
            "d29144deff3a68aa93ced33dddf84b7fdc26070add4aa0f4513094c8332afc4e",
        ),
        (Scanner::Gitleaks, "windows", "aarch64") => (
            "gitleaks_8.30.1_windows_arm64.zip",
            7_701_820,
            "b95f5e4f5c425cedca7ee203d9afd29597e692c4924a12ed42f970537c72cc0f",
        ),
        (Scanner::Gitleaks, "macos", "aarch64") => (
            "gitleaks_8.30.1_darwin_arm64.tar.gz",
            7_897_593,
            "b40ab0ae55c505963e365f271a8d3846efbc170aa17f2607f13df610a9aeb6a5",
        ),
        (Scanner::Gitleaks, "macos", "x86_64") => (
            "gitleaks_8.30.1_darwin_x64.tar.gz",
            8_359_235,
            "dfe101a4db2255fc85120ac7f3d25e4342c3c20cf749f2c20a18081af1952709",
        ),
        (Scanner::Gitleaks, "linux", "aarch64") => (
            "gitleaks_8.30.1_linux_arm64.tar.gz",
            7_601_421,
            "e4a487ee7ccd7d3a7f7ec08657610aa3606637dab924210b3aee62570fb4b080",
        ),
        (Scanner::Gitleaks, "linux", "x86_64") => (
            "gitleaks_8.30.1_linux_x64.tar.gz",
            8_230_402,
            "551f6fc83ea457d62a0d98237cbad105af8d557003051f41f3e7ca7b3f2470eb",
        ),
        _ => return None,
    };
    let (repo, version, license, program) = match scanner {
        Scanner::Opengrep if windows => ("opengrep/opengrep", "2.2.0", "LGPL-2.1", "opengrep.exe"),
        Scanner::Opengrep => ("opengrep/opengrep", "2.2.0", "LGPL-2.1", "opengrep"),
        Scanner::OsvScanner if windows => (
            "google/osv-scanner",
            "2.8.1",
            "Apache-2.0",
            "osv-scanner.exe",
        ),
        Scanner::OsvScanner => ("google/osv-scanner", "2.8.1", "Apache-2.0", "osv-scanner"),
        Scanner::Gitleaks if windows => ("gitleaks/gitleaks", "8.30.1", "MIT", "gitleaks.exe"),
        Scanner::Gitleaks => ("gitleaks/gitleaks", "8.30.1", "MIT", "gitleaks"),
    };
    Some(Package {
        scanner,
        version,
        license,
        url: format!("https://github.com/{repo}/releases/download/v{version}/{file}"),
        size,
        sha256: sha256.to_owned(),
        program,
        archive: file.ends_with(".zip") || file.ends_with(".tar.gz"),
    })
}

fn folder(p: &Package, root: &Path) -> PathBuf {
    let name = match p.scanner {
        Scanner::Opengrep => "opengrep",
        Scanner::OsvScanner => "osv-scanner",
        Scanner::Gitleaks => "gitleaks",
    };
    root.join(name).join(p.version)
}

/// The installed program under `root` (`<data>/scanners`).
pub fn installed(p: &Package, root: &Path) -> Option<PathBuf> {
    let program = folder(p, root).join(p.program);
    program.is_file().then_some(program)
}

/// Deletes the folder of an unfinished install, whatever ended it.
struct Temporary(PathBuf);

impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Installs `p` under `root` and returns its program. `progress` gets the bytes so far.
pub fn install(
    p: &Package,
    root: &Path,
    progress: &dyn Fn(u64),
    cancel: &AtomicBool,
) -> Result<PathBuf, InstallError> {
    if let Some(program) = installed(p, root) {
        return Ok(program);
    }
    // Under `root`: the rename at the end must stay on one drive.
    let temporary = Temporary(root.join(format!(".install-{}", Ulid::new())));
    let ready = temporary.0.join("ready");
    fs::create_dir_all(&ready)?;
    let file = if p.archive {
        temporary.0.join("download")
    } else {
        ready.join(p.program)
    };
    if download(p, &file, progress, cancel)? != p.sha256 {
        return Err(InstallError::WrongHash { url: p.url.clone() });
    }
    if p.archive {
        unpack(&temporary.0)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(ready.join(p.program), fs::Permissions::from_mode(0o755))?;
    }
    if !ready.join(p.program).is_file() {
        return Err(InstallError::Unpack(format!("{} is missing", p.program)));
    }
    let target = folder(p, root);
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    // A folder without the program is left from something else; it would block the rename.
    if target.exists() {
        fs::remove_dir_all(&target)?;
    }
    rename_when_free(&ready, &target)?;
    Ok(target.join(p.program))
}

/// Windows refuses to rename a folder while a file in it is open, and a virus scanner opens every
/// new program for a moment.
fn rename_when_free(from: &Path, to: &Path) -> io::Result<()> {
    let give_up = Instant::now() + RENAME_TIMEOUT;
    loop {
        match fs::rename(from, to) {
            Err(e) if e.kind() == io::ErrorKind::PermissionDenied && Instant::now() < give_up => {
                std::thread::sleep(Duration::from_millis(100));
            }
            done => return done,
        }
    }
}

/// Writes the download to `file`; returns its SHA-256.
fn download(
    p: &Package,
    file: &Path,
    progress: &dyn Fn(u64),
    cancel: &AtomicBool,
) -> Result<String, InstallError> {
    let failed = |why: String| InstallError::Download {
        url: p.url.clone(),
        why,
    };
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_global(Some(DOWNLOAD_TIMEOUT))
        .http_status_as_error(false)
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .root_certs(ureq::tls::RootCerts::PlatformVerifier)
                .build(),
        )
        .build()
        .into();
    let mut response = (agent.get(&p.url).header("User-Agent", USER_AGENT).call())
        .map_err(|e| failed(e.to_string()))?;
    let status = response.status().as_u16();
    if status != 200 {
        return Err(failed(format!("the server answered {status}")));
    }
    // ureq's limit fails on the read after its last byte, also at the end of the body.
    let mut body = (response.body_mut().with_config())
        .limit(p.size + 1)
        .reader();
    let mut file = File::create(file)?;
    let mut sha = Sha256::new();
    let mut buffer = vec![0; 64 * 1024];
    let mut done = 0;
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Err(InstallError::Canceled);
        }
        let n = body.read(&mut buffer).map_err(|e| failed(e.to_string()))?;
        if n == 0 {
            break;
        }
        sha.update(&buffer[..n]);
        file.write_all(&buffer[..n])?;
        done += n as u64;
        progress(done);
    }
    if done != p.size {
        return Err(failed(format!("it stopped at {done} of {} bytes", p.size)));
    }
    file.sync_all()?;
    Ok(sha.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// Unpacks `download` into `ready`, both in `dir`, with the system's `tar`: Windows 10 and macOS
/// ship one that reads zip, and Linux gets `.tar.gz` files only.
fn unpack(dir: &Path) -> Result<(), InstallError> {
    #[cfg(windows)]
    let program = {
        // Never a `tar` from `PATH`: Git's cannot read zip.
        let root = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
        PathBuf::from(root).join("System32").join("tar.exe")
    };
    #[cfg(not(windows))]
    let program = PathBuf::from("tar");
    let mut command = Command::new(program);
    // Relative names: Windows' `tar` does not read every letter in an argument.
    command
        .args(["-xf", "../download"])
        .current_dir(dir.join("ready"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    match command.status() {
        Ok(status) if status.success() => Ok(()),
        Ok(status) => Err(InstallError::Unpack(format!("tar ended with {status}"))),
        Err(e) => Err(InstallError::Unpack(format!("tar did not start: {e}"))),
    }
}
````

Create `crates/mkrew-daemon/src/security/process.rs` (the tests of the first step follow at its end):

````rust
//! One scanner process: started without a shell, with a limit on time and output, and ended with
//! everything it started.

use std::io;
use std::process::{Command, Stdio};
use std::time::Duration;

use tokio::io::{AsyncRead, AsyncReadExt};
use tokio::process::Child;
use tokio::sync::watch;

/// Enough of stderr to recognize a scanner's error; it is never stored or logged.
const MAX_STDERR: u64 = 64 * 1024;

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub time: Duration,
    /// Bytes of stdout.
    pub output: u64,
}

#[derive(Debug, PartialEq, Eq)]
pub enum End {
    Exited {
        /// `None`: ended by a signal.
        code: Option<i32>,
        stdout: Vec<u8>,
        stderr: String,
    },
    TimedOut,
    TooMuchOutput,
    Canceled,
}

/// Runs `command` to its end. `cancel` turning true, a limit, and dropping the future all end the
/// whole process tree.
pub async fn run(
    mut command: Command,
    limits: Limits,
    mut cancel: watch::Receiver<bool>,
) -> io::Result<End> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // The daemon has no console; without this the scanner would open one.
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut command = tokio::process::Command::from(command);
    command.kill_on_drop(true);
    let mut child = command.spawn()?;
    let tree = tree::Tree::of(&child)?;
    let (stdout, stderr) = (child.stdout.take(), child.stderr.take());
    let end = {
        let work = read(&mut child, stdout, stderr, limits.output);
        tokio::select! {
            end = work => end,
            () = tokio::time::sleep(limits.time) => Ok(End::TimedOut),
            // A dropped sender counts as canceled: nobody waits for the result any more.
            _ = cancel.wait_for(|canceled| *canceled) => Ok(End::Canceled),
        }
    };
    // Also after a normal exit: a helper the scanner left behind must not live on.
    drop(tree);
    let _ = child.wait().await;
    end
}

async fn read(
    child: &mut Child,
    stdout: Option<impl AsyncRead + Unpin>,
    stderr: Option<impl AsyncRead + Unpin>,
    max: u64,
) -> io::Result<End> {
    let out = async {
        let mut bytes = Vec::new();
        if let Some(pipe) = stdout {
            // One byte more than allowed tells "full" from "too much".
            pipe.take(max + 1).read_to_end(&mut bytes).await?;
        }
        if bytes.len() as u64 > max {
            // An error ends `try_join` at once; reading on would wait for a flood to stop.
            return Err(io::Error::from(io::ErrorKind::FileTooLarge));
        }
        Ok(bytes)
    };
    let err = async {
        let mut bytes = Vec::new();
        if let Some(mut pipe) = stderr {
            (&mut pipe).take(MAX_STDERR).read_to_end(&mut bytes).await?;
            // Keep the pipe empty, or a chatty scanner blocks on it.
            tokio::io::copy(&mut pipe, &mut tokio::io::sink()).await?;
        }
        Ok(bytes)
    };
    match tokio::try_join!(out, err, child.wait()) {
        Ok((stdout, stderr, status)) => Ok(End::Exited {
            code: status.code(),
            stdout,
            stderr: String::from_utf8_lossy(&stderr).into_owned(),
        }),
        Err(e) if e.kind() == io::ErrorKind::FileTooLarge => Ok(End::TooMuchOutput),
        Err(e) => Err(e),
    }
}

#[cfg(windows)]
mod tree {
    use std::ffi::c_void;
    use std::io;
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

    use tokio::process::Child;
    use windows_sys::Win32::Foundation::HANDLE;
    use windows_sys::Win32::System::JobObjects::{
        AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
        JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
        SetInformationJobObject,
    };

    /// A job object that Windows closes with its last handle, also when the daemon is killed;
    /// that ends every process in it.
    // ponytail: a process the scanner starts before `AssignProcessToJobObject` escapes; start it
    // suspended if one ever does.
    pub struct Tree(#[allow(dead_code)] OwnedHandle);

    impl Tree {
        #[allow(unsafe_code)]
        pub fn of(child: &Child) -> io::Result<Self> {
            // SAFETY: plain Win32 calls with valid arguments. `job` is owned from here on, `info`
            // outlives the call, and `child` owns its handle.
            unsafe {
                let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
                if job.is_null() {
                    return Err(io::Error::last_os_error());
                }
                let job = OwnedHandle::from_raw_handle(job);
                let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
                info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let set = SetInformationJobObject(
                    job.as_raw_handle() as HANDLE,
                    JobObjectExtendedLimitInformation,
                    std::ptr::addr_of!(info).cast::<c_void>(),
                    std::mem::size_of_val(&info) as u32,
                );
                if set == 0 {
                    return Err(io::Error::last_os_error());
                }
                // No handle: the process has ended already.
                if let Some(process) = child.raw_handle()
                    && AssignProcessToJobObject(job.as_raw_handle() as HANDLE, process as HANDLE)
                        == 0
                {
                    return Err(io::Error::last_os_error());
                }
                Ok(Self(job))
            }
        }
    }
}

#[cfg(unix)]
mod tree {
    use std::io;

    use rustix::process::{Pid, Signal, kill_process_group};
    use tokio::process::Child;

    /// The process group the scanner leads.
    pub struct Tree(Option<Pid>);

    impl Tree {
        pub fn of(child: &Child) -> io::Result<Self> {
            let pid = child.id().and_then(|id| i32::try_from(id).ok());
            Ok(Self(pid.and_then(Pid::from_raw)))
        }
    }

    impl Drop for Tree {
        fn drop(&mut self) {
            if let Some(group) = self.0 {
                let _ = kill_process_group(group, Signal::KILL);
            }
        }
    }
}
````

Change `crates/mkrew-daemon/Cargo.toml`:

````diff
--- a/crates/mkrew-daemon/Cargo.toml
+++ b/crates/mkrew-daemon/Cargo.toml
@@ -55,4 +55,6 @@ rustls = { version = "0.23", default-features = false, features = ["ring", "std"
 serde = "1"
 serde_json = "1"
+# Checks a downloaded scanner (SPEC §20P); same version as mkrew-core.
+sha2 = "0.11"
 # `port.list` / `port.stop`: parent pid, start time, cwd and kill of other processes; 0.31 is
 # already in the tree (mkrew-ui, spike-term).
@@ -74,4 +76,6 @@ tracing-subscriber = { version = "0.3.23", features = ["env-filter"] }
 # Same major as mkrew-protocol so `Ulid` types match.
 ulid = "1"
+# Scanner downloads (SPEC §20P). `platform-verifier`: a company proxy may have its own CA.
+ureq = { version = "~3.4.2", default-features = false, features = ["rustls", "platform-verifier"] }
 
 [target.'cfg(windows)'.dependencies]
````

Change `crates/mkrew-daemon/src/lib.rs`:

````diff
--- a/crates/mkrew-daemon/src/lib.rs
+++ b/crates/mkrew-daemon/src/lib.rs
@@ -4,4 +4,5 @@
 //! clients and tests resolve the endpoint exactly like the daemon does.
 
+pub mod security;
 mod attach;
 mod attachment;
````

- [ ] **Step 4: Run the tests**

```bash
cargo fmt --all
cargo test -p mkrew-daemon --lib security
cargo clippy -p mkrew-daemon --all-targets -- -D warnings
```

Expected: 11 passed, clippy exit 0.

- [ ] **Step 5: Commit**

```bash
git add \
  crates/mkrew-daemon/Cargo.toml \
  crates/mkrew-daemon/src/lib.rs \
  crates/mkrew-daemon/src/security.rs \
  crates/mkrew-daemon/src/security/install.rs \
  crates/mkrew-daemon/src/security/process.rs \
  Cargo.lock
git commit -m "feat(daemon): install scanners and run them with limits"
```

### Task 4: Free rules

273 rule files with their licenses, and a loader that knows their ids and hash.

**Files:**
- Modify: `crates/mkrew-daemon/src/security.rs`
- Create: `crates/mkrew-daemon/src/security/rules.rs`
- Create: `crates/mkrew-daemon/security-rules/third-party/` (273 rules, 2 licenses; made by the script below)

**Interfaces:**
- Consumes: nothing.
- Produces: `security::rules::{Rules, load}`; the folder `security-rules/third-party`.

- [ ] **Step 1: Fetch the rules**

Run this from the root of the worktree with Git Bash or `sh`. It needs the network once.

````bash
set -eu
to="$PWD/crates/mkrew-daemon/security-rules/third-party"
tmp="$(mktemp -d)"
git -C "$tmp" init -q
git -C "$tmp" config core.autocrlf false
# The commit id is the check: Git refuses content that does not match it.
git -C "$tmp" fetch -q --depth 1 https://github.com/qodana/opengrep-sast-rules ef50bd41b9200455901676fa816c9597e5b3b3a0
git -C "$tmp" checkout -q FETCH_HEAD
rm -rf "$to" "$tmp/.git" "$tmp/jetbrains" "$tmp/c"
rm "$tmp/csharp/crypto/rule-CertificateValidationDisabled.yml"
for id in \
  javascript_eval_rule-eval-with-expression \
  javascript_react_rule-dangerouslysetinnerhtml \
  python_eval_rule-eval \
  python_exec_rule-exec-used \
  python_exec_rule-os-path \
  python_exec_rule-os-popen2 \
  python_exec_rule-subprocess-call \
  python_exec_rule-subprocess-popen-shell-true \
  python_exec_rule-subprocess-shell-TRUE \
  python_sql_rule-hardcoded-sql-expression \
  rules_lgpl_javascript_database_rule-node-knex-sqli-injection \
  rules_lgpl_javascript_database_rule-node-sqli-injection \
  rules_lgpl_javascript_eval_rule-eval-nodejs \
  rules_lgpl_javascript_eval_rule-vm-code-injection \
  rules_lgpl_javascript_exec_rule-shelljs-os-command-exec \
  rules_lgpl_javascript_ssrf_rule-node-ssrf \
  rules_lgpl_javascript_traversal_rule-join-resolve-path-traversal
do
  file="$(grep -rlE "id: \"?$id\"?\$" "$tmp" --include='*.yml')"
  rm "$file"
done
mkdir -p "$to/rules/lgpl"
for set in csharp go javascript python rules scala; do
  (cd "$tmp" && find "$set" -name '*.yml') | while read -r file; do
    mkdir -p "$to/$(dirname "$file")"
    cp "$tmp/$file" "$to/$file"
  done
done
cp "$tmp/LICENSE" "$to/LICENSE"
cp "$tmp/rules/lgpl/LICENSE" "$to/rules/lgpl/LICENSE"
rm -rf "$tmp"
find "$to" -name '*.yml' | wc -l
````

Expected: `273`.

- [ ] **Step 2: Write the failing tests**

The end of `crates/mkrew-daemon/src/security/rules.rs`:

````rust
#[cfg(test)]
mod tests {
    use super::*;

    /// Free rules that repeat Mkrew's own (spec 8.7). An update of the set must not bring one back.
    const LEFT_OUT: [&str; 17] = [
        "javascript_eval_rule-eval-with-expression",
        "javascript_react_rule-dangerouslysetinnerhtml",
        "python_eval_rule-eval",
        "python_exec_rule-exec-used",
        "python_exec_rule-os-path",
        "python_exec_rule-os-popen2",
        "python_exec_rule-subprocess-call",
        "python_exec_rule-subprocess-popen-shell-true",
        "python_exec_rule-subprocess-shell-TRUE",
        "python_sql_rule-hardcoded-sql-expression",
        "rules_lgpl_javascript_database_rule-node-knex-sqli-injection",
        "rules_lgpl_javascript_database_rule-node-sqli-injection",
        "rules_lgpl_javascript_eval_rule-eval-nodejs",
        "rules_lgpl_javascript_eval_rule-vm-code-injection",
        "rules_lgpl_javascript_exec_rule-shelljs-os-command-exec",
        "rules_lgpl_javascript_ssrf_rule-node-ssrf",
        "rules_lgpl_javascript_traversal_rule-join-resolve-path-traversal",
    ];

    fn shipped() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("security-rules")
    }

    #[test]
    fn the_shipped_sets_are_complete_and_repeat_nothing() {
        let own = load(vec![shipped().join("mkrew")]).unwrap();
        assert_eq!(own.ids.len(), 14);
        assert!(own.ids.iter().all(|id| id.starts_with("mkrew-")));
        let free = load(vec![shipped().join("third-party")]).unwrap();
        assert_eq!(free.ids.len(), 273);
        for id in LEFT_OUT {
            assert!(!free.ids.contains(id), "{id}");
        }
        assert_ne!(own.hash, free.hash);
        assert!(load(vec![shipped().join("mkrew").join("no-such-set")]).is_err());
    }

    /// A message with a metavariable would carry source text, even a password, into the database.
    /// GPL files are not shipped.
    #[test]
    fn free_rules_quote_no_source_and_have_an_allowed_license() {
        let mut files = Vec::new();
        collect(&shipped().join("third-party"), &mut files).unwrap();
        for file in files {
            let text = std::fs::read_to_string(&file).unwrap();
            let license = text.lines().find(|l| l.contains("License:")).unwrap();
            let allowed = [
                "MIT",
                "Apache 2.0",
                "GNU Lesser General Public License v3.0",
            ];
            assert!(
                allowed.iter().any(|a| license.contains(a)),
                "{}",
                file.display()
            );
            // The key and the deeper lines after it.
            let indent = |l: &str| l.len() - l.trim_start().len();
            let mut lines = text.lines().skip_while(|l| {
                let key = l.trim_start().trim_start_matches("- ");
                !key.starts_with("message:")
            });
            let first = lines.next().unwrap();
            let rest = lines.take_while(|l| l.trim().is_empty() || indent(l) > indent(first));
            let message = std::iter::once(first)
                .chain(rest)
                .collect::<Vec<_>>()
                .join("\n");
            let named = message.split('$').skip(1).any(|rest| {
                rest.starts_with(|c: char| c.is_ascii_uppercase() || c.is_ascii_digit())
            });
            assert!(!named, "{}", file.display());
        }
    }
}
````

- [ ] **Step 3: Run them**

Declare the new modules first (the module lines are in the next step).
Run: `cargo test -p mkrew-daemon --lib security`
Expected: it does not compile, because the types and functions are missing.

- [ ] **Step 4: Write it**

Create `crates/mkrew-daemon/src/security/rules.rs` (the tests of the first step follow at its end):

````rust
//! The source rules shipped with Mkrew: `security-rules/{mkrew,third-party}` (spec 8.6, 8.7).

use std::collections::HashSet;
use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Rules {
    pub folders: Vec<PathBuf>,
    pub ids: HashSet<String>,
    /// Over every rule file: another set makes another base scan.
    pub hash: String,
}

/// Reads the rule sets in `folders`; one without a rule file is an error, so a broken install is
/// not taken for clean code.
pub fn load(folders: Vec<PathBuf>) -> io::Result<Rules> {
    let (mut ids, mut sha) = (HashSet::new(), Sha256::new());
    for folder in &folders {
        let mut files = Vec::new();
        collect(folder, &mut files)?;
        if files.is_empty() {
            let message = format!("no rules in {}", folder.display());
            return Err(io::Error::new(io::ErrorKind::NotFound, message));
        }
        files.sort();
        for file in files {
            let text = std::fs::read_to_string(&file)?;
            ids.extend(text.lines().filter_map(rule_id));
            sha.update((text.len() as u64).to_le_bytes());
            sha.update(text.as_bytes());
        }
    }
    Ok(Rules {
        folders,
        ids,
        hash: sha.finalize().iter().map(|b| format!("{b:02x}")).collect(),
    })
}

fn collect(folder: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in std::fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            collect(&path, files)?;
        } else if path.extension().is_some_and(|e| e == "yml" || e == "yaml") {
            files.push(path);
        }
    }
    Ok(())
}

/// `- id: name` or `- id: "name"`, at the start of a rule.
fn rule_id(line: &str) -> Option<String> {
    let id = line.trim_start().strip_prefix("- id:")?.trim();
    let id = id.trim_matches(['"', '\'']);
    (!id.is_empty()).then(|| id.to_owned())
}
````

Change `crates/mkrew-daemon/src/security.rs`:

````diff
--- a/crates/mkrew-daemon/src/security.rs
+++ b/crates/mkrew-daemon/src/security.rs
@@ -3,2 +3,3 @@
 pub mod install;
 pub mod process;
+pub mod rules;
````

- [ ] **Step 5: Run the tests**

```bash
cargo fmt --all
cargo test -p mkrew-daemon --lib security
cargo clippy -p mkrew-daemon --all-targets -- -D warnings
```

Expected: 13 passed, clippy exit 0.

- [ ] **Step 6: Commit**

```bash
git add \
  crates/mkrew-daemon/security-rules/third-party \
  crates/mkrew-daemon/src/security.rs \
  crates/mkrew-daemon/src/security/rules.rs \
  Cargo.lock
git commit -m "feat(daemon): free security rules with their licenses"
```

### Task 5: Scan a workspace

The three scanners over one folder, every repo of a workspace, the comparison with the merge base, and what is fixed.

**Files:**
- Modify: `crates/mkrew-daemon/src/git.rs`
- Modify: `crates/mkrew-daemon/src/git_view.rs`
- Modify: `crates/mkrew-daemon/src/security.rs`
- Create: `crates/mkrew-daemon/src/security/scan.rs`
- Create: `crates/mkrew-daemon/src/security/scan/tests.rs`
- Create: `crates/mkrew-daemon/src/security/workspace.rs`
- Modify: `crates/mkrew-daemon/src/undo.rs`

**Interfaces:**
- Consumes: Tasks 1 to 4.
- Produces: `security::scan::{Tools, scan, Report, Part}`; `security::workspace::{Job, BaseCache, Outcome, run, fixed}`; `GitBackend::{base_worktree_add, base_worktree_remove}`.

- [ ] **Step 1: Write the failing tests**

Create `crates/mkrew-daemon/src/security/scan/tests.rs`:

````rust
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
````

- [ ] **Step 2: Run them**

Declare the new modules first (the module lines are in the next step).
Run: `cargo test -p mkrew-daemon --lib security`
Expected: it does not compile, because the types and functions are missing.

- [ ] **Step 3: Write it**

Create `crates/mkrew-daemon/src/security/scan.rs`:

````rust
//! One folder, three scanners (spec 8.2, 8.3).

use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

use mkrew_core::security::osv::{self, Dependency};
use mkrew_core::security::parse::{self, SecretMatch, SourceReport};
use mkrew_protocol::security::ScannerState;
use tokio::sync::watch;
use ulid::Ulid;

use super::process::{self, End, Limits};

const LIMITS: Limits = Limits {
    time: Duration::from_secs(10 * 60),
    output: 64 * 1024 * 1024,
};
/// One bundled file made a scan take minutes (spec 8.6).
const MAX_SOURCE_BYTES: &str = "300000";
/// Seconds for one rule on one file.
const RULE_TIMEOUT: &str = "30";
/// Opengrep skips these by itself. Named as a target, a folder is scanned.
const SKIPPED: [&str; 4] = ["test", "tests", "build", "dist"];
/// Code of others: never named as a target.
const FOREIGN: [&str; 5] = ["node_modules", "vendor", ".venv", "venv", "site-packages"];
/// Windows takes 32 767 characters for a whole command line.
const MAX_TARGET_CHARS: usize = 20_000;

/// Programs and rules; `None` = that scanner is not installed.
#[derive(Debug, Clone, Default)]
pub struct Tools {
    pub opengrep: Option<PathBuf>,
    pub osv_scanner: Option<PathBuf>,
    pub gitleaks: Option<PathBuf>,
    pub rules: Vec<PathBuf>,
    /// OSV-Scanner uses its local database.
    pub osv_offline: bool,
}

/// What one scanner made of the folder. Paths are relative to it, with `/`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part<T> {
    pub state: ScannerState,
    /// Mkrew's own words.
    pub note: String,
    pub unread: Vec<String>,
    pub found: T,
}

impl<T: Default> Part<T> {
    fn failed(note: impl Into<String>) -> Self {
        Self {
            state: ScannerState::Failed,
            note: note.into(),
            unread: Vec::new(),
            found: T::default(),
        }
    }

    /// The part of a scanner that did not come to its own end; `Err` holds what it left.
    fn ended(end: io::Result<End>) -> Result<Exited, Self> {
        match end {
            Ok(End::Exited {
                code,
                stdout,
                stderr,
            }) => Ok(Exited {
                code,
                stdout,
                stderr,
            }),
            Ok(End::TimedOut) => Err(Self::failed("It took longer than 10 minutes.")),
            Ok(End::TooMuchOutput) => Err(Self::failed("It wrote more than 64 MB.")),
            Ok(End::Canceled) => Err(Self {
                state: ScannerState::Canceled,
                ..Self::failed("")
            }),
            Err(e) => Err(Self::failed(format!(
                "It could not be started: {}.",
                e.kind()
            ))),
        }
    }
}

struct Exited {
    code: Option<i32>,
    stdout: Vec<u8>,
    stderr: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Dependencies {
    pub found: Vec<Dependency>,
    pub lockfiles: Vec<String>,
}

#[derive(Debug)]
pub struct Report {
    pub source: Part<SourceReport>,
    pub dependencies: Part<Dependencies>,
    pub secrets: Part<Vec<SecretMatch>>,
}

/// Scans `dir`, an absolute path. `files` are its files that Git does not ignore, relative to it;
/// `work` is an empty folder outside of it for configs and reports.
pub async fn scan(
    tools: &Tools,
    dir: &Path,
    files: &[String],
    work: &Path,
    cancel: watch::Receiver<bool>,
) -> io::Result<Report> {
    // Mkrew's own configs: the ones in the repo must not hide anything.
    let gitleaks_config = work.join("gitleaks.toml");
    std::fs::write(&gitleaks_config, "[extend]\nuseDefault = true\n")?;
    let osv_config = work.join("osv-scanner.toml");
    std::fs::write(&osv_config, "")?;
    let (secrets, packages) = (work.join("secrets.sarif"), work.join("packages.json"));

    let source = async {
        let Some(program) = &tools.opengrep else {
            return Part::failed(NOT_INSTALLED);
        };
        let (extra, complete) = skipped_folders(files);
        let command = opengrep(program, &tools.rules, dir, &extra, work);
        let mut part = read_opengrep(process::run(command, LIMITS, cancel.clone()).await, dir);
        if !complete && part.state == ScannerState::Done {
            part.state = ScannerState::Partial;
            part.note = "Too many test and build folders to name them all.".into();
        }
        part
    };
    let dependencies = async {
        let Some(program) = &tools.osv_scanner else {
            return Part::failed(NOT_INSTALLED);
        };
        let command = osv_scanner(
            program,
            &osv_config,
            dir,
            &packages,
            tools.osv_offline,
            work,
        );
        read_osv(
            process::run(command, LIMITS, cancel.clone()).await,
            &packages,
            dir,
        )
    };
    let found_secrets = async {
        let Some(program) = &tools.gitleaks else {
            return Part::failed(NOT_INSTALLED);
        };
        let command = gitleaks(program, &gitleaks_config, dir, &secrets, work);
        read_gitleaks(
            process::run(command, LIMITS, cancel.clone()).await,
            &secrets,
            dir,
        )
    };
    let (source, dependencies, secrets) = tokio::join!(source, dependencies, found_secrets);
    Ok(Report {
        source,
        dependencies,
        secrets,
    })
}

const NOT_INSTALLED: &str = "It is not installed.";
const UNREADABLE: &str = "Its report could not be read.";

/// The outermost folders of `files` that Opengrep would skip, and whether all fit into a command.
fn skipped_folders(files: &[String]) -> (Vec<String>, bool) {
    let mut folders = BTreeSet::new();
    for file in files {
        let mut end = 0;
        for part in file.split('/') {
            let start = end;
            end += part.len() + 1;
            if FOREIGN.contains(&part) {
                break;
            }
            // `end > file.len()`: the file itself.
            if SKIPPED.contains(&part) && end <= file.len() {
                folders.insert(&file[..start + part.len()]);
                break;
            }
        }
    }
    let mut chars = 0;
    let all = folders.len();
    let named: Vec<String> = (folders.into_iter())
        .take_while(|f| {
            chars += f.len() + 1;
            chars < MAX_TARGET_CHARS
        })
        .map(str::to_owned)
        .collect();
    let complete = named.len() == all;
    (named, complete)
}

fn command(program: &Path, work: &Path) -> Command {
    let mut command = Command::new(program);
    // Not the repo: a scanner must not pick up a config from its working folder.
    command.current_dir(work);
    command
}

fn opengrep(
    program: &Path,
    rules: &[PathBuf],
    dir: &Path,
    extra: &[String],
    work: &Path,
) -> Command {
    let mut command = command(program, work);
    // Text in the output is UTF-8, whatever the code page of Windows is.
    command.env("PYTHONUTF8", "1");
    command.args(["scan", "--json", "--quiet", "--disable-nosem"]);
    command.args(["--no-rewrite-rule-ids", "--dataflow-traces"]);
    command.args(["--max-target-bytes", MAX_SOURCE_BYTES]);
    command.args(["--timeout", RULE_TIMEOUT, "--timeout-threshold", "0"]);
    // A name no repo can hold, so its `.semgrepignore` has no effect.
    command.arg("--semgrepignore-filename");
    command.arg(format!(".mkrew-{}", Ulid::new()));
    for folder in rules {
        command.arg("--config").arg(folder);
    }
    command.arg(dir);
    // Relative to the scanned folder: the working folder is another one.
    command.args(extra.iter().map(|f| dir.join(f)));
    command
}

fn osv_scanner(
    program: &Path,
    config: &Path,
    dir: &Path,
    report: &Path,
    offline: bool,
    work: &Path,
) -> Command {
    let mut command = command(program, work);
    command.args(["scan", "source", "-r", "--no-ignore", "--format", "json"]);
    command.arg("--output-file").arg(report);
    let mut flag = OsStr::new("--config=").to_owned();
    flag.push(config);
    command.arg(flag);
    if offline {
        command.arg("--offline");
    }
    command.arg(dir);
    command
}

fn gitleaks(program: &Path, config: &Path, dir: &Path, report: &Path, work: &Path) -> Command {
    let mut command = command(program, work);
    // These would replace Mkrew's config.
    command.env_remove("GITLEAKS_CONFIG");
    command.env_remove("GITLEAKS_CONFIG_TOML");
    command.arg("dir").arg(dir);
    command.args(["--report-format", "sarif", "--report-path"]);
    command.arg(report);
    command.arg("--config").arg(config);
    command.args(["--redact=100", "--exit-code", "0"]);
    command.args(["--ignore-gitleaks-allow", "--no-banner"]);
    command
}

/// `raw`, as a scanner wrote it, relative to `dir`; `None` = outside of it.
fn inside(dir: &Path, raw: &str) -> Option<String> {
    let slashes = |text: &str| text.replace('\\', "/");
    // Backslashes are plain letters in a file name on the other systems.
    let (dir, raw) = if cfg!(windows) {
        (slashes(&dir.to_string_lossy()), slashes(raw))
    } else {
        (dir.to_string_lossy().into_owned(), raw.to_owned())
    };
    let dir = dir.trim_end_matches('/');
    let head = raw.get(..dir.len())?;
    let same = if cfg!(windows) {
        head.eq_ignore_ascii_case(dir)
    } else {
        head == dir
    };
    let rest = raw[dir.len()..].strip_prefix('/').filter(|_| same)?;
    let plain = !rest.is_empty() && rest.split('/').all(|p| !matches!(p, "" | "." | ".."));
    plain.then(|| rest.to_owned())
}

/// Paths outside the folder are dropped and counted in the log, never named there.
fn all_inside(dir: &Path, raw: Vec<String>) -> Vec<String> {
    let before = raw.len();
    let kept: Vec<String> = raw.iter().filter_map(|p| inside(dir, p)).collect();
    if kept.len() < before {
        tracing::warn!(
            "{} scanner paths outside the folder dropped",
            before - kept.len()
        );
    }
    kept
}

fn read_opengrep(end: io::Result<End>, dir: &Path) -> Part<SourceReport> {
    let exited = match Part::ended(end) {
        Ok(exited) => exited,
        Err(part) => return part,
    };
    if exited.code != Some(0) {
        return Part::failed(exit_note(exited.code));
    }
    let Ok(mut found) = parse::opengrep(&exited.stdout) else {
        return Part::failed(UNREADABLE);
    };
    found.matches.retain_mut(|m| {
        m.flow.retain_mut(|step| replace(dir, &mut step.path));
        replace(dir, &mut m.place.path)
    });
    found.scanned = all_inside(dir, std::mem::take(&mut found.scanned));
    let unread = all_inside(dir, std::mem::take(&mut found.unread));
    let partial = !unread.is_empty() || found.other_errors > 0;
    Part {
        state: if partial {
            ScannerState::Partial
        } else {
            ScannerState::Done
        },
        note: match found.other_errors {
            0 => String::new(),
            n => format!("{n} problems without a file, for example a rule that does not parse."),
        },
        unread,
        found,
    }
}

fn replace(dir: &Path, path: &mut String) -> bool {
    match inside(dir, path) {
        Some(relative) => {
            *path = relative;
            true
        }
        None => false,
    }
}

fn read_osv(end: io::Result<End>, report: &Path, dir: &Path) -> Part<Dependencies> {
    let exited = match Part::ended(end) {
        Ok(exited) => exited,
        Err(part) => return part,
    };
    let seen = osv::lockfiles(&exited.stderr);
    let unread = all_inside(dir, seen.unread);
    // The exit code first: without network the report is there and empty.
    let found = match exited.code {
        Some(0 | 1) => match std::fs::read(report).map(|json| osv::read(&json)) {
            Ok(Ok(found)) => found,
            _ => return Part::failed(UNREADABLE),
        },
        // No package was read.
        Some(128) => Vec::new(),
        code => return Part::failed(exit_note(code)),
    };
    let mut found = Dependencies {
        found,
        lockfiles: all_inside(dir, seen.read),
    };
    found.found.retain_mut(|d| replace(dir, &mut d.lockfile));
    let state = if !unread.is_empty() {
        ScannerState::Partial
    } else if exited.code == Some(128) {
        ScannerState::NothingToCheck
    } else {
        ScannerState::Done
    };
    Part {
        state,
        note: String::new(),
        unread,
        found,
    }
}

fn read_gitleaks(end: io::Result<End>, report: &Path, dir: &Path) -> Part<Vec<SecretMatch>> {
    let exited = match Part::ended(end) {
        Ok(exited) => exited,
        Err(part) => return part,
    };
    if exited.code != Some(0) {
        return Part::failed(exit_note(exited.code));
    }
    match std::fs::read(report).map(|json| parse::gitleaks(&json)) {
        Ok(Ok(mut found)) => {
            found.retain_mut(|m| replace(dir, &mut m.place.path));
            Part {
                state: ScannerState::Done,
                note: String::new(),
                unread: Vec::new(),
                found,
            }
        }
        _ => Part::failed(UNREADABLE),
    }
}

/// Stderr is not quoted: it can hold paths and source text.
fn exit_note(code: Option<i32>) -> String {
    match code {
        Some(127) => "It ended with code 127. Without network it cannot look up packages.".into(),
        Some(code) => format!("It ended with code {code}."),
        None => "It was ended by the system.".into(),
    }
}

#[cfg(test)]
mod tests;
````

Create `crates/mkrew-daemon/src/security/workspace.rs`:

````rust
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
    Advisory, Detail, Finding, Impact, Place, Scanner, ScannerRun, ScannerState,
};
use mkrew_store::SeenFinding;
use tokio::sync::watch;
use ulid::Ulid;

use super::rules::Rules;
use super::scan::{self, Part, Report, Tools};
use crate::git::GitBackend;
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
        if let Err(e) = self.git.base_worktree_remove(&self.repo, &self.path) {
            tracing::warn!("base checkout not removed: {e}");
            let _ = std::fs::remove_dir_all(&self.path);
            let _ = self.git.worktree_prune(&self.repo);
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
    let (git, dir) = (Arc::clone(&job.git), job.dir.clone());
    let (repos, children) = blocking(move || {
        // Gitleaks calls a missing folder clean.
        if !dir.is_dir() {
            let message = format!("{} is missing", dir.display());
            return Err(io::Error::new(io::ErrorKind::NotFound, message));
        }
        let children = files::child_repos(&dir);
        let mut repos = children.clone();
        if repos.is_empty() || matches!(git.repo(&dir), Ok(Some(_))) {
            repos.insert(0, String::new());
        }
        Ok((repos, children))
    })
    .await?;
    let mut outcome = Outcome {
        scanners: [Scanner::Opengrep, Scanner::OsvScanner, Scanner::Gitleaks]
            .map(|scanner| ScannerRun {
                scanner,
                state: ScannerState::NothingToCheck,
                note: String::new(),
                unread: Vec::new(),
            })
            .into(),
        seen: Vec::new(),
        base_note: None,
        repos: Vec::new(),
    };
    for repo in repos {
        let others = if repo.is_empty() {
            children.as_slice()
        } else {
            &[]
        };
        scan_repo(&job, &repo, others, &*cache, &cancel, &mut outcome).await?;
        if *cancel.borrow() {
            break;
        }
    }
    Ok(outcome)
}

/// The findings of `open` (with their fingerprints) that `outcome` proves gone.
pub fn fixed(dir: &Path, open: &[(String, Finding)], outcome: &Outcome) -> Vec<Ulid> {
    let seen: HashSet<&str> = outcome
        .seen
        .iter()
        .map(|s| s.fingerprint.as_str())
        .collect();
    let gone = open.iter().filter(|(fingerprint, f)| {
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
            && is_fixed(rules, path, dir.join(path).exists(), coverage)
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
    let dir = if repo.is_empty() {
        job.dir.clone()
    } else {
        job.dir.join(repo)
    };
    let prefix = if repo.is_empty() {
        String::new()
    } else {
        format!("{repo}/")
    };
    let before = listed(job, &dir).await?;
    let names: Vec<String> = before.keys().cloned().collect();
    let work = WorkFolder::new(&job.work)?;
    let mut report = scan::scan(&job.tools, &dir, &names, &work.0, cancel.clone()).await?;
    let tree_changed = listed(job, &dir).await? != before;
    drop_foreign(job, &dir, others, &mut report).await?;

    let mut covered = coverage(&job.rules, &report, names, &prefix, tree_changed);
    covered.prefix.clone_from(&prefix);
    for (run, (state, note, unread)) in outcome.scanners.iter_mut().zip(states(&report)) {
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
            Ok(base) => mark_new(&mut seen, &base),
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

fn states(r: &Report) -> [State<'_>; 3] {
    fn of<T>(p: &Part<T>) -> State<'_> {
        (p.state, &p.note, &p.unread)
    }
    [of(&r.source), of(&r.dependencies), of(&r.secrets)]
}

/// The files Git does not ignore (all files that are not hidden or ignored without Git), with what
/// changes when somebody writes one.
async fn listed(
    job: &Arc<Job>,
    dir: &Path,
) -> io::Result<HashMap<String, Option<(SystemTime, u64)>>> {
    let (git, dir) = (Arc::clone(&job.git), dir.to_owned());
    blocking(move || {
        let names = if git.repo(&dir)?.is_some() {
            let mut names = git.tracked_files(&dir)?;
            names.extend(git.untracked_files(&dir)?);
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
    paths.sort();
    paths.dedup();
    let (git, dir) = (Arc::clone(&job.git), dir.to_owned());
    let ignored: HashSet<String> = blocking(move || {
        Ok(match git.repo(&dir)? {
            Some(_) => git.ignored(&dir, &paths)?.into_iter().collect(),
            None => HashSet::new(),
        })
    })
    .await?;
    let keep = |path: &str| {
        let top = path.split('/').next().unwrap_or(path);
        !ignored.contains(path) && !others.iter().any(|o| o == top)
    };
    (report.source.found.matches).retain(|m| keep(&m.place.path));
    report.secrets.found.retain(|m| keep(&m.place.path));
    let dependencies = &mut report.dependencies;
    dependencies.found.found.retain(|d| keep(&d.lockfile));
    dependencies.found.lockfiles.retain(|p| keep(p));
    dependencies.unread.retain(|p| keep(p));
    // A broken lockfile in an ignored folder does not make the scan incomplete.
    if dependencies.state == ScannerState::Partial && dependencies.unread.is_empty() {
        dependencies.state = ScannerState::Done;
    }
    Ok(())
}

fn coverage(
    rules: &Rules,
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
            rules: Some(rules.ids.clone()),
            ..of(r.source.state, &r.source.found.scanned, &r.source.unread)
        },
        dependencies: of(
            r.dependencies.state,
            &r.dependencies.found.lockfiles,
            &r.dependencies.unread,
        ),
        // Gitleaks does not name the files it read.
        secrets: of(r.secrets.state, &names, &r.secrets.unread),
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
    },
}

fn mark_new(seen: &mut [SeenFinding], base: &Base) {
    for s in seen {
        s.new_in_branch = Some(match (base, &s.detail) {
            (Base::Same, _) => false,
            // The branch is at fault for an advisory its version brings, also in an old package.
            (Base::Known { dependencies, .. }, Detail::Dependency { advisories, .. }) => {
                let known = dependencies.get(&s.fingerprint);
                advisories
                    .iter()
                    .any(|a| known.is_none_or(|k| !k.contains(&a.id)))
            }
            (Base::Known { fingerprints, .. }, _) => !fingerprints.contains(&s.fingerprint),
        });
    }
}

/// `Err`: why there is nothing to compare with, for the user.
async fn base(
    job: &Arc<Job>,
    repo: &str,
    dir: &Path,
    prefix: &str,
    cache: &dyn BaseCache,
    cancel: &watch::Receiver<bool>,
) -> Result<Base, String> {
    let name = if repo.is_empty() {
        String::new()
    } else {
        format!("{repo}: ")
    };
    let failed = |e: io::Error| {
        tracing::warn!("base scan failed: {e}");
        format!("{name}The base could not be scanned.")
    };
    let (git, at, configured) = (Arc::clone(&job.git), dir.to_owned(), job.base_ref.clone());
    let found = blocking(move || {
        let Some(head) = (match git.repo(&at)? {
            Some(_) => git.head(&at)?,
            None => return Ok(Err("This folder is not in a Git repository.")),
        }) else {
            return Ok(Err("There is no commit yet."));
        };
        let Some((_, base)) = git_view::resolve_base(&*git, &at, configured.as_deref())? else {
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
        Ok((_, true)) => return Ok(Base::Same),
        Ok((commit, false)) => commit,
    };

    let work = WorkFolder::new(&job.work).map_err(failed)?;
    let (git, at) = (Arc::clone(&job.git), dir.to_owned());
    let (tree, hooks) = (work.0.join("base"), work.0.join("no-hooks"));
    let on = commit.clone();
    let (checkout, folder) = blocking(move || {
        std::fs::create_dir_all(&hooks)?;
        git.base_worktree_add(&at, &tree, &on, &hooks)?;
        let checkout = Checkout {
            git: Arc::clone(&git),
            repo: at.clone(),
            path: tree.clone(),
        };
        let folder = worktree::project_dir(&*git, &at, &tree)?.unwrap_or(tree);
        Ok((checkout, folder))
    })
    .await
    .map_err(failed)?;

    let key = format!("{repo}|{commit}|{}|{}", job.versions, job.rules.hash);
    let known = cache.get(&key);
    let mut tools = job.tools.clone();
    if known.is_some() {
        // Packages are always looked up again: an advisory may be newer than the last look.
        (tools.opengrep, tools.gitleaks) = (None, None);
    }
    let result = async {
        // The branch may have added the folder.
        if !folder.is_dir() {
            return Ok(Vec::new());
        }
        let names: Vec<String> = listed(job, &folder).await?.into_keys().collect();
        let mut report = scan::scan(&tools, &folder, &names, &work.0, cancel.clone()).await?;
        drop_foreign(job, &folder, &[], &mut report).await?;
        let bad = |s| matches!(s, ScannerState::Failed | ScannerState::Canceled);
        let source = known.is_none() && (bad(report.source.state) || bad(report.secrets.state));
        if source || bad(report.dependencies.state) {
            return Err(io::Error::other("a scanner did not finish"));
        }
        findings(&folder, prefix, report).await
    }
    .await;
    // Git runs here, so not on this thread; before the work folder goes.
    let _ = tokio::task::spawn_blocking(move || drop(checkout)).await;
    let (mut fingerprints, mut dependencies) = (Vec::new(), HashMap::new());
    for s in result.map_err(failed)? {
        match s.detail {
            Detail::Dependency { advisories, .. } => {
                let ids = advisories.into_iter().map(|a| a.id).collect();
                dependencies.insert(s.fingerprint, ids);
            }
            _ => fingerprints.push(s.fingerprint),
        }
    }
    let fingerprints = known.unwrap_or_else(|| {
        cache.put(&key, &fingerprints);
        fingerprints
    });
    Ok(Base::Known {
        fingerprints: fingerprints.into_iter().collect(),
        dependencies,
    })
}
````

Change `crates/mkrew-daemon/src/git.rs`:

````diff
--- a/crates/mkrew-daemon/src/git.rs
+++ b/crates/mkrew-daemon/src/git.rs
@@ -157,4 +157,17 @@ pub trait GitBackend: Send + Sync {
     fn worktree_prune(&self, dir: &Path) -> io::Result<()>;
 
+    /// Checks out `commit` at `path` without a branch and without running a hook of the repo.
+    /// `no_hooks` is an empty folder.
+    fn base_worktree_add(
+        &self,
+        dir: &Path,
+        path: &Path,
+        commit: &str,
+        no_hooks: &Path,
+    ) -> io::Result<()>;
+
+    /// Removes a worktree of [`GitBackend::base_worktree_add`], whatever is in it.
+    fn base_worktree_remove(&self, dir: &Path, path: &Path) -> io::Result<()>;
+
     /// `git branch -d <branch>` (never `-D`); `false` when git keeps it (not merged). A branch
     /// that no longer exists counts as deleted.
@@ -752,4 +765,29 @@ impl GitBackend for GitCli {
     }
 
+    fn base_worktree_add(
+        &self,
+        dir: &Path,
+        path: &Path,
+        commit: &str,
+        no_hooks: &Path,
+    ) -> io::Result<()> {
+        let mut hooks = std::ffi::OsString::from("core.hooksPath=");
+        hooks.push(no_hooks);
+        let mut command = git(dir);
+        command
+            .arg("-c")
+            .arg(hooks)
+            .args(["worktree", "add", "--quiet", "--detach"])
+            .arg(path)
+            .arg(commit);
+        run(command).map(drop)
+    }
+
+    fn base_worktree_remove(&self, dir: &Path, path: &Path) -> io::Result<()> {
+        let mut command = git(dir);
+        command.args(["worktree", "remove", "--force"]).arg(path);
+        run(command).map(drop)
+    }
+
     fn worktree_prune(&self, dir: &Path) -> io::Result<()> {
         let mut command = git(dir);
````

Change `crates/mkrew-daemon/src/git_view.rs`:

````diff
--- a/crates/mkrew-daemon/src/git_view.rs
+++ b/crates/mkrew-daemon/src/git_view.rs
@@ -534,5 +534,5 @@ fn since_target(git: &dyn GitBackend, dir: &Path, name: &str) -> Result<Target,
 
 /// The configured base (if it names a commit) or the auto-detected one: name and commit.
-fn resolve_base(
+pub(crate) fn resolve_base(
     git: &dyn GitBackend,
     dir: &Path,
````

Change `crates/mkrew-daemon/src/security.rs`:

````diff
--- a/crates/mkrew-daemon/src/security.rs
+++ b/crates/mkrew-daemon/src/security.rs
@@ -4,2 +4,4 @@ pub mod install;
 pub mod process;
 pub mod rules;
+pub mod scan;
+pub mod workspace;
````

Change `crates/mkrew-daemon/src/undo.rs`:

````diff
--- a/crates/mkrew-daemon/src/undo.rs
+++ b/crates/mkrew-daemon/src/undo.rs
@@ -357,4 +357,10 @@ mod tests {
             unreachable!()
         }
+        fn base_worktree_add(&self, _: &Path, _: &Path, _: &str, _: &Path) -> io::Result<()> {
+            unreachable!()
+        }
+        fn base_worktree_remove(&self, _: &Path, _: &Path) -> io::Result<()> {
+            unreachable!()
+        }
         fn delete_branch(&self, _: &Path, _: &str) -> io::Result<bool> {
             unreachable!()
````

- [ ] **Step 4: Run the tests**

```bash
cargo fmt --all
cargo test -p mkrew-daemon --lib security
cargo clippy -p mkrew-daemon --all-targets -- -D warnings
```

Expected: 19 passed, clippy exit 0.

- [ ] **Step 5: Commit**

```bash
git add \
  crates/mkrew-daemon/src/git.rs \
  crates/mkrew-daemon/src/git_view.rs \
  crates/mkrew-daemon/src/security.rs \
  crates/mkrew-daemon/src/security/scan.rs \
  crates/mkrew-daemon/src/security/scan/tests.rs \
  crates/mkrew-daemon/src/security/workspace.rs \
  crates/mkrew-daemon/src/undo.rs \
  Cargo.lock
git commit -m "feat(daemon): scan a workspace and compare it with its base"
```

### Task 6: Requests, queue, settings and `mk security`

The daemon offers it, the command line uses it, the phone page does not get it.

**Files:**
- Modify: `crates/mkrew-cli/src/main.rs`
- Create: `crates/mkrew-cli/src/security.rs`
- Modify: `crates/mkrew-cli/src/web/relay.rs`
- Modify: `crates/mkrew-core/src/lib.rs`
- Modify: `crates/mkrew-core/src/paths.rs`
- Modify: `crates/mkrew-core/src/settings.rs`
- Modify: `crates/mkrew-core/src/settings_fields.rs`
- Modify: `crates/mkrew-daemon/src/lib.rs`
- Modify: `crates/mkrew-daemon/src/security.rs`
- Create: `crates/mkrew-daemon/src/security/hub.rs`
- Modify: `crates/mkrew-daemon/src/server.rs`
- Create: `crates/mkrew-daemon/src/server/security.rs`
- Modify: `crates/mkrew-daemon/tests/daemon/main.rs`
- Create: `crates/mkrew-daemon/tests/daemon/security.rs`
- Modify: `crates/mkrew-fakeagent/src/main.rs`
- Create: `crates/mkrew-fakeagent/src/scanner.rs`
- Modify: `crates/mkrew-protocol/src/lib.rs`
- Modify: `crates/mkrew-protocol/src/message.rs`
- Modify: `crates/mkrew-protocol/src/security.rs`
- Create: `crates/mkrew-protocol/src/security/tests.rs`
- Modify: `crates/mkrew-ui/src/redraw.rs`
- Modify: `crates/mkrew-ui/src/sidebar.rs`

**Interfaces:**
- Consumes: Tasks 1 to 5.
- Produces: `Request::Security*`, `Event::SecurityChanged`, `Settings::security`, `security::hub::Security`, `mk security`.

- [ ] **Step 1: Write the failing tests**

The end of `crates/mkrew-cli/src/security.rs`:

````rust
#[cfg(test)]
mod tests {
    use super::*;

    fn list(state: ScannerState) -> SecurityList {
        let run = ScannerRun {
            scanner: Scanner::Opengrep,
            state,
            note: String::new(),
            unread: vec!["api/a.py".into()],
        };
        SecurityList {
            active: None,
            last: Some(Scan {
                id: Ulid::new(),
                project_id: Ulid::new(),
                task_id: None,
                started_at: 0,
                ended_at: Some(1),
                scanners: vec![run],
                base_note: None,
            }),
            findings: Vec::new(),
        }
    }

    /// "no findings" is a promise; a scan that missed something must not make it.
    #[test]
    fn only_a_complete_scan_says_no_findings() {
        assert_eq!(report(&list(ScannerState::Done), false), "no findings\n");
        let partial = report(&list(ScannerState::Partial), false);
        assert!(partial.contains("not read: api/a.py"), "{partial}");
        assert!(!partial.contains("no findings"), "{partial}");
        assert!(!report(&list(ScannerState::Failed), false).contains("no findings"));
        assert!(report(&SecurityList::default(), false).contains("not scanned yet"));
    }
}
````

Create `crates/mkrew-daemon/tests/daemon/security.rs`:

````rust
//! Security scans through the daemon, with the fake scanners of `mkrew-fakeagent` (ADR 0135).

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
    assert_eq!(bench.calls("opengrep"), 3);
    assert_eq!(bench.calls("osv-scanner"), 4);
    // A new advisory for a package of the base is not the branch's fault.
    assert_eq!(at(&second, "package-lock.json").new_in_branch, Some(false));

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
````

Create `crates/mkrew-protocol/src/security/tests.rs`:

````rust
use serde_json::json;

use super::*;
use crate::{Event, Message, Request};

#[test]
fn requests_have_their_names_and_stay_off_the_phone_page() {
    let id = Ulid::from_parts(1_700_000_000_000, 7);
    let target = SecurityTarget {
        project_id: id,
        task_id: None,
    };
    let ignore = FindingIgnoreParams {
        id,
        reason: "dev only".into(),
    };
    for (request, method) in [
        (Request::SecurityStatus, "security.status"),
        (Request::SecurityInstall, "security.install"),
        (Request::SecurityScan(target), "security.scan"),
        (Request::SecurityCancel(target), "security.cancel"),
        (Request::SecurityList(target), "security.list"),
        (Request::SecurityGet(FindingRef { id }), "security.get"),
        (Request::SecurityIgnore(ignore), "security.ignore"),
        (
            Request::SecurityReopen(FindingRef { id }),
            "security.reopen",
        ),
    ] {
        assert!(request.is_security(), "{method}");
        let message = Message::Request { id: 1, request };
        let value = serde_json::to_value(&message).unwrap();
        assert_eq!(value["method"], method);
        assert_eq!(serde_json::from_value::<Message>(value).unwrap(), message);
    }
    assert!(!Request::DaemonStatus.is_security());
    let event = Event::SecurityChanged(SecurityChangedEvent {
        project_id: Some(id),
    });
    let value = serde_json::to_value(Message::Event(event)).unwrap();
    assert_eq!(value["event"], "security.changed");
}

#[test]
fn a_finding_says_its_kind_in_the_detail() {
    let detail = Detail::Secret { rule: "aws".into() };
    let value = serde_json::to_value(&detail).unwrap();
    assert_eq!(value, json!({"kind": "secret", "rule": "aws"}));
}
````

- [ ] **Step 2: Run them**

Declare the new modules first (the module lines are in the next step).
Run: `cargo test -p mkrew-daemon --test daemon security`
Expected: it does not compile, because the types and functions are missing.

- [ ] **Step 3: Write it**

Create `crates/mkrew-cli/src/security.rs` (the tests of the first step follow at its end):

````rust
//! `mk security …` (SPEC §9, §20P, ADR 0135).

use std::io::Write as _;
use std::time::Duration;

use anyhow::bail;
use mkrew_protocol::Request;
use mkrew_protocol::security::*;
use ulid::Ulid;

use crate::client::Client;
use crate::session::current_project;

const POLL: Duration = Duration::from_millis(500);

/// Which findings: a workspace, or the worktree of one of its tasks.
#[derive(clap::Args, Debug, Clone)]
pub struct Where {
    /// Workspace id, name or folder; default = this session's, else the current folder's.
    project: Option<String>,
    /// The worktree of this task.
    #[arg(long)]
    task: Option<Ulid>,
}

#[derive(clap::Subcommand, Debug)]
pub enum SecurityCommand {
    /// Show the scanners and what Mkrew would download.
    Status {
        #[arg(long)]
        json: bool,
    },
    /// Download the scanners that are missing.
    Install,
    /// Scan code, packages and secrets; prints the findings when it ends.
    Scan {
        #[command(flatten)]
        at: Where,
        /// Only start it.
        #[arg(long)]
        no_wait: bool,
    },
    /// Stop a scan.
    Cancel {
        #[command(flatten)]
        at: Where,
    },
    /// List the open findings of the last scan.
    List {
        #[command(flatten)]
        at: Where,
        /// Fixed and ignored ones, too.
        #[arg(long)]
        all: bool,
        #[arg(long)]
        json: bool,
    },
    /// Show one finding as JSON.
    Show { id: Ulid },
    /// Ignore a finding.
    Ignore {
        id: Ulid,
        #[arg(long)]
        reason: String,
    },
    /// Open an ignored or fixed finding again.
    Reopen { id: Ulid },
}

pub fn run(client: &mut Client, command: SecurityCommand) -> anyhow::Result<()> {
    match command {
        SecurityCommand::Status { json } => {
            let status: SecurityStatus = client.call(Request::SecurityStatus)?;
            if json {
                println!("{}", serde_json::to_string_pretty(&status)?);
            } else {
                status
                    .scanners
                    .iter()
                    .for_each(|s| println!("{}", scanner_line(s)));
            }
            Ok(())
        }
        SecurityCommand::Install => install(client),
        SecurityCommand::Scan { at, no_wait } => {
            let target = target(client, at)?;
            let _: Scan = client.call(Request::SecurityScan(target))?;
            if no_wait {
                return Ok(());
            }
            loop {
                let list: SecurityList = client.call(Request::SecurityList(target))?;
                if list.active.is_none() {
                    print!("{}", report(&list, false));
                    return Ok(());
                }
                std::thread::sleep(POLL);
            }
        }
        SecurityCommand::Cancel { at } => {
            let target = target(client, at)?;
            client.call(Request::SecurityCancel(target))
        }
        SecurityCommand::List { at, all, json } => {
            let target = target(client, at)?;
            let list: SecurityList = client.call(Request::SecurityList(target))?;
            if json {
                println!("{}", serde_json::to_string_pretty(&list)?);
            } else {
                print!("{}", report(&list, all));
            }
            Ok(())
        }
        SecurityCommand::Show { id } => {
            let f: Finding = client.call(Request::SecurityGet(FindingRef { id }))?;
            println!("{}", serde_json::to_string_pretty(&f)?);
            Ok(())
        }
        SecurityCommand::Ignore { id, reason } => {
            let params = FindingIgnoreParams { id, reason };
            let _: Finding = client.call(Request::SecurityIgnore(params))?;
            Ok(())
        }
        SecurityCommand::Reopen { id } => {
            let _: Finding = client.call(Request::SecurityReopen(FindingRef { id }))?;
            Ok(())
        }
    }
}

fn target(client: &mut Client, at: Where) -> anyhow::Result<SecurityTarget> {
    Ok(SecurityTarget {
        project_id: current_project(client, at.project)?.id,
        task_id: at.task,
    })
}

fn install(client: &mut Client) -> anyhow::Result<()> {
    let () = client.call(Request::SecurityInstall)?;
    loop {
        let status: SecurityStatus = client.call(Request::SecurityStatus)?;
        let Some(now) = status.installing else {
            println!();
            if let Some(error) = status.install_error {
                bail!("{error}");
            }
            status
                .scanners
                .iter()
                .for_each(|s| println!("{}", scanner_line(s)));
            return Ok(());
        };
        let percent = now.done * 100 / now.total.max(1);
        print!("\r{:<12} {percent:>3}%", scanner_name(now.scanner));
        std::io::stdout().flush()?;
        std::thread::sleep(POLL);
    }
}

fn scanner_name(scanner: Scanner) -> &'static str {
    match scanner {
        Scanner::Opengrep => "Opengrep",
        Scanner::OsvScanner => "OSV-Scanner",
        Scanner::Gitleaks => "Gitleaks",
    }
}

fn scanner_line(s: &ScannerInfo) -> String {
    let what = match (&s.custom, &s.download) {
        (Some(path), _) => path.clone(),
        (None, Some(d)) => format!(
            "{}  {} MB  {}  {}",
            d.version,
            d.size / 1_000_000,
            d.license,
            d.url
        ),
        (None, None) => "not available on this system".into(),
    };
    let state = if s.installed { "installed" } else { "missing" };
    format!("{:<12} {state:<10} {what}", scanner_name(s.scanner))
}

/// What the scan could not check comes first: without it an empty list looks like clean code.
fn report(list: &SecurityList, all: bool) -> String {
    let mut out = String::new();
    let Some(scan) = &list.last else {
        return "not scanned yet; run `mk security scan`\n".into();
    };
    let mut complete = true;
    for s in &scan.scanners {
        let state = match s.state {
            ScannerState::Partial => "did not read everything",
            ScannerState::Failed => "failed",
            ScannerState::Canceled => "was stopped",
            ScannerState::Queued
            | ScannerState::Running
            | ScannerState::Done
            | ScannerState::NothingToCheck => continue,
        };
        complete = false;
        let name = scanner_name(s.scanner);
        out.push_str(&format!("! {name} {state}. {}\n", s.note));
        for path in &s.unread {
            out.push_str(&format!("!   not read: {path}\n"));
        }
    }
    if let Some(note) = &scan.base_note {
        out.push_str(&format!("! {note}\n"));
    }
    let shown = (list.findings.iter()).filter(|f| all || f.handling == Handling::Open);
    let mut rows: Vec<&Finding> = shown.collect();
    // New first, then the worst.
    rows.sort_by_key(|f| (f.new_in_branch != Some(true), std::cmp::Reverse(f.severity)));
    for f in &rows {
        out.push_str(&format!("{}\n", row(f)));
    }
    if rows.is_empty() && complete {
        out.push_str("no findings\n");
    } else if rows.is_empty() {
        out.push_str("nothing found in what was checked\n");
    }
    out
}

fn row(f: &Finding) -> String {
    let severity = match f.severity {
        Severity::Critical => "Critical",
        Severity::High => "High",
        Severity::Medium => "Medium",
        Severity::Low => "Low",
    };
    let impact = match f.impact.impact {
        Impact::NotAssessed => "not assessed",
        Impact::None => "none",
        Impact::Low => "low",
        Impact::Medium => "medium",
        Impact::High => "high",
    };
    let title = match &f.detail {
        Detail::Source { message, .. } => {
            let first = message.trim().lines().next().unwrap_or_default();
            first.chars().take(80).collect()
        }
        Detail::Secret { rule } => format!("Secret: {rule}"),
        Detail::Dependency {
            name,
            versions,
            target,
            ..
        } => {
            let to = target.as_deref().unwrap_or("no fix yet");
            format!("{name} {} -> {to}", versions.join(", "))
        }
    };
    let new = if f.new_in_branch == Some(true) {
        "new"
    } else {
        ""
    };
    let rated = if f.rated { "" } else { "  [not rated]" };
    let handling = match f.handling {
        Handling::Open => "",
        Handling::Fixed => "  [fixed]",
        Handling::Ignored => "  [ignored]",
    };
    format!(
        "{new:<4}{severity:<9} impact {impact:<13} {}:{}  {title}{rated}{handling}  {}",
        f.place.path, f.place.start_line, f.id
    )
}
````

Create `crates/mkrew-daemon/src/security/hub.rs`:

````rust
//! The scans that wait and run, the scanners' install, and saving what was found.

use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use mkrew_core::Paths;
use mkrew_protocol::security::{
    Download, InstallProgress, Scan, Scanner, ScannerInfo, ScannerRun, ScannerState,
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

const SCANNERS: [Scanner; 3] = [Scanner::Opengrep, Scanner::OsvScanner, Scanner::Gitleaks];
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
    stopping: bool,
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

fn runs(state: ScannerState, note: &str) -> Vec<ScannerRun> {
    let run = |scanner| ScannerRun {
        scanner,
        state,
        note: note.to_owned(),
        unread: Vec::new(),
    };
    SCANNERS.map(run).into()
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
        let scanners = SCANNERS.map(|scanner| ScannerInfo {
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
        let missing: Vec<Package> = (SCANNERS.into_iter())
            .filter(|s| self.custom(*s).is_none() && self.program(*s).is_none())
            .filter_map(own_package)
            .collect();
        {
            let mut state = lock(&self.state);
            let Some(first) = missing.first().filter(|_| state.installing.is_none()) else {
                return;
            };
            state.install_error = None;
            state.installing = Some(InstallProgress {
                scanner: first.scanner,
                done: 0,
                total: first.size,
            });
        }
        self.changed(None);
        let this = Arc::clone(self);
        tokio::task::spawn_blocking(move || {
            let done = missing.iter().try_for_each(|p| this.install_one(p));
            let mut state = lock(&this.state);
            state.installing = None;
            state.install_error = done.err().map(|e| e.to_string());
            drop(state);
            this.changed(None);
        });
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
            stop.store(state.stopping, Ordering::Relaxed);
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
    fn prepare(&self) -> Result<(Tools, Rules, String), String> {
        let missing = |s: &Scanner| self.custom(*s).is_some() || own_package(*s).is_some();
        let programs = SCANNERS.map(|s| self.program(s));
        if (SCANNERS.iter().zip(&programs)).any(|(s, p)| p.is_none() && missing(s)) {
            return Err("The scanners are not installed.".into());
        }
        let settings = self.settings.current().security;
        let shipped = shipped_rules();
        let mut folders = vec![shipped.join("mkrew"), shipped.join("third-party")];
        if !settings.rules_dir.trim().is_empty() {
            folders.push(settings.rules_dir.trim().into());
        }
        let rules = rules::load(folders).map_err(|e| format!("The rules cannot be read: {e}"))?;
        let [opengrep, osv_scanner, gitleaks] = programs;
        let version =
            |p: &Option<(PathBuf, String)>| p.as_ref().map_or("-".into(), |p| p.1.clone());
        let versions = format!("{}|{}", version(&opengrep), version(&gitleaks));
        let tools = Tools {
            opengrep: opengrep.map(|p| p.0),
            osv_scanner: osv_scanner.map(|p| p.0),
            gitleaks: gitleaks.map(|p| p.0),
            rules: rules.folders.clone(),
            osv_offline: settings.osv_offline,
        };
        Ok((tools, rules, versions))
    }

    pub fn active(&self, target: SecurityTarget) -> Option<Scan> {
        let state = lock(&self.state);
        let found = state.active.iter().find(|a| a.is(target));
        found.map(|a| a.scan.clone())
    }

    /// Queues a scan of `dir`. `Err` is for the user.
    pub async fn scan(
        self: &Arc<Self>,
        project: Project,
        task_id: Option<Ulid>,
        dir: PathBuf,
    ) -> Result<Scan, String> {
        let target = SecurityTarget {
            project_id: project.id,
            task_id,
        };
        if let Some(scan) = self.active(target) {
            return Ok(scan);
        }
        let this = Arc::clone(self);
        let (tools, rules, versions) = tokio::task::spawn_blocking(move || this.prepare())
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
            scanners: runs(ScannerState::Queued, ""),
            base_note: None,
        };
        {
            let mut state = lock(&self.state);
            if state.stopping {
                return Err("Mkrew is stopping.".into());
            }
            // Another client was faster while the rules were read.
            if let Some(active) = state.active.iter().find(|a| a.is(target)) {
                return Ok(active.scan.clone());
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
            scan.scanners = runs(ScannerState::Running, "");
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
        let store = lock(&self.hub.store);
        let saved = match result {
            Ok(outcome) => {
                scan.scanners.clone_from(&outcome.scanners);
                scan.base_note.clone_from(&outcome.base_note);
                store
                    .open_security_findings(scan.project_id)
                    .and_then(|open| {
                        let fixed = workspace::fixed(dir, &open, &outcome);
                        store.save_security_scan(&scan, &outcome.seen, &fixed)
                    })
            }
            // Saved too: an old "No findings" must not stand for a scan that failed.
            Err(e) => {
                tracing::warn!("security scan failed: {e}");
                let note = format!("The scan could not run: {}.", e.kind());
                scan.scanners = runs(ScannerState::Failed, &note);
                store.save_security_scan(&scan, &[], &[])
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

fn own_package(scanner: Scanner) -> Option<Package> {
    install::package(scanner, std::env::consts::OS, std::env::consts::ARCH)
}
````

Create `crates/mkrew-daemon/src/server/security.rs`:

````rust
//! `security.*` requests (SPEC §20P, ADR 0135).

use mkrew_protocol::security::{
    FindingIgnoreParams, FindingRef, SecurityChangedEvent, SecurityList, SecurityTarget,
};
use mkrew_protocol::{ErrorCode, Event, Outcome};
use mkrew_store::StoreError;

use super::{Daemon, ok, store_outcome};

impl Daemon {
    pub(super) async fn security_scan(&self, t: SecurityTarget) -> Outcome {
        let target = match self.target(t.project_id, t.task_id, None).await {
            Ok(target) => target,
            Err(outcome) => return outcome,
        };
        match (self.security)
            .scan(target.project, t.task_id, target.dir)
            .await
        {
            Ok(scan) => ok(&scan),
            Err(why) => Outcome::error(ErrorCode::InvalidState, why),
        }
    }

    pub(super) fn security_list(&self, t: SecurityTarget) -> Outcome {
        // Before the store: a scan that ends in between is then in one of the two.
        let active = self.security.active(t);
        let store = self.store();
        let listed = store.get_project(t.project_id).and_then(|_| {
            Ok(SecurityList {
                active,
                last: store.last_security_scan(t.project_id, t.task_id)?,
                findings: store.security_findings(t.project_id, t.task_id)?,
            })
        });
        store_outcome(listed)
    }

    pub(super) fn security_get(&self, p: FindingRef) -> Outcome {
        store_outcome(self.store().security_finding(p.id))
    }

    pub(super) fn security_ignore(&self, p: FindingIgnoreParams) -> Outcome {
        let reason = p.reason.trim();
        if reason.is_empty() {
            return Outcome::error(ErrorCode::InvalidRequest, "Give a reason to ignore it.");
        }
        let changed = self.store().ignore_finding(p.id, reason);
        self.finding_changed(changed)
    }

    pub(super) fn security_reopen(&self, p: FindingRef) -> Outcome {
        let changed = self.store().reopen_finding(p.id);
        self.finding_changed(changed)
    }

    fn finding_changed(
        &self,
        changed: Result<mkrew_protocol::security::Finding, StoreError>,
    ) -> Outcome {
        if let Ok(f) = &changed {
            let _ = self
                .hub
                .events
                .send(Event::SecurityChanged(SecurityChangedEvent {
                    project_id: Some(f.project_id),
                }));
        }
        store_outcome(changed)
    }
}
````

Create `crates/mkrew-fakeagent/src/scanner.rs`:

````rust
//! Stand-ins for Opengrep, OSV-Scanner and Gitleaks, for the daemon's security tests.
//!
//! With `MKREW_FAKE_SCANNER=<folder>` the program acts as the scanner its arguments are for. It
//! reads the files it is told to scan: `BAD` in a `.py` file is a source problem, `TOKEN=` a
//! secret, and a `package-lock.json` holds nothing but the version of `lodash`. Like the real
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
    writeln!(calls, "{name}")?;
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
    let (mut results, mut scanned) = (Vec::new(), Vec::new());
    for file in files(dir)? {
        if file.extension().is_none_or(|e| e != "py") {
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
    Ok(json!({"version": "0", "results": results, "errors": [], "paths": {"scanned": scanned}}))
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
````

Change `crates/mkrew-cli/src/main.rs`:

````diff
--- a/crates/mkrew-cli/src/main.rs
+++ b/crates/mkrew-cli/src/main.rs
@@ -12,4 +12,5 @@ mod project;
 mod proxy;
 mod schedule;
+mod security;
 mod session;
 mod statusline;
@@ -54,4 +55,9 @@ enum Command {
         command: schedule::ScheduleCommand,
     },
+    /// Find security problems in a workspace (ADR 0135).
+    Security {
+        #[command(subcommand)]
+        command: security::SecurityCommand,
+    },
     /// List or start agent sessions.
     Session {
@@ -389,4 +395,8 @@ fn run(cli: Cli) -> anyhow::Result<ExitCode> {
             schedule::run(&mut client, command).map(|()| ExitCode::SUCCESS)
         }
+        Command::Security { command } => {
+            let mut client = project::connect(&paths)?;
+            security::run(&mut client, command).map(|()| ExitCode::SUCCESS)
+        }
         Command::Ports { command, json } => {
             let mut client = project::connect(&paths)?;
````

Change `crates/mkrew-cli/src/web/relay.rs`:

````diff
--- a/crates/mkrew-cli/src/web/relay.rs
+++ b/crates/mkrew-cli/src/web/relay.rs
@@ -294,4 +294,7 @@ pub fn daemon_request(text: &str) -> FromBrowser {
             refuse("the web client has no meetings".into())
         }
+        Ok(Message::Request { request, .. }) if request.is_security() => {
+            refuse("the web client has no security findings".into())
+        }
         Ok(message @ Message::Request { .. }) => {
             let tail = match &message {
@@ -326,5 +329,5 @@ pub fn browser_message(frame: Frame) -> serde_json::Result<WsMessage> {
 fn for_browser(frame: &Frame) -> bool {
     !matches!(frame, Frame::Message(Message::Event(e))
-        if e.is_meeting() || matches!(e, Event::TspUpdate(_)))
+        if e.is_meeting() || matches!(e, Event::TspUpdate(_) | Event::SecurityChanged(_)))
 }
 
@@ -591,4 +594,13 @@ mod tests {
     }
 
+    #[test]
+    fn security_findings_stay_off_the_phone_page() {
+        let text = r#"{"type":"request","id":4,"method":"security.status"}"#;
+        assert!(matches!(daemon_request(text), FromBrowser::Reply(r) if r.contains("no security")));
+        let changed = mkrew_protocol::security::SecurityChangedEvent { project_id: None };
+        let event = Event::SecurityChanged(changed);
+        assert!(!for_browser(&Frame::Message(Message::Event(event))));
+    }
+
     #[test]
     fn tsp_updates_stay_off_the_phone_and_other_events_go_through() {
````

Change `crates/mkrew-core/src/lib.rs`:

````diff
--- a/crates/mkrew-core/src/lib.rs
+++ b/crates/mkrew-core/src/lib.rs
@@ -8,5 +8,4 @@
 //! skill, command and prompt files of an agent CLI in [`slash`].
 
-pub mod security;
 pub mod agent_review;
 pub mod conflict;
@@ -28,4 +27,5 @@ pub mod review;
 pub mod run;
 pub mod schedule;
+pub mod security;
 pub mod settings;
 pub mod settings_fields;
````

Change `crates/mkrew-core/src/paths.rs`:

````diff
--- a/crates/mkrew-core/src/paths.rs
+++ b/crates/mkrew-core/src/paths.rs
@@ -102,4 +102,14 @@ impl Paths {
     }
 
+    /// Downloaded security scanners (SPEC §20P).
+    pub fn scanners_dir(&self) -> PathBuf {
+        self.data_dir.join("scanners")
+    }
+
+    /// Work folders of security scans; empty while none runs.
+    pub fn security_dir(&self) -> PathBuf {
+        self.data_dir.join("security")
+    }
+
     pub fn agents_dir(&self) -> PathBuf {
         self.config_dir.join("agents")
````

Change `crates/mkrew-core/src/settings.rs`:

````diff
--- a/crates/mkrew-core/src/settings.rs
+++ b/crates/mkrew-core/src/settings.rs
@@ -35,4 +35,20 @@ pub struct Settings {
     /// `[meeting]`: the New meeting form's last choices (ADR 0132).
     pub meeting: MeetingSettings,
+    /// `[security]`: the security scan (SPEC §20P, ADR 0135).
+    pub security: SecuritySettings,
+}
+
+/// `[security]` (ADR 0135). Paths are full paths; empty = what Mkrew brings or downloads.
+#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, Serialize)]
+#[serde(default, deny_unknown_fields)]
+pub struct SecuritySettings {
+    /// Look packages up in OSV-Scanner's local database instead of osv.dev.
+    pub osv_offline: bool,
+    /// More Opengrep rules, next to Mkrew's.
+    pub rules_dir: String,
+    /// The user's own programs.
+    pub opengrep: String,
+    pub osv_scanner: String,
+    pub gitleaks: String,
 }
 
@@ -888,5 +904,15 @@ pub fn template() -> &'static str {
      # translate = true\n\
      # record = false\n\
-     # recording_folder = \"\"\n"
+     # recording_folder = \"\"\n\
+     \n\
+     # The security scan. Package names and versions go to osv.dev unless osv_offline is true.\n\
+     # rules_dir: a folder with more Opengrep rules. opengrep, osv_scanner, gitleaks: your own\n\
+     # programs, as full paths; empty uses the ones Mkrew downloads.\n\
+     [security]\n\
+     # osv_offline = false\n\
+     # rules_dir = \"\"\n\
+     # opengrep = \"\"\n\
+     # osv_scanner = \"\"\n\
+     # gitleaks = \"\"\n"
 }
 
@@ -1150,4 +1176,5 @@ push = true
                 notes: NotesSettings::default(),
                 meeting: MeetingSettings::default(),
+                security: SecuritySettings::default(),
             }
         );
````

Change `crates/mkrew-core/src/settings_fields.rs`:

````diff
--- a/crates/mkrew-core/src/settings_fields.rs
+++ b/crates/mkrew-core/src/settings_fields.rs
@@ -333,4 +333,12 @@ pub const SETTINGS: &[Setting] = &[
         ..hidden("meeting", "record")
     },
+    Setting {
+        kind: Kind::Bool,
+        ..hidden("security", "osv_offline")
+    },
+    hidden("security", "rules_dir"),
+    hidden("security", "opengrep"),
+    hidden("security", "osv_scanner"),
+    hidden("security", "gitleaks"),
     row(
         Notifications,
````

Change `crates/mkrew-daemon/src/lib.rs`:

````diff
--- a/crates/mkrew-daemon/src/lib.rs
+++ b/crates/mkrew-daemon/src/lib.rs
@@ -4,5 +4,4 @@
 //! clients and tests resolve the endpoint exactly like the daemon does.
 
-pub mod security;
 mod attach;
 mod attachment;
@@ -29,4 +28,5 @@ mod retention;
 mod scan;
 mod search;
+pub mod security;
 mod server;
 mod session;
````

Change `crates/mkrew-daemon/src/security.rs`:

````diff
--- a/crates/mkrew-daemon/src/security.rs
+++ b/crates/mkrew-daemon/src/security.rs
@@ -1,4 +1,5 @@
 //! The security scan (SPEC §20P, ADR 0135): scanners as child processes, and what they found.
 
+pub mod hub;
 pub mod install;
 pub mod process;
````

Change `crates/mkrew-daemon/src/server.rs`:

````diff
--- a/crates/mkrew-daemon/src/server.rs
+++ b/crates/mkrew-daemon/src/server.rs
@@ -52,4 +52,5 @@ pub(crate) use resume::replace_session;
 mod run;
 mod schedule;
+mod security;
 mod session_read;
 mod slash;
@@ -78,4 +79,6 @@ pub struct Daemon {
     /// The live meeting and its key (ADR 0132).
     meetings: Arc<crate::meeting::hub::Meetings>,
+    /// Security scans (ADR 0135).
+    security: Arc<crate::security::hub::Security>,
     /// Signalled when a schedule changes, so the scheduler re-reads the next due time.
     schedule_wake: tokio::sync::Notify,
@@ -107,8 +110,12 @@ impl Daemon {
         let secrets = crate::db::secret::open();
         let meetings = crate::meeting::hub::Meetings::new(Arc::clone(&hub), Arc::clone(&secrets));
+        let settings = Arc::new(SettingsHolder::load(paths.settings_file()));
+        let security =
+            crate::security::hub::Security::new(Arc::clone(&hub), Arc::clone(&settings), &paths);
         Arc::new(Self {
             git: Arc::clone(&hub.git),
             hub,
-            settings: Arc::new(SettingsHolder::load(paths.settings_file())),
+            settings,
+            security,
             web: Arc::default(),
             paths,
@@ -149,4 +156,7 @@ impl Daemon {
         let hub = Arc::clone(&self.hub);
         tokio::task::spawn_blocking(move || crate::turns::delete_expired_refs(&hub, now_ms()));
+        let security = Arc::clone(&self.security);
+        // Awaited: a scan must not start in a folder that is being deleted.
+        let _ = tokio::task::spawn_blocking(move || security.clean()).await;
         self.resume_sessions().await;
         self.autostart_runs().await;
@@ -165,4 +175,5 @@ impl Daemon {
             task.abort();
         }
+        self.security.shutdown().await;
         self.meetings.shutdown().await;
         self.hub.shutdown().await;
@@ -401,4 +412,18 @@ impl Daemon {
                 (store_outcome(tasks), After::Continue)
             }
+            Request::SecurityStatus => (ok(&self.security.status()), After::Continue),
+            Request::SecurityInstall => {
+                self.security.install();
+                (ok(&()), After::Continue)
+            }
+            Request::SecurityScan(t) => (self.security_scan(t).await, After::Continue),
+            Request::SecurityCancel(t) => {
+                self.security.cancel(t);
+                (ok(&()), After::Continue)
+            }
+            Request::SecurityList(t) => (self.security_list(t), After::Continue),
+            Request::SecurityGet(p) => (self.security_get(p), After::Continue),
+            Request::SecurityIgnore(p) => (self.security_ignore(p), After::Continue),
+            Request::SecurityReopen(p) => (self.security_reopen(p), After::Continue),
             Request::TaskCreate(params) => (self.task_create(params), After::Continue),
             Request::TaskUpdate(params) => (self.task_update(params), After::Continue),
````

Change `crates/mkrew-daemon/tests/daemon/main.rs`:

````diff
--- a/crates/mkrew-daemon/tests/daemon/main.rs
+++ b/crates/mkrew-daemon/tests/daemon/main.rs
@@ -64,4 +64,5 @@ mod remote_reads;
 mod runs;
 mod schedules;
+mod security;
 mod slash;
 mod states;
````

Change `crates/mkrew-fakeagent/src/main.rs`:

````diff
--- a/crates/mkrew-fakeagent/src/main.rs
+++ b/crates/mkrew-fakeagent/src/main.rs
@@ -26,4 +26,6 @@ use mkrew_core::tsp::wire;
 use mkrew_fakeagent::{DEFAULT_SCENARIO, SCENARIO_ENV, load, run};
 
+mod scanner;
+
 const USAGE: &str = "usage: mkrew-fakeagent [--scenario <file|name>] [--resume <id>] [--listen] [--tsp <fixture.jsonl> [--record <file>] [--hello-delay-ms <n>] [--tsp-tick-ms <n>]] [<prompt>]";
 
@@ -51,4 +53,7 @@ fn main() {
 
 fn real_main() -> Result<i32> {
+    if let Some(folder) = std::env::var_os(scanner::ENV) {
+        return scanner::run(Path::new(&folder), std::env::args().skip(1).collect());
+    }
     let args = parse_args(std::env::args().skip(1))?;
     if args.listen {
````

Change `crates/mkrew-protocol/src/lib.rs`:

````diff
--- a/crates/mkrew-protocol/src/lib.rs
+++ b/crates/mkrew-protocol/src/lib.rs
@@ -4,5 +4,4 @@
 //! No async runtime here: the codec works on byte slices so any transport can drive it.
 
-pub mod security;
 pub mod db;
 pub mod files;
@@ -12,4 +11,5 @@ pub mod message;
 pub mod paint;
 pub mod schedule;
+pub mod security;
 
 pub use db::*;
@@ -21,5 +21,5 @@ pub use schedule::*;
 
 /// Bumped on any incompatible change; `hello` with another value gets `version_mismatch`.
-pub const PROTOCOL_VERSION: u32 = 70;
+pub const PROTOCOL_VERSION: u32 = 71;
 
 /// Errors from encoding or decoding frames.
````

Change `crates/mkrew-protocol/src/message.rs`:

````diff
--- a/crates/mkrew-protocol/src/message.rs
+++ b/crates/mkrew-protocol/src/message.rs
@@ -37,4 +37,5 @@ use crate::schedule::{
     ScheduleRunsParams, ScheduleUpdateParams,
 };
+use crate::security::{FindingIgnoreParams, FindingRef, SecurityChangedEvent, SecurityTarget};
 
 /// One JSON frame.
@@ -467,4 +468,25 @@ pub enum Request {
     #[serde(rename = "meeting.summarize")]
     MeetingSummarize(MeetingRef),
+    /// Returns [`crate::security::SecurityStatus`] (ADR 0135).
+    #[serde(rename = "security.status")]
+    SecurityStatus,
+    /// Downloads the missing scanners. Answers at once; `security.changed` events follow.
+    #[serde(rename = "security.install")]
+    SecurityInstall,
+    /// Queues a scan and returns it; one that waits or runs already is returned instead.
+    #[serde(rename = "security.scan")]
+    SecurityScan(SecurityTarget),
+    #[serde(rename = "security.cancel")]
+    SecurityCancel(SecurityTarget),
+    /// Returns [`crate::security::SecurityList`].
+    #[serde(rename = "security.list")]
+    SecurityList(SecurityTarget),
+    /// Returns [`crate::security::Finding`], like the two after it.
+    #[serde(rename = "security.get")]
+    SecurityGet(FindingRef),
+    #[serde(rename = "security.ignore")]
+    SecurityIgnore(FindingIgnoreParams),
+    #[serde(rename = "security.reopen")]
+    SecurityReopen(FindingRef),
     #[serde(rename = "glossary.get")]
     GlossaryGet(GlossaryRef),
@@ -494,4 +516,20 @@ impl Request {
     }
 
+    /// A `security.*` request. `mk web` refuses them: a list of weak places is not for a phone
+    /// page.
+    pub fn is_security(&self) -> bool {
+        matches!(
+            self,
+            Request::SecurityStatus
+                | Request::SecurityInstall
+                | Request::SecurityScan(_)
+                | Request::SecurityCancel(_)
+                | Request::SecurityList(_)
+                | Request::SecurityGet(_)
+                | Request::SecurityIgnore(_)
+                | Request::SecurityReopen(_)
+        )
+    }
+
     /// A `meeting.*` or `glossary.*` request. `mk web` refuses them.
     pub fn is_meeting(&self) -> bool {
@@ -674,4 +712,6 @@ pub enum Event {
     #[serde(rename = "meeting.summary")]
     MeetingSummary(MeetingSummaryEvent),
+    #[serde(rename = "security.changed")]
+    SecurityChanged(SecurityChangedEvent),
 }
 
````

Change `crates/mkrew-protocol/src/security.rs`:

````diff
--- a/crates/mkrew-protocol/src/security.rs
+++ b/crates/mkrew-protocol/src/security.rs
@@ -277,2 +277,5 @@ pub struct SecurityChangedEvent {
     pub project_id: Option<Ulid>,
 }
+
+#[cfg(test)]
+mod tests;
````

Change `crates/mkrew-ui/src/redraw.rs`:

````diff
--- a/crates/mkrew-ui/src/redraw.rs
+++ b/crates/mkrew-ui/src/redraw.rs
@@ -123,4 +123,6 @@ pub fn event_needs_redraw(event: &Event, shown: &Shown, sessions: &[Session]) ->
         | Event::MeetingLevel(_)
         | Event::MeetingSummary(_) => false,
+        // Nothing shows findings yet.
+        Event::SecurityChanged(_) => false,
     }
 }
````

Change `crates/mkrew-ui/src/sidebar.rs`:

````diff
--- a/crates/mkrew-ui/src/sidebar.rs
+++ b/crates/mkrew-ui/src/sidebar.rs
@@ -667,4 +667,5 @@ impl Sidebar {
                     | Event::MeetingLevel(_)
                     | Event::MeetingSummary(_)
+                    | Event::SecurityChanged(_)
             )
         {
@@ -717,4 +718,5 @@ impl Sidebar {
             | Event::MeetingLevel(_)
             | Event::MeetingSummary(_)
+            | Event::SecurityChanged(_)
             | Event::ProjectCloned(_) => Change::None,
         }
````

- [ ] **Step 4: Run the tests**

```bash
cargo fmt --all
cargo build -p mkrew-cli -p mkrew-fakeagent -p mkrew-daemon --bins
cargo test -p mkrew-daemon --test daemon security
cargo test -p mkrew-protocol -p mkrew-core -p mkrew-cli
cargo clippy --workspace --all-targets -- -D warnings
```

Expected: 4 passed in the daemon tests, no failure in the others, clippy exit 0.

- [ ] **Step 5: Try it with the real scanners**

This downloads 117 MB. It uses its own data folder and socket, never the user's Mkrew. In a PowerShell or Git Bash window that is no Mkrew session (`MKREW_SESSION_ID` must not be set), in a clone made with `git clone --shared`:

```bash
export MKREW_DATA_DIR="$TEMP/mkrew-try/data" MKREW_CONFIG_DIR="$TEMP/mkrew-try/config" MKREW_SOCKET='\\.\pipe\mkrew-try' MKREW_SECRETS=memory
target/debug/mkrew-daemon.exe &
target/debug/mk.exe project add <the clone>
target/debug/mk.exe security install
target/debug/mk.exe security scan <the clone>
target/debug/mk.exe daemon stop
```

Expected: three scanners installed, a list with severity and impact in every row, `git worktree list` in the clone shows one line, and `$TEMP/mkrew-try/data/security` is empty. Delete the clone and `$TEMP/mkrew-try` afterwards.

- [ ] **Step 6: Commit**

```bash
git add \
  crates/mkrew-cli/src/main.rs \
  crates/mkrew-cli/src/security.rs \
  crates/mkrew-cli/src/web/relay.rs \
  crates/mkrew-core/src/lib.rs \
  crates/mkrew-core/src/paths.rs \
  crates/mkrew-core/src/settings.rs \
  crates/mkrew-core/src/settings_fields.rs \
  crates/mkrew-daemon/src/lib.rs \
  crates/mkrew-daemon/src/security.rs \
  crates/mkrew-daemon/src/security/hub.rs \
  crates/mkrew-daemon/src/server.rs \
  crates/mkrew-daemon/src/server/security.rs \
  crates/mkrew-daemon/tests/daemon/main.rs \
  crates/mkrew-daemon/tests/daemon/security.rs \
  crates/mkrew-fakeagent/src/main.rs \
  crates/mkrew-fakeagent/src/scanner.rs \
  crates/mkrew-protocol/src/lib.rs \
  crates/mkrew-protocol/src/message.rs \
  crates/mkrew-protocol/src/security.rs \
  crates/mkrew-protocol/src/security/tests.rs \
  crates/mkrew-ui/src/redraw.rs \
  crates/mkrew-ui/src/sidebar.rs \
  Cargo.lock
git commit -m "feat: security scans from the daemon and mk security"
```

### Task 7: Documents, packages and full verify

The rules reach every package, and the decision is written down.

**Files:**
- Modify: `docs/HUMAN_CHECKS.md`
- Modify: `docs/PROGRESS.md`
- Modify: `docs/SPEC.md`
- Create: `docs/decisions/0135-security-scan.md`
- Modify: `packaging/mkrew.iss`
- Modify: `scripts/package-setup.ps1`
- Modify: `scripts/package.sh`

**Interfaces:**
- Consumes: Tasks 1 to 6.
- Produces: nothing.

- [ ] **Step 1: Write it**

Create `docs/decisions/0135-security-scan.md`:

````markdown
# 0135 - Security scan

- Date: 2026-12-27
- Status: accepted (SPEC §5, §7, §9, §20.0, §20P)
- Protocol: 70 to 71. Migration: 0028.

## Context

The user wants to find security problems in the projects opened in Mkrew, mainly FastAPI with React and Next.js, before code is merged.
Every finding must show how bad it is and whether its fix can break something.

## Decision

- Three scanners do the finding: Opengrep (source), OSV-Scanner (packages) and Gitleaks (secrets).
  An agent only judges and fixes, when the user asks (a later plan).
- The daemon downloads them after a click, in the versions and with the SHA-256 compiled into Mkrew.
  They are unpacked with the system's `tar`, so no archive library joins the tree.
- Mkrew ships its own rules for Python (FastAPI), JavaScript and TypeScript, and 273 free ones (MIT, Apache-2.0, LGPL-3.0) as files with their licenses.
  GPL rules and rules that repeat Mkrew's own are left out.
- The repo cannot hide findings: Mkrew passes its own configs and switches the ignore comments off.
- "New in this branch" compares with a scan of the merge base in a temporary checkout, made without running the repo's hooks.
- A finding is Fixed only when its scanner finished, read its file, ran its rules, and nothing changed meanwhile.
- A finding is named by SHA-256 over kind, CWE, path and the text of its first line.
  A hard-coded credential is named without its text, because a hash of a short password can be guessed.
- No source text and no secret is stored, logged or sent in an event.

## Consequences

- New direct dependencies: `sha2` (core, daemon) and `ureq` (daemon), both in the tree already.
  `platform-verifier` adds five small TLS crates.
- The scanners need about 280 MB on disk.
- A scan checks the base out once more every time, because its packages are looked up again: a new CVE in an old package is not the branch's fault.
- Results appear when the whole scan ends, not scanner by scanner.
- In a workspace folder that is no repo but holds repos, loose files beside them are not scanned.
- C and C++ sources have no rules, and Python rules know FastAPI only.
````

Change `docs/HUMAN_CHECKS.md`:

````diff
--- a/docs/HUMAN_CHECKS.md
+++ b/docs/HUMAN_CHECKS.md
@@ -29,4 +29,14 @@ The loop keeps going; report problems by adding a task line to PROGRESS.md or wr
 - [ ] **macOS:** the app menu's three items; after Restart Mkrew the new window opens by itself.
 
+### To verify - 2026-12-27 Security scan engine (ADR 0135)
+
+There is no pane yet; use `mk security`.
+Restart the daemon and the UI together after installing (protocol 71).
+
+- [ ] **Your projects:** `mk security install`, then `mk security scan` in a FastAPI and in a Next.js project; the findings are real, or tell which are not.
+- [ ] **Installed app:** the scan works from the installed Mkrew, not only from the source tree (it needs `security-rules` beside `bin`).
+- [ ] **After an update** of Mkrew, an ignored finding is still ignored.
+- [ ] **macOS and Linux:** install and one scan. Only Windows was tried.
+
 ### To verify - 2026-12-26 Meeting summary, audio file and copy (ADR 0133)
 
````

Change `docs/PROGRESS.md`:

````diff
--- a/docs/PROGRESS.md
+++ b/docs/PROGRESS.md
@@ -31,4 +31,5 @@ SPEC §18), set `status: RUNNING` and restart the loop.
 ## Notes for the next session
 
+- 2026-12-27 security scan engine (spec docs/superpowers/specs/2026-12-26-security-scan-design.md, plan docs/superpowers/plans/2026-12-27-security-scan-3-engine.md, ADR 0135, protocol 71, migration 0028, SPEC §20P): `mkrew_core::security` (parsers, severity, impact, fingerprints, `close::is_fixed`), daemon `security/` (`install`, `process`, `scan`, `workspace`, `hub`), `mk security`, rules in `crates/mkrew-daemon/security-rules`. Verify, fix and the pane are later plans. Checks in HUMAN_CHECKS "2026-12-27 Security scan engine". Outside the milestone loop.
 - 2026-12-26 tabs that need you (ADR 0116 amendment, no protocol or migration, SPEC §11): `tab_icons` takes `Viewed`, `TabStatus::Finished`, `tab_frame` takes an `attention` fill, icon `circle-check`. Outside the milestone loop.
 - 2026-12-26 Quit Mkrew / Restart Mkrew (ADR 0134, no protocol or migration, SPEC §20J item 8): `mkrew_ui::exit` (texts, `relaunch`, `wait_for_previous`), `shell/leave.rs`, `connect::stop`, `Shell::leaving` (nothing connects meanwhile), `TrayEvent::Leave`, `Extra::Restart` / `Extra::Quit`. Checks in HUMAN_CHECKS "2026-12-26 Quit Mkrew and Restart Mkrew". Outside the milestone loop.
````

Change `docs/SPEC.md`:

````diff
--- a/docs/SPEC.md
+++ b/docs/SPEC.md
@@ -351,4 +351,6 @@ v2 migrations 0008 (M11) and 0009 (M13) are listed in §20; `0010_session_interr
 `0027_meeting_summary_recording.sql` adds `meeting.summary` (Markdown, null = none) and `meeting.recording` (full path of the audio file, null = not recorded) (§20O, ADR 0133).
 
+`0028_security.sql` adds tables `security_finding` (one row per workspace and fingerprint: detail as JSON, severity, impact as JSON, handling, confidence, a hash of the matched lines, place), `security_scan` (the last 20 of the workspace folder and of each task), `security_occurrence` (what a scan of a task's worktree saw) and `security_base` (fingerprints of the last 20 base commits) (§20P, ADR 0135). No column holds source text or a secret.
+
 Split-tree example (`terminal_tab.layout`): vertical split, right half split horizontally.
 `vertical` = children side by side (first left), `horizontal` = stacked (first on top); `ratio`
@@ -787,4 +789,6 @@ Protocol 69 (ADR 0132): requests `meeting.*` and `glossary.*`, events `meeting.u
 Protocol 70 (ADR 0133): request `meeting.summarize`, event `meeting.summary`, `meeting.start` takes `record`, and `MeetingDetail` and `LiveMeeting` have new fields.
 
+Protocol 71 (ADR 0135): requests `security.status`, `security.install`, `security.scan`, `security.cancel`, `security.list`, `security.get`, `security.ignore` and `security.reopen`, event `security.changed { project_id }` (`null` = the install). `mk web` refuses the requests and does not forward the event.
+
 Protocol 41: `session.move` and `Session.position`.
 
@@ -909,4 +913,12 @@ mk schedule rm <id>
 mk schedule run <id>                   # runs it now; prints the session or task id
 mk schedule runs <id> [--limit 20] [--json]
+mk security status [--json]            # the scanners, and what would be downloaded
+mk security install                    # downloads the missing ones
+mk security scan [project] [--task ID] [--no-wait]
+mk security cancel [project] [--task ID]
+mk security list [project] [--task ID] [--all] [--json]
+mk security show <id>
+mk security ignore <id> --reason "..."
+mk security reopen <id>
 mk proxy                               # stdin/stdout ↔ daemon socket, for machine windows over ssh (ADR 0089)
 ```
@@ -2700,4 +2712,11 @@ translate = true
 record = false              # ADR 0133; save the audio
 recording_folder = ""       # a full path; "" = <data>/recordings (set in Settings, not by the form)
+
+[security]                  # §20P, ADR 0135
+osv_offline = false         # true: look packages up in OSV-Scanner's local database, not at osv.dev
+rules_dir = ""              # a folder with more Opengrep rules
+opengrep = ""               # your own programs, full paths; empty = the ones Mkrew downloads
+osv_scanner = ""
+gitleaks = ""
 [features]                  # ADR 0046; optional modules, off by default
 docs = false                # §12 Docs view, "Review in Docs"; applies live
@@ -3528,2 +3547,27 @@ Spec: `docs/superpowers/specs/2026-12-23-meetings-live-design.md`.
 13. **Not done.**
     Free questions about a meeting, names for speakers, a floating window, macOS and Linux, echo cancellation.
+
+### §20P Security scan (outside the milestones, ADR 0135)
+
+Finds problems in the source, packages and secrets of a workspace; design: `docs/superpowers/specs/2026-12-26-security-scan-design.md`.
+
+1. **Scanners.** Opengrep, OSV-Scanner and Gitleaks, downloaded into `<data>/scanners` after `security.install`.
+   A download with a wrong SHA-256 is deleted, with no way around it.
+   `[security]` can name the user's own programs.
+2. **Scan.** One at a time per daemon; others wait.
+   Each repo of the workspace is scanned, files that Git ignores are left out, and each scanner has 10 minutes and 64 MB of output.
+   Stop, a timeout and the end of the daemon end the whole process tree.
+   Source files over 300 KB are not scanned.
+3. **States.** Done, Partial (something was not read, even with exit code 0), Nothing to check, Failed.
+   "No findings" is said only when no scanner is Partial or Failed.
+4. **Findings.** Source: one place and CWE. Package: one per lockfile with all its advisories. Secret: one match.
+   Each has a severity and the impact of its fix; the impact of a package update is estimated from the version numbers and is never "None".
+5. **New in this branch.** Compared with the merge base, scanned in a temporary checkout under `<data>/security`.
+   Without a base the list says why.
+6. **Fixed** is set by a scan only: the scanner finished, ran the rules of the finding, read its file (or the file is gone), and no file changed meanwhile.
+   A finding that comes back opens again; an ignored package opens again with a new advisory.
+7. **Privacy.** Source code stays on the machine. Package names and versions go to osv.dev unless `osv_offline` is on.
+   No source text or secret reaches the database, logs or events, and `mk web` refuses every `security.*` request.
+8. **Rules** are files in `security-rules/mkrew` and `security-rules/third-party` beside the programs.
+   Tests score Mkrew's own against sample sets when `MKREW_TEST_OPENGREP` names an Opengrep program.
+   `MKREW_SECURITY_RULES` names another folder, and `MKREW_FAKE_SCANNER` turns `mkrew-fakeagent` into the scanners.
````

Change `packaging/mkrew.iss`:

````diff
--- a/packaging/mkrew.iss
+++ b/packaging/mkrew.iss
@@ -2,5 +2,5 @@
 ; The first page asks "Install for me only" (no admin: %LOCALAPPDATA%\Programs\Mkrew, user PATH)
 ; or "Install for all users" (UAC: Program Files\Mkrew, system PATH). Silent: /CURRENTUSER or
-; /ALLUSERS with /VERYSILENT. Defines: MyVersion, BinDir, AgentsDir, OutDir.
+; /ALLUSERS with /VERYSILENT. Defines: MyVersion, BinDir, AgentsDir, RulesDir, OutDir.
 ; Keep AppId fixed forever: upgrades replace the previous install of the same scope.
 
@@ -48,4 +48,8 @@ Name: "english"; MessagesFile: "compiler:Default.isl"
 Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
 
+[InstallDelete]
+; A rule that Mkrew no longer ships must not stay from the version before.
+Type: filesandordirs; Name: "{app}\security-rules"
+
 [Files]
 Source: "{#BinDir}\mkrew.exe"; DestDir: "{app}\bin"; Flags: ignoreversion
@@ -58,4 +62,7 @@ Source: "{#BinDir}\OpenConsole.exe"; DestDir: "{app}\bin"; Flags: ignoreversion
 ; Reference copies: the daemon seeds the config dir from profiles compiled into it.
 Source: "{#AgentsDir}\*.toml"; DestDir: "{app}\agents"; Flags: ignoreversion
+; Rules of the security scan with their licenses (ADR 0135), read by the daemon.
+Source: "{#RulesDir}\mkrew\*"; DestDir: "{app}\security-rules\mkrew"; Flags: ignoreversion recursesubdirs
+Source: "{#RulesDir}\third-party\*"; DestDir: "{app}\security-rules\third-party"; Flags: ignoreversion recursesubdirs
 
 [Icons]
````

Change `scripts/package-setup.ps1`:

````diff
--- a/scripts/package-setup.ps1
+++ b/scripts/package-setup.ps1
@@ -52,4 +52,5 @@ $outDir = (Resolve-Path $Out).Path
   "/DBinDir=$((Resolve-Path $BinDir).Path)" `
   "/DAgentsDir=$(Join-Path $root 'agents')" `
+  "/DRulesDir=$(Join-Path $root 'crates\mkrew-daemon\security-rules')" `
   "/DOutDir=$outDir" `
   (Join-Path $root 'packaging\mkrew.iss')
````

Change `scripts/package.sh`:

````diff
--- a/scripts/package.sh
+++ b/scripts/package.sh
@@ -37,4 +37,11 @@ stage="$(mktemp -d)"
 trap 'rm -rf "$stage"' EXIT
 
+# Rules of the security scan with their licenses (ADR 0135), without the test samples.
+copy_rules() {
+  mkdir -p "$1"
+  cp -R "$root/crates/mkrew-daemon/security-rules/mkrew" \
+    "$root/crates/mkrew-daemon/security-rules/third-party" "$1/"
+}
+
 if [ "$app" = 1 ]; then
   [ "$(uname -s)" = Darwin ] || { echo "package: --app needs macOS" >&2; exit 1; }
@@ -52,4 +59,5 @@ if [ "$app" = 1 ]; then
     esac
   done
+  copy_rules "$bundle/Contents/Resources/security-rules"
   # App icon: packaging/macos/mkrew-1024.png (icon/mkrew-1-lanes/tile-dark.svg) at the sizes
   # iconutil wants.
@@ -129,4 +137,5 @@ for bin in mkrew mk mkrew-daemon; do
 done
 cp "$root"/agents/*.toml "$stage/$name/agents/"
+copy_rules "$stage/$name/security-rules"
 cp "$root/README.md" "$stage/$name/"
 
````

- [ ] **Step 2: Score the rules and verify everything**

```bash
export MKREW_TEST_OPENGREP="<an opengrep.exe, for example from the try of Task 6>"
cargo test -p mkrew-daemon --test security_rules -- --nocapture
sh scripts/verify.sh
```

Expected: `gate-4` with Python 50 of 56, JavaScript 55 of 56, TypeScript 54 of 56, and exit 0 from both. On LNK1102 or os error 1455 use `cargo test --workspace -j 2`.

- [ ] **Step 3: Build the setup and look inside**

Build it with the skill `mkrew-build-setup`. Install nothing. Check that the build printed no error and that the setup lists `security-rules\mkrew` and `security-rules\third-party`.

- [ ] **Step 4: Commit**

```bash
git add \
  docs/HUMAN_CHECKS.md \
  docs/PROGRESS.md \
  docs/SPEC.md \
  docs/decisions/0135-security-scan.md \
  packaging/mkrew.iss \
  scripts/package-setup.ps1 \
  scripts/package.sh \
  Cargo.lock
git commit -m "docs: security scan engine, and the rules in every package"
```

## Spec coverage

| Spec | Task |
|---|---|
| 6 Findings, severity, states, fingerprint | 1, 2 |
| 7 Impact: estimate, basis, "Not assessed" | 1, 2; what an agent reports: next plan |
| 8.1 Install | 3, 6 |
| 8.2 Run, states | 3, 5, 6 |
| 8.3 The repo cannot hide findings | 5; naming a `.gitleaksignore`: with the pane |
| 8.4 New in this branch | 5 |
| 8.5 Fixed | 1, 5, 6 |
| 8.7 Free rules | 4 |
| 9 Verify and fix | next plan |
| 10 UI | plan after it |
| 11 Data and protocol | 1, 2, 6 |
| 12 Privacy | 1, 5, 6 |
| 13 Testing | every task |
