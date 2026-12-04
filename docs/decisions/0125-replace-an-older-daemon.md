# 0125 - The UI replaces an older daemon

- Date: 2026-12-04
- Status: accepted (SPEC §7); amends ADR 0071
- Protocol: unchanged. Migration: none.

## Context

On macOS, after the in-app update the new window often showed "client speaks protocol N, daemon speaks N-1; restart the daemon" and stayed there.
It retried every 30 s and got the same answer each time; only a manual `mk daemon stop` helped.

The macOS update runs `mk daemon stop`, swaps the bundle, starts the new app and quits.
The old window loses its connection when the daemon stops and retries 1 s later, starting a daemon if none answers.
If it is still there (a slow quit, an unsaved-changes prompt) it can start a daemon from the old bundle.
A Gatekeeper-translocated old app always does: its translocated path still points to the old bundle (`Mkrew.app.old`) after the swap.
The same dead end follows any other way an old daemon outlives its app (a new `Mkrew.app` copied over a running one, a crash during the update).
The exact path on the user's Mac was not reproduced here (no Mac); the logs would show which daemon started when.

## Decision

1. While `updating`, the window schedules no reconnect.
   When the update fails or is cancelled, the window connects again if it lost its connection.
2. This computer's window, refused with `version_mismatch` by a daemon whose protocol is lower than its own, stops that daemon and starts its own.
   It reads the daemon's protocol from the refusal text ("daemon speaks N", unchanged since protocol 1), greets it with that version and sends `daemon.stop`.
   Neither request has changed its wire form since protocol 1, so this works against every released daemon.
   It then waits up to 15 s for the daemon's instance lock, like `mk daemon stop`, and connects or spawns as usual.
   Agents resume in the new daemon (ADR 0017), as after any update.
3. A newer daemon is left alone: the window that is older shows the message, as before.
   Machine windows are unchanged: they never stop a remote daemon.

## Consequences

Opening a newer Mkrew while an older daemon runs restarts the agents' processes, as the Windows installer already does.
`mkrew_ui::connect::connect_with` takes the launcher, so a test runs it against a fake protocol-1 daemon.
