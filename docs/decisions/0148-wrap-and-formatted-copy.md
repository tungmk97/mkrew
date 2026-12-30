# 0148 - Wrapped Markdown source and formatted copy

- Date: 2026-12-30
- Status: accepted (amends ADR 0028 and ADR 0072; SPEC §12A)
- Protocol and migration: none.

## Context

A new note opens in Source, and its long lines ran out of the pane.
Copy in the Markdown preview gave plain text only, so headings, bold text, code and nested lists were lost in every paste.

## Decision

- The editor's list has one item per drawn row, not per line (`mkrew_ui::wrap::Rows`), so it stays a `uniform_list` with rows of one height.
  The text of the file never gets line breaks from this.
- Only Markdown files wrap; code keeps its horizontal scroll.
- ↑, ↓, PgUp and PgDn go by drawn rows; Home and End go by lines.
- Ctrl+C in the preview puts two forms on the clipboard: Markdown as text, and HTML (`mkrew_ui::rich_copy`).
- A block that is selected whole gives its own source; a part of a block is written again from the parsed page.
- Text inside one code block, or in one style inside one block, has no Markdown marks in the text form, so a copied command runs as it is.
- Windows only for the HTML form: gpui 0.3.7 writes no HTML, so `desktop::copy_rich` writes both forms itself.

## Consequences

- Chat and the omp transcript still copy plain text.
- macOS and Linux get the Markdown form only.
- Copy in Source gives the Markdown text without HTML.
- The rows are cut again on each edit, for the whole file.
