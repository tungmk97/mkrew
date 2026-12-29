# Security (part 1: findings and code scanning) - Design

- Date: 2026-12-26
- Status: approved by the user (2026-12-26); revised the same day after the scanner probe (`2026-12-26-security-scan-probe.md`), revision awaiting review.
- Changed in the revision: sections 3, 4, 6.1, 6.2, 6.4, 8.1 to 8.3, 8.5, 8.6 (new), 10.2, 10.3, 11, 12, 13 and 14.
- ADR: 0135 (free at the time of writing; re-check `docs/decisions/` when the plan starts).
- Protocol: 70 -> 71 (`security.*`, `Leaf::Finding`). Migration: 0028. Re-check both numbers when the plan starts.
- SPEC sections to update with the implementation: new §20Q (Security), §5 (store), §7 (protocol), §9 (`mk security`), §10 (right panel tab), §13 (commands), §14 (severity tokens), §15 (security row: scanner downloads and OSV lookups), §20.0 (settings).

## 1. Problem

The user wants security testing inside Mkrew: scan the code before it is merged, and later attack the running app.
The UI matters as much as the function.

What the user said:

- Do both code scanning (A) and testing of the running app (B).
- The list lives in the right panel and the detail in a center pane.
- Scanners find problems and an agent verifies them, only when the user clicks.
- Every item that needs an update shows its **severity** and whether the update has an **impact on functionality**.

Assumptions:

- It is for every Mkrew user, not only the author.
- Client-facing pentest reports and engagement management are out.

Success looks like this:

- After one click the user sees which problems the current branch adds, how bad each one is, and what fixing it may break.
- "Fixed" is a fact from a scanner, never an agent's claim.

## 2. Decomposition

| Part | Scope | Status |
|---|---|---|
| 1 | Findings, UI, scanning of source, dependencies and secrets, verify, fix, rescan | This spec |
| 2 | Testing the running app: allowed targets, sign-in, dynamic scanners, request/response evidence | Spec later |
| 3 | Scheduled scans, merge gate, report export | Spec later |

Out of part 1: Git history scans, container and IaC scans, any request to a running app, and everything in parts 2 and 3.

## 3. Evidence

- `inspector.rs`: `PanelTab::{Files, Session, Git, Schedules}`; the tab is saved through `RightPanelMode`.
- `split.rs`: `Leaf` is untagged JSON in the saved layout, so a new leaf needs no migration, but an older UI drops it, so the protocol version must change.
- The Git panel (ADR 0084) is the pattern for "list in the panel, detail in the center".
- `git_view.rs` already finds a branch's base (`project.base_ref`, `merge_base`); `worktree.rs` creates task worktrees.
- A workspace can hold several repos (ADR 0029).
- PTYs get `MKREW_SESSION_ID`, so `mk` knows which session calls it.
- `mkrew_ui::update::download` checks only the size, so it is not enough for scanner downloads. `ring` is already in the repo.
- [Opengrep](https://github.com/opengrep/opengrep) (LGPL-2.1) has Windows, macOS and Linux binaries, JSON output and [taint traces](https://www.opengrep.dev/docs/flags/dataflow-traces.html).
- [OSV-Scanner JSON](https://google.github.io/osv-scanner/output/) carries package versions and full advisories, and it has an [offline mode](https://google.github.io/osv-scanner/usage/offline-mode/).
- [Gitleaks](https://github.com/gitleaks/gitleaks) (MIT) redacts secrets and writes SARIF. Its author ships only security patches from now on.
- [qodana/opengrep-sast-rules](https://github.com/qodana/opengrep-sast-rules) collects rules under MIT, Apache-2.0, LGPL-3.0 and, in its C rules, GPL-2.0; each file names its license. Its `jetbrains/` folder has a Commons Clause. It has no Rust rules.
- The probe (Opengrep 2.2.0, OSV-Scanner 2.8.1, Gitleaks 8.30.1 on Windows): the scanners work from a path with spaces and Vietnamese letters, without admin rights. The rules found 4 of 4 Python samples, but 2 of 4 JavaScript and 1 of 4 TypeScript samples. They have no `child_process` rule, and their SQL rule misses `import`.
- Four trial rules found all 8 JavaScript and TypeScript samples with a data path. They were written with those samples in view.

## 4. Decisions

| Question | Decision |
|---|---|
| Who finds problems | Scanners: Opengrep, OSV-Scanner, Gitleaks |
| Who judges them | An agent, only on a click; Mkrew never spends tokens by itself |
| Where scanners run | In the daemon, as child processes |
| Scanner delivery | Downloaded after the user agrees, pinned version and SHA-256 |
| Rules | Mkrew's own rules for Python (FastAPI), JavaScript and TypeScript (section 8.6), plus the MIT, Apache-2.0 and LGPL-3.0 files of `opengrep-sast-rules` at a pinned commit (273 rules), shipped as separate files with their licenses. `jetbrains/`, one C# rule that does not parse, the 62 C and C++ rules marked GPL-2.0, and the 17 rules that repeat Mkrew's own (section 8.7) are left out |
| Severity | Required on every finding (section 6) |
| Impact on functionality | Required on every finding; "Not assessed" is a visible value (section 7) |

Rejected: agent only (each run differs, so "fixed" cannot be trusted) and scanners only (too many false positives).

## 5. Architecture

```mermaid
flowchart LR
  UI[Security tab, Finding pane] -->|security.*| D[daemon security]
  D --> S[scanner processes]
  S -->|JSON, SARIF| C[core security]
  C --> DB[(SQLite)]
  D -->|verify, fix| A[agent session, task]
  A -->|mk security verdict, impact| D
```

| Unit | Job |
|---|---|
| `mkrew-core::security` | Pure: parsers, fingerprints, severity and impact rules, reconcile. No I/O. |
| `mkrew-store` | Migration 0028 and its queries. |
| `mkrew-daemon::security` | `install.rs` (download), `run.rs` (processes), `hub.rs` (queue, reconcile, events), `prompt.rs` (verify and fix prompts). |
| `mkrew-ui::security_view` | Pure model: groups, selection, filters, states. |
| `shell/security_panel.rs`, `shell/finding_pane.rs` | Drawing and actions. |

On a remote machine (ADR 0089) the scanners run on that machine, next to its daemon.

## 6. Finding and severity

### 6.1 One finding is one change to make

- Source: one place in the code. Matches of several rules with the same file, start line and CWE are one finding that keeps all their rule ids. Mkrew's own rule gives the title and text when it is among them.
- Secret: one match.
- Dependency: one package in one lockfile, with all its advisories, because one update fixes them together.

### 6.2 Severity

Levels: Critical, High, Medium, Low.
Every finding has one, with its basis:

| Kind | Rule |
|---|---|
| Dependency | The worst advisory by CVSS: 9.0 and up Critical, 7.0 High, 4.0 Medium, below that Low |
| Source | The rule's `security-severity` word, in any letter case; Info becomes Low. Without it: `ERROR` High, `WARNING` Medium, `INFO` Low. A merged finding takes the highest |
| Secret | High |
| No score from the scanner | Medium, shown as `Medium · not rated` |

An agent may suggest another severity with a reason.
The pane shows the suggestion beside the scanner's value; it never replaces it.

### 6.3 Two separate states

- **Handling:** Open, Fixed, Ignored (a reason is required).
- **Confidence:** Suspected, Confirmed, Likely false positive.

### 6.4 Fingerprint

- Source: CWE (the rule id when there is none), path, a hash of the normalized text of the start line, and a counter for equal lines. The line number and the rule are not part of it, so a rule update does not lose an ignore or a verdict.
- Dependency: ecosystem, package, lockfile path. The advisory ids are stored beside it.
- Secret, and source rules about hard-coded credentials: scanner, rule, path, counter. The matched text is never hashed or stored.
- A renamed file gives a new finding and closes the old one. This is accepted.
- When the start line changes, the finding is new.
- A verdict also stores a hash of all matched lines. When another of those lines changes, the finding stays but goes back to Suspected, so an old verdict never covers new code.
- An ignored dependency opens again when it gets an advisory that was not there when it was ignored.

## 7. Impact on functionality

Severity says how bad the problem is.
Impact says what the **fix** may break.
They are shown side by side and never merged into one score.

| Impact | Meaning |
|---|---|
| None | No legitimate flow changes |
| Low | A narrow, known effect |
| Medium | A legitimate flow behaves differently: stricter validation, a changed default, a cookie or header a client reads |
| High | A breaking API, a changed sign-in or permission, a data migration, or code every request passes through |
| Not assessed | Nobody has looked yet |

Each value also stores:

- **Basis:** `Estimated` (from version numbers), `Assessed` (an agent read the callers or the changelog), `Tested` (an agent reports the test commands it ran with the fix applied, and their results).
- **Reason:** one or two sentences.
- **Affected:** the flows or callers, as `file:line` where possible.
- **Tests:** what should be run, or what was run.

Automatic estimate for dependencies:

| Update | Estimate |
|---|---|
| Patch or minor, from 1.0; patch below 1.0 | Low |
| Major; a minor change below 1.0; any change below 0.1 | High |
| Not semver, or no fixed version | Not assessed |

- Mkrew never estimates None from a version number.
- Source and secret findings start as Not assessed.
- Verify and Fix both require the agent to report the impact.
- `Tested` is shown as `Tested · reported by agent`, because Mkrew did not run the tests itself.
- Starting a fix whose impact is High asks for confirmation and lists the affected flows.
- A fix that ends without an impact report shows `Impact missing` with an "Ask again" action.

## 8. Scanning

### 8.1 Install

- The first scan shows what will be downloaded: name, version, size, source and license.
- On Windows that is about 117 MB to download.
- The manifest (URL, version, SHA-256 per platform) is compiled into Mkrew. Versions come from it, not from the scanners' output.
- A download goes to a temp folder, is checked, unpacked, and then renamed into `<data>/scanners/<name>/<version>/`.
- A wrong hash deletes the file and is an error, with no way to continue anyway.
- `[security]` settings can point to the user's own scanner executable or an extra rules folder.
- A platform with no binary shows that scanner as "Not available on this system".

### 8.2 Run

- One scan runs at a time per daemon; others wait and show "Queued".
- The three scanners run in parallel, each with a 10 minute limit and a 64 MiB output limit.
- Stop, a timeout and daemon exit kill the whole process tree.
- Programs are started with an argument list, never through a shell.
- Results appear when the whole scan ends, in one step, so the list never shows half a scan.
- Every repo of a workspace is scanned. Mkrew checks that the folder exists first, because Gitleaks reports success for a missing one.
- Git-ignored files are dropped from the results.
- Opengrep skips folders such as `test`, `tests`, `build` and `dist` by itself. Mkrew names those that hold files Git does not ignore, at any depth, as extra targets. It never writes a file into the repo.
- `node_modules`, `vendor` and virtual environments stay skipped. So do source files over 300 KB (section 8.6), and the tab says how many.
- OSV-Scanner runs with `--no-ignore`; otherwise it skips a worktree that lies in an ignored folder.
- The exit code is read before the output. OSV-Scanner without network writes an empty result file and exits with 127.

Each scanner ends in one of these states:

| State | When |
|---|---|
| Done | It finished and read everything |
| Partial | It finished but reported a file, lockfile or rule it could not read, even with exit code 0 |
| Nothing to check | OSV-Scanner found no lockfile and reported no read error |
| Failed | An error exit code, a timeout, or output that cannot be read |
- Paths from a scanner must resolve inside the scanned folder; others are dropped and logged.

### 8.3 Repository settings cannot hide findings

- `nosemgrep` comments are off (`--disable-nosem`) and so are `gitleaks:allow` comments (`--ignore-gitleaks-allow`).
- Gitleaks and OSV-Scanner get Mkrew's own config, so `.gitleaks.toml` and `osv-scanner.toml` in the repo have no effect.
- Opengrep gets a random ignore file name, so `.semgrepignore` has no effect.
- `.gitleaksignore` cannot be switched off. Mkrew scans by absolute path, so its relative entries match nothing, but an entry with the user's exact folder still works. When the scanned folder has this file, the tab shows "This repo has a .gitleaksignore, which may hide secrets", with Open file.
- Ignoring happens in Mkrew, with a reason.

### 8.4 New in this branch

- Mkrew scans the merge base in a temporary detached worktree under its data folder, then removes it. The checkout runs no hook of the repo.
- When the working tree equals the merge base, nothing is new and the base is not scanned.
- In a workspace folder that is no repo but holds repos, only the repos are scanned.
- A finding whose fingerprint is not in the base is "New in this branch".
- When `HEAD` is the merge base, uncommitted code is what counts as new.
- Source and secret results of the base are cached by commit, scanner version and rules hash.
- Dependencies of the base are looked up again on every scan. Otherwise a newly published CVE in an old package would look like the branch's fault.
- Without Git or without a base there is one group, "All findings".
- If the base scan fails, the groups are replaced by "All findings" and a note says why.

### 8.5 When a finding becomes Fixed

All of these must hold:

- Its scanner ended as Done, or as Partial with this file not among the problems.
- Every rule that reported it was part of the run. A rule that a Mkrew update removed closes nothing.
- Its file was scanned, or no longer exists. For source this comes from `paths.scanned` in Opengrep's JSON. For a dependency its lockfile must have been read.
- The working tree did not change during the scan.
- The finding is gone.

Otherwise its state stays as it was.
A Fixed finding that comes back opens again.

### 8.6 Mkrew's own rules

The scan is for the projects the user opens in Mkrew, not for Mkrew's own code.
Those projects are mainly FastAPI back ends with React and Next.js front ends, so the rules and their samples put these three first.

The rules cover Python (FastAPI), and JavaScript and TypeScript including `.jsx` and `.tsx`, because the free set is weak there.
On 11 small FastAPI files with one problem each, the free Python rules found 4, and none of them names FastAPI.
They missed every path, request forgery, scripting and redirect problem.

| Category | CWE | Reaches |
|---|---|---|
| Command injection | 78 | `child_process` and common wrappers |
| Path traversal | 22 | `fs` reads, writes and `sendFile` |
| SQL injection | 89 | Query calls of common drivers, and raw queries of common ORMs |
| Code injection | 95 | `eval`, `Function`, `vm` |
| Server-side request forgery | 918 | `fetch`, `axios`, `http` |
| Cross-site scripting | 79 | `innerHTML`, `dangerouslySetInnerHTML`, unescaped responses |
| Open redirect | 601 | `redirect` |

- In JavaScript and TypeScript the rules follow data from a request (Next.js route handlers, server actions and page props first, then Express, Koa, Fastify) or, for cross-site scripting and redirects, also from the page address, to a dangerous call.
- In Python they follow the parameters of a FastAPI route function (path, query, body model, form, header, cookie, upload name) and `Request`. A parameter typed as a number, boolean, UUID, date or enum is safe. A `Depends(...)` parameter is not request data by itself.
- Python calls: `subprocess` and `os.system`; `open`, `pathlib`, `shutil` and `FileResponse`; `text()` and string queries of SQLAlchemy, asyncpg, psycopg, pyodbc and sqlite; `eval` and `exec`; `httpx`, `requests` and `aiohttp`; `HTMLResponse` and unescaped Jinja2; `RedirectResponse`.
- A check clears the data only if it really limits it. A scheme test, a blocklist, a `startsWith` on a path that is not resolved, or a check that only logs does not count.
- Source files over 300 KB are not scanned, because one bundled file made a scan take minutes. The coverage view lists them as not scanned.
  With this limit all rules with data paths took 37 seconds on a project with 744 source files.
- Known limits, not followed: FastAPI `BackgroundTasks` and values returned by a `Depends(...)` function, a React `useState` value, a property from one component to another, a TypeScript constructor property, and a class that stores a host.
- Known weak checks that still hide a problem: `startsWith("/")` with `!startsWith("//")` only (browsers also accept a backslash), a path prefix without a separator, `quote` or `encodeURIComponent` around a host, and an imported helper whose name says "allowed" or "safe".
- Opengrep exits with 0 when a rule runs out of time on a file and lists it under `errors`. The scan is then Partial and names the file and the rule.
- Not supported yet: NestJS, tRPC, Hono, next-safe-action, Bun and browser drivers.
- A helper function in the same file counts as a check only if its body compares with a fixed list. A helper from another file counts by its name for hosts and redirects.
- They work with `require` and `import`, and they know the usual safe forms: bound parameters, `path.basename`, argument lists without a shell, allowlists.
- They live in `crates/mkrew-daemon/security-rules/mkrew/`, one file per category, and are shipped as files beside the third-party set.
- They are written from scratch. No rule text is copied from a set whose license forbids it.
- An update of the rules changes the rules hash, so the base is scanned again.

**Quality gate**, before any other work on the engine:

- One agent writes the rules with its own practice samples. Another agent, which never sees the rules, writes the test samples from the table above.
- Rounds 1 and 2 used 4 vulnerable and 4 safe files per category for JavaScript and TypeScript, and both failed. See `2026-12-26-security-rules-gate.md`.
- Round 3 has 8 vulnerable and 8 safe files per category for each of Python, JavaScript and TypeScript: 56 vulnerable and 56 safe per language, 336 in all.
- Python samples use FastAPI. At least 6 of 8 JavaScript and TypeScript samples of each kind use React or Next.js.
- In each category at least 3 vulnerable files hold a check that is weak or unrelated, and at least 2 safe files hold ordinary code that looks similar, such as an API client with a fixed host.
- To pass, each language needs at least 80% of the vulnerable files found, at least 4 of 8 in every category, and at most 10% of the safe files flagged.
- The rules are committed before the samples are written, and the samples before the first score.
- Round 3: JavaScript passed, Python and TypeScript failed. The user approved a round 4 with the same limits and new samples.
- Round 4 scores all three languages again, because JavaScript and TypeScript share their rules and a repair for one changes the other.
- NestJS is not supported: its decorators are not a known source, round 4 has no NestJS samples, and the app says so when a project uses it.
- Round 4 passed for all three languages. The rules were repaired once more after the score, see the gate report.
- A language that fails a later gate is left out of the source scan, and the app says that its source is not scanned. Secrets and dependencies are still scanned.
- The numbers count for these samples only. The app never shows them as a detection rate.
- The samples stay in the repo as a regression test.

### 8.7 Free rules that are left out

The user decided on 2026-12-27 to leave out the free rules that repeat Mkrew's own seven categories.
On all sample sets they found almost nothing that Mkrew's own rules missed, and they flagged safe files.

A rule is left out when Mkrew's own rules check the same calls, not merely because it has the same CWE:

- `javascript_eval_rule-eval-with-expression`
- `javascript_react_rule-dangerouslysetinnerhtml`
- `python_eval_rule-eval`
- `python_exec_rule-exec-used`
- `python_exec_rule-os-path`
- `python_exec_rule-os-popen2`
- `python_exec_rule-subprocess-call`
- `python_exec_rule-subprocess-popen-shell-true`
- `python_exec_rule-subprocess-shell-TRUE`
- `python_sql_rule-hardcoded-sql-expression`
- `rules_lgpl_javascript_database_rule-node-knex-sqli-injection`
- `rules_lgpl_javascript_database_rule-node-sqli-injection`
- `rules_lgpl_javascript_eval_rule-eval-nodejs`
- `rules_lgpl_javascript_eval_rule-vm-code-injection`
- `rules_lgpl_javascript_exec_rule-shelljs-os-command-exec`
- `rules_lgpl_javascript_ssrf_rule-node-ssrf`
- `rules_lgpl_javascript_traversal_rule-join-resolve-path-traversal`

- Free rules in the same categories stay when Mkrew has no rule for those calls, for example `tarfile`, zip libraries, Playwright and Puppeteer, Mako, Handlebars, `os.exec*` and Django `extra`. They flagged no sample file.
- The cost: Mkrew's own Python rules follow FastAPI routes only. In a Flask or Django project these left-out rules would have reported `eval`, `subprocess` and SQL strings, and now nothing does. The app says that Python source is checked for FastAPI.
- The list is by rule id. A test fails when an id no longer exists in the pinned set, so an update of the set cannot bring a rule back unseen.

## 9. Verify and fix

### 9.1 Verify

- Available for one finding, or for the group "New in this branch" as one session. The user picks the agent, with the workspace's default preselected.
- It opens a normal, visible session.
- The prompt asks for a verdict, the reason, the path from input to sink as `file:line`, and the impact of the proposed fix.
- The agent answers with `mk security verdict <finding>` and `mk security impact <finding>`.
- The daemon accepts these only from the session it started for that finding.
- "Likely false positive" never hides a finding; the user decides.
- Secret findings have no Verify, because the agent would read the secret and send it to its provider.

### 9.2 Fix

- One start takes one or more findings; one agent fixes them in one task and one turn (user, 2026-12-29).
- By default Mkrew creates a task with its own worktree and runs the agent there.
- If the finding's file has uncommitted changes, the worktree would not hold that code. Mkrew then offers to fix it in the workspace instead.
- For a secret, a dialog first says that the agent will read the file, and offers "Fix it myself".
- A secret always shows "Revoke this key". Removing it from the code does not remove it from Git history.
- When the fix session finishes a turn, Mkrew rescans that worktree. This costs no tokens.
- A clean result shows "Fixed in task". The finding becomes Fixed only after the merge and a scan of the workspace.
- If the fix adds new findings, the pane lists them above the merge action.

### 9.3 Untrusted text

Code, rule messages and advisories are data, not instructions.
The prompt puts them in a marked block and says so.
The UI draws them as plain text.

## 10. UI

App texts are in English, like the rest of Mkrew.
Colors, spacing and sizes come from `theme.rs`; interactive elements use the shared widgets.

### 10.1 Security tab

- Tab label with the number of open findings that are new in this branch.
- With five tabs a narrow panel has no room for all labels. When they do not fit, inactive tabs show only their icon with a tooltip.
- Header: Scan (or Stop), time of the last scan, filter field.
- Groups: "New in this branch", then "Existing". Inside a group: severity, then path.
- Footer: Fixed and Ignored counts; a click shows them.

Each row has two lines:

1. Severity icon and title.
2. Severity, impact, and place, for example `High · Impact: Low · orders.py:42`.

At 240 px the place is cut first; severity and impact always stay readable.
Confidence shows as a check mark for Confirmed and a muted title for Likely false positive, both with a tooltip.

### 10.2 Tab states

| State | Shows |
|---|---|
| Never scanned | One sentence, what will be downloaded, "Download and scan" |
| Downloading | Each scanner with its progress, Cancel |
| Scanning | Each scanner with its state; the last results stay until the scan ends |
| Partial or failed | A banner naming what was not scanned and why, Retry, View log |
| Nothing to check | "No lockfile found" beside Dependencies; not an error |
| No findings | "No findings", scanners used, time, languages without rules |
| Changed since the scan | A quiet "Code changed" beside the time |

- "No findings" never appears after a partial or failed scan.
- New rows never move the selected row out of view, and the selection is kept by finding id.

### 10.3 Finding pane

- Opens in the center. Another finding replaces its content instead of opening a second pane.
- Header: title, then severity, impact, confidence and place.
- **Problem:** the explanation, and the data path when the scanner or agent gave one. Without one the section shows only the explanation, with no empty box.
- **Code:** read live from disk, with the match marked. For a secret the whole line is masked, because Gitleaks can report its range one column off.
- **Fix:** the proposed change. For a dependency: current version, target version, and the advisories it closes.
- **Impact on functionality:** level, basis, reason, affected flows, tests.
- **History:** first seen, verdicts, fixes, ignores.
- Actions: Fix with agent (primary), Verify, Rescan, Ignore, Open file.
- A finding that no longer exists shows an empty state with Close.

### 10.4 Color and keyboard

- Four severity tokens in both themes, always with an icon and the word. They are separate from the agent state colors.
- Impact is text without color, so it is not mistaken for severity. High impact adds a warning icon.
- Up, Down, Enter and Esc work in the list. Every action is in the command palette and has a tooltip with its shortcut.

## 11. Data and protocol

Migration 0028:

| Table | Holds |
|---|---|
| `security_scan` | project, optional task, start and end, commit, state per scanner, versions, rules hash |
| `security_finding` | project, fingerprint (unique per project), kind, rule ids, CWE, title, severity and its basis, handling, ignore reason and advisories, confidence, verdict and its code hash, impact fields, verify session, fix task |
| `security_occurrence` | what a scan of a task's worktree saw: scan, finding, path, range, new or not. The place of a finding of the workspace is in its own row, so it survives old scans |
| `security_base` | cached base fingerprints by commit, scanner version and rules hash |

Mkrew keeps the last 20 scans of the workspace folder and of each task; findings stay.

| Request | Purpose |
|---|---|
| `security.status` / `security.install` | Scanners: installed, missing, download |
| `security.scan` / `security.cancel` | Start or stop, for a project or a task |
| `security.list` / `security.get` | Rows for the tab, one full finding |
| `security.ignore` / `security.reopen` | Handling, `ignore` needs a reason |
| `security.verify` / `security.fix` | Start the agent |
| `security.verdict` / `security.impact` | From `mk`, inside the started session |

Event `security.changed {project_id}` covers scan progress and finding changes, at most 4 times a second.

Settings `[security]`: `osv_offline = false`, `rules_dir = ""`, and `opengrep`, `osv_scanner`, `gitleaks` as optional executable paths.

## 12. Privacy

- Scanning sends no source code anywhere.
- OSV-Scanner sends package names and versions to osv.dev; `osv_offline = true` uses a local database.
- Verify and Fix let an agent read the code, like any session.
- A secret's value never reaches the database, logs, events, prompts or toasts. Gitleaks runs with full redaction.
- Scanner output holds source text in several fields, also inside the data path. Mkrew keeps only file, range, rule and its own hashes, and drops the author and email fields. Raw output is never stored or logged; "View log" shows Mkrew's own summary.

## 13. Testing

No test uses the network or a real agent.
A fake scanner in `mkrew-fakeagent` returns sample output, fails, hangs, or writes broken or oversized output.

| Area | Must be proven |
|---|---|
| Severity | Each mapping, the CVSS limits, `security-severity` over the rule level, and `not rated` |
| Merge | Two rules on one line with one CWE give one finding; different CWEs stay apart |
| Fixed version | Only the package itself counts, not siblings such as `lodash-es` |
| Impact | Each version estimate, never None, missing report, confirmation on High |
| Fingerprint | Lines added above keep the finding; changed code makes a new one; equal matches stay apart |
| Fixed | A failed, timed out or outdated scan closes nothing; a partial one closes nothing in the files it could not read |
| States | Exit 0 with a read error is Partial; OSV-Scanner 127 with an empty file is Failed; 128 with a broken lockfile is Partial |
| Hiding | `nosemgrep`, `gitleaks:allow` and repo config hide nothing; a `.gitleaksignore` is named |
| Base | New against existing, no Git, `HEAD` as base, a new CVE in an old package |
| Secrets | A marker value is absent from the database, logs, events and prompts |
| Install | A wrong hash is refused and leaves no files |
| Identity | A verdict from another session is refused |
| Processes | Stop ends the process tree on Windows |

The rule samples run only when `MKREW_TEST_OPENGREP` names an Opengrep executable, and are skipped with a printed note otherwise.

UI check with `scripts/smoke.ps1`: every tab state and the pane, dark and light, at 240 px, with 200 findings.
The repo has no `e2e/e2e.config.ts` and Mkrew is a native app, so there are no Playwright cases.

## 14. Proven, and still to prove

The probe ran on 2026-12-26; its report has the details and the output formats.

| Question | Answer |
|---|---|
| Do the scanners run on Windows without admin rights? | Yes |
| Can Mkrew override the repo's own ignore settings? | Yes, except an absolute entry in `.gitleaksignore` |
| Are the free rules good enough? | Python yes on 4 samples; JavaScript and TypeScript no |
| Does the output hold what the design needs? | Yes, with Opengrep's JSON instead of SARIF |

Order of the remaining work:

1. **Rules plan:** Mkrew's own rules and the quality gate of section 8.6. It stops there if the gate fails.
2. **Engine plan:** protocol, core, store, daemon and `mk security`.
3. **Agent plan:** verify and fix, with the verdict and impact an agent reports.
4. **UI plan:** the tab and the pane.

Not proven yet: macOS and Linux, dependencies outside npm and Cargo, and scan time on a large JavaScript project.
The engine plan measures the last one on a project the user names.
