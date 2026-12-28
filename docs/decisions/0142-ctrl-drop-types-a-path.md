# 0142 - A Ctrl drop types the path into the chat

- Date: 2026-12-28
- Status: accepted (SPEC §10, §20B.5; amends ADR 0108)
- Protocol: none. Migration: none.

## Context

Since ADR 0108 a Files tree row dropped on an agent's pane opens the file in a split; only the composer takes the path.
The composer is a small target, so the user kept getting a new pane when the file was meant for the chat.

## Decision

- A plain drop stays as it is.
- With Ctrl held (Cmd on macOS, where Ctrl + click is a right click) at the drop, a file or folder row dropped anywhere on a session pane types its path, as a drop on the composer does, with no Enter.
- The whole pane lights up instead of one half, and follows the key while the pointer rests.
- Shell panes take it too and get the bare path.
- Ctrl changes nothing for other drags and on panes that are not sessions.

## Rejected

- The middle of the pane types and the edges split: it changes what a plain drop does, and the user asked to keep that.
