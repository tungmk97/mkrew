# 0145 - Fix findings with an agent

- Date: 2026-12-29
- Status: accepted (SPEC §5, §13, §20Q)
- Protocol: 79 (`security.fix_check`, `security.fix`). Migration: 0032.

## Context

The Security tab (ADR 0138) shows problems but had no way to hand them to an agent.
The user wants to pick one or several findings and have them fixed in one turn.

## Decision

- One pick is one task, one prompt and one turn, for any number of findings.
  Several agents would edit the same files, and each would read the same code again.
- It reuses `task.create` and `task.run`, so worktree, merge, undo and the board work as for any task.
- The task gets its own worktree, unless a picked file is not committed or lies in a repo of its own.
  A worktree starts at `HEAD` and would not hold that code, so the agent then works in the workspace folder and the dialog says so.
- Only a scan says that a finding is fixed.
  The daemon scans after every turn of the agent and keeps the result in `security_fix`, apart from the state of the finding in the workspace.
- A secret or a hard-coded credential needs the user's consent.
  The daemon checks it too, not only the dialog.
- The prompt holds no source text.
  Texts of rules and advisories are cut to one line without control characters, in a block marked as data.
  A prompt over 24,000 bytes is refused, never cut: a Windows command line ends at 32,767 characters, and a cut prompt would drop findings without a word.

## Consequences

- A finding remembers its newest fix only.
- The agent writes the impact of its change in its last message. A report that Mkrew can read comes with Verify, which needs the same channel.
- Every turn of the fixing agent starts a scan, which costs CPU time but no tokens.
- If the daemon misses the end of a turn, the fix stays "not checked" until the next turn or a scan by hand.
