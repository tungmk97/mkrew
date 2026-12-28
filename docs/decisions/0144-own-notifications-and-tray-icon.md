# 0144 - Notifications and the tray icon look like Mkrew

- Date: 2026-12-28
- Status: accepted (SPEC §3, §8, §20J; amends ADR 0064 and ADR 0079)
- Protocol: none. Migration: none.

## Context

Windows toasts were shown under PowerShell's app id, so their header read "Windows PowerShell".
Needs input and Done looked the same.
While an agent worked or waited, the tray icon was a plain colored dot that did not say whose it was.

## Decision

- Toasts use the app id `Mkrew`.
  When the OS notifier starts, it writes `DisplayName` and `IconUri` under `HKCU\Software\Classes\AppUserModelId\Mkrew`.
  This needs no Start Menu shortcut and no COM activator, because a click still opens a `mkrew://` link (ADR 0079).
- The pictures are built into the daemon and written to `%LOCALAPPDATA%\mkrew\toast`, because Windows reads them from files.
  The folder does not follow the data dir, so a test or dev daemon cannot leave the icon pointing into a deleted folder.
- A session's toast shows Mkrew's icon with an amber "!" (needs input) or a green check (done), and an Open button.
- Each toast is tagged with its session id, so a newer one replaces the older one in the Notification Center.
- The tray icon is always Mkrew's own icon.
  Working and needs you add a dot in the state's color at its bottom right.

## Alternatives

- A toast window drawn by Mkrew: it would ignore Do Not Disturb and the Notification Center, and the daemon has no window.
- An app id on the Start Menu shortcut: only the installer could set it, so a dev build would have no name.

## Consequences

- Windows lists Mkrew as its own app in Settings > Notifications, so it can be silenced without touching PowerShell.
  Choices made there for PowerShell no longer apply to Mkrew.
- Uninstalling leaves the registry key and the pictures, as it does the `mkrew://` key.
- macOS and Linux are unchanged.
