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

## Decision

**STOP before plan 2.**
The scanners work, but the chosen rules miss too much JavaScript and TypeScript.
The user has to choose where the missing rules come from.

## Output formats

| Field | Opengrep (SARIF) | Gitleaks (SARIF) | OSV-Scanner (JSON) |
|---|---|---|---|
| Results | `runs[].results[]` | `runs[].results[]` | `results[].packages[]` |
| Rule or advisory id | `ruleId` | `ruleId` | `vulnerabilities[].id`, `.aliases[]` |
| Severity | In the rule, not the result: `tool.driver.rules[].properties.security-severity` (a word) and `.defaultConfiguration.level` | None | `groups[].max_severity` (CVSS score as text) |
| File | `locations[0].physicalLocation.artifactLocation.uri`, relative to the working folder | Same path, absolute when the scanned folder is absolute | `results[].source.path`, absolute |
| Range | `physicalLocation.region`: `startLine`, `startColumn`, `endLine`, `endColumn` | Same | None |
| Message | `message.text` | `message.text` | `vulnerabilities[].summary` |
| Data path | `codeFlows[].threadFlows[].locations[].location` | None | None |
| Version | None | None | `package.name`, `.version`, `.ecosystem` |
| Fixed version | None | None | `vulnerabilities[].affected[].ranges[].events[].fixed` |

- All 352 rules carry `security-severity`: Critical, High, Medium, Low or Info, in mixed case.
- `region.snippet.text` holds source code, so the reader must drop it.
- `partialFingerprints` of Gitleaks has author and email fields, so the reader must drop it too.

## Exit codes

| Scanner | Findings | No findings | Error |
|---|---|---|---|
| Opengrep | 0 | 0 | 2, also when one rule does not parse but the scan finishes |
| Gitleaks | 0 with `--exit-code 0`, else 1 | 0 | 126 for a wrong flag |
| OSV-Scanner | 1 | Not measured | 127 for a wrong flag or a missing offline database |

OSV-Scanner exits with 128 and writes no file when a folder has no package files.
That means "nothing to check", not an error.

## Flags that differ from the plan

- **Opengrep:** `--no-rewrite-rule-ids`, because rule ids otherwise contain the local folder path.
- **Opengrep:** `csharp/crypto/rule-CertificateValidationDisabled.yml` is left out of the rule set. It does not parse, and `--exclude-rule` does not prevent exit 2.
- **Opengrep:** the reader ignores the `suppressions` mark. Opengrep sets it for a `nosem` comment even with `--disable-nosem`.
- **Gitleaks:** the folder is given as an absolute path, from a working folder outside the repo.
- **OSV-Scanner:** `--no-ignore`, because a repo inside a folder that its parent repo ignores, such as a worktree, is otherwise skipped whole. `--output` is deprecated; use `--output-file`.

## Limits found

- **FAIL, JavaScript 2 of 4:** command injection through `child_process` and path traversal through `fs` are missed. No rule in the set names `child_process`, and `readFile` appears only in an XPath rule.
- **FAIL, TypeScript 1 of 4:** only `eval` is found. 10 rule files name TypeScript, against 84 for JavaScript.
- Adding TypeScript to 74 JavaScript rule files did not find more of the TypeScript samples, so this is not only a missing language entry.
- **Data path:** 1 of 12 results had one. The Finding pane must look complete without it, and Verify is the main source.
- **`.gitleaksignore`:** it cannot be switched off. An absolute path makes the relative entries match nothing, but a repo that knows the user's exact folder could still hide a secret.
- **Ignored folders:** Gitleaks and OSV-Scanner read them, so Mkrew must filter the results. On the main checkout 12 of 139 secret results and 21 of 296 packages were not ignored.
- **Time:** OSV-Scanner took the longest on Mkrew, see the table. Opengrep has no Rust rules, so its time there says nothing about a large JavaScript or Python project.
- **Offline database:** see its size in the table; that was npm only.
- **Sample size:** four problems per language show gaps, not a detection rate.

## Changes to propose for the spec

1. Section 6.2: take source severity from `security-severity`, and fall back to `ERROR` / `WARNING`. Info becomes Low.
2. Section 8.3: add the reader and path rules above, and name the remaining `.gitleaksignore` limit.
3. Section 8.2: "nothing to check" is a scanner state of its own.
4. Section 10.3: the data path is optional.
5. Section 4: the rule source for JavaScript and TypeScript, after the user's choice.
