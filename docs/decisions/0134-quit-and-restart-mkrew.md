# 0134 - Quit Mkrew and Restart Mkrew

- Date: 2026-12-26
- Status: accepted (SPEC §20J, §20L); extends ADR 0064
- Protocol: unchanged. Migration: none.

## Context

The only way out was "Quit UI (agents keep running)" (ADR 0064).
The daemon, the agents and the terminals stayed, and stopping them needed `mk daemon stop`.
The user wants to close Mkrew completely, or restart it, as in other applications.

## Decision

- "Quit Mkrew" and "Restart Mkrew" stop the daemon and every session with the UI.
  They are in the tray menu, the palette and the macOS menu.
- "Quit UI" stays, and so does what ✕ does.
  On macOS Cmd+Q still quits the UI only; its menu item is now named "Quit UI (Agents Keep Running)".
- One confirmation names what stops. Without a running session there is none.
- A live meeting can only be ended or the way out cancelled: no daemon is left to transcribe.
- The last saves reach the daemon before it is told to stop.
  While it stops, the UI does not connect, because that would start a new daemon.
- Restart starts the same exe with `--after-exit` and a pipe as its stdin.
  The new process waits for the end of that pipe, which the OS closes when the old process is gone.

## Alternatives

- gpui's `App::restart`: on Windows it needs PowerShell and passes on the DirectComposition variable that Mkrew sets for itself (ADR 0111); on macOS it uses `open`, which loses the environment (`MKREW_SOCKET`).
- Starting the new process without waiting: the old tray window still exists, so the new process takes itself for a second launch and exits.
- Restarting only the UI: rejected by the user; it does not replace a daemon that misbehaves.

## Consequences

- Shells and run commands without autostart are lost, and an agent's current turn is cut off.
- A daemon that hangs is not killed: Mkrew stays open and says that it did not stop.
- Phone access stops until the next start, because the daemon runs it.
