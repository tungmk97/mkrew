# 0150 - Floating transcript

- Date: 2026-12-30
- Status: accepted (amends ADR 0132; SPEC §20O)
- Protocol and migration: none.

## Context

During a call the user had to split the screen between the call app and Mkrew to read the transcript.

## Decision

- One small window shows the live meeting's words, above other windows, with a button back to the pane.
- It is a GPUI `WindowKind::PopUp` window that gets a resize border and a taskbar button from Mkrew.
  A normal GPUI window opened without the keyboard does not become topmost: Windows accepts the call and ignores it.
  A pop-up is topmost from the start, takes no focus, and can still be unpinned and pinned again.
- It is not a `HostId`: it has no tabs, panes or workspace.
- A pane and the window each hold a `Reader`, so they scroll and select apart and either may close first.
- It is hidden from screen sharing with `SetWindowDisplayAffinity`, on by default (`[meeting] hide_from_sharing`).
  When Windows refuses, the window says so and still opens.

## Consequences

- The text of the live meeting is held twice while both are open.
- The user's own screenshots do not show the window while the setting is on.
- GPUI shows a window before Mkrew can hide it from capture: a viewer may see an empty frame with the title "Mkrew transcript" for a moment, never words.
- The setting is a request to Windows, not a security boundary, and it does not cover the Mkrew window.
- "Me" rows have no translation, so the `VI` choice shows their original.
