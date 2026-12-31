# 0136 - E2E pane: runs of the e2e-kit, hand-off to an agent

- Date: 2026-12-27
- Status: accepted (SPEC §20P; spec `docs/superpowers/specs/2026-12-26-e2e-pane-design.md`)
- Protocol: 72 (`e2e.*`, `Leaf::E2e`); 71 is used by branches that are not merged, as is ADR 0135. Migration: none.

## Context

The `e2e-kit` harness in a project's `e2e/` folder writes a report for every run, with a screenshot for every expected line.
The user read those reports as loose files and copied a failure to an agent by hand.

## Decision

- **The kit owns the runner and the pass rules.**
  Mkrew reads `results.json`, shows the kit's status words and keeps no copy, so there is one source of truth.
- **The daemon reads the reports.**
  Every worktree writes to the `e2e/reports/` folder of the main worktree, which `fs.*` refuses from a task worktree, and a remote machine's files are only on that machine.
- **A run is `node lib/cli.ts run <scope>` in a shell session,** not a run command.
  The scope changes each time, run commands are limited to 8, and npm wrapper scripts on Windows handle `--` and Ctrl+C differently per shell.
- **Fix with agent writes a draft and never sends it.**
  It never types into a terminal, where a line break could submit it.
- **Screenshots use the media cache under `e2e-run://` keys.**
  Traces, videos and logs are never served: they can hold typed passwords.
- **A report is input from outside.**
  The parser refuses a report whose case ID or feature is not a plain name, because they reach command lines and paths.
  It drops a screenshot path that is not a plain `shots/**.png`, and a trace path with characters a shell reads inside quotes.
  The daemon does not follow a link or junction for a run folder, `results.json` or a screenshot.
- **Worktrees share one reports folder,** so `e2e.changed` goes to every pane that reads it, and one run started by Mkrew at a time is allowed per folder.
- **Stop sends one Ctrl+C,** so the kit can write its report; a second one could cost it.
  `results.json` is the kit's first file, so the session gets 2 s more to exit by itself, 10 s in all; then its terminal is closed and its shell killed.
- **A pane keeps its target's folder watched** with its own claim on the watch the Files and Git views use, so an agent's fix is seen without a session or an open view.
  `git.changed` says with `files` whether working files changed: the kit's own `git status` rewrites the index and is no change of the code.
  The pane reads the runs again on each such event, one request at a time.
- **A batch of changes only under `e2e/reports/` sends no `git.changed`.**
  The kit's `.md` reports are watched although Git ignores them, and they showed "Code changed since this run" after every run.
  The wider rule (every ignored `.md`) would stop the Files tree from showing ignored plans.
- **An omp session gets the draft in its own field only while Mkrew edits that field.**
  A session not shown since the app started has no copy of the field yet, so the draft goes to Mkrew's composer.

- **"Show environment" runs the workspace's `e2e.config.ts`,** because the config is a program and reads `.env` and variables.
  Opening a pane must not run a workspace's code, so only a click does.
  A fixed list of fields is printed; commands, accounts and passwords stay in that process.

- **E2E is offered in every workspace (amended 2026-12-31).**
  It was hidden without a harness, so nobody could find out that it exists.
  The empty pane has "Set up with agent", which writes a draft for the `e2e-kit` skill's bootstrap mode and, like a fix, never sends it.
  Mkrew has no setup form: the skill finds the ports, commands and sign-in in the code and asks for the rest, so a second form would ask the same things.

## Alternatives

- A pane over `fs.*` only: it cannot reach the shared reports folder from a worktree.
- Generated run commands in Run setup: they use the limit of 8 commands, and a new scope needs a config change each time.
- Embedding Playwright: a second runner to maintain, and a heavier app.

## Consequences

- A change of the kit's format or CLI is handled in `mkrew-core::e2e` alone.
- No live progress per case: the kit writes `results.json` when the run ends.
- A commit, or a branch switch that changes no file, in a task worktree or in a project below the repository root raises no event: its git folder is outside the watched one.
- A client that goes away without `e2e.release` leaves the watch until the daemon stops, like the other folder watches.
- A new report `.md` under `e2e/reports/` reaches the Files tree only with its next refresh.
- Phone access (`mk web`) refuses `e2e.*` and does not forward `e2e.changed`.
- Found on the way and fixed for **every** session: on Windows the daemon inherited "ignore Ctrl+C" from `CREATE_NEW_PROCESS_GROUP`, so Ctrl+C did not reach programs in sessions (SPEC §8).
