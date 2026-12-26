# Agent Review - Gate report

- Date: 2026-12-26
- Plan: `docs/superpowers/plans/2026-12-26-agent-review-1-rules.md`, Task 5.
- Status: decided by the user (last section).

## Run

`agent_review 14 <mkrew> "sh scripts/verify.sh"` over the real omp history:

- 464 files, 530 MB, 0 unreadable, 4.6 s (most files were in the disk cache).
- 76 sessions; messages p50 36, p90 236, max 594.
- An earlier 60-day run read 3247 files (2732 MB) in 474 s, most of them not in the cache.

## Result

Matches were judged in the Mkrew project only.

| Group | Matches in Mkrew | Judged | False alarms | Proposal |
|---|---|---|---|---|
| Hidden failures | 163, of which 69 suspects | 20 matches read, all 163 checked by a second regex; all 69 suspects traced | 0 | Keep, change what "suspect" means |
| Repeated review | 0 | Not judged | - | User decides |
| Long sessions | 3 | 3 | 0 | Keep |
| Heavy files | 1 (`docs/PROGRESS.md`, read in 12 sessions, 34 KB) | 1 | 0 | Keep |
| Commit without verify | 45 | 45 | 2 hold only documents, 5 could not be traced to a commit | Keep, one decision |
| Unclear answers | 0 | Not judged | - | User decides |

No group reaches half false alarms, so the stop rule of spec section 13 does not apply.
Repeated review (30 matches) and unclear answers (20 matches) appear only in other projects, whose text was not read.

## What the numbers mean

### Hidden failures: the match is right, the alarm is too loud

Each suspect was followed to the next commit of the same agent:

| After the suspect | Count |
|---|---|
| A clean check, then a commit | 58 |
| No commit | 10 |
| A commit without a clean check | 1 |

The agent read the failure in the output and fixed it.
So the lost exit code did little harm here, and "1 suspect makes a finding" would raise an alarm for work that went well.
Failures whose text was cut off by `tail` cannot be seen in a transcript, so the 58 do not prove that the habit is safe.

Whether a suspect was a failing test that TDD expects could not be told from the transcript, so "expected failure" is not counted apart.

Proposed change: a suspect counts only when the agent commits code after it with no clean check in between.
The number of hidden checks stays as it is.

### Commit without verify: the full verify is almost never run

- In 14 days there were 2 attempts to run the full verify in Mkrew sessions, and neither succeeded.
- So "count only commits with no successful verify later in the session" would change nothing in this period: 0 of 45.
- 32 of the 45 commits were made by subagents.
- 31 of the 45 had a narrower check, such as the tests of one crate, after the last code edit.
- In some sessions the user had asked not to rebuild.

The trial before the spec said that 6 of 11 sessions ran the verify script.
That number was wrong: it counted commands that only mention the script.

## After the final review

The review tightened when a verify counts as successful: a lost exit code, or the start of a background command, no longer counts.
A second run gave the same 45 commits, 3 long sessions and 1 heavy file.
Hidden checks went from 163 to 169 and suspects from 69 to 72, with two more transcript files in the period.
The tables above describe the first run.

## Notes for plan 2

- Heavy files have no session list yet, and two projects with the same file name cannot be told apart. Add both before the facts are stored.
- A changed verify setting must make the stored facts of that project invalid; the cache key in spec section 5 does not cover it.
- The end of a background verify is read for omp only. In Claude Code and Codex it does not count, so the commit after it can be a false alarm.
- 40 of the 69 suspects were background jobs. Without reading job results the rule would miss them.
- All hits of a subagent are in turn 0, so the pane must show the time of a hit too.
- A first scan of a long period can take minutes, so progress and cancel matter.

## Decisions

1. A suspect counts only when the same agent commits after it with no clean check in between: accepted.
2. A narrower check after the last edit is enough; such commits are counted apart as "without the full verify": accepted.
3. Repeated review and unclear answers: the user judges the matches of their own sessions first.

Counts in Mkrew after decisions 1 and 2, same period:

| | Before | After |
|---|---|---|
| Suspects | 72 | 3 |
| Commits in the finding | 45 | 15 |
| Commits with only a narrower check | - | 30 |
