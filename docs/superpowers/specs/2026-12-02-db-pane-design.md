# Database pane (part 1: core, SQLite and PostgreSQL) - Design

- Date: 2026-12-02
- Status: implemented (2026-12-03); approved by the user (2026-12-02). Plan: `docs/superpowers/plans/2026-12-02-db-pane.md`.
- ADR: 0123 (free at the time of writing; re-check `docs/decisions/` when the plan starts).
- Protocol: 65 -> 66 (`db.*` requests, `Leaf::Db`). Migration: 0024 (`db_connection`, `db_pane`).
- SPEC sections to update with the implementation: new §20N (Database pane), §5 (store), §7 (protocol), §10 (`+` row), §13 (new commands), §14 (new tokens, if any).

## 1. Problem

The user wants a database view in Mkrew, modeled on Tern's Database block.
Hovering `+` in the tab strip offers one more item that opens a database connection.
The connection shows as a pane, and its UI follows Tern.

Tern's block is SQLite only (a port of DB Browser for SQLite).
The user also wants servers: PostgreSQL, MySQL, SQL Server and MongoDB.

Purpose, in the user's words and choices:

- See the data an agent wrote, run queries, and edit cells in the grid with Write Changes / Revert.
- Connections belong to a workspace (project), not to the whole app.
- The app must not get noticeably heavier or use more RAM when no database pane is open.

## 2. Decomposition

The work is four parts, each with its own spec, plan and branch.

| Part | Scope | Status |
|---|---|---|
| 1 | Core: `Leaf::Db`, `+` item, connection picker and dialog, secrets, daemon engines, Browse with cell editing, Execute; engines SQLite and PostgreSQL | This spec |
| 2 | MySQL (`mysql_async`) and SQL Server (`tiberius`) engines on the same `Engine` trait; almost no UI change | Spec later |
| 3 | MongoDB (`mongodb`): its own UI (collections, JSON filter, document tree) inside the same pane frame | Spec later |
| 4 | Structure area (schema tree), New Record, delete rows, export CSV / JSON, undo after Write | Spec later |

Part 1 builds every shared piece; parts 2 to 4 add engines or areas to it.

## 3. Evidence

- Tern's Database block ([bitdoze review](https://www.bitdoze.com/tern-terminal/), [SDK docs](https://docs.stencil.so/tern/scripts/sqlite.html)): a header with the database path and a segmented control `Structure · Browse · Execute · Pragmas`; Undo, Revert and Write Changes on the right.
  Browse: a table picker, a row-number gutter, a Filter field per column, "Filter in any column", paging with "Go to row".
  Execute: SQL tabs, Execute with its shortcut, "Results · N rows", a log strip at the bottom ("Execution finished without errors. Result: 8 rows returned in 0ms").
  Changes are staged and written by Write Changes.
- The repo already has `tokio` (UI and daemon), `rustls` 0.23, `ring` and `rusqlite` 0.40 bundled (daemon and store), so the new crates add only drivers.
- `plus_row.rs`: `RowItem::{Agent, Shell, Note, Browser, More}` and `NewKind`; the Browser item (ADR 0111) is the pattern for a new leaf with a `+` item.
- `split.rs` `Leaf::{Session, File, Diff, Web}`; the layout is untagged JSON in `terminal_tab.layout`, so a new leaf needs no migration, but an older UI drops an unknown leaf, so the protocol version must change (ADR 0111).
- Secrets today come only from environment variables (`[jira] api_token_env`, `[voice] api_key_env`); there is no keyring.
- `mkrew_core::run::parse_env` reads a `.env` file; run commands keep `env_file` relative to the project folder (ADR 0049).
- `highlight.rs` uses `syntect` with its default syntaxes, which include SQL; `editor.rs` `Editor` is the Files editor.
- Reusable widgets in `shell/widgets.rs`: `segmented` / `segment`, `search_box`, `dropdown_trigger`, `icon_button`, `kbd`, `caret_field`, `empty_state`, `menu_panel`, `toggle`; `shell/path_field.rs`; `shell/confirm_prompt.rs`.
- Size estimates (not measured): `tokio-postgres` adds about 1 to 2 MB to the daemon executable; parts 2 and 3 add about 7 to 11 MB more.

## 4. Decisions

| Question | Decision |
|---|---|
| Engines in part 1 | SQLite and PostgreSQL |
| What part 1 does | Browse, Execute, cell editing with Write Changes / Revert |
| Where connections live | Per workspace (project) |
| Where drivers run | In the daemon (approach A); the UI talks `db.*` over the socket |
| Password storage | OS keyring, or an environment variable, or none |

Approaches considered for where drivers run:

- **A. In the daemon (chosen).**
  The connection list must live in the daemon store anyway, the daemon already has `tokio` and `rusqlite`, connections and running queries survive a UI restart and serve detached windows, and `mk web` or agents can use them later.
- B. In the UI process: the UI loses its connections on restart and the connection list would be split between two processes.
- C. A separate `mkrew-db` process started on demand: frees all memory when the last pane closes, but adds a binary to package and a new IPC pattern the repo does not have.

## 5. Architecture

```mermaid
flowchart LR
  subgraph UI[mkrew-ui]
    PR["+ row: Database"] --> PK[Connection picker / dialog]
    PK --> LEAF["Leaf::Db pane"]
    LEAF --> VM["db_view.rs (pure model)"]
    VM --> RP["shell/db_pane.rs (render)"]
  end
  subgraph D[mkrew-daemon]
    H["db/mod.rs: one handle per pane"] --> E{{trait Engine}}
    E --> S[sqlite.rs: rusqlite]
    E --> P[postgres.rs: tokio-postgres + rustls]
    H --> ST[(store: db_connection, db_pane)]
    H --> KR[SecretStore: OS keyring]
  end
  VM -- "db.* (protocol 66)" --> H
```

| Unit | Job |
|---|---|
| `mkrew-core::db` | Pure: `DbKind`, `ConnSpec`, `Cell`, `Page`, `Edit`, the filter parser, the statement splitter, and the SQL builder for pages and updates per dialect. No I/O. |
| `mkrew-store` | Migration 0024 and the `db_connection` / `db_pane` queries. |
| `mkrew-daemon::db` | `trait Engine` (`tables`, `page`, `query`, `apply`, `cancel`), `sqlite.rs`, `postgres.rs`, the per-pane handle table, `SecretStore`. |
| `mkrew-protocol` | The `db.*` requests and replies; `PROTOCOL_VERSION` 66. |
| `mkrew-ui::split` | `Leaf::Db { db: Ulid, id: Ulid }` (`db` = connection id, `id` = pane id), `PaneKey::Db(id)`. A leaf without `id` is dropped with a warning like any bad leaf. |
| `mkrew-ui::plus_row` | `RowItem::Database`, `NewKind::Database`, after Browser. |
| `mkrew-ui::db_view` | Pure pane model: area, table, page, filters, sort, SQL tabs, pending edits, conflicts, request `seq`. |
| `shell/db_pane.rs` | Draws the pane inside `pane_frame`. |
| `shell/db_connect.rs` | The `+` picker and the connection dialog. |

Engine rules:

- One connection per pane, opened on the pane's first request and closed when the pane closes.
- SQLite calls run in `spawn_blocking`.
- Each request runs in its own task; a panic in one fails only that pane's request and closes its connection.
- Connect times out after 10 s and a Browse page after 30 s; Execute has no timeout (the user has Stop).

## 6. Protocol 66

| Request | Reply |
|---|---|
| `db.list {project}` | connections of the project, each with `has_password: bool`; never a secret |
| `db.save {project, connection, password?}` | the saved connection; `password` only when `secret = keyring` and the user typed one |
| `db.remove {id}` | ok; deletes the keyring entry and the connection's `db_pane` rows |
| `db.test {connection, password?}` | ok or the error text, without saving |
| `db.tables {pane, connection}` | tables and views with their columns, primary key, column types, and whether each is editable |
| `db.page {pane, table, offset, limit, filters, global, sort, seq}` | `{columns, rows, total: Some(n) or None, seq}` |
| `db.query {pane, sql, seq}` | per statement: rows (at most 10,000) or affected count, time, error with line; `truncated` flag |
| `db.cancel {pane}` | ok |
| `db.write {pane, edits}` | ok, or `Conflict {edit, current}`, or the error |
| `db.pane_save {pane, tabs, browse}` | ok |
| `db.close {pane, forget}` | ok; `forget` deletes the `db_pane` row |

`Cell` on the wire: `Null | Text(String) | Number(String) | Blob(len)`.

## 7. UI

The pane sits in `pane_frame` like every pane (grip, focus stripe, gap).
Every color, spacing, radius and font size comes from `theme.rs` (SPEC §14); interactive elements are widgets or `.pressable(..)`.

### 7.1 Header

- Left: a database icon, the muted prefix (`host:port/` or the SQLite folder) and the database name in MEDIUM weight.
- A `segmented` control `Browse · Execute`.
  Tern's Structure is part 4; Pragmas is SQLite only and dropped.
- Right: Revert (icon button, tooltip with its shortcut), **Write Changes · N** with `Ctrl+S` (disabled with no pending edit), and a `⋯` menu: Refresh schema, Edit connection, Disconnect.

### 7.2 Browse

- Toolbar: a table / view `dropdown_trigger`, Refresh, Clear filters, and a `search_box` "Filter in any column" with `Ctrl+F`.
- Grid: a muted row-number gutter, column names (foreign-key columns in italic, as in Tern), a Filter row with one field per column, numbers right-aligned in the mono font, `NULL` in muted italic, `<blob 1.2 KB>` for blobs.
- Rows are virtual (`uniform_list`); a page holds 500 rows.
- Footer: first / previous / next / last, `1 - 500 of 12,480`, and a "Go to row" field.
  A PostgreSQL count runs with a 2 s statement timeout; past it the footer says `of many`.
- Clicking a column header cycles its sort: ascending, descending, off (one column at a time).

### 7.3 Cell editing

- Double-click or Enter opens a `caret_field` in the cell; Enter stages the value, Esc cancels.
- A staged cell has an accent tint and a `✎` mark.
- The cell's context menu: Set NULL, Revert cell.
- Read only, with a tooltip saying why: blobs, tables without a primary key (SQLite tables use `rowid` unless `WITHOUT ROWID`), views, and read-only connections.

### 7.4 Execute

- A row of SQL tabs (`SQL 1 ×`, `+`).
- The primary **Execute** button with `Ctrl+Enter` runs the editor, or the selection when there is one; Execute line runs the statement at the caret; Stop shows while a query runs.
- The SQL editor is `Editor` with `highlight.rs` SQL highlighting.
- Results: `Results · N rows` above the same grid, read only, holding at most 10,000 rows (`showing first 10,000`).
- A mono log strip at the bottom with a left bar in success or danger color: one line per statement (rows returned or affected, time), and the line of the failing statement.
- SQL tabs and the Browse state are saved through `db.pane_save` (debounced 1 s) and come back after a restart.

### 7.5 States

- Connecting: the orbit mark and `Connecting to <name>…`.
- Connection failed: `empty_state` with the error, Retry and Edit connection.
- Password missing (keyring entry gone): a password field in the pane.
- No tables: `empty_state`.
- Connection removed: `empty_state` with Close.
- Closing the pane with pending edits: `confirm_prompt`.

### 7.6 `+` row, picker and dialog

- `RowItem::Database` after Browser in `plus_row_items`; tooltip "New database pane".
- A click opens a popover (`menu_panel`): the workspace's connections (kind icon, name, muted host or path), then **New connection…**.
  Picking one opens the pane like the Browser item does (a new tab in a Space window, a split in a detached window); dragging the item works like the other items.
- The dialog: a `segmented` `SQLite · PostgreSQL`, Name, then:
  - SQLite: Path (`path_field` with Browse…), Read-only.
  - PostgreSQL: Host, Port (5432), Database, User, Password source (Password / From env var / Full URL from env var / None), SSL (disable / prefer / require), Read-only.
- **Test connection** (secondary, shows the result on one line) and **Save** (primary).
- The palette lists "Database: New connection…" and one "Database: Open <name>" per connection.

## 8. Data flow

### 8.1 Browse

- The SQL builder in `mkrew-core::db` quotes identifiers per dialect and binds every value as a parameter; no value is ever concatenated into SQL.
- PostgreSQL pages select `col::text` for each column, so every type (uuid, jsonb, arrays, enums, PostGIS) shows without a per-type mapping; column types from the catalog decide alignment and casts on write.
- SQLite reads `ValueRef` and maps it to `Cell`.
- `ORDER BY` the sort column, then the primary key (or `rowid`), so pages are stable.
- Typing in a filter waits 200 ms; every reply carries the request's `seq`, and the model drops replies older than the newest request.

Filter syntax (a subset of Tern's):

| Input | Meaning |
|---|---|
| `abc` | contains, case-insensitive (`ILIKE` on PostgreSQL over `col::text`, `LIKE` on SQLite) |
| `=x`, `!=x`, `>x`, `<x`, `>=x`, `<=x` | comparison |
| `a~b` | between `a` and `b`, inclusive |
| `NULL`, `!NULL` | is null, is not null |

The global filter is an OR of "contains" over every column.

### 8.2 Execute

- The statement splitter in `mkrew-core::db` understands quotes, `--` and `/* */` comments and PostgreSQL `$tag$…$tag$` bodies; it also finds the statement at the caret.
- Statements run in order and autocommit.
- PostgreSQL uses the simple query protocol (text values, any type) and streams rows; at 10,000 rows it stops reading and cancels the rest, so memory stays bounded.
- Stop sends `db.cancel`: PostgreSQL `CancelToken::cancel_query`, SQLite `InterruptHandle::interrupt()`.

### 8.3 Writing pending edits

Pending edits live in `db_view`, for the whole pane, and survive switching tables.

```mermaid
sequenceDiagram
  participant UI as db_view (pending edits)
  participant D as daemon db
  participant DB
  UI->>D: db.write [{table, key, col, old, new}...]
  D->>DB: BEGIN
  loop each edit
    D->>DB: UPDATE t SET c=$new WHERE pk=$key AND c IS NOT DISTINCT FROM $old
    alt affected != 1
      D->>DB: ROLLBACK
      D-->>UI: Conflict {edit, current value}
    end
  end
  D->>DB: COMMIT
  D-->>UI: Ok, then the page reloads
```

- SQLite uses `IS` for the null-safe compare.
- A conflict rolls back the whole write; the cell turns danger-tinted with the tooltip `Changed since loaded: now X` and two actions, Reload row and Keep mine (Keep mine stages the edit again with the current value as `old`).
- Types: PostgreSQL binds text and casts `$1::<column type>`, so the database reports a wrong value; SQLite follows the column's type affinity (numeric affinity parses to integer or real, otherwise text).
- Revert discards every pending edit, asking first when there is at least one.
- Pending edits are not saved: closing the pane asks, quitting the app loses them.

### 8.4 Read-only connections

- PostgreSQL sets `default_transaction_read_only = on` on connect; SQLite opens with `SQLITE_OPEN_READ_ONLY`.
- The grid is read only and a write in Execute shows the database's error.

## 9. Storage and secrets

### 9.1 Migration 0024

```sql
CREATE TABLE db_connection (
  id         TEXT PRIMARY KEY,                         -- ulid
  project_id TEXT NOT NULL REFERENCES project(id),
  position   INTEGER NOT NULL,
  name       TEXT NOT NULL,                            -- unique per project
  kind       TEXT NOT NULL,                            -- 'sqlite' | 'postgres'
  path       TEXT,                                     -- sqlite: relative to the project folder or absolute
  host       TEXT,
  port       INTEGER,
  database   TEXT,
  user       TEXT,
  ssl        TEXT NOT NULL DEFAULT 'prefer',           -- 'disable' | 'prefer' | 'require'
  read_only  INTEGER NOT NULL DEFAULT 0,
  secret     TEXT NOT NULL DEFAULT 'none',             -- 'none' | 'keyring' | 'env_password' | 'env_url'
  env_file   TEXT,                                     -- relative to the project folder, e.g. '.env'
  env_key    TEXT,                                     -- e.g. 'PGPASSWORD' or 'DATABASE_URL'
  UNIQUE (project_id, name)
);
CREATE TABLE db_pane (
  id            TEXT PRIMARY KEY,                      -- the leaf's pane id
  connection_id TEXT NOT NULL REFERENCES db_connection(id),
  tabs          TEXT NOT NULL DEFAULT '[]',            -- JSON: SQL tabs
  browse        TEXT NOT NULL DEFAULT '{}'             -- JSON: table, filters, sort
);
```

### 9.2 Secret sources

| `secret` | Behavior |
|---|---|
| `keyring` | The dialog sends the typed password once in `db.save`; the daemon stores it with the `keyring` crate (Windows Credential Manager, macOS Keychain) under `mkrew/db/<id>`. |
| `env_password` | `env_key` read from `env_file` through `mkrew_core::run::parse_env`, or from the daemon's environment when `env_file` is empty. |
| `env_url` | `env_key` holds a whole `postgres://` URL; host, port, database, user and SSL fields are ignored. |
| `none` | SQLite, or PostgreSQL with trust or `.pgpass`. |

- `SecretStore` has the keyring implementation and an in-memory one for tests, so tests never touch the real credential store.
- Linux has no keyring backend (ponytail: secret-service pulls in D-Bus; add it when Linux users ask); the dialog hides the Password choice there.
- A secret is held in a `Secret` newtype whose `Debug` prints `***`.
- A secret never appears in the store, the layout JSON, `db.list`, logs, tracing, error messages or toasts; an `env_url` URL is shown with its password replaced by `***`.

### 9.3 Lifecycle

- Removing a connection deletes its keyring entry and its `db_pane` rows; an open pane shows "Connection removed".
- Archiving a project (`project.archive`, the only project removal there is) keeps its connections and keyring entries, so unarchiving brings them back; `db.list` of an archived project still answers.
- Closing a pane sends `db.close {forget: true}`.
- On daemon start, `retention.rs` deletes `db_pane` rows that no saved layout references.
- SQLite opens without `SQLITE_OPEN_CREATE` (a missing file is "File not found") and with `busy_timeout` 5 s, so an agent writing at the same time does not fail the read.

## 10. Testing

No test calls a real agent or the network.

| Layer | Tests |
|---|---|
| `mkrew-core::db` | SQL builder for both dialects (identifiers with quotes, spaces and keywords; bound parameters; `ORDER BY` with the key; null-safe updates) as hand-written `.snap` files; filter parser (each form, bad input); statement splitter (`;` in strings, comments, `$$` bodies, statement at caret). |
| Engines | One conformance suite over `trait Engine`. Always against SQLite on a temp file: paging, filters, sort, count, a successful write, a conflict that rolls everything back, a table without a key is read only, read-only connection, the 10,000-row cap, `cancel` stopping a long recursive CTE, a missing file. Against PostgreSQL only when `MKREW_TEST_PG_URL` is set; skipped otherwise. |
| Secrets | In-memory `SecretStore`; `env_password` and `env_url` from a temp `.env`; a secret absent from `Debug`, `db.list` and error text. |
| Store | Migration 0024 on an empty and on a populated database; `UNIQUE (project_id, name)`; removing a connection removes its `db_pane` rows. |
| Daemon e2e | `tests/daemon/db.rs`: `db.save` → `db.page` → `db.write` → `db.close {forget}` on SQLite through the real socket; orphan `db_pane` rows pruned on start; protocol 66 refuses an older client. |
| UI (pure) | `db_view`: stage, change and revert edits, the pending count, stale `seq` dropped, conflict and Keep mine; `plus_row_items` with `Database`; `Leaf::Db` serde round trip and a leaf without `id` dropped. |
| Smoke (Windows) | `scripts/smoke.ps1` with a sample SQLite file: `+` → Database → New connection → Browse → filter → edit a cell → Write → Execute with and without an error; screenshots `docs/screenshots/db-pane-<view>-<dark|light>.png`. |
| HUMAN_CHECKS | A real PostgreSQL (SSL require, `env_url` from `.env`, a conflict while an agent edits the same row); keyring after a restart; daemon RAM before and after opening and closing three panes; side by side with Tern for layout. |

Final checks through Git Bash: `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace -j 2`; the `ui-reviewer` subagent checks the UI diff.

## 11. Non-goals (part 1)

- MySQL and SQL Server (part 2), MongoDB (part 3).
- Structure area, New Record, deleting rows, export, undo after Write (part 4).
- SSH tunnels to a database.
- Database access for agents or the CLI (`mk db`).
- Opening a `.db` file from the Files tree.
- Multi-column sort, display formats, conditional formats, plots, the cell sheet with hex / JSON / image editors, Pragmas.
- Certificate verification (`verify-ca`, `verify-full`).
- Saving pending edits across an app restart.
- Keyring on Linux.

## 12. Planning amendments (2026-12-02)

Found while writing the plan from the code; they refine sections 5 to 9.

- The five long requests (`db.test`, `db.tables`, `db.page`, `db.query`, `db.write`) run beside the connection's read loop, like `fs.search` (`server.rs`): the daemon reads requests one at a time, so an awaited query would block terminal input and `db.cancel` could never reach it.
- `Engine` is an enum over the two engines instead of a trait object; the conformance suite runs against it.
- `Cell` gains `Long(String)`: a text value over 16 KiB arrives as its head and is read-only in the grid.
- A reply stops adding rows past 8 MiB of cell text and sets `truncated` (frames are capped at 16 MiB).
- New request `db.pane {pane}` returns the pane's saved state (default when none); `db.pane_save` carries the connection id with the pane id.
- Every pane request carries both the pane id and the connection id, so a daemon restart needs no handshake.
- `prefer` and `require` keep libpq's meaning: `require` encrypts and does not verify the certificate.
- Page and count timeouts use a timer plus cancel instead of `statement_timeout`, so Execute stays unlimited.
- PostgreSQL Execute runs each statement on its own (split by `mkrew-core::db`), so each autocommits and one failure stops the rest without undoing earlier ones.
- Error codes: missing secret `not_found`, missing SQLite file `invalid_request`, connect failure `invalid_state`, page timeout `timeout`, a cancelled job `invalid_state` with `cancelled`.
- The UI loads every project's connections with one `db.list` after connecting and after each save or remove; the palette's "Database: Open <name>" entries read that list.
