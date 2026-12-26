# 0135 - Agent Review

- Date: 2026-12-26
- Status: accepted (SPEC §5, §7, §11, §13, §15, §20P)
- Protocol: 70 to 71. Migration: 0028.

## Context

The user works with coding agents all day and cannot see which habits, rules or files make that work worse.
The transcripts of omp, Claude Code and Codex hold the answer, but they are large (548 MB for 14 days here) and private.
The design is `docs/superpowers/specs/2026-12-26-agent-review-design.md`; its rules were checked on the real history (`2026-12-26-agent-review-gate.md`).

## Decision

- **Rules count, an agent judges.** A scan costs no tokens. An agent reads a finding only after a click.
- **Facts, not text.** SQLite holds counts, times, turn numbers and file names. The agent's answer is the only free text, and it can be deleted.
- **A scan is saved in one transaction at its end.** Cancel leaves the old results whole. A transcript is read again only when its size, its time, the rules version or the project's verify commands changed.
- **Findings are computed when asked**, so a new rule needs no migration of findings.
- **The user sees the prompt before it is sent**, and exactly that text goes back in `agent_review.assess`. Excerpts are off by default per project, masked, and can be left out one by one.
- **The agent runs as meeting summaries do** (ADR 0133): `ask`, else `oneshot`, in the scratch folder, with the transcript marked as data. `omp` and `codex` have only `oneshot`, so they keep the tools of that command.
- **Mkrew changes no file.** Applying opens a normal session with the proposal as its prompt. The answer's target must be inside the project, or one of the user's own rules files when the finding is about all projects; `.git` and links that lead out are refused.
- **The comparison gives averages per session**, needs 5 sessions on each side, and calls a change under 20% no clear change. It never names a cause.
- **A pane, not a dialog.** Reading findings takes time and the change runs in a session beside them, so it is a leaf like the diff: one per workspace, with one shared state because a scan covers every project. The prompt and the project settings are pages of its right side.
- **The app places the session of a change**, as it does for every session it starts; the daemon makes no tab, else the session would be in two.
- **A turn is found in the Chat view by its time**, because that view can start in the middle of a transcript and counts from there.

## Consequences

- New verify commands make the facts of a project useless, so saving them starts a scan.
- An older app drops a `{"review": true}` leaf from a layout with a log line.

- The first scan of 14 days reads everything once: 18.1 s for 484 files and 548 MB in a release build. 60 days with cold files took 474 s before, so a scan runs beside everything else, shows its progress and can be cancelled.
- A new version of the rules reads every transcript again.
- Facts are deleted 90 days after the last activity of a session.
- Sessions without a user are not counted. For Codex this rests on `source: "exec"`, which nobody could check here.
- Stopping the daemon cancels a scan; an answer that comes after "Clear all data" is dropped.
- Masking is an extra layer. Names of people and clients can stay in an excerpt, so the app must not call it anonymous.
- `mk web` refuses the requests and does not forward the event.
