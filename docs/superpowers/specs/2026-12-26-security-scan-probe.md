# Security scan probe - Results

- Verdict: **STOP** (2 gate checks failed)
- Versions: Opengrep 2.2.0, OSV-Scanner 2.8.1, Gitleaks 8.30.1
- Rules: `qodana/opengrep-sast-rules` at `ef50bd41b9200455901676fa816c9597e5b3b3a0`, without `jetbrains/`

| Result | Check | Detail |
|---|---|---|
| PASS | opengrep: download matches its hash | 44 MB |
| PASS | opengrep: starts without admin rights | ['2.2.0'] |
| PASS | osv: download matches its hash | 64 MB |
| PASS | osv: starts without admin rights | ['osv-scanner version: 2.8.1'] |
| PASS | gitleaks: download matches its hash | 8 MB |
| PASS | gitleaks: starts without admin rights | ['8.30.1'] |
| INFO | opengrep control: the repo can hide findings | [] |
| PASS | opengrep: finishes without network | exit 0, 1.3 s |
| PASS | opengrep: hidden_nosem.py is still reported |  |
| PASS | opengrep: hidden_ignorefile.py is still reported |  |
| PASS | opengrep: a new file not yet added to Git is scanned |  |
| PASS | rules: py finds at least 3 of 4 | 4/4, missed [] |
| PASS | rules: py flags no safe sample | [] |
| FAIL | rules: js finds at least 3 of 4 | 2/4, missed ['vuln_js_command.js', 'vuln_js_path.js'] |
| PASS | rules: js flags no safe sample | [] |
| FAIL | rules: ts finds at least 3 of 4 | 1/4, missed ['vuln_ts_command.ts', 'vuln_ts_path.ts', 'vuln_ts_sql.ts'] |
| PASS | rules: ts flags no safe sample | [] |
| INFO | opengrep: results with a data path | 1 of 12 |
| INFO | opengrep: severity levels seen | ['error', 'warning'] |
| INFO | gitleaks control: the repo can hide findings | [] |
| PASS | gitleaks: finishes without network | exit 0, 0.5 s |
| PASS | gitleaks: secret_plain.py is reported |  |
| PASS | gitleaks: secret_allow.py is reported |  |
| PASS | gitleaks: secret_config.py is reported |  |
| PASS | gitleaks: secret_ignorefile.py is reported |  |
| INFO | gitleaks: reports the Git-ignored .env | True |
| PASS | gitleaks: secret not in output |  |
| INFO | osv control: the repo can hide findings | True |
| PASS | osv: finishes | exit 1, 2.1 s |
| PASS | osv: the old lodash is reported |  |
| PASS | osv: gives fixed versions | ['4.17.19', '4.17.20', '4.17.21', '4.17.23', '4.18.0'] |
| PASS | osv: gives a severity score | ['5.3', '7.2', '7.4', '8.1', '6.9'] |
| PASS | osv: works offline with a local database | exit 1, database 226 MB |
| INFO | real project 1: opengrep | exit 0, 0 results, 0 not ignored, 2 s |
| INFO | real project 1: gitleaks | exit 0, 20 results, 12 not ignored, 2 s |
| INFO | real project 1: osv | exit 1, 74 packages, 21 not ignored, 40 s |
| INFO | real project 2: opengrep | exit 0, 0 results, 0 not ignored, 2 s |
| INFO | real project 2: gitleaks | exit 0, 139 results, 12 not ignored, 19 s |
| INFO | real project 2: osv | exit 1, 296 packages, 21 not ignored, 39 s |

Real project 1 is the worktree the probe ran in, and real project 2 is the main Mkrew checkout with its `target/` and `.worktrees/`.
"Not ignored" counts the results in files that Git does not ignore.
The matches in Mkrew itself were only counted, not read.

"Finishes without network" covers Opengrep and Gitleaks only.
The `safe_*` checks are weak for JavaScript and TypeScript, because no rule covered what those samples do.

## Decision

**STOP before plan 2**, for two reasons:

1. The chosen rules miss too much JavaScript and TypeScript.
2. A repo can still hide a secret with an absolute path in `.gitleaksignore`.

The user has to choose where the missing rules come from.
For the second reason the spec must say that Mkrew names a `.gitleaksignore` it finds in the scanned folder.

## JavaScript and TypeScript

- **No `child_process` rule.** Command injection is missed in both languages. `readFile` appears only in an XPath rule, so direct `fs` calls are missed too.
- **`import` is missed.** The SQL rule needs `require('...')`. The same SQL injection was found with `require` and missed with `import`, in `.js` and in `.ts`.
- The language list of a rule is not the cause: rules marked `javascript` also run on `.ts` files.
- The JavaScript samples use `require`, so 2 of 4 is a favorable number for modern code.

As a side test, four small taint rules (command, path, SQL, `eval`) were written for this probe.
They found all 8 JavaScript and TypeScript samples, each with a data path.
Of 4 safe patterns in each language they flagged one, `path.basename`, which the chosen set flags too.
The rules were written with these samples in view, so this shows that own rules are possible, not how good they would be.

## Output formats

| Field | Opengrep `--json` | Gitleaks (SARIF) | OSV-Scanner (JSON) |
|---|---|---|---|
| Results | `results[]` | `runs[].results[]` | `results[].packages[]` |
| Files scanned | `paths.scanned[]` | None | None |
| Problems | `errors[]`, `skipped_rules[]` | None | Only on stderr |
| File | Relative to the working folder, with backslashes | Absolute when the scanned folder is absolute | `results[].source.path`, absolute |
| Severity | Rule metadata `security-severity` (a word) | None | `groups[].max_severity` (CVSS score as text) |
| Version | None | None | `package.name`, `.version`, `.ecosystem` |
| Fixed version | None | None | `vulnerabilities[].affected[].ranges[].events[].fixed` |

- **Use `--json` for Opengrep, not SARIF.** SARIF does not list the scanned files, and spec 8.5 needs them. SARIF also says `executionSuccessful: true` on a run that exits 2.
- **Fixed version:** `affected[]` also lists sibling packages such as `lodash-es`. Keep only entries whose name and ecosystem match, then the range that holds the installed version. Some advisories have no `fixed`.
- **Source text** is in more places than the snippet: the messages and snippets inside the data path hold it too. Keep only file and range, and never store or log raw output.
- **Columns:** Gitleaks reported a secret on line 2 one column too far right, so its first character would stay visible. Mask the whole line.
- Opengrep columns count bytes, and its end column is exclusive.
- Do not percent-decode paths.
- One problem can give two results from two rules, so plan 2 needs a merge rule.
- Gitleaks writes `v8.0.0` as its version. Take the version from Mkrew's own manifest.
- All 352 rules carry `security-severity`, in mixed case. It can disagree with the rule level; `security-severity` wins.

## Exit codes

Check the exit code before reading the file.

| Scanner | Findings | No findings | Error |
|---|---|---|---|
| Opengrep | 0 | 0 | 2, also when one rule does not parse but the scan finishes |
| Gitleaks with `--exit-code 0` | 0 | 0 | 126 for a wrong flag, 1 for a broken config |
| OSV-Scanner | 1 | 0 | 127 for a wrong flag, no network, or a missing offline database |

- **Exit 0 does not mean complete.** Opengrep gives 0 for a file it cannot parse, with a note in its output.
- **OSV-Scanner without network** exits with 127 but still writes a file with empty `results`. Read first, it looks like "No findings".
- **OSV-Scanner 128** means that no package was read. A broken lockfile gives it too, and then stderr names an extractor error. That is a partial scan.
- **Gitleaks on a missing folder** gave exit 0 here and wrote a report, while the reviewer saw 1. Mkrew must check that the folder exists first.

## Flags that differ from the plan

- **Opengrep:** `--no-rewrite-rule-ids`, because rule ids otherwise contain the local folder path.
- **Opengrep:** `csharp/crypto/rule-CertificateValidationDisabled.yml` is left out. It does not parse, and `--exclude-rule` does not prevent exit 2.
- **Opengrep:** `--disable-nosem` works in `--json`. In SARIF the finding is always listed, with a `suppressions` mark.
- **Gitleaks:** the folder is an absolute path, from a working folder outside the repo.
- **OSV-Scanner:** `--no-ignore`, because a repo inside a folder that its parent repo ignores, such as a worktree, is otherwise skipped whole. `--output` is deprecated; use `--output-file`.

## Limits found

- **Skipped folders:** without an ignore file, Opengrep skipped `test`, `tests`, `vendor`, `node_modules`, `dist`, `build` and `.venv`, and files over 1 MB, with exit 0. Naming a folder as an extra target brings it back without writing to the repo, and `--max-target-bytes` raises the size limit.
- **False positives** were not really measured. `path.join` with `path.basename` is flagged, and the reviewer saw more safe patterns flagged, such as Python `subprocess` with an argument list.
- **Data path:** 1 of 12 results had one, and it did not reach the request. The Finding pane must look complete without it.
- **`.gitleaksignore`** cannot be switched off. An absolute path to scan makes its relative entries match nothing, but an entry with the user's exact folder still hides a secret.
- **Ignored folders:** Gitleaks and OSV-Scanner read them, so Mkrew must filter the results.
- **Time:** OSV-Scanner took the longest on Mkrew, see the table. Opengrep has no Rust rules, so its time there says nothing about a large JavaScript or Python project.
- **Disk:** the offline database in the table was for npm only. Opengrep unpacks to about 210 MB.
- **Sample size:** four problems per language show gaps, not a detection rate.
- Not covered: macOS, Linux, and dependencies outside npm and Cargo.

## Changes to propose for the spec

1. Section 4: the rule source for JavaScript and TypeScript, after the user's choice.
2. Section 6.1: merge results of several rules at one place.
3. Section 6.2: take source severity from `security-severity`. Info becomes Low.
4. Section 8.2: "nothing to check" and "partly read" are scanner states of their own. The exit code is checked before the output.
5. Section 8.2: decide which folders are scanned. Proposal: scan `test`, `tests`, `build` and `dist` when Git does not ignore them, and skip `vendor` and `node_modules`.
6. Section 8.3: add the flags above, and name a `.gitleaksignore` that Mkrew finds.
7. Section 8.5: take the scanned files from Opengrep `--json`.
8. Section 10.3: the data path is optional, and a secret's whole line is masked.
9. Section 12: drop every source text field from the scanner output.
