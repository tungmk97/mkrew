# 0151 - Small developer tools in a pane

- Date: 2026-12-30
- Status: accepted
- Milestone: none (outside the milestone loop)

## Context

The goal is that a developer opens only Mkrew while working.
Formatting JSON, hashing a text or reading a JWT still needed a web page or another app, and a web page gets the pasted token.

## Options

1. A pane with the tools, opened from the palette and the `+` row - pros: room for long texts, sits beside a terminal / cons: one more pane kind; chosen.
2. Palette commands that change the clipboard - pros: the smallest change / cons: a long result, an error or a choice has no place; rejected.
3. A right click on selected text - pros: no copy and paste / cons: must be built into the terminal, files and databases one by one; possible later on the same logic.

## Decision

- The logic is pure and in `mkrew_core::tools`; the UI runs it on the background executor.
  There is no protocol, daemon or database change.
- The tools are an enum and a `match`, not plugins.
- JSON is laid out token by token instead of parsed and printed again, because that would round large numbers and drop duplicate keys.
- Nothing typed in a tool is saved or logged, so a restart brings back the pane and the tool, not the text.
  The types that hold it have no `Debug`, and error messages never quote it.
- The SQL editor's drawing moved to `shell/plain_editor.rs`, which both panes use.
- "Tools: Open" has no default key: the free combinations belong to the terminal.

## Consequences

- An older Mkrew drops a Tools leaf from a layout with a warning.
- Every crate was in the tree already.
- The editor shows and copies lines with LF ends, so Hash and the encoders have a choice for CRLF; exact bytes of a file need the file hash of part 2.
