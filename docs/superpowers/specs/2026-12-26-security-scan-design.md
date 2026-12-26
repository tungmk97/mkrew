# Security (part 1: findings and code scanning) - Design

- Date: 2026-12-26
- Status: design approved by the user in chat (2026-12-26); written spec awaiting review.
- ADR: 0135 (free at the time of writing; re-check `docs/decisions/` when the plan starts).
- Protocol: 70 -> 71 (`security.*`, `Leaf::Finding`). Migration: 0028. Re-check both numbers when the plan starts.
- SPEC sections to update with the implementation: new §20P (Security), §5 (store), §7 (protocol), §9 (`mk security`), §10 (right panel tab), §13 (commands), §14 (severity tokens), §15 (security row: scanner downloads and OSV lookups), §20.0 (settings).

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
- [Opengrep](https://github.com/opengrep/opengrep) (LGPL-2.1) has Windows, macOS and Linux binaries, SARIF output and [taint traces](https://www.opengrep.dev/docs/flags/dataflow-traces.html).
- [OSV-Scanner JSON](https://google.github.io/osv-scanner/output/) carries package versions and full advisories, and it has an [offline mode](https://google.github.io/osv-scanner/usage/offline-mode/).
- [Gitleaks](https://github.com/gitleaks/gitleaks) (MIT) redacts secrets and writes SARIF. Its author ships only security patches from now on.
- [qodana/opengrep-sast-rules](https://github.com/qodana/opengrep-sast-rules) collects rules under MIT and LGPL-3.0. Its `jetbrains/` folder has a Commons Clause. It has no Rust rules.

## 4. Decisions

| Question | Decision |
|---|---|
| Who finds problems | Scanners: Opengrep, OSV-Scanner, Gitleaks |
| Who judges them | An agent, only on a click; Mkrew never spends tokens by itself |
| Where scanners run | In the daemon, as child processes |
| Scanner delivery | Downloaded after the user agrees, pinned version and SHA-256 |
| Rules | The MIT and LGPL folders of `opengrep-sast-rules` at a pinned commit, shipped as separate files with their licenses; `jetbrains/` is left out |
| Severity | Required on every finding (section 6) |
| Impact on functionality | Required on every finding; "Not assessed" is a visible value (section 7) |

Rejected: agent only (each run differs, so "fixed" cannot be trusted) and scanners only (too many false positives).

## 5. Architecture

```mermaid
flowchart LR
  UI[Security tab, Finding pane] -->|security.*| D[daemon security]
  D --> S[scanner processes]
  S -->|SARIF, OSV JSON| C[core security]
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

- Source: one rule match.
- Secret: one match.
- Dependency: one package in one lockfile, with all its advisories, because one update fixes them together.

### 6.2 Severity

Levels: Critical, High, Medium, Low.
Every finding has one, with its basis:

| Kind | Rule |
|---|---|
| Dependency | The worst advisory by CVSS: 9.0 and up Critical, 7.0 High, 4.0 Medium, below that Low |
| Source | The rule's own severity: `ERROR` High, `WARNING` Medium, `INFO` Low |
| Secret | High |
| No score from the scanner | Medium, shown as `Medium · not rated` |

An agent may suggest another severity with a reason.
The pane shows the suggestion beside the scanner's value; it never replaces it.

### 6.3 Two separate states

- **Handling:** Open, Fixed, Ignored (a reason is required).
- **Confidence:** Suspected, Confirmed, Likely false positive.

### 6.4 Fingerprint

- Source: scanner, rule, path, normalized matched code, and a counter for equal matches. The line number is not part of it.
- Dependency: ecosystem, package, lockfile path. The advisory ids are stored beside it.
- Secret, and source rules about hard-coded credentials: scanner, rule, path, counter. The matched text is never hashed or stored.
- A renamed file gives a new finding and closes the old one. This is accepted.
- When the matched code changes, the finding is new, so an old verdict never covers new code.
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
| Patch or minor, from 1.0 | Low |
| Major, or a minor change below 1.0 | High |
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
- The manifest (URL, version, SHA-256 per platform) is compiled into Mkrew.
- A download goes to a temp folder, is checked, unpacked, and then renamed into `<data>/scanners/<name>/<version>/`.
- A wrong hash deletes the file and is an error, with no way to continue anyway.
- `[security]` settings can point to the user's own scanner executable or an extra rules folder.
- A platform with no binary shows that scanner as "Not available on this system".

### 8.2 Run

- One scan runs at a time per daemon; others wait and show "Queued".
- The three scanners run in parallel, each with a 10 minute limit and a 64 MiB output limit.
- Stop, a timeout and daemon exit kill the whole process tree.
- Programs are started with an argument list, never through a shell.
- Each scanner's results appear when it finishes.
- Every repo of a workspace is scanned, and Git-ignored files are dropped from the results.
- Paths from a scanner must resolve inside the scanned folder; others are dropped and logged.

### 8.3 Repository settings cannot hide findings

- `nosemgrep` comments are off (`--disable-nosem`) and so are `gitleaks:allow` comments (`--ignore-gitleaks-allow`).
- Mkrew passes its own config and ignore files, so files such as `.gitleaks.toml` or `.semgrepignore` in the repo have no effect.
- Ignoring happens in Mkrew, with a reason.

### 8.4 New in this branch

- Mkrew scans the merge base in a temporary detached worktree under its data folder, then removes it.
- A finding whose fingerprint is not in the base is "New in this branch".
- When `HEAD` is the merge base, uncommitted code is what counts as new.
- Source and secret results of the base are cached by commit, scanner version and rules hash.
- Dependencies of the base are looked up again on every scan. Otherwise a newly published CVE in an old package would look like the branch's fault.
- Without Git or without a base there is one group, "All findings".
- If the base scan fails, the groups are replaced by "All findings" and a note says why.

### 8.5 When a finding becomes Fixed

All of these must hold:

- Its scanner finished without an error or timeout.
- Its rule was part of the run.
- Its file was scanned, or no longer exists.
- The working tree did not change during the scan.
- The finding is gone.

Otherwise its state stays as it was.
A Fixed finding that comes back opens again.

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
| Scanning | Each scanner with its state; results appear as they arrive |
| Partial | A banner naming what was not scanned and why, Retry, View log |
| No findings | "No findings", scanners used, time, languages without rules |
| Changed since the scan | A quiet "Code changed" beside the time |

- "No findings" never appears after a partial scan.
- New rows never move the selected row out of view, and the selection is kept by finding id.

### 10.3 Finding pane

- Opens in the center. Another finding replaces its content instead of opening a second pane.
- Header: title, then severity, impact, confidence and place.
- **Problem:** the explanation, and the data path when the scanner or agent gave one.
- **Code:** read live from disk, with the match marked. A secret's range is masked.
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
| `security_finding` | project, fingerprint (unique per project), kind, rule, title, severity and its basis, handling, ignore reason and advisories, confidence, verdict, impact fields, verify session, fix task |
| `security_occurrence` | scan, finding, path, range, "in base" |
| `security_base` | cached base fingerprints by commit, scanner version and rules hash |

Mkrew keeps the last 20 scans per project; findings stay.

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
- A secret's value never reaches the database, logs, events, prompts or toasts. Gitleaks runs with full redaction, and Mkrew does not store code snippets.

## 13. Testing

No test uses the network or a real agent.
A fake scanner in `mkrew-fakeagent` returns sample output, fails, hangs, or writes broken or oversized output.

| Area | Must be proven |
|---|---|
| Severity | Each mapping, the CVSS limits, and `not rated` |
| Impact | Each version estimate, never None, missing report, confirmation on High |
| Fingerprint | Lines added above keep the finding; changed code makes a new one; equal matches stay apart |
| Fixed | A failed, timed out, partial or outdated scan closes nothing |
| Hiding | `nosemgrep`, `gitleaks:allow` and repo config hide nothing |
| Base | New against existing, no Git, `HEAD` as base, a new CVE in an old package |
| Secrets | A marker value is absent from the database, logs, events and prompts |
| Install | A wrong hash is refused and leaves no files |
| Identity | A verdict from another session is refused |
| Processes | Stop ends the process tree on Windows |

UI check with `scripts/smoke.ps1`: every tab state and the pane, dark and light, at 240 px, with 200 findings.
The repo has no `e2e/e2e.config.ts` and Mkrew is a native app, so there are no Playwright cases.

## 14. Prove first

The plan starts with a throwaway probe, before any product code, because these are not yet tested on Windows:

1. The three scanners run without admin rights from a path with spaces and Unicode.
2. The flags in 8.3 really override the repo's config in the pinned versions.
3. Opengrep gives data paths with the chosen rules, and the rules find known problems in a sample JavaScript, TypeScript and Python project.
4. OSV-Scanner JSON holds what the fixed version needs. For ecosystems without semver the pane lists the fixed version per advisory instead of one target.
5. Scan time and download size.

If the rules find too little, stop and bring the result to the user before building the UI.
