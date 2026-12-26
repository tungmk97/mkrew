# Agent Review - Design

- Date: 2026-12-26
- Status: approved by the user (2026-12-26); section 6 changed after the gate (`2026-12-26-agent-review-gate.md`).
- ADR, protocol version and migration: take the next free numbers when the plan starts. The Security spec (2026-12-26) already claims ADR 0135, protocol 71 and migration 0028, and other specs of this week may claim more.
- SPEC sections to update with the implementation: a new §20 subsection (Agent Review), §5 (store), §7 (protocol), §10 (pane), §13 (command), §15 (privacy).

## 1. Problem

The user works with coding agents all day and cannot see which habits, rules or files make that work worse.
Mkrew reads the recent agent sessions, shows what goes wrong repeatedly, and proposes a concrete change.

What the user approved:

- Rules find the problems at no token cost; an agent judges them only on a click.
- All six groups found in the trial (section 2) are in the first version.
- Applying a suggestion opens a visible agent session; Mkrew never writes the change itself.

Success looks like this:

- A finding names a number and leads to the exact turns behind it.
- A suggestion is a change the user can read before accepting.
- After a change, the user sees whether the number went down.

## 2. Evidence from the trial

The trial read 14 days of omp history: 71 sessions, subagents included.

| Observation | Consequence for the design |
|---|---|
| 337 check commands were piped to `tail` or `head`; 24 showed a clear failure but were reported as successful | Group 1 is worth detecting; some of the 24 may be the failing-test-first step of TDD |
| `PROGRESS.md` (34 KB) was read in 11 of 15 Mkrew sessions | Group 4 is worth detecting |
| 11 Mkrew sessions committed, 6 ran the full verify script | Group 5 must tell code from docs, or it raises false alarms |
| A keyword rule for "the user corrects the agent" matched 16 prompts, mostly wrongly | There is no such group |
| 348 failed `bash` calls fell into 254 clusters | A raw error count is not shown as a finding |
| Masking by regular expressions let some names through | Text is off by default (section 7) |

Local transcripts at the time of writing: omp has 450 files (520 MB) changed in 14 days, Claude Code has 1, Codex has none.
So Claude Code and Codex support rests on fixtures, and only omp can be checked against real use on this machine.

## 3. Out of scope

- Skills that should have run but did not, and expensive models on mechanical work: the trial did not prove these.
- Creating slash commands, scheduled scans, a total score, `mk` commands, the phone page.
- Comparing users or sharing results.

## 4. Architecture

```mermaid
flowchart LR
  T[Transcripts] --> S[daemon: scan]
  S --> F[core: facts and rules]
  F --> DB[(SQLite)]
  DB --> P[Agent Review pane]
  P -->|Assess| O[one-shot agent]
  O --> DB
  P -->|Apply| A[agent session]
```

| Unit | Job |
|---|---|
| `mkrew-core::agent_review` | Pure: facts from transcript lines, rules, before/after comparison, prompt, answer parser, masking |
| `mkrew-core::thread` | Its line decoder is split out and shared, so the three formats are parsed in one place |
| `mkrew-store` | One migration and its queries |
| `mkrew-daemon::agent_review` | Finds files, reads them, caches facts, runs the assessment |
| `mkrew-ui::agent_review_view` | Pure view model |
| `shell/agent_review_pane.rs` | Drawing and actions |

- `ThreadReader` keeps few turns and cuts long results, so it cannot be used for counting.
  The shared decoder must give the whole result; cutting stays in `ThreadReader`.
- Transcript folders come from `usage::root`.
- On a remote machine (ADR 0089) the scan runs there, next to its daemon.

## 5. Scanning

- A scan starts only on a click. The user picks 7, 14 (default) or 30 days.
- One scan runs at a time. It runs off the async threads, reads files as a stream and can be cancelled.
- A file is read when it changed inside the window. Its facts are cached by path, size, modification time and rules version, so an unchanged file is not read again.
- A malformed line is skipped. An unreadable file is skipped and counted, and the pane shows "N files could not be read".
- A session is a main transcript with its subagent transcripts. It belongs to the window when its last activity is inside it, and it is then counted whole.
- Its project is the working folder in the transcript. A folder inside a workspace, or inside one of its worktrees, belongs to that workspace. Other folders are listed by path.
- One-shot calls made by Mkrew (Agent Review, commit messages, Ask AI) can leave their own transcripts. They run in known folders or start with a known prompt, and they are not counted.
- Text that a harness injects as a user message (notifications, reminders, skill bodies) is not a prompt.

## 6. The six groups

The thresholds are constants, not settings.
The plan checks them once against the real omp history before the UI is built (section 13).

| # | Group | Counted | Becomes a finding when |
|---|---|---|---|
| 1 | Hidden failures | Check commands piped to `tail` or `head`; those with failure text but no error, followed by a commit of the same agent with no clean check in between, are "suspect" | 5 commands in at least 2 sessions, or 1 suspect |
| 2 | Repeated review | Prompts under 400 characters that ask for a review, in one session | 3 in one session |
| 3 | Long sessions | User and assistant messages of the main transcript; local days with activity | Over 400 messages, or 3 days |
| 4 | Heavy context files | `.md` and `.txt` files read by the main agent, and the characters returned | Read in half of the project's sessions (at least 5 sessions) and 16 KB or more on disk |
| 5 | Commit without verify | Commits of code with no check after the last code edit; apart from them, commits with only a check narrower than the verify | 1 commit with no check |
| 6 | Unclear answers | Prompts that ask to explain again, or more simply or briefly | 3 prompts in at least 2 sessions |

Rules in detail:

- **Group 1:** a check command is a known build, test or lint command (cargo, npm, pnpm, yarn, bun, pytest, tsc, dotnet, go) or the project's verify command. A command that uses `pipefail` or `PIPESTATUS` does not count.
- **Groups 2 and 6:** fixed Vietnamese and English phrase lists.
- **Group 4:** files the harness loads by itself, such as `AGENTS.md`, leave no read in the transcript and are not counted. The pane says so.
- **Group 5:** each project has its own list of verify commands, set in the pane. Without one the group shows "Not configured" and gives no finding. A verify whose exit code is lost, or that only started in the background, does not count as successful. A narrower check, such as the tests of one crate, is enough to give no finding, but the pane shows "N commits without the full verify". Edits to `.md` and `.txt` files are not code. omp commits made through `eval` count as commits. Files changed by a shell command are not seen.
- A group that a format cannot measure shows "Not measured" with the reason, never 0.

A finding is identified by its group and scope.
The scope is one project, or "All projects" when at least 2 projects have the same finding.
Heavy files never get "All projects": a document belongs to one project, so there is nothing to change for all of them.

## 7. Privacy

- By default the pane shows numbers, project names, file names and turn positions, and no transcript text.
- "Allow excerpts" is a switch per project, off by default. It is needed to see excerpts in the pane and to send them to an agent.
- Assess always shows the exact prompt first. The user can remove any excerpt or cancel.
- For "All projects", only excerpts from projects with the switch on are used.
- Emails, URLs, GUIDs and long tokens are masked in excerpts. This is an extra layer, and the pane does not claim that the text is anonymous.
- The database stores no prompts, tool output or excerpts. It stores the agent's answer. The prompt forbids quoting, but Mkrew cannot guarantee that, so "Delete answer" removes it.
- Logs hold counts and error kinds only.
- "Clear all data" removes everything this feature stored. It does not touch the transcripts.

## 8. Assess

- It uses the agent profile's `ask` command, else `oneshot`: prompt on stdin, answer on stdout. `ask` runs without tools when the profile can say so. The user picks the agent, with the default agent preselected. Profiles without either are not offered.
- The prompt holds the numbers, the chosen excerpts and the current text of the file to change. Excerpts are at most 20 and 24 KB in total.
- Excerpts and file text stand in a marked block, and the prompt says that they are data, not instructions.
- With excerpts off, Assess still works from the numbers. The prompt preview says that the answer will be weaker.
- The answer is JSON: verdict (`real`, `false_alarm`, `unsure`), reason, target file, and the change as a diff or, for groups 2 and 3, a checklist.
- An answer that cannot be parsed shows an error with "Try again" and changes nothing.
- A false alarm verdict is shown, but only the user dismisses a finding.
- The target must be a file inside the workspace, or the user's global `AGENTS.md` or `CLAUDE.md` when the scope is "All projects". Any other target is refused.

## 9. Apply

| Groups | Action |
|---|---|
| 1, 4, 5, 6 | "Apply with agent" opens a normal session in the workspace, with the suggestion and the diff as its prompt |
| 2, 3 | "Copy checklist" |

- For "All projects" the user picks the workspace in which the session opens.
- A folder that is not a Mkrew workspace offers only "Copy suggestion".
- The diff is a proposal for the agent, not a patch that Mkrew applies, so an outdated diff cannot damage a file.
- Mkrew cannot know that the change was made. After the session starts, the finding shows "Mark as applied", and that click sets the date for the comparison.
- For groups 2 and 3 the copy sets the date.
- States: Open, Suggested, In progress, Applied, Dismissed. Applied and Dismissed can be reopened.

## 10. Before and after

- "Before" holds sessions that ended before the date; "after" holds sessions that started after it. A session across the date is left out.
- "Before" covers the 30 days before the date. A scan also reads these days and the days since for every applied finding, even when the chosen period is shorter.
- Each side needs at least 5 sessions; otherwise the pane shows "Not enough data yet" with the count.
- The compared value is the average per session: hidden checks (1), review prompts (2), messages (3), characters read from the file (4), unverified commits (5), clarification prompts (6).
- A change under 20% shows as "No clear change". Otherwise the pane shows both values with "Lower" or "Higher".
- The pane never says that the suggestion caused the change.
- Facts are kept for 90 days after a session's last activity, so the comparison does not need the old transcript.

## 11. UI

App texts are in English; colors, spacing and sizes come from `theme.rs`; interactive elements use the shared widgets.

- The palette command "Global: Agent Review" opens one center pane. When it is already open, the command focuses it.
- Header: period, project filter, Scan or Cancel, time of the last scan.
- Left: the findings by group, each with its scope, main number and state.
- Right: the selected finding, with these parts: what was counted, sessions and turns, suggestion, before and after, actions.
- A turn opens in the Chat view when Mkrew knows the session. Otherwise the row shows the session id and turn number with a copy button.
- In a narrow pane the detail replaces the list, with a Back button.
- Project settings (excerpts, verify commands) open from the project filter.
- Up, Down, Enter and Esc work in the list, and every action is in the palette.

| State | Shows |
|---|---|
| Never scanned | One sentence, the period, Scan, and "Reading sessions uses no tokens" |
| Scanning | Files done and total, Cancel; the old results stay visible |
| No transcripts | The folders that were searched |
| No findings | "No findings", with the number of sessions read |
| Partial | The number of files that could not be read |

## 12. Data and protocol

| Table | Holds |
|---|---|
| `agent_review_file` | path, size, modification time, rules version, agent, project folder, start and end, facts as JSON (counts and turn positions) |
| `agent_review_finding` | group and scope (unique together), state, applied date, verdict, reason, target, change |
| `agent_review_project` | project folder, excerpts allowed, verify commands |

| Request | Purpose |
|---|---|
| `agent_review.scan` / `agent_review.cancel` | Start or stop |
| `agent_review.get` | Findings, numbers and comparison for a period and project |
| `agent_review.preview` | The exact assessment prompt |
| `agent_review.assess` | Run it with the excerpts the user kept |
| `agent_review.apply` | Start the session |
| `agent_review.set_state` | Applied, dismissed, reopened, answer deleted |
| `agent_review.set_project` | Excerpts and verify commands |
| `agent_review.clear` | Delete all stored data |

- Event `agent_review.changed` covers progress and results, at most 4 times a second.
- The pane is a new `Leaf`, so the protocol version changes. An older UI drops the pane from a saved layout.

## 13. Order of work

1. Build the facts and rules, and run them over the real omp history, printing counts only.
2. Compare with section 2 and read a sample of matches in the Mkrew project only.
3. If most matches of a group are false alarms, stop and bring the result to the user before building the UI.
4. Then store, protocol, daemon, UI.

## 14. Testing

No test uses the network, a real agent or a real transcript.
Fixtures are synthetic, one set per format; `mkrew-fakeagent` plays the one-shot agent.

| Area | Must be proven |
|---|---|
| Formats | The same story in omp, Claude Code and Codex gives the same facts, or "Not measured" |
| Decoder | `ThreadReader` behaves as before; the decoder gives an uncut result |
| Group 1 | Pipe with and without `pipefail`; failure text at the end of a long output |
| Group 5 | Verify before the last edit, a docs-only commit, a hidden failure, not configured, a commit in a subagent |
| Prompts | Injected user messages are not counted |
| Cache | An unchanged file is not read again; an appended file and a new rules version are |
| Comparison | Session across the date, too few sessions, the 20% limit |
| Privacy | A marker text from a transcript is absent from the database, logs and events; excerpts off sends none; a removed excerpt is not sent |
| Answer | Broken JSON, and a target outside the workspace, change nothing |
| Cancel | A cancelled scan keeps the old results |

UI check with `scripts/smoke.ps1`: every state, dark and light, wide and narrow.
The repo has no `e2e/e2e.config.ts` and Mkrew is a native app, so there are no Playwright cases.

Performance: a repeated scan with no changed file must not open any transcript.
The first scan of the 14-day omp history is measured and the result is written in the ADR; memory must not grow with file size.
