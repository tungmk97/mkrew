# 0123 - Database pane: SQLite and PostgreSQL connections owned by the daemon, drawn as a fifth leaf

- Date: 2026-12-03
- Status: accepted (amends ADR 0108 and 0111: leaf kinds; adds the first OS keyring use)
- Milestone: none (human request 2026-12-02, spec `docs/superpowers/specs/2026-12-02-db-pane-design.md`, plan `docs/superpowers/plans/2026-12-02-db-pane.md`)
- Numbers: 0123 was free on master (0124 was taken meanwhile), migration 0024, protocol 66.

## Context

Tern has a Database block (a port of DB Browser for SQLite), and the user wants the same next to the agents: see the data an agent wrote, run queries and edit cells.
The user also wants servers, starting with PostgreSQL.
Connections must belong to a workspace, and the app must not get heavier or use more RAM when no database pane is open.
ADR 0108 made a pane a typed leaf of the split tree, so a database can be one more leaf.

## Decision

- **A fifth leaf.**
  A leaf can be `{"db": "<connection id>", "id": "<pane id>"}` (`Leaf::Db`, key `PaneKey::Db(id)`).
  The daemon keeps it like a web leaf.
  Protocol 66, because an older UI would drop the leaf and write the layout back without it.
- **Drivers run in the daemon.**
  `mkrew-daemon::db` has an `Engine` enum over `rusqlite` and `tokio-postgres` (with `tokio-postgres-rustls`).
  One connection per pane, opened on its first request and closed with the pane.
  A connection dropped by the server is opened again by the next request.
- **Twelve `db.*` requests.**
  `db.test`, `db.tables`, `db.page`, `db.query` and `db.write` run beside the connection's read loop like `fs.search`, so a slow query never blocks terminals, and `db.cancel` reaches it.
  The phone page of `mk web` is refused every `db.*` request.
- **Connections belong to a workspace.**
  Migration 0024 adds `db_connection` and `db_pane`; archiving a project keeps its connections.
- **Secrets.**
  The OS keyring (`keyring` 3.6: Windows Credential Manager and macOS Keychain) under service `mkrew`, user `db/<id>`; or a variable of the workspace env file (`env_password`, `env_url`); or none.
  A secret is never in the store, the layout, logs or errors.
  `redact_url` is an allow-list: an error shows `<scheme>://***` for a URL, or the setting names as `key=***`, and never a value.
  This is the first keyring use; other settings keep their `*_env` variables.
  A PostgreSQL connection needs a user, unless its source is "Full URL from env var".
- **Reading.**
  Pages are 500 rows, an Execute result holds 10,000 rows, a reply 8 MiB, a cell 16 KiB (`Cell::Long` beyond, read-only).
  The 8 MiB is one budget per reply, shared by all statements of an Execute; a statement the budget starved says "rows not sent (reply size limit)".
  PostgreSQL pages and counts run in a transaction with `SET LOCAL statement_timeout` (30 s and 2 s).
  A count past 2 s shows "of many" on both engines.
  At the row or byte cap PostgreSQL drains the rest of the result instead of cancelling, because a cancel can hit the next statement or roll back a `RETURNING` write.
- **Stop.**
  Stop cancels the running request and every request already waiting for that connection, and the log shows "Stopped." in the neutral colour.
  Requests started after the Stop are not affected.
- **Writing.**
  Edits stage in the pane and go in one transaction with an optimistic check per cell (`IS NOT DISTINCT FROM` the loaded value); one conflict rolls back all, and the cell offers Reload row and Keep mine.
  Key columns (and `rowid`) are read only in the grid ("Key columns are read only"): a key edit together with another edit in the same row could never be written.
  The cell editor commits on blur (Tab and Shift+Tab move to the next cell); a cleared number cell is NULL.
- **Read-only connections.**
  SQLite opens with `SQLITE_OPEN_READ_ONLY`; PostgreSQL sets `default_transaction_read_only=on` in the connection options, so `RESET ALL` does not undo it.
  PostgreSQL read-only guards against mistakes; a read-only database role enforces it.
- **SSL.**
  `prefer` tries TLS and, after a failed handshake, retries once without it.
  `require` never falls back, encrypts, and does not verify the certificate (libpq's meaning).
  `disable` never uses TLS.
- **Keys.**
  Ctrl+S writes, Ctrl+Enter executes, Ctrl+Alt+Enter executes the statement at the caret (Cmd+Alt+Enter on macOS), Ctrl+F filters in any column.
  Ctrl+Shift+Enter is not used: it is OpenComposer.
- **Saved state.**
  A pane's SQL tabs and Browse state are saved 1 s after the last change, and flushed when the pane leaves and when the app quits.
  Staged cell edits are not saved: closing a pane, a tab or a workspace asks "Discard {n} unsaved changes?", and quitting the app loses them.
- **Colours.**
  The dark `syntax_keyword` token is now `0xB69CF8` (it looked white next to plain text in SQL); the Files editor in dark takes the same colour.
  mkrew-ui-design rule 11 and ui-reviewer check 9 exempt data grid cells from the hover rule (a selection surface).

## Alternatives

- Drivers in the UI process: connections are lost on restart and the list is split between two processes.
- A separate `mkrew-db` process: frees memory when unused, but adds a binary to ship and an IPC pattern the repo does not have.
- A `dyn Engine` trait object: needs `async_trait` for two engines; an enum is enough.
- `statement_timeout` for the whole connection: it would also limit Execute, which has Stop.
- Certificate verification in `require`: breaks most hosted PostgreSQL with private CAs; `verify-full` is future work.
- Letting a key cell be edited: a key edit and another edit in one row cannot both be written with the old key.

## Consequences

- Protocol 66: restart the daemon after the update.
- The daemon gains `tokio-postgres`, `tokio-postgres-rustls` and `keyring`.
  Size change of `mkrew-daemon.exe`: not measured (disk); a HUMAN_CHECKS item measures it.
- Linux has no keyring (env or none only): the dialog hides the Password choice there.
- Staged cell edits are lost when the app quits.
- A page or write refuses while an Execute transaction has written something.
  A transaction that has written nothing is ended by the page: its snapshot, advisory locks and `SET LOCAL` values are lost, but no data.
  The check needs PostgreSQL 10 or newer.
- The PostgreSQL path (catalog queries, TLS, timeouts) was never run against a server during the build; `postgres_conforms` runs with `MKREW_TEST_PG_URL` and a HUMAN_CHECKS item asks for it.
- Not built: MySQL, SQL Server, MongoDB, the Structure area, New Record, row delete, export, undo after Write (spec section 11).
