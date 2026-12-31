# 0015 - Only visible screen changes count as activity

- Date: 2026-10-07
- Status: accepted (amended by ADR 0155: a resize is not activity)
- Milestone: post-M13 fixes

## Context

SPEC §6 said a session is `working` while it is "producing output" and `idle` after
`idle_after_ms` (3 s) with no output. Oh My Pi and Claude Code send bytes at an idle prompt at
least every 3 s, and those bytes change nothing the user can see: cursor show/hide, OSC title
and progress sequences, synchronized-update markers, repaints of identical text. The user's
database had three omp sessions in `working` (source `screen`) for 882 s while they sat at a
static prompt, and the UI's elapsed counter kept going from the first output after spawn.

## Options

1. Count only output that changes the visible screen text (a hash of the visible cells'
   characters after each batch). Cheap, deterministic, needs no profile change.
2. alacritty damage tracking. Also flags cursor moves and mode changes, so the same false
   activity remains.
3. Per-agent ignore patterns for the invisible sequences. Breaks §2.1 (no per-agent code) and
   needs tuning for every agent release.

## Decision

Option 1. `Emulator::text_fingerprint` hashes the characters of the visible screen (no colors,
no cursor); `Actor::on_output` calls the state machine only when the fingerprint changed since
the last batch. The first batch always counts, so hook-only profiles still leave `starting`.
The send queue still sees every byte.

## Consequences

- SPEC §6 "Session states": `working` / `idle` are defined by visible text changes.
- Typing at a prompt echoes, so a session shows `working` for up to `idle_after_ms`.
- A frozen screen during a long silent tool call shows `idle`, as true silence already did.
- ~~A status-line clock that ticks once a minute causes a short `working` blip.~~ See the amendment.

## Amendment 2026-12-26: a clock is not activity

omp's status line can show a clock with seconds.
It changed the visible text every second, so four resting sessions stayed `working` for 47 minutes, a `done` from a hook would turn `working` again after the 10 s hook window, and queued sends waited.

- `text_fingerprint` counts the digits of `HH:MM` and `HH:MM:SS` as one fixed digit, for every agent.
  A clock that appears, moves or goes away is still a change.
- Rejected: letting only hooks set `working` for an agent that has hooks.
  Work the hooks do not report would not show.
- Limit: an elapsed time written as `MM:SS` looks the same.
  An agent that changes nothing else on the screen while it works shows `idle`.

## Amendment 2026-12-29: hours with one digit

omp writes the hours before 10:00 with one digit (`0:34:57`), which the first amendment did not match.
Resting sessions turned `working` at midnight and would have stayed so until 10:00.

- `H:MM:SS` is a clock too.
- `H:MM` is not: it is how a short elapsed time looks (`3:07`), and a working agent would show `idle`.
- The limit above now also covers an elapsed time written as `H:MM:SS`.

## Amendment 2026-12-31: an open omp question is not ended by the screen

omp redraws while its question waits, for example an elapsed time once a minute.
After the 10 s hook window each redraw turned `needs_input` into `working` and 3 s later `idle`, so the tab and the sidebar did not show that the agent waits.
In the user's database 22 of 45 omp questions open for more than 20 s left `needs_input` before the answer.

- omp's extension reports `busy` when the user answered, so its `needs_input` (`HookEvent::Asking`) stops the screen scan until omp's next state hook or the exit.
- Rejected: the same for every agent.
  Claude Code and Copilot fire no hook on an approval, so their sessions would show `needs_input` until the turn ends.
- Limit: when the `busy` hook is lost (the daemon does not answer), the session shows `needs_input` until omp's next hook.

## Amendment 2027-01-01: a redraw after a resize is not activity

A TUI redraws in several chunks after `session.resize`, so a resting session turned `working`, and a `done` one left the "Needs you" count until it was quiet again.

- For 500 ms (two `SCAN_GAP`s) after a resize to a new size, output is not classified.
  One scan at the end of the window moves the fingerprint baseline and reads the tail for a prompt: a partly drawn screen can show an old prompt line near the cursor.
  A prompt printed inside the window shows at most 500 ms after the last resize.
  A `needs_input` that the screen set, whose tail then holds no prompt, turns `working` and decays, as after any output.
  One that a hook set stays: a Copilot approval or a Claude question need not match any pattern.
  An open omp question keeps its state, since the screen is not read.
  The reflow itself moves the baseline too, and a resize to the same size does nothing.
  Each resize of a drag starts the window again.
- `starting` and `working` sessions are exempt: the first must leave that state, the second must not fall to `idle` early.
  A working session that finishes just before a resize stays `working` until `idle_after_ms` after the last redraw.
- A delivered `session.send` ends the window, and a resize opens none while a delivered text still waits for output: the redraw would release the next queued one.
- Limit: other work that starts inside the window shows as `working` up to 500 ms late, and work whose whole output lands inside it and then rests does not show.
- Limit: a hook's `needs_input` answered inside the window stays until the next output after it.
