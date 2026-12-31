# Mkrew — Product & Technical Specification

> Canonical spec. If this file and any other document disagree, this file wins.
> Agents: do NOT read this file top to bottom every session. Read `docs/PROGRESS.md` first,
> then open only the sections your current task needs (search for the `§` anchors).

## Table of contents

- §1 Product overview
- §2 Design principles
- §3 Architecture
- §4 Tech stack & repo layout
- §5 Data model & SQLite schema
- §6 Agent profiles & agent state
- §7 IPC protocol
- §8 Daemon
- §9 CLI
- §10 UI: layout, workspaces & terminals
- §11 UI: per-session status
- §12 UI: Markdown review
- §12A UI: Files (tree and file pane)
- §12B UI: Git (right panel tab and Diff pane)
- §13 UI: keyboard shortcuts
- §14 UI: visual design system
- §15 Non-functional requirements
- §16 Testing strategy & fake agent
- §17 Conventions & Windows notes
- §18 Milestones & acceptance criteria
- §19 Risks, open questions, backlog
- §20 v2: working with agents (M9–M11, M13)

---

## §1 Product overview

**Mkrew** (MK + crew: "MK's crew of agents") is a lightweight, native Rust desktop app for
dispatching tasks to many coding agents (Claude Code, Codex, Oh My Pi, …) across many
projects at once, watching their state, and knowing instantly which agent needs the user.
Reading and editing code is delegated to the Zed editor; Mkrew only orchestrates.

**Target user:** one developer running 2–5 projects in parallel, 1–2 agents each, on a
mid-range machine. Windows native is first-class; Linux and macOS are supported.

**Goals**

- Lightweight: UI idle < 150 MB RAM, daemon < 50 MB (agent processes excluded).
- Agents live independently of the window: closing or crashing the UI never stops an agent.
- The user learns within 2 s that an agent needs input or has finished.
- New agents are added with one TOML file, no code changes.
- Task board: every task belongs to a workspace and an agent and runs with one action.
- No forced git worktrees: agents run directly in the project folder by default.
- Each workspace opens many terminals: tabs, each tab split into panes, each pane an agent or a shell.
- Every session shows its own agent status on its pane, its tab and the sidebar.
- Fully keyboard-driven; every shortcut is configurable.
- Review Markdown files (plans, specs) in-app: preview, comment on passages, send comments
  back to the very agent session that wrote the plan so it updates the file in the same context.
- Browse project files, view and edit them (a plain editor with find & replace, ADR 0028); see git changes, stage, commit, and compare
  against a base branch (default `main`, configurable per workspace) like Orca; comment on diff
  lines and send the comments to an agent.
- Simple, calm, beautiful UI — soft, not rigid.
- v2 (§20, M9–M11, M13): make the daily loop with agents faster — notice who needs you, answer
  without switching, instruct precisely, review and undo per turn, and isolate parallel work in
  worktrees when asked.

**Non-goals**

- Not an IDE: no LSP, completion or multi-cursor. A file pane has a plain editor (ADR 0028); diffs are read-only; bigger edits happen in Zed.
- No native mobile app, cloud sync or user accounts. A browser on the user's own tailnet can watch and answer sessions through `mk web` (ADR 0052). Optional phone notifications (§20.0 `[web] push`, ADR 0067) are the other exception to "no cloud" and are described below.
- No issue tracker integration with GitHub or Linear.
  Pull requests and merge requests are in scope (§20R, ADR 0139): Mkrew lists, reviews, merges and checks them out on the GitHub and GitLab hosts the user connected.
- Mkrew never calls LLM APIs itself; it only runs CLI agents the user installed. Two exceptions:
  voice input (§20G) sends a recording the user started to the speech-to-text API they configured
  (ADR 0045), and a meeting (§20O) sends the audio of a call to a hosted speech provider while it is live
  (ADR 0132).
- Mkrew runs no cloud service of its own. Its only outbound requests are voice input and meetings (above),
  requests to the GitHub and GitLab hosts the user connected (§20R: API calls of the daemon, and `git fetch` of a
  pull request with the user's own git credentials) and,
  only while the user has turned `[web] push` on and a phone has opted in, end-to-end encrypted
  Web Push messages to that phone's push service (Apple, Google, Mozilla or Microsoft; ADR 0067).

**Naming**

| Thing | Name |
| --- | --- |
| App (UI binary) | `mkrew` |
| Daemon binary | `mkrew-daemon` |
| CLI binary | `mk` |
| Crates | `mkrew-core`, `mkrew-protocol`, `mkrew-store`, `mkrew-daemon`, `mkrew-cli`, `mkrew-ui`, `mkrew-fakeagent` |
| Env vars | `MKREW_SESSION_ID`, `MKREW_SOCKET`, `MKREW_MK`, `MKREW_LOG` |
| Config dir | `<config>/mkrew/` (e.g. `~/.config/mkrew/`, `%APPDATA%\mkrew\`) |
| Data dir | `<data>/mkrew/` with `mkrew.db`, `logs/`, `sessions/`, `backups/` |
| IPC endpoint | Unix socket `$XDG_RUNTIME_DIR/mkrew.sock` (fallback `<data>/mkrew.sock`); Windows named pipe `\\.\pipe\mkrew-<username>` |

---

## §2 Design principles

When the spec is silent, decide by these principles, in priority order.

1. **An agent is just a terminal command.** No per-agent code in the core. Every agent
   difference lives in its TOML profile.
2. **The daemon is the single source of truth.** It owns tasks, sessions, PTYs. UI and CLI are
   clients that may come and go at any time.
3. **Simple first, optimize later.** Shell out to `git` instead of a git library; JSON over a
   socket instead of a binary protocol; SQLite instead of anything fancier.
4. **Windows is first-class.** Every feature must work on native Windows (ConPTY, named pipes).
5. **Never lose user data.** Never delete files, never auto-commit in the user's projects, never
   run branch-changing git commands on its own. Git actions (stage, commit, push) happen only when
   the user triggers them; destructive actions (discard) always require confirmation; never force-push.
   Read-only snapshots (`git write-tree` with a temporary index, §20C) and task worktrees on their
   own `mkrew/…` branch (§20E) are allowed: neither changes the user's branch, HEAD, index or files
   (ADR 0010).
   So are a fetch of a pull request into `refs/mkrew/pr/` and a task worktree whose new branch starts at the
   pull request's head (§20R, ADR 0010).
6. **Few dependencies.** Every new crate needs a reason; prefer popular, maintained crates.

---

## §3 Architecture

Three binaries talk over a local socket. The daemon holds all state and agent processes; UI and
CLI are clients.

```
┌───────────────┐   local socket (JSON)   ┌─────────────────────────────┐
│  mkrew (UI)   │ ◄─────────────────────► │  mkrew-daemon               │
│  GPUI         │   request / event       │  - PTY of every session     │
│  board, inbox │                         │  - SQLite                   │
│  terminals    │                         │  - file watcher             │
│  docs review  │                         │  - OS notifications         │
└──────┬────────┘                         └──────────────▲──────────────┘
       │ spawns `zed path[:line]`                        │ local socket
       ▼                                                 │
┌───────────────┐                         ┌──────────────┴──────────────┐
│  Zed          │                         │  mk (CLI)                   │
│  read / edit  │                         │  - typed by the user        │
└───────────────┘                         │  - called by agent hooks    │
                                          └─────────────────────────────┘
```

**Another computer (ADR 0089):** a machine window (`mkrew-ui --machine <name>`) runs `ssh <host> mk proxy` and speaks §7 over its pipes; the other computer's daemon keeps its local owner-only socket. This computer's window spawns one machine window per entry of `<config>/mkrew/machines.toml` at startup. Quit, closing this computer's window (without a tray), the update install and Remove send the machine window a `quit` line on its stdin: it runs its own quit path (asking about unsaved Files changes) and exits by itself. A machine window keeps its Inbox "viewed" state in its own file `ui_viewed-<key>.json` in the data dir.

**Lifecycle**

- UI starts → connects to the daemon; if none is running it spawns `mkrew-daemon` detached,
  then reconnects.
- Connection lost or a connect fails → the UI shows why with Reconnect / Retry and also retries
  on its own after 1 s, 2 s, 5 s, 10 s, then every 30 s (each try may start the daemon, like
  startup; one try at a time; the status line says "Reconnecting automatically in N s…"; a timer
  per try, no per-frame work). Reconnect / Retry tries at once and restarts the backoff. The task
  dialog and the Add workspace / clone dialog stay open with their text (they cannot send until
  connected); everything mirroring daemon state is cleared. With no workspace the main area offers
  Add workspace (Ctrl+Shift+K).
- UI closes → daemon and all agents keep running.
- `mk daemon stop` or a reboot → agents stop. On next start the daemon restores workspaces,
  tasks, tabs and sessions; agents whose profile has `resume` and that reported their own
  session id are relaunched into their old conversation: task sessions (running/needs_input),
  and agent panes without a task that a tab still showed.
- Exactly one daemon per user, enforced by a lock file in the data dir.

**Agent state flow:** agent (e.g. Claude Code) fires a hook → the hook runs `mk hook <agent> <event>`
→ the CLI sends `hook.report` to the daemon → the daemon updates the session, moves the task,
pushes events to UIs and fires an OS notification. Agents without hooks get state from screen
detection.

---

## §4 Tech stack & repo layout

Rust stable, one Cargo workspace. When adding a crate, check its latest version and current API
(docs.rs / its repo) — never rely on memory.

| Concern | Crate / tool | Notes |
| --- | --- | --- |
| Async runtime | `tokio` | daemon, CLI |
| UI | `gpui` + `gpui-component` | crates.io `gpui-pre` (imported as `gpui`) + `gpui-kit` (gpui-component, `longbridge/gpui-kit`), pinned to the gpui version gpui-kit needs (ADR 0001). Fallback: Tauri + React + xterm.js (see §19, decided in M0) |
| PTY | `portable-pty` | ConPTY on Windows |
| Terminal emulation | `alacritty_terminal` | UI draws the cell grid itself |
| IPC | `interprocess` | named pipe / Unix socket |
| Serialization | `serde`, `serde_json`, `toml` | |
| Database | `rusqlite` (feature `bundled`) | hand-written numbered migrations |
| IDs | `ulid` | time-sortable |
| CLI | `clap` (derive) | |
| File watching | `notify` | conflicts (M5), docs (M6) |
| OS notifications | `notify-rust` (Linux, macOS); WinRT toasts through `windows` (Windows, ADR 0079, ADR 0144) | |
| Paths | `directories`, `dunce` | |
| Markdown | `pulldown-cmark` | docs review (M6) |
| Syntax highlighting | `syntect` (pure-Rust regex feature, lazy-loaded) | files & diffs (M7) |
| Diagrams | `mermaid-rs-renderer` (no default features) | Mermaid in the Docs preview (ADR 0021) |
| File walking | `ignore` | respects .gitignore (M7) |
| Fuzzy matching | `nucleo-matcher` | palette Files scope (M7) |
| Content search | `grep-searcher`, `grep-regex`, `grep-matcher` | `fs.search` (ripgrep's engine over the files `ignore` walks) |
| Diff | `similar` | |
| Audio capture | `cpal` | voice input (§20G, UI; WASAPI on Windows, ALSA on Linux); meetings (§20O, daemon, Windows only: microphone and output loopback) |
| WebSocket to the speech provider | `tokio-tungstenite` (rustls) | meetings (§20O), in the daemon |
| HTTPS client | `ureq` (rustls) | voice input speech to text (§20G); Jira REST (§20I) |
| Base64 | `base64` | Jira Basic auth header (§20I), Base64 and JWT tools (§20T) |
| Hashes, ids, URL encoding | `sha1`, `sha2`, `md-5`, `uuid`, `getrandom`, `percent-encoding` | Tools pane (§20T) |
| Errors | `thiserror` (libs), `anyhow` (bins) | |
| Logging | `tracing`, `tracing-subscriber`, `tracing-appender` | |
| Tests | `insta`, `tempfile` | |

**Repo layout**

```
mkrew/
├── Cargo.toml                # workspace
├── AGENTS.md / CLAUDE.md     # agent instructions
├── docs/                     # SPEC, PROGRESS, BUILD_LOOP, HUMAN_CHECKS, decisions/, screenshots/
├── scripts/                  # verify, autobuild, status, package (setup .exe / tar.gz / macOS app), fetch-conpty (Windows ConPTY files, §17)
├── packaging/                # mkrew.iss (Inno Setup 6 setup .exe, installs conpty.dll and OpenConsole.exe); macos/ (app icon source, entitlements)
├── agents/                   # sample profiles: claude.toml codex.toml omp.toml shell.toml fake.toml
└── crates/
    ├── mkrew-core/           # models, config, profile parsing, state machine. NO I/O beyond files, except the `tailscale` CLI runs of `mkrew_core::tailscale` (ADR 0053).
    ├── mkrew-protocol/       # Request/Response/Event types, frame codec, snapshot → ANSI
    ├── mkrew-store/          # SQLite + migrations
    ├── mkrew-daemon/         # bin: PTYs, sessions, detectors, watchers, notifications
    ├── mkrew-cli/            # bin `mk`
    ├── mkrew-ui/             # bin `mkrew` (GPUI)
    └── mkrew-fakeagent/      # bin used by tests and demos (§16)
```

`mkrew-core` and `mkrew-protocol` must not depend on tokio, GPUI or SQLite.

---

## §5 Data model & SQLite schema

Project (= workspace) contains Tasks; a Task spawns Sessions; a Session runs an AgentProfile.
Profiles come from TOML files and are not stored in the DB. IDs are ULIDs; times are unix ms.

```sql
-- migrations/0001_init.sql (M1)
CREATE TABLE project (
  id          TEXT PRIMARY KEY,
  name        TEXT NOT NULL,
  path        TEXT NOT NULL UNIQUE,      -- absolute, normalized
  dev_command TEXT,
  default_agent TEXT,                    -- profile id used for new tasks/panes
  review_globs TEXT,                     -- JSON array, NULL = defaults (§12)
  created_at  INTEGER NOT NULL,
  archived    INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE task (
  id            TEXT PRIMARY KEY,
  project_id    TEXT NOT NULL REFERENCES project(id),
  title         TEXT NOT NULL,
  prompt        TEXT NOT NULL DEFAULT '',
  agent_profile TEXT NOT NULL,
  status        TEXT NOT NULL,           -- todo|running|needs_input|review|done
  position      REAL NOT NULL,
  checkpoint    TEXT,                    -- git HEAD before run (M5)
  checkpoint_at INTEGER,                 -- Unix ms the checkpoint was taken (undo, ADR 0005)
  error_flag    INTEGER NOT NULL DEFAULT 0,
  created_at    INTEGER NOT NULL,
  updated_at    INTEGER NOT NULL
);

CREATE TABLE session (
  id                TEXT PRIMARY KEY,
  task_id           TEXT REFERENCES task(id),     -- NULL = free terminal
  project_id        TEXT NOT NULL REFERENCES project(id),
  agent_profile     TEXT NOT NULL,
  kind              TEXT NOT NULL DEFAULT 'agent', -- agent|shell
  title             TEXT,                -- user's pane name (session.rename); the agent's terminal title is memory-only (ADR 0031)
  color             TEXT,                -- user's pane color: a workspace color name (session.set_color, ADR 0037)
  native_session_id TEXT,
  state             TEXT NOT NULL,       -- starting|working|needs_input|idle|done|exited|unknown
  exit_code         INTEGER,
  cols              INTEGER NOT NULL,
  rows              INTEGER NOT NULL,
  started_at        INTEGER NOT NULL,
  ended_at          INTEGER
);

CREATE TABLE session_event (
  id         INTEGER PRIMARY KEY AUTOINCREMENT,
  session_id TEXT NOT NULL REFERENCES session(id),
  kind       TEXT NOT NULL,              -- state_changed|hook|files_changed|...; files_changed/hook/edited rows are pruned after 7 days (ADR 0060)
  payload    TEXT NOT NULL,              -- JSON
  at         INTEGER NOT NULL
);

-- migrations/0002_terminals.sql (M2)
CREATE TABLE terminal_tab (
  id         TEXT PRIMARY KEY,
  project_id TEXT NOT NULL REFERENCES project(id),
  title      TEXT NOT NULL,
  position   REAL NOT NULL,
  layout     TEXT NOT NULL               -- JSON split tree; leaves are sessions, files or the diff (ADR 0108)
);

-- migrations/0003_session_state.sql (M3, ADR 0003)
ALTER TABLE session ADD COLUMN state_source TEXT NOT NULL DEFAULT 'daemon'; -- hook|screen|daemon
ALTER TABLE session ADD COLUMN state_changed_at INTEGER NOT NULL DEFAULT 0;
UPDATE session SET state_changed_at = COALESCE(ended_at, started_at);
CREATE INDEX session_event_session ON session_event(session_id, id);

-- migrations/0005_doc_review.sql (M6; 0004 = checkpoint_at)
CREATE TABLE doc_comment (
  id          TEXT PRIMARY KEY,          -- 'c_' + ULID (shown to agents, §12)
  project_id  TEXT NOT NULL REFERENCES project(id),
  file_path   TEXT NOT NULL,             -- relative to project root
  parent_id   TEXT REFERENCES doc_comment(id), -- thread root of a reply; replies keep status 'open'
  author      TEXT NOT NULL,             -- 'user' or agent profile id
  body        TEXT NOT NULL,
  start_line  INTEGER,
  end_line    INTEGER,
  quote       TEXT,
  status      TEXT NOT NULL,             -- open|sent|addressed|resolved|outdated
  sent_to     TEXT REFERENCES session(id),
  sent_snapshot TEXT,                    -- file content when sent, for diff
  created_at  INTEGER NOT NULL,
  updated_at  INTEGER NOT NULL
);
CREATE INDEX doc_comment_file ON doc_comment(project_id, file_path);

-- migrations/0006_files_git.sql (M7)
ALTER TABLE project ADD COLUMN base_ref TEXT;                          -- NULL = auto-detect
ALTER TABLE doc_comment ADD COLUMN context TEXT NOT NULL DEFAULT 'doc'; -- doc|diff

-- migrations/0007_dev_server.sql (M8)
ALTER TABLE project ADD COLUMN dev_autostart INTEGER NOT NULL DEFAULT 0; -- start dev_command after daemon start

-- migrations/0011_run_commands.sql (Run button, ADR 0018)
CREATE TABLE run_command (
  project_id TEXT NOT NULL REFERENCES project(id),
  position   INTEGER NOT NULL,           -- order in the menu and in the run tab
  name       TEXT NOT NULL,              -- unique per project, e.g. "BE"
  dir        TEXT NOT NULL DEFAULT '.',  -- relative to the project folder
  command    TEXT NOT NULL,              -- typed into the shell, e.g. "npm run dev"
  env_file   TEXT,                       -- relative to the project folder (ADR 0049), e.g. "EA-BE/.env"
  env        TEXT NOT NULL DEFAULT '[]', -- JSON [[key, value], …], applied after env_file
  PRIMARY KEY (project_id, name)
);
INSERT INTO run_command (project_id, position, name, command)
  SELECT id, 0, 'dev', dev_command FROM project WHERE dev_command IS NOT NULL;
ALTER TABLE project DROP COLUMN dev_command;
ALTER TABLE project RENAME COLUMN dev_autostart TO run_autostart;
```

v2 migrations 0008 (M11) and 0009 (M13) are listed in §20; `0010_session_interrupted.sql` adds
`session.interrupted INTEGER NOT NULL DEFAULT 0` (ADR 0017). `0012_session_hidden.sql` adds
`session.hidden INTEGER NOT NULL DEFAULT 0` (ADR 0019). `0013_project_color.sql` adds
`project.color TEXT` (ADR 0020). `0014_project_default_shell.sql` adds
`project.default_shell TEXT` (shell profile for new shell panes, NULL = not picked; ADR 0032).
`0015_session_color.sql` adds `session.color TEXT` (ADR 0037). `0016_pinned.sql` adds `pinned INTEGER NOT NULL DEFAULT 0` to `project`, `session` and
`terminal_tab` (pinned workspaces, sessions and tabs lead their lists, §10).
`0017_session_plan.sql` adds `session.plan_path TEXT` (the linked plan `.md`: relative to the project folder with `/` when inside, else absolute; NULL = none; ADR 0039).
`0021_project_jira_keys.sql` adds `project.jira_keys TEXT` (JSON array of Jira project keys, NULL = none; §20I, ADR 0066).
`0022_viewed_files.sql` adds table `viewed_file(project_id, worktree_task_id, repo, list, path, hash, marked_at)`, one row per file the user marked as viewed in the Git tab (§12B, ADR 0065).
`0024_db.sql` adds tables `db_connection(id, project_id, position, name, kind, path, host, port, database, user, ssl, read_only, secret, env_file, env_key)`, one row per database connection of a workspace (`kind` = `sqlite` or `postgres`, `secret` = `none`, `keyring`, `env_password` or `env_url`, `UNIQUE (project_id, name)`, never a password), and `db_pane(id, connection_id, tabs, active_tab, browse)`, the saved state of a database pane: the SQL tabs as JSON, the index of the tab in front, and the Browse table, filters and sort as JSON (§20N, ADR 0123).
`0025_schedule.sql` adds tables `schedule(id, project_id, name, enabled, action, agent_profile, prompt, command, target, worktree, run_at, cron, grace_min, next_run_at, created_at, updated_at)`, one row per schedule of a workspace (`action` = `agent` or `command`, `target` = `session` or `task`, exactly one of `run_at` (unix ms) and `cron` (5 fields, local time) set, `next_run_at` NULL = no further run, index on `project_id`), and `schedule_run(id, schedule_id, due_at, at, status, manual, session_id, task_id, error)`, one row per handled occurrence (`status` = `started`, `missed`, `skipped_busy` or `failed`; `session_id` and `task_id` carry no foreign key; the newest 50 per schedule are kept; §8, ADR 0127).
`0026_meeting.sql` adds tables `meeting(id, project_id, title, started_at, ended_at, state, notes)` (`state` = `live`, `ended` or `interrupted`), `meeting_segment(meeting_id, seq, kind, source, speaker, start_ms, end_ms, text, translation)` (`kind` = `speech`, `gap` or `speakers_reset`, `source` = `client` or `me`, times in ms from the start of the meeting, deleted with its meeting), and `glossary(project_id, description)` with `glossary_term(project_id, position, source, target)`, the keywords of a workspace (§20O, ADR 0132).

`0027_meeting_summary_recording.sql` adds `meeting.summary` (Markdown, null = none) and `meeting.recording` (full path of the audio file, null = not recorded) (§20O, ADR 0133).

`0028_security.sql` adds tables `security_finding` (one row per workspace and fingerprint: detail as JSON, severity, impact as JSON, handling, confidence, a hash of the matched lines, place), `security_scan` (the last 20 of the workspace folder and of each task), `security_occurrence` (what a scan of a task's worktree saw) and `security_base` (fingerprints of the last 20 base commits) (§20Q, ADR 0137). No column holds source text or a secret.

`0029_forge.sql` adds tables `forge_account(id, kind, base_url, login, version, source, created_at)` (`UNIQUE (base_url, login)`, never a token), `forge_repo(project_id, repo, remote, account_id)` (the chosen remote and account of a repository), `pr_cache(account_id, path, number, json, loaded_at, reviewed_head, checkout_task)` (`number` 0 = the list of a repository), `pr_review(account_id, path, number, summary, verdict, state, message, head, base_sha, start_sha, started_at, phase, summary_server_id, lost_at)` (one unsent review per account and pull request) and `pr_draft(id, account_id, path, number, json, server_id, created_at)` (its comments) (§20R, ADR 0139).

`0030_tab_group.sql` adds `terminal_tab.tab_group TEXT` (JSON `{id, name, color, collapsed}`, the same on every tab of the group; NULL = no group; §10, ADR 0140).

`0031_agent_review.sql` adds tables `agent_review_file(path, bytes, modified, rules, format, session, agent, end_at, facts)`, one row per read transcript (`facts` = JSON of counts, times, turn numbers and file names, never text), `agent_review_scan(id, info)`, the last finished scan, `agent_review_finding(kind, scope, state, applied_at, file, answer)`, what the user or an agent did about a finding, and `agent_review_project(folder, excerpts, verify)`, the settings of a project folder (§20S, ADR 0135).

`0032_security_fix.sql` adds table `security_fix(finding_id, task_id, started_at, state)`, the newest task that was asked to fix a finding; `state` is `unchecked`, `still_there` or `fixed` and only a scan changes it (§20Q, ADR 0145).

Split-tree example (`terminal_tab.layout`): vertical split, right half split horizontally.
`vertical` = children side by side (first left), `horizontal` = stacked (first on top); `ratio`
is the first child's share; every split has exactly two children; `null` = a tab without panes.
Leaves are sessions, files, the diff, web pages, databases, meetings, E2E panes, Agent Review or Tools (ADR 0108, 0111, 0123, 0132, 0135, 0136, 0151).
A Tools pane (§20T) is `{"tools": "<tool id or empty>", "id": "<pane id>"}`; `""`, or a tool this version does not know, is the list, and what was typed there is never saved.
An Agent Review pane (§20S) is `{"review": true}`.
An E2E pane (§20P) is `{"e2e": "<task id or empty>", "id": "<pane id>"}`; both keys are always written, and `""` = the project folder.
The other leaves are: `{"session": "<ulid>", "chat": true}` (`chat` optional), `{"file": "src/a.rs", "task": "<ulid>", "md": "split", "preview": true}` (`task`, `md` and `preview` optional; the path is relative to the folder the file is of, with `/`, or absolute for a note in an absolute notes folder; `task` = the task worktree the file is of, absent = the project folder, which is what a layout of protocol 58 or 60 means), `{"diff": true}`, `{"web": "https://example.com/", "id": "<ulid>"}` (a browser pane, ADR 0111; `""` before its first page; `id` is required, so two panes can show the same URL) and `{"db": "<connection id>", "id": "<pane id>"}` (a database pane, ADR 0123; `id` is required). A Meeting pane is `{"meeting": "<meeting id or empty>", "id": "<pane id>"}` (ADR 0132; both keys are always present: `""` = the list).
A key (a session, a file's path with its `task`, the diff, a web page's `id`) appears at most once in a tab, and a file or the diff at most once per workspace; the same path in the project folder and in a worktree are two files.
The daemon reads only the leaves with a `session` key (`cut`, `layout_sessions`) and keeps the others as they are; a leaf the UI cannot parse is dropped with a warning and the rest of the tab loads.

```json
{"split":"vertical","ratio":0.5,"children":[
  {"session":"01JA..."},
  {"split":"horizontal","ratio":0.6,"children":[{"session":"01JB..."},{"session":"01JC..."}]}
]}
```

**Task status transitions** (automatic; the user can still drag cards):

| Event | New task status |
| --- | --- |
| Run pressed, session starts | running |
| Session → needs_input | needs_input |
| Session needs_input → working | running |
| Session done, or exited with code 0 | review |
| Session exited non-zero | needs_input + `error_flag = 1` |
| User approves | done |

SQLite runs in WAL mode with `synchronous=NORMAL` (a power cut can lose the last commits, never the consistency of the file). Schema changes are always a new migration file; never edit old ones.

---

## §6 Agent profiles & agent state

Each agent is a TOML file in `<config>/mkrew/agents/`; the file stem is the profile id.
Sample profiles live in the repo's `agents/` and are copied to the config dir on first run if absent.

```toml
# agents/claude.toml
name    = "Claude Code"
# Short badge before the agent name (≤ 3 characters). Missing = the id's first letter.
icon    = "✻"
command = "claude"
args    = []
# How the task prompt reaches the agent:
#   "arg"  = append prompt as the last argument
#   "type" = type prompt into the PTY once the agent is ready, then Enter
#   "none" = do not send
prompt_mode = "arg"
# Optional extra environment variables for this agent
env = {}
# Resume command; {session_id} = native_session_id. Empty = no resume. Split on whitespace,
# "…" / '…' group words (no escapes); {session_id} is replaced inside each word.
resume = "claude --resume {session_id}"
# One-shot text (✦ commit message §12B, ✦ improve prompt §20B.1): non-interactive command,
# split like `resume`; the prompt goes on stdin, stdout is the answer. Empty = not offered.
oneshot = "claude -p"
# Ask AI (§20H, ADR 0061): any question, outside every project; split like `oneshot`, the
# question on stdin. `ask` missing = `oneshot`; `ask_web` missing = no "Web search".
ask     = 'claude -p --safe-mode --tools "" --no-session-persistence --system-prompt "…"'
ask_web = 'claude -p --safe-mode --tools WebSearch --no-session-persistence --system-prompt "…"'

[state]
mode = "hook+screen"            # "hook" | "screen" | "hook+screen"
idle_after_ms = 3000
needs_input_patterns = ['(?i)do you want to', '(?i)\(y/n\)', '❯ 1\. Yes']
```

```toml
# agents/codex.toml
name = "Codex"
icon = "⌬"
command = "codex"
prompt_mode = "arg"
resume = "codex resume {session_id}"
oneshot = "codex exec --sandbox read-only --skip-git-repo-check -"   # prompt on stdin ("-")
[state]
mode = "hook+screen"
idle_after_ms = 3000
needs_input_patterns = ['(?i)allow command', '(?i)approve']
```

```toml
# agents/omp.toml
name = "Oh My Pi"
icon = "π"
command = "omp"
prompt_mode = "type"
resume = "omp --resume {session_id}"   # {session_id} reported by the Mkrew extension
fork = "omp --fork {session_id}"   # `/fork pane|tab` (ADR 0131); this is omp's default, "" = off
oneshot = "omp -p --no-session"  # one-shot text; prompt on stdin
# tsp = true                      # native surface (ADR 0107): on by default for omp_jsonl profiles; false = omp draws as text
[state]
mode = "hook+screen"
idle_after_ms = 3000
needs_input_patterns = []
```

```toml
# agents/copilot.toml
name = "GitHub Copilot"
icon = "⊙"
command = "copilot"
prompt_mode = "type"             # copilot takes no positional prompt
resume = "copilot --resume={session_id}"
# no oneshot: `copilot -p` takes the prompt as an argument, not on stdin
[state]
mode = "hook+screen"
idle_after_ms = 3000
needs_input_patterns = []
```

`agents/shell.toml` (kind shell, no command = the OS default shell), the shell profiles
`pwsh.toml`, `powershell.toml`, `cmd.toml`, `bash.toml` (first `bash` on PATH) and `git-bash.toml`
(`C:\Program Files\Git\bin\bash.exe`) (ADR 0032), and `agents/fake.toml` (command =
`mkrew-fakeagent`, see §16) also ship. Seeding writes every missing sample at each daemon start and
never overwrites one. Optional key `kind = "agent" | "shell"` (default `agent`); a shell profile
may omit `command` to use the OS default shell (`%COMSPEC%` / `$SHELL`). Optional key `icon` (≤ 3 characters, ADR 0025) is the badge shown
before the agent name; a missing or blank one uses the shipped sample's icon for the same id,
else the id's first letter, uppercased (the shipped `claude`, `codex`, `copilot` and `omp` ids
show their logo instead, ADR 0058 — the one per-agent exception to §2.1, display only); a longer
one is a parse error. Unknown keys and invalid `needs_input_patterns` regexes are parse errors.
Profiles written before `oneshot` existed are not updated (seeding never overwrites); ✦ then
answers `invalid_state` naming the key and the file.

Optional key `tsp` (bool, ADR 0107) turns on omp's native surface.
Absent: on when the profile's `[usage] format` is `omp_jsonl`, off otherwise, so an existing omp profile gets it without an edit.
`tsp = false` turns it off; `tsp = true` on an agent that does not speak TSP (no hello ever comes): the pane shows Starting for 10 s after the first output, then the terminal grid with one "omp is drawing as text" toast, and Chat is unavailable for it meanwhile (`chat::available` needs `tsp` `Off`).
With it on, the daemon starts the agent with `PI_TUI_NATIVE=1`, answers its hello and keeps the surface (§11); every other PTY the daemon opens gets `PI_TUI_NATIVE=0`, so an omp started by hand in a shell pane draws text rows.
The value is read when a session starts.

Two optional keys serve the `/` picker (§20B.7, ADR 0094):

```toml
cli = "claude"                  # "claude" | "codex" | "omp" | "copilot"
[slash]
hide = ["desktop", "upgrade"]   # names removed from the picker
[[slash.add]]                   # a command the scan cannot see; wins over every other source
name = "deploy"
description = "Deploy to staging"
argument_hint = "<env>"         # optional
```

`cli` names the CLI the agent runs.
A missing `cli` is inferred from the file stem of `command`, lowercased, with `.exe`, `.cmd`, `.bat` and `.ps1` removed: `claude`, `codex`, `omp` or `copilot`.
A wrapper (`npx`, a script) infers nothing, so the user sets `cli`.
A shell profile (`kind = "shell"`) never has a CLI.
An unknown `cli` value is a parse error, listed like the other profile errors.
The shipped `agents/*.toml` state `cli` explicitly; `AgentProfileInfo` (§7) does not change.
`[slash] hide` removes rows by name after every source is merged.
`[[slash.add]]` rows get the source `profile`.

Patterns above are starting points only. They must be refined by recording real agent output
(add the recordings as test fixtures under `crates/mkrew-core/tests/fixtures/`).

**Session states**

| State | Meaning | Source |
| --- | --- | --- |
| starting | spawned, no output yet | daemon |
| working | the visible screen text changed in the last `idle_after_ms`, or hook says busy | hook / screen |
| needs_input | waiting for the user to answer/approve | hook / pattern |
| idle | the visible screen text unchanged for `idle_after_ms` (cursor, title, color or identical-redraw output does not count, nor a ticking `HH:MM[:SS]` or `H:MM:SS` clock), no pattern match | screen |
| done | hook says the turn finished | hook |
| exited | process exited | daemon |
| unknown | cannot tell | default |

Hook events take priority; screen detection applies only when the mode includes `screen` and no
hook event arrived in the last 10 s.
For 500 ms after a resize, redraws are not activity unless the session is `starting` or `working`: the screen is read once, when that window ends, so a prompt printed then shows as `needs_input` at most 500 ms after the last resize, and a `needs_input` that the screen set, whose prompt is gone by then, ends as after any output; one that a hook set stays (ADR 0015).
An omp `needs_input` holds until omp's next state hook (`busy` when the user answered, `done`) or the exit, however the screen changes meanwhile; Claude Code and Copilot report no answer, so the screen may end theirs after the 10 s (ADR 0015).
Patterns match the last lines of the **emulated screen**
(the daemon's per-session terminal emulator, §8), never the raw byte stream: TUIs redraw with
cursor movement, so stripping ANSI from the raw stream gives garbage.

The daemon scans a session's screen at most 4 times a second (a scan after the last output closes the gap, so the final screen is always classified) and the state machine reads only the last 4 non-blank rows up to the cursor; a state shown by the screen can therefore appear up to 250 ms after the output (ADR 0088).
A session with a queued `session.send`, and a run session, is scanned on every output (inside a resize's window only for a run session's ports), and while the machine ignores the screen (hook-only profile, or a hook event in the last 10 s) no scan work is done.
A session whose `tsp` is `live` (§11, ADR 0107) is hook-only while its surface is open: the screen text stays still, so the machine ignores the screen and the state comes from the hooks (`unknown` without them); when the surface closes or the session falls back, screen detection resumes.

**Hook integrations — `mk integration install|uninstall|status <agent>`**

- The daemon sets `MKREW_SESSION_ID`, `MKREW_SOCKET` and `MKREW_MK` (the absolute path of the
  `mk` next to the daemon; the bare `mk` (`mk.exe` on Windows) when none sits next to it, and then
  `mk hook` does not forward) in every PTY it creates (ADR 0059).
- Hook configs never run a bare `mk`: `mk integration install` writes the canonical absolute path
  of the `mk` that runs it; `mk hook` inside a pane re-runs itself through `MKREW_MK` when that is
  another file, so the daemon's own version always reports. Reinstall after moving Mkrew.
- Claude Code: hooks in `~/.claude/settings.json` for `SessionStart`, `UserPromptSubmit`,
  `Notification`, `Stop`, each in exec form `{"type": "command", "command": "<mk>", "args":
  ["hook", "claude", "<event>"]}` (no shell: Git Bash and PowerShell expand variables
  differently). The hook reads JSON from stdin and takes `session_id` as `native_session_id`.
- Codex: `notify = ["<mk>", "hook", "codex"]` in `~/.codex/config.toml` (argv, no shell); Codex
  passes JSON as an argument.
- Oh My Pi: `mk integration install omp` writes the Mkrew-owned extension
  `<PI_CODING_AGENT_DIR or ~/.omp/agent>/extensions/mkrew.ts`; it runs `MKREW_MK` (falling back to
  `mk`) as `hook omp <busy|needs_input|done|session_start> {"session_id": …}` (root session only:
  not with `OMPCODE=1`, not without a UI).
- GitHub Copilot CLI: `mk integration install copilot` writes the Mkrew-owned
  `<COPILOT_HOME or ~/.copilot>/hooks/mkrew.json` (`sessionStart`, `userPromptSubmitted`,
  `agentStop`, `notification` matching `permission_prompt|elicitation_dialog`), each
  `exec: <mk>`, `args: [hook, copilot, <event>]`, JSON on stdin, `sessionId` = `native_session_id`.
- Install treats an older Mkrew entry (bare `mk` or any `mk` path) as its own: status says
  `partly installed`, install replaces it, uninstall removes it.
- A failed `mk hook` (no daemon, `version_mismatch`, timeout) exits 1 and appends one line to
  `<data>/logs/hook.log` (rotated to `hook.log.1` above 1 MiB): agents drop hook stderr. The
  daemon logs a refused `hello` at `warn`.
- Owned files (omp, Copilot): install writes the whole file (backing up a different one),
  uninstall deletes it. Install prints the `resume` line when the user's profile lacks one.
- Install must: back up the original file (timestamped `.bak`), merge instead of overwrite, be
  idempotent, and have a working uninstall.
- Before coding this, check the CURRENT hook formats in the official Claude Code and Codex docs.
- `mk hook` without `MKREW_SESSION_ID` exits 0 silently (agent running outside Mkrew).
- Event mapping (`mkrew_core::hook`): Claude `UserPromptSubmit` → working, `Notification` with
  `notification_type` `permission_prompt`/`elicitation_*`/`agent_needs_input` (or none) →
  needs_input, `Stop` → done, `SessionStart` and other types → recorded only; Codex
  `agent-turn-complete` → done, `thread-id` = `native_session_id`; fake `busy`/`needs_input`/`done`;
  omp `busy`/`needs_input`/`done` like fake, but its `needs_input` holds until the next of them;
  Copilot `userPromptSubmitted` → working,
  `notification` `permission_prompt`/`elicitation_dialog` → needs_input, `agentStop` → done.

---

## §7 IPC protocol

Length-prefixed JSON frames (u32 big-endian length). Three frame types: `request` (client → daemon,
has `id`), `response` (same `id`), `event` (daemon push, no `id`). All types live in `mkrew-protocol`.

```json
{"type":"request","id":7,"method":"task.run","params":{"task_id":"01J...","cols":120,"rows":40}}
{"type":"response","id":7,"result":{"session_id":"01J..."}}
{"type":"response","id":8,"error":{"code":"not_found","message":"task 01J... not found"}}
{"type":"event","event":"session.state","data":{"session_id":"01J...","state":"needs_input"}}
```

**Requests**

| Method | Main params | Returns |
| --- | --- | --- |
| `hello` | `client` (ui/cli/hook), `protocol_version` | `daemon_version` |
| `project.list/add/update/archive` | `path`, `name`, `run_commands`, `run_autostart`, `color`, `pinned` (update only), `position` (update only), `review_globs`, `default_agent?`, `default_shell?`, `jira_keys?` | Project (`update`: absent field = unchanged, `null` = cleared; `pinned` is a bool; `position` is an integer, the sidebar order inside the pinned or unpinned group (ascending, 0 = never moved, then by age); `run_commands` replaces the list; each command is trimmed and checked (name 1–20 chars without `/` `:`, unique; one-line command; relative `dir`/`env_file` inside the project; env keys `[A-Za-z_][A-Za-z0-9_]*`; max 8); `default_agent` must be an agent profile; `default_shell` must be a shell profile (same absent / `null` rules); `jira_keys` (string list) replaces the list, `[]` clears it, `null` = unchanged; each key is trimmed, upper-cased and de-duplicated (first-seen order), and must match `^[A-Z][A-Z0-9_]+$` (`invalid_request` naming the key; ADR 0066); `color` must be one of red, orange, yellow, lime, green, teal, blue, purple, pink (`null` = none)); `archive`: `project_id` → Project (`archived: true`, also `project.updated`): its live sessions are asked to stop, clients leave archived projects out, `add` of an archived project's folder un-archives it (same id, tasks and history) — ADR 0019 |
| `project.clone` | `clone_id` (client-chosen), `url`, `parent` (absolute folder) | `null` at once (ADR 0076); refused when the URL names no folder (`invalid_request`), `parent` is no folder (`invalid_request`) or `<parent>/<repository name>` exists and is not empty (`invalid_state`); then `git clone --quiet -- <url> <name>` runs in `parent` in the background (no terminal prompt, no console) and the clone is added like `project.add`; the end in `project.cloned` |
| `project.run_start` | `project_id`, `name?`, `cols`/`rows` (default 120×30) | `RunStarted { tab_id?, sessions: [{name, session_id, started}] }` — a run command (ADR 0018) runs as the project's live `shell`-kind session titled `run:<name>` (always the `shell` profile, not `default_shell`; ADR 0032): without `name` every command not already running starts; a running one is reported with `started: false`. cwd = `<project>/<dir>`; env = the shell profile's, then the env file (relative to the project folder), then `env`; the command is typed into the shell followed by an exit for that shell family. Every command is validated before anything spawns (missing folder, unreadable env file → `invalid_request` naming the command). The live run sessions lie side by side in the project's `run` tab (created when missing; layout rebuilt on every start, config order). No commands: `invalid_state`; unknown `name`: `not_found` |
| `project.run_restart` | `project_id`, `name?`, `cols`/`rows` | `RunStarted` — stops the targets like `run_stop` (5 s grace, then forced kill), waits until they exited (max 10 s, else `timeout`, nothing started), then starts them like `run_start`; the new session (a new id: a run is one session with its own log and History entry) takes the old pane's place in the `run` tab and keeps its color and pin |
| `project.run_stop` | `project_id`, `name?` | ok — asks the run sessions to terminate (without `name`: every live run session of the project, also one whose name left the config); ok when nothing runs. Each one leaves the `run` tab when it exits (§10) |
| `session.ports` | `project_id` | `[{session_id, ports}]` of the project's live sessions with ports (kept in daemon memory only) |
| `port.list` | – | `PortRow[]`: every listening TCP port of the daemon's machine (`port`, `addr`, `pid`, `process`, `project_id?`, `worktree_task_id?`, `branch?` without `mkrew/`, `session_id?`, `session_title?`, `run_command?`); a pid under a live session takes that session's workspace, worktree and run command; else a cwd inside a workspace or task worktree folder (the longest wins) takes it; the daemon and its own children (`mk web`) are left out (spec 2026-11-01, ADR 0091) |
| `port.stop` | `port`, `pid` | ok - lists again first; `not_found` when `pid` no longer holds `port`; a run command's session is killed like `project.run_stop`; any other process is killed with its descendants, never its parents, so a shell pane or an agent stays; `invalid_state` when the OS refuses, when the daemon is among the descendants (it never kills itself), or when `pid` is a session's own root process |
| `watch.release` | `project_id`, `worktree_task_id?` | ok (`null`) - the UI no longer shows that workspace (or task worktree): it gives back the file watcher that `doc.*`, `fs.*` and `git.status` keep running. The watcher stops unless a session of the project is live or an E2E pane shows the folder (§20P); a later request of those kinds keeps it again (ADR 0087) |
| `limits.get` | - | `AgentLimits[]`: the newest 5-hour and weekly limits each agent reported (`agent` = claude or codex, `five_hour?` / `weekly?` = `{used_percent, resets_at?}`, `observed_at` Unix seconds); kept in daemon memory only (ADR 0102) |
| `limits.report` | `AgentLimits` | ok (`null`) - from `mk statusline`; the daemon keeps the newest `observed_at` per agent (a tie: the later report) and announces `agent.limits`; `invalid_request` for an agent other than claude and codex or a percentage that is not a number; percentages are clamped to 0-100 |
| `task.list/create/update/move/delete` | `project_id`, `status`, `position` | Task (`list`: Task[], filters `project_id?`/`status?`; `create` = Todo card, `title`, `prompt`, `agent_profile?` (none = project `default_agent` at run time, stored as `''`), `position?` (after the last Todo card); `update`: `title`/`prompt`/`agent_profile`, absent = unchanged, `null` agent = default; `move`: `status` + `position`; `delete` returns ok, `invalid_state` while a session of the task is not exited, its exited sessions stay as history with `task_id` = NULL — ADR 0004) |
| `task.run` | `task_id`, `cols`, `rows` | `session_id` |
| `task.undo_preview` | `task_id` | `checkpoint`, `fingerprint` (opaque), `changed[]` (tracked files restored), `added[]` (tracked since the checkpoint, deleted), `created[]` (untracked files created since, deleted), `diff` (≤ 1 MiB) + `diff_truncated`; `invalid_state` without a checkpoint (ADR 0005) |
| `task.undo` | `task_id`, `confirm: true`, `created[]` + `fingerprint` (from the preview) | ok — restores the project folder to the checkpoint and deletes the previewed `created` files that are still new; `invalid_request` without `confirm`, `invalid_state` while a session of the task is live, without a checkpoint, or when the tracked changes no longer match `fingerprint` |
| `session.spawn` | `project_id`, `agent_profile?`, `kind`, `tab_id?`, `title?`, `cols`, `rows` | `session_id` — no `agent_profile` = project `default_agent` (agent) or `default_shell` (shell), `invalid_request` when that default is not set; a named profile sets the kind; a tab with `null` layout gets the session as its only pane |
| `session.list` | `project_id?` | Session[] (with `terminal_title?` and `tsp` from daemon memory) |
| `session.attach` | `session_id` | screen snapshot (grid + cursor + modes) + subscribe to output |
| `session.detach` | `session_id` | ok |
| `session.input` | `session_id`, `data` (base64) | ok |
| `session.send` | `session_id`, `text`, `submit` (bool) | `send_id`, `queued` (from M10, §20B.2) — queued if the session is working; multi-line text goes as a bracketed paste when the program enabled mode 2004 |
| `session.wait` | `session_id`, `until` (states), `timeout_ms` | final state |
| `session.resize` | `session_id`, `cols`, `rows` | ok |
| `session.kill` | `session_id`, `force` | ok |
| `session.remove` | `session_id` | ok — leaves the session out of `session.list` for good (row, log, turns kept); a live one is asked to stop first (ADR 0019) |
| `session.rename` | `session_id`, `title?` (trimmed; `null`/blank clears) | the Session, also broadcast as `session.updated` — `invalid_state` for a run session (named by its command) or one caught exiting, `invalid_request` for a title starting with `run:` (ADR 0031) |
| `session.pin` | `session_id`, `pinned` | the Session, also broadcast as `session.updated`; a live session through its task, an exited one in the store (`invalid_state` for one caught exiting); a resumed session keeps the pin (ADR 0017) |
| `session.move` | `session_id`, `position` (finite number; non-finite = `invalid_request`) | the Session, also broadcast as `session.updated`; like `session.pin` (live through its task, exited in the store); sidebar order inside the workspace group, ascending, 0 = never moved; a resumed session keeps it |
| `session.set_color` | `session_id`, `color?` (a workspace color name; `null` clears) | the Session, also broadcast as `session.updated` — `invalid_request` for a name outside the palette, `invalid_state` for one caught exiting (ADR 0037) |
| `session.history` | `session_id` | `files[]`: existing session log files, oldest first (`<id>.log.1`, `<id>.log`); works for exited sessions (also from before a restart); empty after retention deleted the log (ADR 0060). Windows read logs with `session.log_tail`; `session.history` serves `mk web` and the CLI on the daemon's computer |
| `session.log_tail` | `session_id`, `max_bytes` (capped at `READ_WINDOW`, 4 MiB) | `data` (base64 on the wire): the newest bytes of the session log (`<id>.log.1` then `<id>.log`), `cut`: older output was left out. Works for exited and hidden sessions; `not_found` for an unknown id |
| `session.transcript` | `session_id`, `offset` (0 on the first read) | `found`, `format` (the profile's `[usage] format` as written, `""` without `[usage]`), `start`, `len`, `data` (base64): one window (at most `READ_WINDOW`) of the agent's transcript file. From `offset` while the file still reaches it, else from 0; from 0 the last window. `found: false` with empty `data` when there is no profile `[usage]`, native id or file. The found path is kept until it no longer opens, and `recap` is queried again only when `history.db` or its `-wal` changed. omp only: `recap` (`{text, at}`, `at` in Unix seconds), the newest row of `session_recaps` in omp's `history.db` for the session (ADR 0105); absent for the other agents and when omp wrote none |
| `session.resume` | `session_id`, `tab_id?` | `SessionSpawnResult` — relaunches an exited agent session into its conversation with the profile's `resume` command, as a new session (same title, color, pin, plan, size; a task's session stays the task's, in its worktree); placed where the old pane still is, else into `tab_id` when that tab is empty (the client places it otherwise). `invalid_state` while the session is live, for a shell, without `native_session_id` or `resume`, in an archived workspace, or while a live session has the same `native_session_id` or task (ADR 0055) |
| `session.relaunch` | `session_id`, `tsp` | `SessionSpawnResult` — stops a live agent session and resumes its conversation like `session.resume`, in the same pane, with TSP on (`tsp: true`) or off (omp's own terminal UI); the pane keeps the choice as `"tsp"` on its layout leaf, which every later resume of that pane follows (ADR 0121). `invalid_state` for a shell, an exited session, while the agent is `working`, or when the session could not resume; `timeout` when it does not stop within 10 s |
| `session.fork` | `session_id`, `native_session_id?` (default: the last one reported), `place` (`pane`/`tab`) | `SessionSpawnResult` — runs the profile's `fork` command as a new session in the source's folder (a task's worktree too, but never as part of the task); the source keeps running. `pane` splits the source's pane, the copy on the right with the same `chat`/`tsp`; `tab`, or a source no tab shows, makes a tab after the source's. Sends `tab.updated`, then `session.forked` (ADR 0131). `invalid_state` for a shell, without a native id or `fork`, or in an archived workspace |
| `session.link_plan` | `session_id`, `path?` (a `.md` file, absolute or project-relative; `null` unlinks) | the Session (also `session.updated`) — live sessions only (`invalid_state`/`not_found` otherwise); `invalid_request` when the file is not `.md`, missing, a folder, over 2 MiB or not UTF-8; the daemon then watches that one file (ADR 0039) |
| `session.plan` | `project_id` | `[{session_id, name, done, total, items[], error?}]` of the project's live sessions with a plan (the last announced checklist, for a client that connects later) |
| `tsp.snapshot` | `session_id` | `{state, surfaces, blobs, reason?}` (ADR 0107): `state` is the session's `tsp`; `surfaces` = `[{id, mode, role?, title?, read_only, seq, root}]` (`mode` `inline` or `screen`, `seq` the last applied frame of omp, `root` the node tree `{id, k, p?, c?}`; at most 3 surfaces); `blobs` = `[{id, mime, data}]` (`data` base64) of the images an `image` node still names, at most 4 MiB; `reason?` is why the session fell back, for the toast. A session that is not TSP, or has no open surface, answers its `state` with empty lists; a session that is not live is answered as `session.attach` answers it. A reply that would pass the 16 MiB frame limit is sent without its blobs (an image then draws its alt text); if it is still too large the call fails with `internal` ("snapshot too large") and the connection stays open |
| `tsp.event` | `session_id`, `surface`, `event` | `null`: `event` is an object whose `ev` is one of `action`, `toggle`, `select`, `activate`, `focus`, `theme`; the daemon adds `sf` (the surface) and writes it to the agent's input as a TSP message. Another `ev` is `invalid_request`. A `theme` event (`{ev:"theme", dark}`) also becomes the `dark` of the next hello |
| `tab.pin` | `tab_id`, `pinned` | TerminalTab, also broadcast as `tab.updated`; pinning takes the tab out of its group; `position` is left alone, so unpinning puts the tab back (right after a group that formed around its place) |
| `tab.arrange` | `project_id`, `tabs` (`[{tab_id, position, group}]`, `group` = `null` or `{id, name, color, collapsed}`) | the changed TerminalTab[], each also broadcast as `tab.updated`; all or nothing (ADR 0140). A group's value goes to every tab of that group. `invalid_request` for a tab of another project, a group on a pinned tab or an unknown color |
| `tab.set_layout` | `tab_id`, `layout` | ok (the daemon stores the JSON as given and validates nothing; leaves are sessions, files, the diff or web pages, §5; `cut` and `layout_sessions` read only session leaves) |
| `hook.report` | `mkrew_session_id`, `agent` (`claude`/`codex`/`omp`/`copilot`/`fake`), `event`, `payload` | ok — `not_found`/`invalid_state` unless the session is live; the report is not stored |
| `agent.profiles` | – | AgentProfile[] (each with `installed`: its program, or the OS shell for a shell without `command`, is found on PATH) + parse errors |
| `slash.list` | `profile_id`, `project_id`, `worktree_task_id?` | `cli?` (absent when the profile's CLI is unknown, then `items` is empty), `items[]` (`name` without `/`, `description`, `argument_hint?`, `source`: `built_in`, `project`, `user`, `managed`, `{"plugin": name}` or `profile`; `group?` on the omp `skill:` row), `errors[]` (files that could not be read); the `/` commands of the profile's agent CLI in the project folder, or the task's worktree, read on the daemon's machine |
| `doc.list` | `project_id` | `DocFile[]` sorted by path: md files matching review globs + md files in `files_changed` session events of the last 24 h + files with unresolved comments (existing files only); each with `open_comments` (unresolved thread roots), `last_session_id?`/`last_changed_at?` (newest such event). Keeps the project watched for `doc.changed` until released (`watch.release`) or the daemon stops |
| `doc.read` | `project_id`, `file_path` | `file_path`, `content`, `hash` (opaque); ≤ 2 MiB UTF-8; `invalid_request` for absolute/`..` paths. Also keeps the project watched (until released) |
| `comment.list/create/reply/resolve/reopen` | `file_path`, `start_line`, `end_line`, `quote`, `body` | DocComment (every comment carries `context`: `doc` (default) or `diff`, replies = their root's; `list`: `project_id` + `file_path?` + `context?` → DocComment[], roots and replies oldest first; `create`: `project_id`, 1-based inclusive lines, `context?` (`diff` = new-side lines of a diff); `reply`: `comment_id`, `body`, `mkrew_session_id?` (set by `mk comment reply` = agent author); `resolve`/`reopen`: `comment_id`). Ids are `c_` + ULID; the prefix is optional when parsing |
| `comment.send_to_agent` | `comment_ids[]`, `session_id` | the thread roots, now `sent` (`sent_to`, `sent_snapshot` = file content), request order; reply ids stand for their thread; all on one file of the live session's project and of one `context` (`diff` → the prompt asks to "Fix the code in <file>" instead of "Update <file>", without "Only edit this file"). The §12 prompt is queued like `session.send` (submit); multi-line sends are wrapped as a bracketed paste when the program enabled mode 2004 |
| `fs.list` | `project_id`, `dir`, `show_ignored` | children (lazy) with git status |
| `fs.read` | `project_id`, `path`, `index_text?` (bool) | content (≤ 2 MB), binary flag, language, `hash?` (opaque, set with `content`), `index_text?` (asked for: the file's text in the git index, ADR 0047); `path` is relative to the root, or an absolute path inside the daemon's absolute notes folder (`[notes] folder`, normalized, no `..`; ADR 0108); any other absolute path is refused as before |
| `fs.read_bytes` | `project_id`, `worktree_task_id?`, `path`, `offset`, `len` | `data` (base64), `size`, `version` (size and modification time): up to 8 MiB of a file for media previews (ADR 0122); `len` over 8 MiB is `invalid_request`; `path` follows the same rule as `fs.read` |
| `fs.write` | `project_id`, `path`, `content`, `expected_hash` | `saved`, `hash`. Writes an existing file (≤ 2 MB text, in place) only if it still hashes to `expected_hash`; else `saved: false`, nothing written, `hash` = the disk's (ADR 0028); `path` follows the same rule as `fs.read`: root-relative, or absolute inside the notes folder (ADR 0108) |
| `fs.create` | `project_id`, `worktree_task_id?`, `dir?` (`/`-separated, `""` = the root), `name` (may hold `/` or `\`: missing folders are made), `folder` | `path` of the new empty file or folder, relative to the root. `already_exists` for an existing entry; `invalid_request` for an empty name, `.`/`..`/drive parts, or a `dir`/`name` outside the root or inside `.git` (checked before anything is created) |
| `fs.new_note` | `project_id`, `worktree_task_id?` | `FsCreated { path }` - creates an empty `note-YYYYMMDD-HHMMSS.md` (local time; `-2`, `-3`, ... while the name exists, up to `-1000`; when all 1000 names are taken the answer is `already_exists`) in the daemon's `[notes] folder` (§20.0: empty = the root of the project or task worktree, relative = under it, absolute = as is), making missing folders; `path` is relative to the root when the note is inside it, else absolute. `invalid_request` (the message names the reason) for a bad folder setting (`..`, `~`, an unusable drive, not a folder) and for a create failure (the OS message: no write access, disk full); `internal` when the blocking task fails to join; nothing is created on an error (ADR 0108) |
| `fs.ignore` | `project_id`, `worktree_task_id?`, `path`, `is_dir` | `null` — appends `/path` (`/path/` for a folder) to the root `.gitignore`, creating it, keeping its line endings, not twice. `invalid_request` for a path outside the root or inside `.git` |
| `fs.find` | `project_id`, `query`, `limit` | fuzzy file matches |
| `fs.search` | `project_id`, `worktree_task_id?`, `query`, `regex?` (default false), `limit?` (default 200) | `{hits: SearchHit[], truncated}`; a `SearchHit` is `{path, line, preview, ranges: [[start, end]]}` (byte ranges in `preview`, at most 200 chars of the line, trimmed); text files up to 2 MiB under the root, smart case (case-insensitive unless the query has an upper-case letter), `invalid_request` for an invalid regex; runs beside the read loop, and a newer `fs.search` on the same connection stops an older one, which answers `invalid_state` |
| `db.list` | `project_id?` (none = every workspace) | `DbConnection[]` by workspace then position, each with `has_password`; a secret is never returned (ADR 0123) |
| `db.save` | `connection`, `password?` | the saved `DbConnection`; `password` only with `secret = keyring` and a typed password, stored in the OS keyring under `mkrew` / `db/<id>`; `already_exists` for a name taken in the workspace, `invalid_request` for a config the daemon rejects (a PostgreSQL connection without a host or user, unless `env_url`) |
| `db.remove` | `id` | `null` - deletes the connection, its keyring entry and its pane states; `not_found` for an unknown id |
| `db.test` | `connection`, `password?` | `null` or the error; connects with the dialog's values without saving (a draft with `secret = keyring` and no typed password uses the stored password); runs beside the read loop |
| `db.tables` | `pane`, `connection` | `DbTable[]`: tables and views with their columns (type, key, foreign key), `editable` and `rowid`; opens the pane's engine on first use; runs beside the read loop |
| `db.page` | `pane`, `connection`, `table`, `offset`, `limit` (at most 500), `filters`, `global`, `sort` | `DbPage {columns, rows, total?, truncated}`; `total` is `null` when the count passed 2 s; a page past 30 s is `timeout`; runs beside the read loop |
| `db.query` | `pane`, `connection`, `sql` | `DbQueryReply {statements}`: per statement its line, text, milliseconds and `rows` (at most 10,000, `truncated`), `affected` or `error`; one 8 MiB budget per reply; no timeout; runs beside the read loop |
| `db.cancel` | `pane` | `null` - stops the running request of the pane and every request already waiting for it; the stopped ones answer `invalid_state` ("cancelled") |
| `db.write` | `pane`, `connection`, `edits` | `written`, or `conflict {index, current?}` after rolling every edit back; one transaction, each cell checked against the loaded value; runs beside the read loop |
| `db.pane` | `pane` | the saved `DbPaneState` (the default when none) |
| `db.pane_save` | `pane`, `connection`, `state` | `null` |
| `db.close` | `pane`, `forget?` | `null` - closes the pane's engine; `forget` also deletes its saved state |
| `meeting.list` | `project_id`, `query?` | `Meeting[]`, newest first; `query` is looked for in the title, notes, summary, transcript and translation, ignoring case; runs beside the read loop (ADR 0132) |
| `meeting.get` | `id` | `MeetingDetail {meeting, notes, segments, summary?, summarizing, recording?}`; for the live meeting it holds every row that an event has shown, and it is `invalid_state` when those rows cannot be saved |
| `meeting.status` | - | `MeetingStatus {live?}` |
| `meeting.devices` | - | `{available, outputs, inputs, has_key}`; `available` is false outside Windows; runs beside the read loop |
| `meeting.probe` | `output`, `input`, `on` | `null` - loudness events for 10 s, sends nothing; `on` again renews, `false` ends it; runs beside the read loop |
| `meeting.set_key` | `key` | `null` - stores the provider key in the OS keyring; an empty key deletes it; a live meeting takes a new key over; runs beside the read loop |
| `meeting.test_key` | - | `null` or the reason; runs beside the read loop |
| `meeting.start` | `project_id`, `title`, `output`, `input`, `translate`, `record?` | the live `Meeting`; `invalid_state` naming the live one, without a key, outside Windows, or when the audio file cannot be made; runs beside the read loop |
| `meeting.set` | `translate?`, `output?`, `input?`, `apply_keywords?` | `null` - the live meeting only; also tries a failed source again |
| `meeting.stop` | - | the ended `Meeting`, after the last text is saved; `invalid_state` when the meeting ended but that text could not be saved; runs beside the read loop |
| `meeting.update_info` | `id`, `title?`, `notes?` | `null` |
| `meeting.remove` | `id` | `null`, its audio file goes too; `invalid_state` for the live meeting or while that file cannot be deleted |
| `meeting.summarize` | `id` | `null` once the agent runs (also when it already did), then `meeting.summary {id, state}` events: `writing`, `{done: markdown}` or `{failed: why}`; `invalid_state` for the live meeting, an empty one, or without an agent that has `ask` or `oneshot` (ADR 0133) |
| `e2e.runs` | `project_id`, `worktree_task_id?`, `brief?` | `{harness, installed, branch?, head?, features[], runs[], active?}` of the target's `e2e/` (§20P, ADR 0136); `brief` answers `harness` and `installed` only, reads no report and starts no watch |
| `e2e.run` | `project_id`, `worktree_task_id?`, `run` | the parsed report of one run; `not_found` for an unreadable or missing one, with the reason |
| `e2e.file` | `project_id`, `worktree_task_id?`, `run`, `path`, `offset`, `len` | as `fs.read_bytes`, for a `.png` under the run's `shots/` only; anything else is `not_found` |
| `e2e.start` | `project_id`, `worktree_task_id?`, `scope[]`, `keep_data?`, `all_viewports?`, `cols`, `rows` | `{session_id}`; `keep_data` adds the kit's `--no-reset` and `all_viewports` its `--all-viewports`; `invalid_request` for a scope that is not plain names or is too long, `invalid_state` without `e2e/node_modules` or while a run Mkrew started goes on for the same reports folder |
| `e2e.env` | `project_id`, `worktree_task_id?` | `{base_url, repos[], services[], reset, browser, viewports[]}`: what a run from this target would use, each repo with its path, branch and commit. Runs the workspace's `e2e/e2e.config.ts` with Node (20 s at most), so the UI sends it only on a click; commands, service variables, personas and passwords are left out, and URLs lose user, password and query. `invalid_state` with the config's own error |
| `e2e.stop` | `project_id`, `worktree_task_id?` | `null`, also when nothing runs; on a run that ended without a report it forgets it |
| `e2e.release` | `project_id`, `worktree_task_id?` | `null` - the client closed its last pane on this target; its watches end (the Files and Git views' claim on the folder stays) |
| `glossary.get` | `project_id` | `Glossary {description, terms}` |
| `glossary.save` | `project_id`, `glossary` | the `Glossary` as saved (trimmed); `invalid_request` for a term listed twice or more than 8,000 characters |
| `forge.setup` / `forge.accounts` | – | `{keyring, gh_logins[]}` / `ForgeAccount[]`, each with `state` (§20R) |
| `forge.connect` | `kind`, `base_url`, exactly one of `token` and `gh_login` | the `ForgeAccount`; `invalid_request` for another address than https (or http on this computer), a GitHub account for another address than github.com (or this computer), or a `gh_login` for another host than github.com |
| `forge.remove` | `account_id`, `confirm?` | ok; `invalid_state` naming the unsent comments without `confirm` |
| `forge.repos` / `forge.link` | `project_id` / `at` (`RepoRef`: `project_id`, `repo`), `remote?`, `account_id?` | `ForgeRepo[]` / the `ForgeRepo` |
| `forge.list` | `project_id?` (none = every workspace), `refresh?` | `PrList[]` |
| `forge.pr` | `pr` (`PrRef`: `account_id`, `path`, `number`), `refresh?` | `PrDetail` |
| `forge.files` / `forge.diff` | `at`, `pr`, `since?`, `commit?` / the same as `target`, `path`, and `head` (the commit on screen) | `{head, files[], viewed[]}` / the file's diff as `git.diff` answers; `forge.diff` is refused when the pull request has another head by now |
| `forge.set_viewed` | `at`, `pr`, `path`, `viewed`, `head` | ok; refused when the pull request has another head by now |
| `forge.viewing` | `pr?` (none = no pull request) | ok; the pull request this connection has on screen and focused, which gets no notification meanwhile (§20R) |
| `forge.review` / `forge.review_set` | `pr` / `pr`, `summary`, `verdict` | `PrReview` / ok |
| `forge.draft_save` / `forge.draft_remove` | `pr`, `draft` / `pr`, `id` | the `PrDraft` / ok |
| `forge.submit` | `at`, `pr`, `head`, `other_drafts` | the `PrReview` left over, empty when all arrived (§20R) |
| `forge.unlock` | `pr` | the `PrReview`, editable again |
| `forge.comment` | `at`, `pr`, `head`, `body`, `anchor?` | ok |
| `forge.reply` / `forge.resolve` | `pr`, `thread`, `body` / `pr`, `thread`, `resolved` | ok; `invalid_state` for a thread that is not in the cached pull request |
| `forge.merge` | `pr`, `head`, `target` (the target branch on screen), `method` (`merge`/`squash`/`rebase`), `delete_branch` | ok; refused when the pull request has another head or target branch by now |
| `forge.checkout` | `at`, `pr` | the `Task` |
| `git.status` | `project_id`, `mode` (`working`/`base`), `since?` (base mode: compare from this commit instead of the merge-base, e.g. `task.checkpoint`; `merge_base` = it) | `branch?`, `head?`, `upstream?`, `ahead`/`behind`, `base_ref?` + `base_auto`, `merge_base?` (base mode); changed files (`path`, `old_path?`, `kind`, `added?`/`removed?`) in `staged`/`unstaged`/`untracked` (working mode; conflicts are `unstaged`) or `against_base` (base mode) |
| `git.diff` | `project_id`, `path`, `mode`, `staged?` (working mode: index side), `commit?`, `since?` (base mode, as in `git.status`) | `binary`, `too_large`, `added`/`removed`, `hunks[]` (`old/new_start/lines`, `header`, `lines[]` with `kind`, `text`, `old_line?`/`new_line?`, `no_newline`, `crlf`) |
| `git.viewed` | the params of `git.status` | `ViewedFile[]` (`path`, `staged`): the files of that list (`working` / `base` / the `since` checkpoint) whose viewed mark still stands (ADR 0065). Re-hashes the marked files through the diff cache and deletes marks whose diff text changed |
| `git.set_viewed` | the params of `git.diff` (no `commit`), `viewed` (bool) | `null`; hashes the file's diff now and stores (`viewed: true`) or removes the mark; `invalid_state` for a file with no diff, `invalid_request` with `commit` |
| `git.stage` / `git.unstage` | `paths[]` or `hunk` | ok; `invalid_request` for a hunk line holding a line feed (it would add sections to the patch) |
| `git.discard` | `paths[]` (empty with a hunk) or `hunk` (a `HunkTarget` of the unstaged diff), `confirm: true` | ok (destructive; UI always confirms first). A hunk is reversed in the working tree only (`git apply -R`, the index stays); `invalid_request` for `paths` together with a hunk, for an untracked file or for a hunk line holding a line feed; a hunk that no longer applies fails with git's text |
| `git.commit` | `message` | new commit hash |
| `git.log` | `limit`, `path?` | Commit[] |
| `git.show` | `commit` | commit info + changed files |
| `ai.generate` | `generation_id` (client-chosen), `project_id?` (required except for `ask`), `worktree_task_id?`, `agent_profile?` (none = project `default_agent`; required for `ask`), `kind` (`commit_message`/`enhance_prompt`/`ask`), `input`, `web?` (`ask` only, default false) | `null` at once; runs the profile's `oneshot` (§6) with a 120 s limit in the project/worktree folder, prompt on stdin; `ask` runs `ask` (else `oneshot`), or `ask_web` with `web`, in `<data>/mkrew/scratch` with the question as the prompt (ADR 0061); a missing command is `invalid_state` naming the line to add; answer in `ai.generated` |
| `git.set_base` | `project_id`, `base_ref` (`null`/blank = auto-detect; trimmed; refused if it starts with `-` or contains whitespace or control characters) | ok — broadcasts `project.updated` (Project carries `base_ref`) |
| `git.fetch` / `git.push` | `project_id` | ok (push = current branch to its upstream, never force) |
| `git.repos` | `project_id` | `string[]`: `""` when the project folder is in a git repository, then each direct child folder holding `.git` (folder or file), sorted; hidden folders, `node_modules` and `target` skipped; not filtered by `.gitignore`; read on every call (ADR 0029) |
| `git.branches` | `project_id`, `worktree_task_id?`, `repo?` (ADR 0029) | `Branch[]`, newest commit first: `{name, remote, current, upstream?, last_commit_at, subject}`; `refs/remotes/*/HEAD` and remote branches that have a local branch are left out; `invalid_state` outside a repository |
| `git.checkout` | `project_id`, `worktree_task_id?`, `repo?`, `branch` | `null`; `git switch <branch>`, for a remote branch `git switch --track <remote>/<name>`; git's stderr is the `invalid_state` message; broadcasts `git.changed` |
| `daemon.status/stop` | – | info / ok; `status` carries `web` = `{enabled, running, error?}`: the `mk web` child the daemon supervises while `[web] enabled` (§20.0, ADR 0053); `error` = the child's last stderr line |
| `agent_review.scan` | `days` (7, 14 or 30) | `null` once the scan runs, then `agent_review.changed` events; `invalid_state` while one runs (ADR 0135) |
| `agent_review.cancel` | - | `null` - stops the scan and keeps the results of the last one |
| `agent_review.get` | `project?` (a folder); the period is that of the last scan | `Overview {scan?, running?, folders, sessions_read, items, sessions, projects, not_measured}`; runs beside the read loop |
| `agent_review.preview` | `group`, `scope`, `skip?` (excerpt ids) | `Preview {prompt, excerpts, withheld}`: the exact prompt; excerpts only from projects that allow them; `not_found` when the finding is gone |
| `agent_review.assess` | `group`, `scope`, `agent_profile`, `prompt` (of the preview) | `null` once the agent runs; the answer or the error is in the item after `agent_review.changed` |
| `agent_review.apply` | `group`, `scope`, `project_id`, `agent_profile?` | `{session_id}` of a new session, which the app places beside the pane; `invalid_state` without a suggestion or for a checklist, `invalid_request` for another workspace |
| `agent_review.set_state` | `group`, `scope`, `action` (`applied`, `dismiss`, `reopen`, `delete_answer`) | `null` |
| `agent_review.set_project` | `folder`, `excerpts`, `verify` | `null`; new verify commands make the next scan read the project again; `invalid_state` while a scan runs |
| `agent_review.clear` | - | `null` - deletes everything the feature stored, not the transcripts; `invalid_state` while a scan runs |

`git.status`, `git.diff`, `git.stage`/`git.unstage`, `git.discard`, `git.commit`, `git.log`, `git.show`, `git.fetch`/`git.push`, `git.viewed`, `git.set_viewed`, `git.branches`, `git.checkout` and `ai.generate` accept `repo?`: one folder name from `git.repos`; the request runs in that child repository. Paths in requests and replies stay relative to the project folder (`fe/src/a.ts`); a path outside the repo, a bad name or `repo` together with `worktree_task_id` is `invalid_request`. `git.changed` has no repo: clients refresh the shown repo (ADR 0029).

**Events**

| Event | When |
| --- | --- |
| `session.output` | **binary frame** (see below): raw PTY bytes, only to attached clients, batched ≤ every 16 ms |
| `session.snapshot` | only to an attached client whose output queue overflowed: fresh screen snapshot replacing the dropped output (backpressure, below) |
| `session.state` | session state changed (`state`, `source` = hook/screen/daemon, `changed_at`) |
| `session.exited` | process exited, with `exit_code` |
| `session.ports` | a run session's port list grew (`session_id`, `ports`): ports are scanned from its screen text (`http(s)://<host>:<port>`, `port(s)[:=] <n>`), first 4 distinct, never removed while it lives |
| `session.usage` | an agent session's token usage changed at a turn end (§20E.3): `session_id`, `input` (fresh, cache excluded), `output`, `cache_read`, `cache_write`, `context`, `context_window?`, `model?`, `transcript?` |
| `agent.limits` | an agent's newest limits changed (`AgentLimits`, see `limits.get`); Codex's come from its transcript at a turn end (§20E.3), Claude's from `mk statusline` |
| `task.updated` / `project.updated` / `tab.updated` | entity changed |
| `session.updated` | a session's title, color, pin, position or plan link changed (`session.rename`, `session.set_color`, `session.pin`, `session.move`, `session.link_plan`), or its `tsp` state changed (ADR 0107): the whole Session |
| `session.terminal_title` | an agent session's terminal title (OSC 0/2) changed: `session_id`, `title?` — leading glyphs stripped, paths ignored, ≤ 60 chars, once per change; memory only (ADR 0031) |
| `tsp.update` | omp's surface changed (ADR 0107): `session_id`, `surface`, `change` = `{kind:"frame", seq, ops, blobs?}` after the daemon applied a frame of omp (`ops` are the ops that applied, without a `set` that changed nothing (kept for `editor`, `input`, `picker`, `image` and `toast` nodes), plus the daemon's own eviction ops, so they can be empty; `blobs` the images the frame needs), `{kind:"open", surface}` when omp opens a surface, or `{kind:"closed", keep}`. Updates arrive in order, one `seq` after the other; a client that sees a gap asks `tsp.snapshot` again. The `mk web` relay does not forward it |
| `session.plan` | the checklist of a linked plan changed (`session_id`, `name` = file name without `.md`, `done`, `total`, `items[]` = first 200 task items `{done, text}` (text cut at 120 chars with `…`), `error?` = why the file cannot be read, counts then 0): sent at once on link and ≤ 1 s after each change of the file (debounced), never twice with the same content; `-`, `*` or `+` items (`[ ]`/`[x]`/`[X]`) outside code fences (ADR 0039) |
| `task.deleted` | task removed (`task_id`, `project_id`; ADR 0004) |
| `conflict.detected` | two sessions edited the same file within 60 s (M5): `project_id`, `path`, `session_ids`, `task_ids` |
| `doc.changed` | a watched md file changed (`project_id`, `file_path`, new `hash`, `null` = deleted); its comments are re-anchored right after (`comment.updated`) |
| `comment.updated` | comment created/replied/state changed (incl. agent replies via CLI) |
| `session.forked` | a `session.fork` placed its session (`session_id`, `project_id`); the UI focuses that pane |
| `notification.clicked` | user clicked an OS notification on Linux (UI focuses that pane; Windows uses a `mkrew://` link, §8) |
| `git.changed` | workspace git state changed (debounced: 300 ms quiet, at most 2 s after the first change, 5 s while an agent session of the project is `working`; a batch with nothing to report after filtering sends nothing). `files` is true when working files changed, false when only the git state did; the daemon's own announcements after a git request send false and the watcher reports the files |
| `ai.generated` | answer to an `ai.generate` (`generation_id`, `project_id?` = the request's, `text?` trimmed and, except for `ask`, unfenced, `error?`) |
| `project.cloned` | end of a `project.clone` (`clone_id`, `project?` the added workspace, `error?` git's message) |
| `meeting.update {id, rev, segments, pending}` | rows of the live meeting are new or changed, or its unfinished text changed; `rev` grows by one; each unfinished text has `start_ms` and `row`, the `seq` of the segment it continues, if any |
| `meeting.status {live?}` | something shown about the live meeting changed (state per source, error, devices, translation, `recording` and `recording_error`), or it ended |
| `meeting.level {client, me}` | loudness of both sources, 5 times a second, while a meeting is live or a probe runs |
| `meeting.summary {id, state}` | an agent began (`writing`) or ended (`{done: markdown}`, saved already, or `{failed: why}`) the summary of a finished meeting |
| `agent_review.changed {running?, error?}` | a scan moved on (at most 4 times a second), ended, or an item changed; `running` is `{done, total}`; holds no transcript text |
| `e2e.changed {project_id, worktree_task_id?}` | the reports or the run of an E2E target changed; ask `e2e.runs` again; sent to every watched target that reads the same reports folder |
| `forge.changed {account_id, pr?}` | an account, a list or a pull request changed; a client asks again for what it shows (§20R) |
| `forge.clicked {project_id, pr?, thread?}` | the user clicked the OS notification of a pull request on Linux; no `pr` = the page of all pull requests (Windows uses a `mkrew://pr` link) |

**Framing.** Every frame = `u32` big-endian length + `u8` kind + payload. Kind `0x01` = JSON
(requests, responses, events). Kind `0x02` = terminal output: 16-byte binary ULID of the session
followed by raw PTY bytes — no JSON, no base64, because agents and builds can print tens of MB.
The length counts the kind byte plus the payload; frames longer than 16 MiB are rejected as a
protocol error (the connection is dropped). Small inputs (`session.input`) may stay base64-in-JSON.

**Order of replies.** The daemon reads one connection's requests in order and most replies follow
that order. Requests that can take long run beside the read loop and answer when they are done,
so a later request can be answered first and clients match replies by `id`: `git.*` (not
`git.set_base`), `session.transcript`, `session.log_tail`, `session.files`, `doc.list`, `fs.find`,
`fs.search`, `slash.list`, `port.list`, and the requests marked "runs beside the read loop" above.
`session.input`, `tsp.event`, resize, attach, detach and tab, task and project edits are handled in
the loop, in order. The git writes of one connection (`git.stage`/`unstage`, `git.discard`,
`git.commit`, `git.checkout`, `git.set_viewed`) run one at a time in the order they were sent.
`git.fetch`/`push` start after the writes sent before them (a push sees the commit). Later writes
wait only while a push reads its branch and upstream, never for the network, so a hung remote blocks
no stage or commit; a commit made before git reads the branch may go along with the push. Git reads
wait for none of these writes, except `git.viewed`, which answers after the marks set before it;
at most 4 reads per connection run at a time. So a client that needs to read what it wrote waits for
the write's reply first. `turn.restore`, `task.undo`, `task.merge` and `task.remove_worktree` change
the working copy: they are handled in the loop after the writes sent before them.
What keeps a folder watched (`git.status`, `fs.find`, `doc.list`) is
done in the loop, so a later `watch.release` wins. A request whose connection closed still runs to
its end; its reply is dropped.

**Backpressure.** Each attached client has a bounded output queue (e.g. 4 MB). If it overflows
(slow or frozen UI), the daemon drops the queued bytes and sends a fresh screen snapshot instead.
The daemon never buffers unboundedly and never blocks a PTY reader on a slow client.

**Screen snapshot.** `session.attach` returns `{state, snapshot}`; `session.snapshot` carries
the same `snapshot`. A snapshot is the visible screen of the daemon's emulator plus its history
(ADR 0030): `cols`, `rows`, `lines` (one array per row of style runs `{text, fg, bg, flags}`,
trailing default blanks omitted), `history` (the rows above the screen in the same format, oldest
first, at most the daemon's 1,000 lines; empty and omitted on the alternate screen), `cursor`
`{row, col, visible}` and `modes` (`alt_screen`, `app_cursor`,
`app_keypad`, `bracketed_paste`, `mouse`, `sgr_mouse`, `focus_events`). Colors are `"default"`,
`{"indexed": n}` (0–15 = ANSI) or `{"rgb": [r, g, b]}`. `flags` bits: bold 1, dim 2, italic 4,
underline 8, inverse 16, hidden 32, strikeout 64, wide 128 — a run is all single-width or all
double-width (`wide`) chars. Output frames sent after a snapshot continue from it. Painting a
snapshot scrolls `history` into the client terminal's scrollback before it draws the screen.

Rules: on
`protocol_version` mismatch the daemon replies `version_mismatch` (its text names both versions).
This computer's window then stops an older daemon (greeting it with its own version, then `daemon.stop`), waits for its lock and starts its own; a newer daemon is left running and the window shows the message (ADR 0125).
While an in-app update installs, the window does not reconnect, so it never starts the old daemon again under the new app.

v2 adds requests and events in §20; each milestone that changes the protocol bumps `PROTOCOL_VERSION`.

Protocol 40 (ADR 0053): `daemon.status` gains `web`.

Protocol 49 (ADR 0087): request `watch.release`.

Protocol 50 (remote machine, spec 2026-10-29 §5): requests `session.log_tail`, `session.transcript`, `fs.create` and `fs.ignore`.

Protocol 51 (port manager, spec 2026-11-01): requests `port.list` and `port.stop`.

Protocol 52 (slash picker, spec 2026-11-04): request `slash.list`.

Protocol 53 (ADR 0095): `attachment.save` takes `owner` (`{"session": id}` or `{"project": id}`) instead of `session_id`.

Protocol 54 (Polish spec 2026-11-21 §8): requests `git.branches`, `git.checkout`, `fs.search`.

Protocol 55 (Widget bar spec 2026-11-22 sections 5 and 6, ADR 0102): requests `limits.get` and `limits.report`, events `agent.limits` and `machine.stats`.

Protocol 56 (ADR 0103): `git.discard` takes `hunk`.

Protocol 57 (ADR 0105): `session.transcript` result gains `recap`.

Protocol 58 (ADR 0106): event `machine.stats` and `MachineStats` removed; `agent.limits`, `limits.get` and `limits.report` stay.

Protocol 60 (ADR 0108): a tab layout's leaves can be files (`{"file": "..."}`) and the diff (`{"diff": true}`) as well as sessions; request `fs.new_note`; `fs.read` and `fs.write` accept an absolute path inside the daemon's notes folder.

Protocol 61 (ADR 0107): requests `tsp.snapshot` and `tsp.event`, event `tsp.update`, and `Session.tsp` (`off`, `waiting`, `live`, `fallback`; daemon memory only, like `terminal_title`).

Protocol 62 (ADR 0111): a tab layout's leaves can be browser panes (`{"web": "<url>", "id": "<ulid>"}`); an older UI would drop the leaf and write the layout back without it.

Protocol 65 (ADR 0122): request `fs.read_bytes`.

Protocol 66 (ADR 0123): `db.*` requests; a layout leaf can be a database pane.

Protocol 67 (ADR 0127): requests `schedule.list`, `schedule.create`, `schedule.update`, `schedule.delete`, `schedule.run_now` and `schedule.runs`, event `schedule.changed { project_id }`.
`schedule.create` and `schedule.update` take `when` (`{"once": <unix ms>}` or `{"cron": "<5 fields>"}`); a bad value is an `invalid_request` error.

Protocol 68 (ADR 0131): request `session.fork`, event `session.forked`.

Protocol 69 (ADR 0132): requests `meeting.*` and `glossary.*`, events `meeting.update`, `meeting.status` and `meeting.level`.
`mk web` refuses these requests and does not forward these events.

Protocol 70 (ADR 0133): request `meeting.summarize`, event `meeting.summary`, `meeting.start` takes `record`, and `MeetingDetail` and `LiveMeeting` have new fields.

Protocol 72 (ADR 0136): requests `e2e.*`, event `e2e.changed`, and a layout leaf can be an E2E pane.
`mk web` refuses these requests and does not forward the event.
71 is not used.

Protocol 73 (ADR 0137): requests `security.status`, `security.install`, `security.scan`, `security.cancel`, `security.list`, `security.get`, `security.ignore` and `security.reopen`, event `security.changed { project_id }` (`null` = the install). `mk web` refuses the requests and does not forward the event.

Protocol 81 (ADR 0150): `security.scan` takes `categories?` (empty = everything) and `Scan` has `categories`. 80 was never released: the pull requests UI takes 82.

Protocol 76 (ADR 0140): request `tab.arrange` and `TerminalTab.group`; `tab.move` is gone.

Protocol 75 (ADR 0139): requests `forge.*`, events `forge.changed` and `forge.clicked`.
`mk web` refuses these requests and does not forward these events.

Protocol 77 (ADR 0135): requests `agent_review.*`, event `agent_review.changed`.
`mk web` refuses these requests and does not forward this event.

Protocol 82 (ADR 0139): request `forge.viewing`; `head` in `forge.diff` and `forge.set_viewed`; `target` in `forge.merge`; `port` and `http` of a remote in `forge.repos`.

Protocol 41: `session.move` and `Session.position`.

Protocol 45: `Project.jira_keys`, `project.update` `jira_keys?` (ADR 0066).

Protocol 46 (ADR 0065): `git.viewed`, `git.set_viewed`.

Protocol 47 (ADR 0069): `Project.position`, `project.update` `position?`.

---

## §8 Daemon

- **Startup:** take the lock (exit if another daemon runs); run migrations; mark sessions left in working/needs_input/idle as `exited`; mark a meeting left live as `interrupted`; run retention (ADR 0060) and `VACUUM` the database when over a quarter of it is free; open the IPC endpoint;
  then resume (below).
- **Spawn:** create the PTY with `portable-pty`, `cwd` = project path, env `MKREW_SESSION_ID`,
  `MKREW_SOCKET`, `MKREW_MK`, `TERM=xterm-256color`. The daemon removes `OMPCODE` from the PTY environment,
  so a daemon started from an omp shell does not make the omp extension turn itself off.
  On Windows the daemon is started in a new process group, which makes it ignore Ctrl+C, and every session process would inherit that.
  The daemon clears the flag at startup, so Ctrl+C reaches the programs in a session (`ping -t` in cmd, a node program in PowerShell).
- **PTY reader threads:** `portable-pty` reads are blocking, so each session gets ONE dedicated OS
  thread that reads into a buffer and forwards chunks over a bounded channel to tokio. Never call
  blocking PTY reads inside async tasks.
- **Headless emulator per session:** the daemon feeds every chunk into its own
  `alacritty_terminal` instance sized to the session, with a bounded scrollback (1,000 lines,
  ADR 0082). It is used for (a) state detection on the real screen text and (b) instant attach
  snapshots, which carry those lines (ADR 0030).
  Memory budget: a cell costs about 24 bytes (≈ 2.9 MB per full 120-column history), so the
  daemon scrollback stays bounded. Long history lives in the session log file on disk.
- Output fan-out per chunk: emulator → state detector (at most 4 scans/s per session, ADR 0088),
  session log file (buffered writer), attached clients (binary frames, §7).
- **Command lookup:** on Windows try `PATHEXT` (`claude.cmd`, `.ps1` shims).
  Clear error if not found.
  On macOS the `PATH` is the login shell's, merged before the process's own (`mkrew_core::login_path`, §20L).
  So Homebrew/npm installs are found, also by an app opened from Finder, the Dock or non-interactive ssh.
- **State detection:** one state machine per session (lives in `mkrew-core`, pure, unit-tested).
- **Send queue:** `session.send` while the session is `working` is queued and delivered when the
  session reaches idle/done/needs_input.
  A delivery ends a resize's settle window (§6), and a resize opens none while a delivered text still waits for output, so the agent's reaction counts.
- **Resume:** on startup, for each task in running/needs_input whose last session has a
  `native_session_id` and whose profile has `resume`, spawn the resume command. Otherwise set the
  task to needs_input with the note "session stopped — run again?". Then, for each session marked
  `interrupted` (it exited during the daemon stop, or was still live at startup after a
  crash/reboot) that has no task, is an agent, and is still a leaf of a tab layout: spawn the
  resume command in the same pane. One that cannot resume stays exited. The mark is cleared at
  startup, so each session is resumed at most once. A resumed session keeps its linked plan
  (`plan_path`). Then every interrupted session that did not come back (a shell, a run command,
  an agent that cannot resume) leaves its tabs; a tab left without panes closes unless pinned,
  and interrupted shells and run commands are hidden like `session.remove`, while agents stay in
  History (archived workspaces are skipped; ADR 0093). A session that exits while the daemon runs
  (a shell or agent that quits, a killed one, a run command) leaves its tab layout; one cut off by
  the daemon stop keeps its pane until that startup step (ADR 0017, ADR 0033). Any exited agent
  session can also be resumed on request: `session.resume`, History's **Resume**,
  `mk session resume` (ADR 0055).
- **Run commands:** after resume, `project.run_start` (all) for every non-archived project with
  `run_autostart` and at least one command (ADR 0018).
- **Schedules:** a tokio task `scheduler`, started after resume and the run-command autostart (ADR 0127).
  Each loop loads the enabled schedules of non-archived workspaces with `next_run_at` set.
  For each one due by the wall clock it fires, or records `missed`, then sets `next_run_at` to the next occurrence; a once schedule is then done and disabled.
  The loop sleeps until the earliest `next_run_at` but at most 30 s, or until a create, update, delete or enable wakes it; the wall clock decides, so a sleeping Mac fires late by at most that cap.
  A run missed while the machine slept or the daemon was stopped runs once when `now - due` is within the schedule's grace (default 60 min); else it is `missed`.
  Many missed occurrences give one run.
  An agent run with `target = session` spawns a session in the workspace's "Scheduled" tab (created on first use, pane title `⏰ <name>`); with `target = task` it creates a task and runs it, optionally in a worktree; a command run types the command into a shell in the "Scheduled" tab.
  When the previous run's session is still `working` or `needs_input`, the run is `skipped_busy`; Run now ignores that.
  An error (unknown profile, no default agent, spawn or worktree failure) records a `failed` run and keeps the next run.
  An OS notification "⏰ <name> started" or "⏰ <name> failed: <error>" shows under `[notify] schedules`; Run now shows none.
  Hourly retention keeps the newest 50 runs per schedule.
  Schedules fire only while the daemon runs.
- **Notifications:** OS notification when a session enters needs_input or done; at most one per
  session per 30 s. Clicking it shows that session's pane: on Windows the toast opens
  `mkrew://session/<id>?project=<id>`, which the user's daemon registers under HKCU for the
  `mkrew.exe` beside it (the running UI shows the pane, or a new UI starts on it, ADR 0079).
  A Windows toast shows under the name and icon of Mkrew, with a picture of the state (needs input,
  done) and an Open button; a session's newer toast replaces its older one (ADR 0144); on
  Linux it emits `notification.clicked`. Pull requests notify too (§20R). While `[web] push` is on, `mk web` also
  sends a Web Push notification to each phone that opted in, under the same `[notify]` switches and
  the same 30 s limit (ADR 0067; §20.0).
- **Session logs:** `<data>/mkrew/sessions/<session_id>.log`, rotated at 5 MB; deleted 7 days after the session ended unless a tab still shows it (ADR 0060).
- **Retention:** hourly (and at startup): logs as above; `session_event` rows of kind `files_changed`, `edited` (and `hook`, which older versions wrote) older than 7 days. Session rows, turns and `usage` events stay.
  Cached pull requests that are closed or merged, or open but gone from a later complete list of their repository, go 7 days after their last load, unless they have an unsent review or their checkout task still exists (§20R).
- **Pull requests (§20R):** before clients connect, a review left in `sending` becomes `unknown`.
  A background task then refreshes the lists of the connected accounts.
- **Project watcher:** skips `.git`, `node_modules`, `target` and `.worktrees/`; honours every `.gitignore` from the project root down and `.git/info/exclude`, with git's precedence (the deepest level with a match decides each path prefix; nothing inside an ignored folder is reported or read, except Markdown, which stays reported when gitignored (not under `.git`, `node_modules`, `target`, `.worktrees`) for doc review). One `files_changed` row per batch, stored on the project's newest live session.
  A batch of files only under an `e2e/reports/` folder, without a git state change, sends no `git.changed`: an e2e-kit run writes ignored `.md` reports there (§20P).
- **Backups:** daily copy of `mkrew.db` to `<data>/mkrew/backups/`, keep 7; through a connection of its own, so requests do not wait for the copy.
- **Live meeting (§20O, ADR 0132):** at most one, owned by the daemon, so it goes on without a UI.
  A live meeting holds the sleep inhibitor, whatever `[awake]` says (§20A.5).
- **Shutdown:** `daemon.stop` asks every PTY to terminate, waits ≤ 5 s, then kills.
  A live meeting gets 2 s to save its text; the next start marks it `interrupted`.
  A change to the user's files that is running (file save, undo, turn restore, a Git view change other than fetch and push, task merge, worktree removal) is finished, without a limit.
  Any other blocking work (host requests, `gh`, `ssh`, `git fetch` or `push`, clone) gets 3 s, then the daemon ends without it.
- **Logging:** daily rotating files; level via `MKREW_LOG`. Panics are logged with backtrace.
  The UI writes `<data>/logs/ui.log` the same way (moved to `ui.log.1` at a start that finds it above 1 MiB).
- On Windows, start detached with no console window (`CREATE_NO_WINDOW | DETACHED_PROCESS`).

---

## §9 CLI (`mk`)

```
mk daemon start | stop | status
mk project add <path> [--name N]
mk project list
mk project update <project> [--base develop | --auto-base] [--run-autostart on|off] [--jira <KEYS>]
mk project run <project> [name]      # runs the run commands in the "run" tab (prints `<name> <session id>`)
mk project restart <project> [name]  # stops, then runs them again
mk project stop <project> [name]     # stops them
mk ports [--json]                      # listening TCP ports of the daemon's machine: port, workspace, main or worktree branch, source, pid
mk ports stop <port> [--pid <pid>]     # stops the process on that port (a run command's session ends); --pid when several listen
mk task add <project> "<title>" [--prompt "..."] [--agent claude]
mk task list [--project P] [--status S]
mk task run <task-id>
mk task undo <task-id> [--yes]         # prints files + diff since the checkpoint; --yes discards
mk session list [--project P]
mk session history <session-id>        # prints the session's raw output log (also exited ones)
mk session resume <session-id>         # relaunches an exited agent session's conversation; prints the new id
mk session fork [<session-id>] [--tab] [--native-id ID]   # copies its conversation into a pane beside it (or a tab); default: this pane's session; prints the new id
mk session spawn <project> --agent <profile>   # prints the new session id
mk attach <session-id>                 # raw-mode attach; detach with Ctrl+]
mk web [--listen ADDR] [--host NAME] [--new-token]  # phone page over the tailnet (ADR 0052); --new-token also drops push subscriptions (ADR 0067)
mk send <session-id> "<text>" [--no-submit]
mk wait <session-id> --until idle,needs_input,done [--timeout 60000]
mk integration install|uninstall|status <claude|codex|omp|copilot>
mk hook <agent> <event>                # called by agent hooks, not by users
mk statusline                          # Claude Code's status line command (ADR 0102): reports the rate limits, then runs your own status line; set up by `mk integration install claude`
mk open <project> [file[:line]]        # opens in Zed
mk comment list [--file <path>] [--project P]  # default project: MKREW_SESSION_ID's, else cwd's
mk comment reply <comment-id> "<text>" # used by agents to answer review comments
mk schedule add <project> --name N (--at "2026-12-21 09:00" | --at 09:00 | --every hourly|daily|weekdays|weekly [--time 09:00] [--day mon] | --cron "0 9 * * 1-5") (--prompt "..." [--agent omp] [--task [--worktree]] | --command "npm run backup") [--grace 60] [--disabled] [--json]
mk schedule list [--project P] [--json]
mk schedule edit <id> [the add flags] [--enable | --disable]   # --agent default clears the agent
mk schedule rm <id>
mk schedule run <id>                   # runs it now; prints the session or task id
mk schedule runs <id> [--limit 20] [--json]
mk security status [--json]            # the scanners, and what would be downloaded
mk security install                    # downloads the missing ones
mk security scan [project] [--task ID] [--category injection,secrets] [--no-wait]
mk security cancel [project] [--task ID]
mk security list [project] [--task ID] [--all] [--json]
mk security show <id> [--task ID]      # --task: as the list of that task shows it
mk security ignore <id> --reason "..." [--task ID]
mk security reopen <id> [--task ID]
mk proxy                               # stdin/stdout ↔ daemon socket, for machine windows over ssh (ADR 0089)
```

`mk` resolves the current session from `MKREW_SESSION_ID` when relevant (e.g. `comment reply`
records the agent as author). `mk attach` makes Mkrew usable without the UI, including over SSH.

---

## §10 UI: layout, workspaces & terminals

One Space window with the sidebar (or one Space window per workspace, see "Window modes", ADR 0115), plus any number of detached windows holding terminal tabs (ADR 0096).
A title bar on top spans both columns (Windows and macOS draw it; Linux keeps the OS
title bar and shows the same bar under it, without window controls; ADR 0034):

```
┌───────────────────────────────────────────────────────────────────────────────────────┐
│ ◧ A api ▾ │ [▣ ● tab ✕] [>_ ○ tab ✕] [▤ a.rs ● ✕] [± Diff ✕] +  ⚠ Claude 5h 84% (● 2 running ▾) ▦ ▤ ◫ ◨ ─ □ ✕ │
├──────────────┬────────────────────────────────────────────────────────────────────────┤
│ [⌕ Filter… /]⇲+│ ┌ the terminal pane, no header ──────────── ⤢ Pane zoomed ┐              │
│ [All│Working│Needs you]│                                                              │
│ ▾ A api         (◌ 1)│  Todo │ Running │ Needs input │ …                              │
│   ◌ fix login     2m │  …or the terminal tabs/panes                                   │
│   ▾ Runs 1           │  …or the Markdown review view                                  │
│   ● FE        :5180  │                                                                │
│ ──────────────────── │                                                                │
│ ▸ W web          idle│                                                                │
│ ▸ 2 empty workspaces │                                                                │
│ ● Next that needs you ⇤│                                                              │
└──────────────┴────────────────────────────────────────────────────────────────────────┘
```
ADR 0054 simplified this screen: one place per piece of information, color for status only,
empty things hidden, detail on hover / in menus. It removed the old status bar; ADR 0102 added a thin widget bar along the bottom and ADR 0106 removed it again: there is no bottom bar, the terminal tabs live in the title bar, and the agents' limits show as a chip in it (see "Limits chip" below).
The right panel (below) is a third column right of Terminals.
Its tab row is `[Files│Session│Git]`; files and the diff open as tabs and panes of Terminals (ADR 0108), so the title bar has no Editor or Diff chip.

- **Sidebar:** workspaces; expanding one lists its live sessions with status (§11); a session that
  exited leaves the list and its pane leaves its tab (ADR 0033; History keeps it).
  A **search field** (`⌕ Search sessions`, with its shortcut at the right) is the top of the sidebar, beside a **New session** button (the default agent, in the shown workspace).
  `/` (while no terminal or field has the keyboard) and Alt+0 (⌘K on macOS) focus it; Esc clears it and gives the keyboard back; `×` inside it clears it while it holds text.
  It matches workspace name, agent and
  session title as you type (every word must match; client-side, not remembered; while it holds
  text ↑/↓ move a highlight over the matching session rows, no wrap, and Enter opens the
  highlighted one, the first by default, or the first workspace when no session matches; with an
  empty box Enter gives the keyboard back to the pane).
  Alt+0 (§13) focuses the box with the active row highlighted, and ↑/↓ in an empty box does the same: with an empty box ↑/↓ walk every visible row, ←/→ fold / unfold the highlighted row's workspace and Enter opens it; with text ←/→ move the caret. The highlighted row scrolls into view.
  Tab / Shift+Tab in the box step the All / Working / Needs you chips.
  The sidebar has no row of buttons above the list: "Remove idle agents and terminals" and "Collapse all workspaces" / "Expand all workspaces" are palette entries (§13), and workspaces are added from the switcher, the palette and the Add workspace command (§13).
  Without workspaces the sidebar keeps its "Workspaces" header with `+` and the empty state, whose primary action adds one.
  The segmented control `All N`, `Working N` and `Needs you N` (N amber while
  above 0) sits under it and narrows the list (the numbers count the sessions matching the filter text). *Needs
  you* is what the Inbox listed before: needs_input, plus done and not yet viewed (ADR 0036).
  While a filter or chip is on, only workspaces with a match show, open.
  The list is flat (ADR 0152): no cards, no stripes, no boxes around rows.
  The open workspaces come first, each a header with its rows under it; then a thin line, the collapsed workspaces as headers, and one row `N empty workspaces` (no session and no run command, except the shown and the pinned ones) that lists them on a click.
  A **header** has a chevron, the colored letter avatar (the only place the workspace color shows), the name and a pin icon.
  At its right are an amber chip with the number of sessions that need you and a blue one with a running arc and the number that work, else the word `idle`.
  Under the pointer they give way to New session in this workspace, Pin / Unpin and More (the workspace menu, also on a right-click).
  The shown workspace's header is filled only while none of its rows is the selected one (collapsed, filtered out, or no session focused; ADR 0068), so one highlight marks where you are.
  A **session row** has a status icon (§11; its hover says the state), a pin icon when pinned, the keyword in grey, the title (ellipsized, in full in its tooltip), the time in one unit (`24m`, `3h`, `1d`; the exact time in its tooltip) and ✕ (always on the selected row, else on hover over the end of the title).
  Agents come before terminals, whose title is `powershell · title`, without a time.
  Run sessions are not session rows.
  The Runs rows described next are hidden for now (`SHOW_RUNS` in `shell/sidebar_list.rs`, ADR 0154); the palette's Run commands and the `run` tab do their work.
  A **Runs** row with the number of run commands closes the workspace; a click folds it, and folded it shows the ports.
  Under it each run command has a green dot while running, a hollow ring when stopped or a red × after an exit, its name and its ports; a running one opens its pane on click (right-click: pane menu) and has Restart and Stop on hover, a stopped one has Start.
  The **footer** (inside the sidebar's width) has `Next that needs you` (hidden without one; it opens the next session as Ctrl+Shift+I does, unfolds its workspace and scrolls to its row), the voice input state while there is
  one (§20G; shown in the title bar while the sidebar is hidden) and the compact toggle.
  There is no Inbox card: the chips, the footer and Ctrl+Shift+I replace it; hovering a
  session row still peeks it (§20A). Toggle sidebar (Ctrl+Shift+B, the title bar's `◧`, palette) hides it.
  The layout is remembered as `[ui] sidebar = "full" | "compact" | "hidden"` (default full),
  written by both toggles and read at start (a peek or menu showing it for a moment is not saved).
  Toggle compact sidebar (Ctrl+Alt+B, the footer's `⇤` / `⇥`, palette) narrows it to a rail:
  workspace avatars with `?` or the working count, and per open workspace its sessions' status
  mark + agent chip; hovering a rail row shows its full name, status and folder as a tooltip
  (instead of the peek). Entering the rail clears the filter and chip; a hidden sidebar comes back
  at the width it had, and Ctrl+Alt+B on a hidden sidebar shows the rail. Not remembered
  across restarts (ADR 0040). Drag the full sidebar's right edge to resize it (200–480 px, at most
  half the window; saved as `[ui] sidebar_width` when the button is released).
- **Plan progress:** the selected session row of a session with a linked plan shows a thin
  progress bar (done / total of its checklist) under its name line (ADR 0039).
- **Remove:** the workspace menu's "Remove workspace…" archives it after a confirmation
  (`project.archive`, ADR 0019); a session row's ✕ (on hover) removes a live session from the
  sidebar (`session.remove`; it asks first and the session is stopped). A session that exits needs
  no removing (ADR 0033).
- **Color:** the workspace menu's swatches give a workspace one of 9 colors, shown as a letter
  avatar tinted with the color before its name (decoration only, ADR 0020, ADR 0027, ADR 0152).
  A pane has its own color too: right-click its tab, Change color (the sidebar row menu has it as well; same palette; ADR 0037).
  A colored pane has a 2 px line of its color at its top.
- **Pin:** the workspace menu, the pane menu (right-click a sidebar session row; Shift+F10 on a terminal) and the tab menu have Pin / Unpin
  (the palette has "Pane: Pin / Unpin" for the focused pane; `project.update` `pinned`, `session.pin`, `tab.pin`, §7). A
  pinned workspace leads the sidebar, a pinned session leads its workspace's list and a pinned tab
  sits at the left of the tab area; each group keeps its usual order (workspaces by dragged order, then age;
  sessions newest first, tabs by position), and unpinning puts the item back in it. A pinned item
  shows a pin icon next to its name (after it in the sidebar, before it on a tab). Pins are stored (§5), so they survive a restart; a resumed session
  keeps its pin (ADR 0017).
- **Reorder:** drag a workspace's header in the full sidebar to move it among the pinned or the
  unpinned workspaces (`project.update` `position`, the group numbered `1..=n`; ADR 0069), with
  the same drag look as tabs and rows; off while filtering and in the compact rail.
- **Views per workspace:** Terminals (a click on any tab: terminal, file or diff), Board and Docs (icons in the title bar, only with `[features] docs` for Docs; a second click returns to Terminals).
  There is no Editor view and no Diff view: files and the diff are tabs and panes of Terminals (ADR 0108).
- **Title bar** (44 px, ADR 0027, ADR 0034, ADR 0054, ADR 0106, ADR 0141), one bar across both columns, left to right:
  the computer chip (below); the sidebar toggle `◧`; the workspace avatar + name ▾ (a dropdown of the workspaces, click switches, plus "Add workspace…" and, in this computer's window, the other computers, below);
  the tab area; a drag space; the right group; on Windows the window controls.
  A 1 px rule (`title_rule`) sets the groups apart: between the left group and the tab area, between the `+` row and the drag space, and before the right group (the one before the window controls stays).
  A rule is never a drag or press target; a detached window draws the rules where its groups exist (its left group is the computer chip alone).
  While the full sidebar is open, the tab area starts at the sidebar's right edge and follows it when it is dragged (`sidebar::tabs_start`, ADR 0149); the rule before it is not drawn then, and the room after the workspace name drags the window.
  A left group wider than the sidebar pushes the tab area on.
  With the compact rail, a hidden sidebar, a window per workspace or a detached window, the tab area follows the left group.
  - **Tab area:** the pinned tabs, a 1 px rule, the other tabs (terminal tabs, file tabs and the Diff tab alike), and the `+` row (below).
    The area scrolls sideways when the tabs do not fit; the active tab is scrolled into view; a tab shrinks to `TAB_MIN_WIDTH` (`TAB_ACTIVE_MIN_WIDTH` for the active one) before the area scrolls, `TAB_MAX_WIDTH` (`TAB_ACTIVE_MAX_WIDTH` for the active one) is its maximum; the `+` row stays visible after the scrolled tabs.
    Only empty room of the bar moves the window, so a click on a tab never does.
    A tab shows its status icon (see Terminals below), a pin icon when pinned, its keyword, its title and ×; the active tab has a solid `tab_active` fill (never equal to `pane_gap`, a `theme::problems()` rule) and a stronger outline, the others are transparent with a hover fill (§14); a click activates the tab and shows Terminals, a middle click closes it.
  - **Meeting chip** (§20O): while a meeting is live, every window and workspace shows a chip in the right group with a red dot and the running time; a click shows the meeting.
  - **`+` row** (ADR 0108): the button is a `+`.
    On hover or keyboard focus it grows to the right, on the same line, in 150 ms ease-out (at once with reduce motion), into `[+] [default agent] [default terminal] [new note] [browser] [database] [tools] [E2E] [meeting] [▾]` (the meeting item on Windows only, not in a machine window, §20O).
    It collapses 150 ms after the pointer leaves both the `+` and the row, so the pointer can travel to the items.
    The items are the default agent profile's logo (tooltip "New <agent> tab" with Ctrl+Shift+A; hidden when no profile is installed), `square-terminal` (tooltip "New <shell> tab" with Ctrl+Shift+T; the workspace's default shell), `notebook-pen` (tooltip "New note" with Ctrl+Alt+N), a globe (a browser pane, §20M), a database icon (tooltip "New database pane", §20N), a wrench (tooltip "New tools pane", §20T), a list-checks icon (tooltip "New E2E pane", §20P; the `▾` menu has no row for it), a meeting icon (tooltip "New meeting pane", §20O) and `▾`.
    A click on an agent, shell or note item opens a new tab right after the active one; a drag starts the same thing as a leaf at the drop edge of a pane (see Drops below) or a new tab on the tab area.
    `▾` (tooltip "More…") opens the menu of before: one row per installed agent profile (the workspace's default first with ✓ and Ctrl+Shift+A), "Agent" when none is listed, Shell (Ctrl+Shift+T), Browser, Database, Tools, Meeting, Empty tab; each row opens a new tab; it is not draggable.
    Keyboard: Tab reaches `+`, ← / → move between the items, Enter picks, Esc collapses.
    While a session starts the row shows the starting spinner (loading dots) instead.
    Every item is a `Look::Icon` button with a focus ring.
    Alt+Shift+A and Alt+Shift+S add a pane to the current tab instead.
  - **Right group:** the voice status while the sidebar is hidden, the "need you" chip (a window per workspace only, see "Window modes"), the limits chip (Space windows, only at 80% or more, see "Limits chip"), the Run pill (only with `[ui] run_button`, off by default, ADR 0143), the update button (only when an update is known), the toggles of the focused agent pane (below), Board (`SquareKanban`), Docs (`BookOpen`, only with `[features] docs`), Split ▾ (`◫`: Split right, Split down, Equalize panes, layouts, then "Open each workspace in its own window…" or "Combine into one window"; in a Space window only while Terminals show, a detached window always has it) and the right panel toggle (`◨`, ADR 0038, ADR 0081).
    Board and Docs show in the accent color while their view is shown.
  - **Pane toggles** (ADR 0106; only while an agent pane has the focus and its terminals are on screen; they act on that pane): Terminal | Chat (`MessageSquare`, only for a pane that can chat, accent while Chat shows, Ctrl+Alt+T and the palette "Agent: Toggle chat view"; new agent panes follow `[ui] chat_default`; on an omp pane with TSP it restarts omp in the other view, see §11 and ADR 0121), Reading width (`AlignCenter`, accent while on, the palette "Pane: Reading width (on / off)") and, only with `[features] share`, Share (`Share2`, accent while following; its menu has "Follow in Zed").
  - History (palette "Global: History…"), the theme toggle (Ctrl+Shift+J, palette, Settings > Appearance), Phone access (palette "Global: Phone access…"), the branch chip and repository menu (the Git panel, Ctrl+Shift+4) and the logo are not in the bar.
  - Every icon is gray (`text-muted`, `text` on hover); color is for status (the tab's icon, §11) and the accent of a toggle or view icon that is on.
    The Git tab's count comes from `git.repos` and one `git.status` per repository, asked for the shown workspace only, on a workspace switch and on its `git.changed`; no polling, nothing for hidden workspaces. It is read at most once per 2 s per workspace, with one trailing read for what changed meanwhile, and at once after the user's own git action in Mkrew. While the Git view of that workspace shows the working changes of a repository, the count takes the view's `git.status` answer for it instead of asking again. An older answer never replaces a newer one.
  - Window: the empty part (the drag space) is the drag area; it keeps a minimum width of 32 px so the window stays movable with many tabs.
    **Windows:** double-click maximizes or restores, ─ □ ✕ at the right (hovering □ shows the Windows 11 Snap Layouts flyout), all edges resize; ✕ and Alt+F4 hide the window to the tray while `[ui] close_to_tray` is on (§20J); the controls are hidden in full screen.
    **macOS:** native traffic lights at the left, centered in the bar at any `[ui] font_size` (no gap is left for them in full screen), drag and double-click as the OS does.
    **Linux:** the OS title bar stays. Minimum window size 1100 × 560.
    Without a workspace only the computer chip, the sidebar toggle, the limits chip, the drag space and the window controls show.
- **Which computer (ADR 0147):** the **computer chip** is the first element of the title bar of every window (after the macOS inset), detached ones included, and never hides.
  This computer: Lucide `monitor` in `text-muted` alone, no name, no outline, no dot; the tooltip says "This window works on this computer" (ADR 0149).
  Another computer: Lucide `server`, the machine's name in `text`, an `accent` outline and a status dot.
  It is not clickable; a long name is cut with `…` at `TITLE_CHIP_MAX_WIDTH`; the tooltip has the full name and the state in words (§11).
  Every OS title (taskbar, Alt+Tab, Mission Control) names the computer too, `<computer>` being "This computer" or the machine's name: `Mkrew - <computer>`, a window per workspace `<workspace> - <computer> - Mkrew`, a detached window `<tab title> - <computer>`.
- **Other computers in the switcher (ADR 0147, this computer's window only):** after "Add workspace…" a separator, the heading "Other computers" with a row per machine (state dot, name, short state in words; a click opens or raises its window), and last "Connect to a computer…" (§14).
  Without machines only "Connect to a computer…" shows.
  The switcher needs a workspace, so the sidebar's empty state has "Connect to a computer…" under "Add workspace".
- **Machine windows** (ADR 0089, `mkrew-ui --machine <name>`; this computer's window is unchanged):
  - The computer chip's tooltip says `<name>: <state>`, and the chip stays while the window is disconnected.
    Dot: `status-done` connected, `status-needs-input` connecting or reconnecting, `status-exited` not reachable or another version.
  - **First connect:** the "Connecting…" screen names the machine.
    **Unreachable** (before the first `hello`, from ssh): the machine name, the reason, one hint (spec 2026-10-29 §4.4), the seconds to the next try (1, 2, 5, 10 s, then every 30 s) and **Try now**.
    **Version differs:** both protocol numbers, no retry, **Try now** to check again after updating.
    `ssh` runs with `ConnectTimeout=10`, so an unreachable host fails within about 10 s.
  - **Connection lost after it worked** (a machine window, and this computer's window when its daemon restarts): the window keeps its workspace, tabs, panes and last frames, and shows a banner under the title bar: "Connection to <name> lost. Next try in N s." (N is fixed per attempt; "Reconnecting…" while one runs; "the daemon" stands for the name in this computer's window).
    A second line gives the last attempt's detail: the unreachable reason and hint, the error, or the version message.
    **Try now** is always there except while an attempt runs; only one attempt runs at a time.
    The panes, sidebar and title bar ignore keyboard and mouse; a dialog that was open stays open, and its confirm toasts "Not connected to <name>. Reconnecting…".
    On reconnect the window rebuilds from the daemon, shows the same workspace and re-attaches every visible pane (snapshot first).
    Files tabs with unsaved changes, a Docs comment draft, a Git commit message and a card's follow-up text are kept; Save uses the old hash, so a file changed meanwhile is refused as always.
  - **Typed paths:** where this computer's window opens a picker (Add workspace, Clone into, Link plan), a machine window asks for a path on the other computer in a text field ("Folder on <name>", "Clone into (folder on <name>)", "Plan file on <name>"); the daemon checks it and its refusal shows under the field.
  - **This computer only:** Zed, Follow, Open transcript, Explorer / Finder and Reveal stay in the menus and toast "Opens files on this computer only; <name> is another computer."
    Files dropped on a pane, or a file list pasted, toast "These files are on this computer; <name> cannot read them." and type nothing.
    Phone access and the in-app update are hidden; close-to-tray is off.
  - **Notifications:** the window shows OS notifications on this computer from `session.state`, with this computer's `[notify]` settings; the link is `mkrew://session/<session>?project=<project>&machine=<name>` and a click raises that machine's window.
    The other computer's daemon still notifies on the other computer.
- **No status bar** (ADR 0054, ADR 0106): its sidebar toggle is in the title bar, its Inbox state and
  compact toggle in the sidebar footer, its git HEAD in the Git panel's repository strip, the
  focused agent's context share in the composer, and the
  other usage fields (tokens, cache, model) on the Session tab's card.
  There is no bottom bar of any kind: the folder is in the palette ("Reveal in Explorer"), the Git branch in the Git panel, the version in Settings, the agents' limits in the title bar chip.
- **Board:** columns by task status, drag & drop. Card: title, agent, run time, session status.
  Done draws the 30 cards that changed last, in board order, then **Show all (N)**; its header counts all of them (ADR 0155).
  Todo cards have Run. Running cards have a **follow-up** input (sends via `session.send`; Esc gives
  the keyboard back and keeps a typed draft on the card, like the composer).
  New task: the empty board's button, or `New task` in the Todo column header.
  With `[jira] site` set, a `Tasks | Jira` switch heads the Board (§20I).
  On the Tasks side a `This workspace | All workspaces` switch heads the Board (ADR 0090; `[ui] board_all_workspaces` keeps it across restarts and is also a switch on Settings → General; the palette has "Board: Toggle This workspace / All workspaces").
  All workspaces shows the tasks of every listed workspace (archived ones are not listed) in the same five columns.
  Inside a column the cards go by workspace in sidebar order, then by position; each card names its workspace (avatar and name) above its title.
  A drag or Shift+←/→ moves a card among its own workspace's cards (positions are per workspace); dropped before another workspace's card, it lands after its own workspace's last card in that column.
  Clicking a card, its Changes and Enter open it in its own workspace; New task (and Ctrl+Shift+N) adds the task to the active workspace, and the button's tooltip names it.
  The arrows, Ctrl+Enter, `a`, `e` and Shift+F10 act on every card of the All workspaces board.
  Show Board (Ctrl+Shift+2) again switches Tasks / Jira, and the card keys walk the Jira rows.
  Shift+F10 on the selected card opens its menu: Approve, Undo…, Changes, Merge back…, Remove worktree…, Compare…, Run with…, Run with several agents… (each as its hover button; the buttons stay and call the same functions).
- **Terminals:** the tabs are in the title bar (above); each tab is a split tree of panes; each pane is a session, a file or the diff (ADR 0108) with no header of its own (ADR 0106): a terminal fills its pane, a file pane shows the editor (§12A) and the diff pane the diff (§12B).
  A file or the diff opens as a tab right after the active tab, or as a pane when dropped on a pane (below).
  Panes sit on a frame with an 8 px gap and no border; a stripe at the top edge marks the focused pane, a pane that needs input or a pane color (§14).
  Each file and the diff exist at most once per workspace, in one pane across all tabs and windows.
  Each tab starts with its status icon (ADR 0141, §11), when it has a status.
  The focused pane's 12 px icon follows in a neutral color: `square-terminal` for a shell, `play` for a run pane, the kind of a file, diff or other pane.
  An agent's logo or glyph shows only while the window's tabs hold agents of more than one profile, or while the agent has no status yet; a tab without panes shows no icon.
  Next come a pin icon when pinned, the keyword of the title (`USAGE: Brainstorm`, §11), the rest of the title and a ✕ (always on the active tab; on hover over the end of the title for the others); closing never
  activates the tab first.
  The chip's tooltip says the status in words.
  A file or diff pane adds its file-type icon or the diff icon (in `text-muted`) to the pane icons, and the tab's title follows the focused pane (§11).
  The `+` row (below) follows the tabs.
  The split button (title bar, right group) opens
  the layout menu: Split right, Split down, Equalize panes, then the layouts 2 columns, 2 rows,
  3 columns, 1 + 2 and 2 × 2, each with a small drawing and its shortcut (§13). Equalize panes
  gives every pane of a run of same-direction splits the same share (split right twice: 50/25/25
  becomes thirds; a stack inside a column counts as one column) and saves the layout. A layout rearranges the active tab:
  its panes keep their tree order (left to right, top to bottom within a column) and the panes it
  lacks start sessions of the focused pane's kind (as Split right), one after another; then the
  layout is saved once. A layout with fewer panes than the tab has is greyed (its tooltip says
  why); if a start fails, the sessions that started are placed as Split right places them.
  Every popover menu below opens by mouse or keyboard, takes the keyboard while it is open and gives it back when it closes (§13).
  A right-click on a tab opens the tab menu: Pin, Split right, Split down, Rename, Close,
  Close others, Close tabs to the right (both leave pinned tabs and make the menu's tab active;
  greyed when nothing would close); on the active tab also the focused pane's Rename pane, Close
  pane and, for an agent, Follow in Zed (✓ while on) and Turns…. The tab is
  activated first, so the menu acts on the tab it was opened on. Closing a tab stops its panes'
  sessions and removes them from the sidebar (ADR 0041); a running agent among them asks first
  (once for Close others / to the right). Drag a tab along the tab area to reorder it (`tab.arrange`),
  among the pinned or the unpinned tabs only; tabs and sidebar rows share one drag look: a small
  title chip follows the pointer, the item stays dim in place and an accent line marks the gap
  it lands in.
  **Tab groups** (ADR 0140): unpinned tabs of a workspace can be in a group with a name (may be blank), one of the workspace colors or none (gray), and a collapsed flag.
  Its tabs sit side by side behind a label with a dot in the group's color and its name; a line in that color runs under them.
  A click on the label collapses or expands the group. Collapsed, the label adds the number of tabs and the most urgent state of the hidden ones (needs input, finished, working), and only the active tab stays on the strip.
  Next / previous tab and "go to tab N" skip the hidden tabs.
  In a Space window the tab menu has Add to new group (then the name is typed in place), Add to <name> for each other group, and Remove from group; the label's menu has Rename, Collapse / Expand, Change color, Ungroup and Close group (asks as Close others does). The palette has the first, the third and Collapse / Expand for the active tab.
  A dropped tab joins the group of the tab it lands beside, or leaves its group beside a tab without one; the left half of a label is before the group, the right half first in it.
  Dragging a label moves the group; over another group it goes to the nearer side.
  Move tab left / right enters and leaves groups at their edges and steps over a collapsed one.
  A tab in a detached window keeps its group; that window draws no labels.
  **Drops** (ADR 0108): a pane has four drop zones, one per edge, and no zone in the middle: the edge nearest the pointer wins (ties: right, then bottom).
  The half of the pane that the new leaf will take lights up (the accent tint), and the drop splits the pane 50 / 50 there.
  Every draggable uses them: a file row of the Files tree (opens the file), a `+` row item (starts that agent, shell or note), a tab (merges its panes, keeping its layout) and a pane by the grip on its top edge (an 8 px strip that shows a grip on hover; only in a split tab), which moves the whole leaf, of any kind.
  A pane or tab dropped on the empty part of the tab area becomes a tab of its own; a file row or a `+` row item dropped there becomes a new tab right after the active one.
  A pane dropped on itself, or a tab on the tab that holds only that pane, does nothing; nothing drops while a dialog is open.
  A file row dropped on an agent pane's composer inserts the path (§20B.5).
  With `Ctrl` held (`Cmd` on macOS) at the drop, a file or folder row dropped anywhere on a session pane types its path there instead of splitting, and the whole pane lights up (ADR 0142).
  A pane moves within its tab or out of another one; an emptied tab closes after both layouts are saved (`tab.set_layout`, then `tab.close`).
  OS files dropped on a terminal pane type their paths (§20B.5); on a file or diff pane they open as new tabs.
  Sessions are `agent` (from a profile) or `shell` (a shell profile, §6: the workspace's default
  shell, picked in the workspace menu under "Default shell for new panes" like the default agent;
  a new shell pane without one asks the user to pick; ADR 0032).
  New panes open in the project folder. Closing a pane with a running agent asks: kill the
  session, or just hide it (still reachable from the sidebar). A pane whose session exits closes
  itself. Layout persists (`terminal_tab`). Drag the gap between two panes to resize them (each
  side keeps at least 10 % of the split; hidden while a pane is zoomed); the layout is saved once
  when the button is released.
  No hard limit on terminals; warn above 12 running sessions per workspace.
  **Reading width** (agent panes): the title bar's Reading width toggle limits the terminal to 960 px (≈ 120–140
  columns), centered, so the agent wraps there: the terminal element is narrower and the usual
  resize sends `session.resize` (nothing reflows its output). Agent panes start with
  `[ui] reading_width` (default `true`); the toggle holds per pane until restart. Shell and run
  panes are always full width.
- **Right panel** (ADR 0038, ADR 0081, ADR 0084): a column right of the Terminals view (the tab's panes) with
  tabs `Files │ Session │ Git │ Schedules │ Security` (icon tabs on the left of its tab row with the title in the tooltip, Tern style, ADR 0110; a click switches the tab; the `Git` tab shows the changed count, the `Security` tab the open findings that are new in the branch). The title bar's `◨` and `Ctrl+Shift+Y` hide
  and show it and keep the tab; from the Board or Docs view the key shows Terminals with the
  panel open. `[ui] right_panel` (`"files"`, `"session"`, `"git"`, `"schedules"`, `"security"` or `"hidden"`, default hidden) remembers
  it across restarts. Drag its left edge to resize (240–560 px, one width for all tabs, saved as
  `[ui] inspector_width` when the button is released); the terminals lose that width, so an agent
  redraws once. **Files tab:** the file tree of §12A. **Session tab:** the session of the active
  tab's focused pane (nothing for a file or diff pane); shown only while `[features] session` is
  true (default false: the tabs are `Files │ Git` and a saved `"session"` opens on Files).
  **Git tab:** the Git list (header, Working / Vs. base / History, filter, Changed by, changes, commit box); a file's diff shows in the Diff pane (§12B).
  **Schedules tab** (icon Clock, ADR 0127): the shown workspace's schedules, with the header "Schedules" and **+ New**.
  A row has an enabled toggle, the name, a line with the `describe` text, the agent (or `command`) and the relative next run, and a status dot for the last run (`started` success, `missed` and `skipped_busy` warning, `failed` error).
  Hovering a row shows **Run now** and **⋯** (Edit, Delete with confirmation).
  While a Run now waits for the daemon the row says **Starting…** with the loading dots, and a second press does nothing.
  The list takes the keyboard (Ctrl+Shift+6, a click, or Alt+→ from the last pane): ↑ ↓ move, Enter edits, Space switches on or off, R runs now, Shift+F10 opens the **⋯** menu. After a delete the row that took its place is selected, else the last one.
  A click expands the 10 newest runs: time, status, `manual` mark, error text and **Open**, which focuses the run's session pane.
  The empty state explains schedules and has a **New schedule** button.
  The list refreshes on `schedule.changed`; relative times tick once a minute.
  The create and edit dialog has Name, Do (`Agent | Command`), the agent's profile, Prompt, Run as (`Session | Task`) and Worktree (Task only, git workspaces only), or a one-line Command, and When (`Once`: date and time; `Repeat`: Hourly, Daily, Weekdays, Weekly or Custom cron, stored as cron).
  It shows the next 3 runs and, folded, the grace minutes; Create and Save stay disabled while a field is invalid.
  **Security tab** (icon ShieldCheck, ADR 0138): the findings of the shown workspace, §20Q item 9.
  **Session card:** agent, title, state + time, the usage of §20E.3 (context
  share, tokens, cache, model; rows without data are left out), **Open transcript** (the agent's
  `.jsonl` in Zed; disabled until the daemon located it) and **Stop** (`session.kill`; a running
  agent asks first, a shell does not; the pane closes when the session exits, ADR 0033).
  **Changes card:** one line per repository with changes, `M 23 ?3` (modified paths, untracked
  files) with **Review diff**, which opens the Git tab and the diff of that repository (§12B); a workspace
  folder without `.git` still lists its child repositories (ADR 0029). Clean repositories have no
  line (`Working tree clean` when none changed); no repository, no card. The counts are the
  shown workspace's git summary, refreshed on `git.changed` (paced as for the Git tab's count, §14).
  **Plan card** (agent sessions, after Changes): `Plan <name> 6/20`, a progress bar and the
  checklist of the linked file's `- [ ]` / `- [x]` lines: the first unchecked item highlighted
  (two rows of context above it), at most 8 rows, `N more` for the rest. **Link plan…** (a file
  picker) links a `.md` file; **Change…** and **Unlink** replace or remove it. The link is per
  session and survives restarts (the resumed pane keeps it). The counts follow the file within
  about a second (the daemon watches only that file); a file that cannot be read shows the
  reason instead of the bar. There is no "Setup / Tasks / Finish" phase bar: progress comes
  from the file only, for any agent (ADR 0039).
  **Thread** (agent sessions whose profile has `[usage]`, after the cards, filling the rest of
  the panel): the session's transcript read like a chat. Each prompt sits on a card block, the
  agent's text shows as Markdown, and consecutive tool calls form one `▸ +N tool calls` row (a
  click gives one line per call: name + target). Thinking, tool output and sub-agent lines are
  left out. The file is read only while the panel shows the session: the last 4 MiB first (at
  most 20 turns; older ones give "Earlier turns: Open transcript"), then what was appended,
  checked every second. Closing the panel or focusing another pane stops reading. A muted
  "Working…" ends the list while the agent works. The list follows the bottom unless scrolled
  up (ADR 0057).
- **Terminal rendering:** cell grid from `alacritty_terminal`; 256-color/truecolor, cursor,
  selection (a drag; a double-click takes the word, a triple-click the line, and a drag after either extends by words or lines; a bracket selects through its partner) & copy (the copied text never ends with a line break), paste (bracketed), scrollback (UI-side, 1,000 lines like the daemon's, only for
  attached panes; the History replay pane keeps 10,000; ADR 0088),
  wheel (scrolls that history; a program that turned on mouse tracking, like Claude Code's
  full-screen view, gets wheel reports instead, SGR when it asked; a full-screen program with
  alternate scroll gets Up/Down; copy mode always scrolls the history),
  a trackpad's pixel scrolling counts half a line per line of travel when it goes to a program (wheel reports or arrow keys) and a full line when it scrolls the history, and a change of direction drops the left-over fraction (ADR 0099),
  search, resize → `session.resize`. Performance rules (mandatory — this is the hottest path):
    - Batch adjacent cells with identical style into one shaped text run per row (as Zed's
      terminal element does). Never one GPUI element per cell.
    - Re-layout only dirty rows; cache shaped rows otherwise.
    - Present at most once per display refresh; coalesce output that arrives between frames.
    - Panes that are not visible (other tab, other workspace, minimized window) are detached:
      no parsing, no layout, no rendering. Re-attach uses the daemon snapshot, so the pane's
      scrollback restarts from the daemon's ≤ 1,000 history lines (ADR 0030, 0082).
    - Use a monospace font with a precomputed cell size (width and line height are whole device pixels, ADR 0099); no per-cell measurement.
- **Open in Zed:** on task cards, the workspace menu, the file tree menu and Docs; runs
  `zed <path>[:line]`; on macOS also `/usr/local/bin/zed`, `/opt/homebrew/bin/zed`, `~/.local/bin/zed`
  and the tool inside `Zed.app`, and with only the app installed `open -a Zed.app <path>` (no line);
  clear error with install hint if none is found.
- **Open in File Explorer** ("Reveal in Finder" on macOS): in the workspace menu and in the file tree's right-click menu
  (§12A). It opens the OS file manager (Explorer, Finder, the Linux file manager): a folder is
  opened, a file is shown selected in its folder.
- **Terminal links:** while Ctrl (Cmd on macOS) is held over a terminal pane (agents and
  shells) the link under the pointer is underlined and the pointer is a hand; Ctrl+Click
  (Cmd+Click) opens it. Links are `http://` / `https://` URLs (opened in a browser pane, §20M) and file
  paths, relative (`./src/a.rs`, `crates/x/main.rs`) or absolute (`/home/u/a.rs`,
  `C:\x\a.rs`), with an optional `:line` or `:line:col`. A path is a link only if it names an
  existing file inside the pane's folder (the project folder, or the worktree of the pane's
  task); it opens in a file pane (§12A) with the caret on that line. Trailing `.,;:!?`,
  unbalanced closing brackets and quotes are not part of a link. `file(12)` (the path before
  the bracket is the link, without the line), `~/…` paths and links wrapped over two rows are
  not detected. Perf: the row text comes from the cached grid, for the hovered row only, while
  the key is held and the pointer moves to another cell; nothing runs while output is parsed
  or painted.
- **Copy mode** (`Alt+Shift+C`, ADR 0085): keyboard selection in the focused pane, on `alacritty_terminal`'s vi mode.
  While it is on the keys go to the UI, not the program, and a floating badge in the pane's top-right corner shows `Copy mode` with the key hints.
  `←↓↑→` / `h j k l` move the cursor; `w` / `b` / `e` by word, `0` / `$` line start / end, `g` / `G` top / bottom of the history, `PgUp` / `PgDn` a page.
  `v` / `Shift+V` start, switch or drop a character / line selection; entering copy mode clears a mouse selection.
  `y` or `Enter` copy it (a trailing newline of a line selection is trimmed) and leave; `Ctrl+Shift+C` copies it too and stays in copy mode; `Ctrl+Shift+L` sends it to an agent's composer and leaves copy mode; `Ctrl+Shift+F` opens the find bar, whose match moves the cursor.
  `Esc` drops the selection, or leaves copy mode when there is none (an empty selection from a click counts as none).
  Copy mode survives the pane losing focus.
  With copy mode on, voice text goes to the clipboard, not the terminal.
  Output that arrives meanwhile is held back (up to 1 MiB) so the view and the cursor stay on their text; leaving copy mode applies it and returns to the live screen.
- **Link hints** (`Alt+Shift+O`, ADR 0085): labels every link of the visible rows (the same detection as Ctrl+Click, so a path counts only when it names a file of the pane's folder) with `a`, `s`, `d`, `f`, … then two letters.
  Typing a label opens that link exactly like Ctrl+Click; `Esc` or any other key cancels.
  Output is held back while the labels show (up to 1 MiB, like copy mode).
  Any key, a wheel scroll, a click or the pane losing focus ends the hints and applies the held output.
  No link on screen: a toast says "No links on screen.".
- **Run pill** (ADR 0018, ADR 0054) in the title bar, shown only with `[ui] run_button = true`
  (default `false`, a switch on Settings → General, applies live, ADR 0143; hidden, it stays hidden
  while commands run, and the palette's Run commands do its work; the sidebar's Runs rows are hidden for now, ADR 0154):
  while something runs a green pill
  `● 2 running :8080 :5180 ▾` (`run-pill-*` tokens; amber dot and `1/2 running` when some
  exited; a steady dot: a pulse would redraw the window for as long as a server runs, §15);
  otherwise a muted `Run ▾`. Ports: every distinct port of the live run sessions, config order,
  up to 4 then `+N`; tooltip `name — :port …` per command. A click opens the Run menu
  (mouse-driven, 280 px wide): `RUNNING IN <WORKSPACE>` (`RUN IN` while idle), one row per command (state
  dot, name, ports or state in words, ↻ on hover and a red ■ while it runs, ▶ otherwise; a click on the row
  or Enter stops or starts it, the buttons keep the menu open), then
  `Restart all` / `Stop all` while anything runs or `Start all` while nothing does, `Show Run
  tab`, `Run setup…` (with no command, saving there also runs). Only Stop is red. Run from
  all-stopped switches to Terminals and the `run` tab; Restart and per-command Run keep the
  view. A stopped command leaves the `run` tab at once; so does one that ends by itself when its
  `Close the pane when it ends` box is on (ADR 0063; off, the shell stays open showing the
  output) (the tab
  stays, empty after the last one). Restart puts the new session where the old pane was, so the
  tab shows one terminal per command, never an old one beside a new one. A run pane's title is
  `<name> · :8080`; the sidebar's Runs rows list the commands. Ports load with `session.ports` per workspace on refresh
  and stay live through the `session.ports` event. **Run setup dialog:** command cards (Name,
  Folder, Command, Env file, Env as multi-line `KEY=VALUE`, and a `Close the pane when it ends`
  checkbox, off by default: on, an exit is typed after the command); only the card holding the
  keyboard shows its fields, every other one folds to a line (number, name, command, folder;
  Duplicate / Remove on hover) that opens on click (ADR 0063), `+ Add command`, `Duplicate` (a
  copy right below, named `<name> copy`, refused at 8), `Remove`, a
  `Start with the daemon` checkbox; Ctrl+Enter (or Enter outside Env) saves; errors show in
  the dialog. Folder and Env file have `Browse…`: a picker over the workspace (`fs.list`,
  ignored files shown) that opens folders on click and goes `↑ Up`; for Folder it starts at the
  workspace root and `Use this folder` (Enter) takes the shown one (`.` at the root); for Env
  file it starts in the card's folder (the root when that is not a folder of the workspace), can go up to
  the workspace root, and a click on a file takes it relative to the workspace (ADR 0049). Esc closes only the picker. Palette: `Run: Start all`
  (Ctrl+F5), `Run: Restart all` (Ctrl+Shift+F5), `Run: Stop all` (Ctrl+Alt+F5), `Run: Setup…`, `Run: Show Run tab`; the Run menu
  shows the three keys. Restart / Stop act only while a run session lives; Start with nothing set up opens Run setup.
  Until a Start, Stop or Restart is done, its menu row says `Starting…`, `Stopping…` or `Restarting…` without its buttons, the pill shows the same word with the loading dots, and pressing it again does nothing; a request for all commands covers each of them.
  A Start and a Restart are done when the daemon answers; a Stop when the command has exited (the answer only says the daemon asked). An error or a lost connection also ends the state.
- **Ports dialog** (spec 2026-11-01, ADR 0091): every listening TCP port of the daemon's machine, opened by `Ports: Show…` in the palette and `All ports…` at the end of the Run menu.
  One group per workspace with ports (sidebar order), then `OUTSIDE MKREW`; a row shows `:port`, `main` or `⎇ <branch>`, the run command (else the pane title, else the process name), `pid N` and a red ■.
  A click on a row with a pane opens that pane and closes the dialog.
  ■ (or Delete on the selected row) stops a run command at once; any other row asks in the footer ("Stop node.exe (pid 1234) on :3000? The pane stays open.") with Cancel and a red Stop that runs only after Tab moved onto it; Esc cancels the question, then closes the dialog.
  `port.list` is asked when it opens, every 2 s while it is open and after each Stop; nothing runs while it is closed; it closes on disconnect.
  `↑` / `↓` select, Enter opens the pane.
- **Empty states** everywhere (see §14).

### Limits chip (ADR 0106, replaces the widget bar of ADR 0102)

- A chip in the title bar's right group, before the Run pill, shown only while an agent's limit window is at 80 % or more (the rounded percent); no data, or nothing at 80 %, means no chip.
- It shows the highest window, `⚠ Claude 5h 84%`; a tie goes to the window that resets later.
  Amber (`status_needs_input`) from 80 % to 94 %, red (`danger_text`) from 95 %; always the ⚠ icon and the text.
- The tooltip lists every known window (Claude 5h and 7d, Codex 5h and 7d) with its percent and its reset in local time and as "in 2 h 10 min".
  A window whose reset time passed counts as unknown until a new report.
- A click opens Settings at the Integrations page.
- The chip is inert while a dialog is open and while the window is reconnecting.
- Every Space window has it; detached windows have none.
- Sources are unchanged: Codex from its transcript at a turn end (§20E.3), Claude from `mk statusline` (`limits.report`).
- `[ui] widget_bar` and `[ui] widgets_hidden` are retired keys (§20.0).

### Detached windows (ADR 0096)

- A terminal tab moves into a window of its own by dragging its chip outside every Mkrew window (the new window opens at the pointer), with `Shift+F4`, or from the tab menu and the palette.
- A detached window draws the same title bar (ADR 0106): the computer chip, its tabs as chips with the workspace name in front, Move all back, Split ▾ and the window controls; it has no workspace switcher, Board, Docs, Run pill or limits chip; it has the `+` row (a note goes to the window's workspace). Below it are the tab's panes.
- Tabs move between windows by dragging their chip onto another window (onto its strip: at the gap under the pointer) or with the tab menu's Move back / Move to window: `<tab> - <workspace>` (named by the tab that window shows).
  Move back and "Move all back" go to the Space window showing the tab's workspace; in a window per workspace, when no window shows it, a new one opens for it (ADR 0115).
- Its keys act on its own tab only: tab and pane commands of §13, the palette (its commands only: also Window: Close and Window: Move all tabs back), the context menu, the composer. The `/` and `@` pickers and the prompt picker open in the window of their composer. Turns… opens in the Space window used last. Settings (Ctrl+, or ⌘,) opens in the Space window used last on every OS (not over another dialog, not while reconnecting).
- Closing a detached window (✕ or Window: Close) closes its tabs (one confirmation for running agents); quitting Mkrew keeps them and reopens the windows on the next start (`<data>/windows.json`).
- A hidden or minimized detached window detaches its panes like a Space window.
- File and diff tabs tear off like terminal tabs (ADR 0108): a detached window draws file and diff panes from the workspace's store, one pane per file across all windows; opening a file that is open in another window focuses it there and raises that window.

### Window modes (ADR 0115)

- `[ui] window_mode` picks how workspaces map to windows: `single` (default) is one Space window with the sidebar listing every workspace; `per_workspace` gives each opened workspace its own Space window, at most one per workspace.
- Mode 1 looks and behaves as before.
- Mode 2 has no sidebar: `◧` is hidden and the sidebar commands (Toggle sidebar, Toggle compact sidebar, Collapse / Expand all workspaces, Focus sidebar filter) are not in the palette and do nothing.
  The tabs and the palette's Sessions scope list the sessions, the Run pill (when shown) and the palette hold RUN, the "need you" chip and Ctrl+Shift+I replace the Inbox footer.
- A mode 2 window shows its workspace in the OS title (`<workspace> - <computer> - Mkrew`, so the taskbar and Alt+Tab name both); no color stripe (ADR 0115, amended).
- The switcher lists every workspace; one that has a window ends with `◳`.
- **Mode 1 to mode 2:** the palette "Window: Open each workspace in its own window…", the Settings row Windows, or the same row of the Split ▾ menu (mode 1, two or more workspaces).
  The picker "Open workspaces in windows" lists every workspace with a checkbox (avatar, name, working and needs-you counts); the shown one is ticked.
  Typing filters; ↑ / ↓ move the highlight into the list, where Space ticks; Alt+A ticks every shown row (or unticks them all); a click ticks; Enter confirms; Esc cancels and nothing changes.
  The button says `Switch` with one ticked and `Open N windows` with more; with none it is disabled.
  With two or more, a confirmation step says which workspace stays in this window and which open in new ones, with [Back] and [Open N windows].
  The kept workspace is the shown one when ticked, else the first ticked; new windows open in list order at the asking window's size, each 32 px right and down from the previous, and the asking window keeps the keyboard.
  With zero or one workspace the mode changes at once.
- **Opening a workspace in mode 2** (the switcher, Alt+1…9, the palette, the end of Add workspace, and every jump to a session: Ctrl+Shift+I, a notification, the tray, the "need you" chip, the palette's Sessions scope): a workspace that has a window is focused (and the session with it); otherwise `[ui] open_workspace` decides.
  `new_window` opens one, `replace` shows it in the asking window (the old workspace's agents keep running), `ask` (default) asks "Open `<workspace>`" with [New window] (default) and [This window] and "Don't ask again", anchored under the switcher or centered for a key or the palette.
  Ctrl+click or Ctrl+Enter takes the other choice than the saved one (with `ask`: a new window without asking).
  A session that lives in a detached window comes forward there.
- **Mode 2 to mode 1:** the palette "Window: Combine into one window", the Settings row or the Split ▾ menu.
  The window the user is in becomes the single window with the sidebar and keeps its workspace; every other Space window closes without a question (sessions and tabs live in the daemon); detached windows stay; a toast says "Combined N windows" (N counts every window combined, this one too) when some closed.
- Changing `window_mode` in Settings runs these flows (`per_workspace` opens the picker and saves only when it is confirmed); a hand edit of `settings.toml` switches without a picker (to `per_workspace` every window becomes its workspace's window; to `single` they combine into the one used last).
- **"Need you" chip** (mode 2): while sessions of other workspaces need the user (§20J), the title bar shows a bell and their number in the needs-input color (ADR 0143); the tooltip says `N need you · <workspace>` (or `· M workspaces`).
  A click lists them, `<workspace> · <title> · <state>` with the workspace avatar, newest first; picking one shows the session where it lives.
  It never shrinks: the tab area gives way first.
- **Closing:** in mode 2 a Space window's ✕ closes that window only; the agents keep running and its detached windows stay.
  Closing the last Space window hides every window to the tray with `[ui] close_to_tray`, else Mkrew saves and quits; detached windows alone never keep the app running.
  A workspace that is removed or archived closes its window, except the last one, which shows the default workspace (the one with the newest live session), or the empty state with Add workspace when none is left.
  A palette or menu whose window closes closes with it; an open dialog moves to the Space window used last with what was typed.
- **A dialog in another window:** one dialog is open at a time, in one window. The panes of the other windows keep working; a press on their title bar, a shortcut or a menu there brings the dialog's window forward (restored when minimized).
- `[ui] panel_side` (`right` default, `left`; both modes) puts the Files / Session / Git panel on that side of the panes; its resize edge and the toggle icon follow; the palette "Panel: Move to the other side" switches it.
- `<data>/windows.json` version 2 keeps the Space windows (`spaces`: workspace, bounds, maximized, full screen; the one used last at the end, which gets the keyboard at start), the detached windows and the floating transcript's place and language (`meeting_float`).
  Mode 1 opens its one window where the window used last was, showing the workspace it showed before modes existed (the one with the newest live session); mode 2 restores every entry whose workspace is listed, the one used last in front.
  A version 1 file reads `main-window.json` once as the single Space window.

---

## §11 UI: per-session status

Status shows in two places: the tab status icon (and its tooltip) and the sidebar row.
A pane has no header and shows no status pill, elapsed time or context share (the composer shows the context share).
**Title badge:** a title of the form `KEYWORD: rest` (2 to 12 of `A-Z`, `0-9`, `-`, `_`, a letter first) shows the keyword without the colon, then the rest, on tabs and on the sidebar's agent rows.
On a tab it is plain mono text in a color of its own (`TabColors::keyword`, one of six: a fixed list gives common keywords the color of their topic, a hash picks any other's), the same on every tab and after every start (ADR 0141); in the sidebar every keyword is the same grey (ADR 0152).
The stored title does not change: tooltips, renaming and search keep the full text. Files, pages and other panes that are not sessions get no badge.

A tab shows one status icon (ADR 0141), of the first state that holds for any of its panes; its accessible name is in brackets:

1. A pane needs input: a filled dot (Needs you).
2. A pane finished and was not viewed, or was marked unread (the "Needs you" rule of the sidebar): a check (Done).
3. A session exited with a non-zero code: a cross (Failed). Most panes close when their session exits, so this is rare.
4. An agent works: three quarters of a ring that turns one of 8 places per status tick (Running).
5. An agent is done and was viewed: a check (Done).
6. An agent is idle: a hollow ring (Idle).

A tab without an agent (a shell, a run command, a file) has no status and shows only its pane's icon.
The tooltip gives the full title, the status in words, the time and the turns, so color is never the only signal.

| State | Icon | Extra |
| --- | --- | --- |
| starting | ◌ | |
| working | ● a still dot in the working color (no animation, ADR 0086) | elapsed time |
| needs_input | ? | `status-needs-input` stripe at the pane's top edge, counted in "Needs you" |
| idle | ○ | idle time |
| done | ✓ | counted in "Needs you" until viewed |
| exited | ✕ | exit code (History); its sidebar row and pane close (ADR 0033) |
| unknown | · | |

- Each state's mark has its own color (`status_working`, `status_needs_input`, `status_done`, `status_exited`, `status_idle`; dark and light), drawn beside its icon or text, never alone.
  Nothing loops while an agent works: the dot is still and the time text moves (ADR 0086); the running arc of a tab or a sidebar agent row is the exception and moves on the status tick only (ADR 0141).
  The loading mark (a pane being started, a transcription, a Jira fetch, the omp dock's working row, an omp `spinner` of style `dots`) is three dots taking turns on the status tick.
  Any other omp `spinner`, and a progress of unknown amount, is the orbit mark: a 12 px ring at 22 % with a 3 px dot that moves one of 8 places per tick (ADR 0116).
  A pane shows dots in one place only; the model pill, the todo HUD, checklist phases and subagent chips show still marks.
- Pane signals (ADR 0054, ADR 0106): a pane has no header.
  Transient signals are a small stack of floating badges in the pane's top-right corner, drawn only while they apply: a conflict warning, an hourglass icon and `N queued`, `Copy mode` with the key hints, and while the pane is zoomed a maximize icon and `Pane zoomed` with a "Show all panes" button.
  Nothing is drawn in the normal case.
  The badges that only show text let clicks pass through to the terminal; the conflict warning's Dismiss and the "Show all panes" button take their own clicks.
  The agent controls (Terminal | Chat, Reading width, `Share`) are icon toggles in the title bar (§10), acting on the focused agent pane.
  `Share` (its menu has "Follow in Zed", ✓ while on) shows only with `[features] share`.
  "Turns…" and "Follow in Zed" are in the tab menu (right-click a tab).
  A pane is renamed with F2, the tab menu's "Rename pane" or a double-click on a tab that keeps its default name: the field shows in the tab chip (Enter saves, Esc cancels, blank clears; run panes keep their command name, ADR 0031).
  A tab still named `Terminal` / `Terminal N` shows its focused pane's session title (cut with `…`, full on hover) and follows the focus to another pane.
  A name the user gave the tab always wins.
  A double-click on a default-named tab renames the focused pane, on a named tab the tab.
  The focused pane decides the chip's title and icon for every kind of leaf (ADR 0108): a session as above; a file shows its file-type icon and file name, `●` while unsaved, and an italic title while it is the preview tab; the Diff pane shows the diff icon and `Diff`; Agent Review a light bulb and its name.
  Only a session pane can be renamed: F2 and a double-click on a tab whose focused pane is a file or the diff rename the tab.
  Without a title an agent pane shows the title its agent gave the terminal, e.g. Claude's conversation summary.
  Everywhere a session is named the order is: user title > terminal title > agent name.
  The active tab has a solid card fill (the Tern chip look); in a split the focused pane has a stripe
  at its top edge (§14), the unfocused ones are dimmed. The sidebar session row also puts the badge
  before the title. The badge is a bordered square chip (a logo chip has no border at rest, one
  color, ADR 0058); it also shows on board cards and in agent menus.
- **Chat mode** (ADR 0104): an agent pane whose profile has a readable transcript (Claude, Codex, omp) has a Terminal | Chat toggle in the title bar and `Ctrl+Alt+T` toggles it (palette: "Agent: Toggle chat view").
  The mode is kept per pane in the tab layout: the pane's leaf holds `chat: true` or `chat: false` (it survives a UI restart and the daemon's startup resume), and a leaf without the flag follows `[ui] chat_default` (default `false`).
  Picking Terminal or Chat (the title bar toggle, `Ctrl+Alt+T`, the palette) also writes `[ui] chat_default` (the last pick, shown in Settings as "Chat view by default") and pins the panes that had no saved mode, so new agent panes and the next start use it (ADR 0105).
  Chat draws the last 50 turns of the transcript: the prompt as a right-aligned card, the agent's text as Markdown (selectable inside one message), tool calls as collapsed rows `name target` that open to the arguments and the result (an error result in the danger color), thinking as a collapsed row (Claude, omp), the latest plan as a card, a pending Claude question as a card whose "Answer in terminal" button switches to Terminal, and a tray of the turn's running Claude subagents.
  The plan comes from Claude `TodoWrite`, Claude's task tools (`TaskCreate`, `TaskUpdate`, `TaskList`, which current Claude Code uses by default) or Codex `update_plan`.
  A Claude subagent started in the background stays in the tray until its `<task-notification>` arrives.
  Codex tool output is read in the shapes current Codex writes: a JSON string with `metadata.exit_code`, or text with an `Exit code: N` or `Process exited with code N` line before `Output:`.
  The tool and thinking row toggles, the "earlier turns" link and "Answer in terminal" are Tab stops (Enter or Space presses them); PageUp, PageDown, Home, End and the arrows scroll the list, and Esc ends a selection, else returns to the composer.
  ADR 0105 gives the page a centered column of 760 px with `space::XL` side padding: the prompt is a right-aligned bubble, the agent's text has `accent` headings and bullets (ADR 0119), inline code and file paths are pills (a path in a Chat message opens the file in a file pane at its `:line`), code blocks are sunken cards (`code_bg`, a `layer[1]` ring) with a 32 px head holding the language and a text-only Copy (```` ```mermaid ```` blocks are diagrams with Expand, ```` ```csv ```` and ```` ```tsv ```` blocks are tables, §12), and thinking and tool calls between two texts are one activity row ("Thought for 4s · 3 commands, 2 reads", "Working…" while it runs) that opens to the thinking text and the tool rows.
  An omp turn ends with omp's recap line when it is not older than the turn's prompt and the agent is not working.
  The composer is a floating card in the same column (§20B).
  In a narrow card Send is never clipped: the chip cell shrinks and clips, and the Prompts and sparkle tools drop whole when the row has no room for them (ADR 0107).
  The terminal keeps running underneath and still reports the state.
- **omp native surface** (ADR 0107): an omp pane whose session has `tsp` `live` draws omp's own interface instead of the terminal grid or Chat.
  Its `Terminal | Chat` toggle, `Ctrl+Alt+T` and the palette entry are the omp view switch (ADR 0121): omp picks TSP or its own terminal UI only when it starts, so they restart omp with `session.relaunch` in the other view, same conversation, same pane, accent while the TSP view shows.
  The pane keeps the choice, also across a daemon restart, and switches back the same way; a pane switched to omp's terminal UI has no Chat mode.
  The switch shows only on a live pane whose agent reported its conversation id; while the agent is `working` the daemon refuses it with a toast.
  omp describes its interface as a tree of nodes (the Tern Surface Protocol, sent inside the PTY stream); the daemon applies the tree and the UI draws it in Mkrew's colors, spacing and fonts (§14), dark and light.
  `main` is a scrolling list that follows its end, with the scroll-to-end button, laid out only around what is on screen (ADR 0114): in the Chat page's centered column (`CHAT_COLUMN_WIDTH`) when the pane is the only one shown in its tab (or zoomed), and as wide as the pane less `space::XL` at both sides, like Tern, when other panes are shown beside it (ADR 0112; the PTY is sized to the same width); `dock` (the HUD pills, the status, the context meter, the editor, and the bar with model, effort, rate, cost and Send or Stop) sits under it in the Chat column and is always shown; `layer` children and `overlay` nodes are a modal inside the pane; a `screen` surface covers the whole pane until omp closes it.
  Keys, paste, image paste and file drops go to the PTY as in a terminal pane (Mkrew's own shortcuts first), except in the composer field, which Mkrew edits itself while omp's focus is on it, no modal is open and the editor is not in vim mode (ADR 0113): typing, deletions, caret moves, Shift selection, Ctrl+A, Ctrl+Z / Ctrl+Y, Ctrl+C / Ctrl+X with a selection, Ctrl+V with text, Shift+Enter and a file drop (from the OS or the Files tree, typed at the caret; the pane keeps the keyboard) change the field at once (a visible caret, the selection highlighted, a click or drag places the caret) and go to omp as one `edit` event; Enter, Tab, Esc, the arrows in omp's completion list, Up on the first line and Down on the last (history), Ctrl+C / Ctrl+X without a selection, an image paste and omp's other shortcuts go to the PTY after the caret.
  A text omp draws that Mkrew did not send (a completion, the history, a send that empties it) replaces the field as one undo step.
  The editor is one wrapping text, so a skill or mention stays inline with the prompt; an attachment shows above it, a pasted image as a square `TSP_THUMB_SIZE` thumbnail (cropped to fill) and pasted text as a small accent `#n` chip, and its click shows the image or text in a panel above it.
  A sent prompt's images (`row role=omp.user.images`) are the same thumbnails in the message; any other `image` is drawn whole at its own size, scaled down to the transcript's column when wider (ADR 0119).
  A click on a node with a click action (the model chip, Stop, Send, the agent pill, the jobs pill, the context meter, the cost) goes to omp, which opens its own selector or overlay; the events sent are `action`, `toggle`, `select`, `activate`, `focus`, `theme` and `edit`.
  The context meter's row shows the conversation's title (the session's name) before the window size; a space of `space::L` parts the last message from the dock, and `space::S` parts the status row, the meter and the card.
  A pane that shares the tab's height with another shows only the composer card's field while it has no keyboard; the status row, the meter, the chips and the bar come back when it has.
  Text selects inside one node and Ctrl+C copies it; a node's `title` is its tooltip; hovercards are ignored.
  An older document is cut when it passes 20,000 nodes or 1 MiB of text (counted as JSON, so an escape such as `\u001b` counts 6 bytes): the oldest rows of `main` go and the list starts with "Earlier messages were trimmed".
  A document that is still over a bound with `main` empty (the excess is in `dock` or `layer`) makes the session fall back ("document over bounds").
  At most 3 surfaces stay open: a fourth open drops the oldest read-only one, else the oldest.
  The bounds keep a `tsp.snapshot` reply under the 16 MiB frame: 3 x (1 MiB of text + 20,000 nodes at about 100 bytes) + 5.3 MiB of base64 blobs is about 14 MiB.
  Any node kind enters the document: omp 19 sends `button` and `menu` whatever the hello lists, and a kind the UI does not know is drawn generically (§14); a `button` click sends `action` with its `actions.click`, else `click`, and nothing while it is `disabled` or `busy` (ADR 0118).
  An op that fails is skipped; omp gets one `error` event per frame, the daemon log a warning for the first failing frame of each surface and `debug` lines after it (ADR 0118).
  An omp frame renders only the panes that show that session, and their window root (ADR 0118).
  A `picker` node (omp 19's sheets: the model switcher, `/agents`, the agent hub, sessions, the session tree, `/copy`, history search, logins, plugins) is drawn as Tern's sheet (ADR 0119): a `floating_panel` sized by `size` (`md` fits its rows up to 680 x 540 px, `lg` up to 1120 x 760 px, `screen` fills the pane) or, with `anchor: "composer"`, rising from the bottom of the pane (up to 820 x 380 px).
  Its head holds the icon, the title and subtitle, the search text omp keeps (its caret an `accent` bar while the list has the keys, else the placeholder), the count (`12 of 1,604` while filtered), the head actions and an Esc keycap; with `search: "list"` the head is a search row over the list instead.
  The scope column (220 px, group heads, counts, dots; `rail`: 52 px of icons with the label as tooltip), the tabs, the column heads and the list follow; the list lays out only the rows on screen (rows 36 px, `snug` 30, cards 54, group heads 32/26), each row the picked look of `list_row`, a check before the current items, a mark (the icon, else two initials on a color picked by the seed), icon or dot, the label (search hits SEMIBOLD, a `mono` label's prefix up to the last `/` muted), badges, chips, the detail, and right-aligned mono facts (a `bar` fact is a 36 x 4 px meter).
  The picker's children are the preview of the selected item, 340 px beside the list or under it; the chip `strip`, the `level` slider (the track filled with the accent tint up to the current step, named in its middle) and the action bar (buttons with their keycaps, `end` ones at the right) close the sheet; `confirm` is a danger bar over the list's foot with Cancel and its action.
  omp owns the keys, the filtering and the selection; a press on an item sends `select`, on the selected item (or a double press) `activate`; a scope, tab, strip chip or level step sends `action` with `act` `scope`, `tab`, `strip` or `level` and its `value`; a button sends its id; Esc sends `close`. omp's `itemsAdd`/`itemsDel` are folded into `items` by the daemon's document.
  The pane by `Session.tsp`: `off` is the terminal pane with the title bar's `Terminal | Chat` toggle; `waiting` (TSP on, no surface yet) is the starting state of an agent pane; `live` is the surface; `fallback` (no hello within 10 s of the session's first output, because resumed and concurrently started omp sessions need over 2 s to send it, or an unsupported hello version, or omp closed the surface with `x {keep:false}`, or omp said hello but opened no surface within 60 s of the first output) is the terminal grid without the Chat toggle and one info toast "omp is drawing as text: <reason>"; a hello that still arrives within 60 s of the first output after the 10 s fallback is answered and the pane switches to the native surface, while later hellos and the other fallbacks are final; an exited session keeps its last document, read-only, under the existing exited notice.
  While `live` the state comes from omp's hooks only (§6); without hooks it is `unknown`.
  `mk web` shows "This omp session uses Mkrew's native view. Open it on the desktop." in place of the terminal of a live session that has not exited; an exited one shows its replay, which holds only what omp printed before the hello (the log keeps plain bytes only), so the read-only document survives only in a UI that was connected when omp exited; its state, Stop, the reply chips and the quick keys keep working.
  The dock is drawn as Tern's composer from the pieces of the Chat composer card (§20B, ADR 0105, ADR 0116), with omp as the only source of the content: the context meter on the card's top edge (an absolute box 12 px above the card, 16 px in from both sides, a 1 px track at the foot of its 14 px box, the rail `text` at 9 %, the fill `text` at 42 %, `status_needs_input` past `thresholds.warn`, `danger_text` past `bad`, the percent above the end of the fill and the total at the right in OVERLINE mono MEDIUM `text_subtle`, marks as ticks shown while the meter is hovered, a click sends `status.context`), the card (`composer_fill`, `radius::PANEL`, a 1 px `layer[1]` ring, the `glass_hi` top line, `shadow_composer`, padding `pt(M) pb(S) px(M)`, as wide as the transcript column and `space::L` above the pane bottom) holding the editor line (the placeholder in `subtle`, upright, no icon; omp's `ghost` text right after the caret) and the chip row: the model pill (24 px, `radius::MEDIUM`, a `layer[0]` fill with no ring, hover `layer[1]`, `text` at 500, a `text_subtle` chevron; omp's effort glyph leads it and the effort label is in its tooltip), quiet mono fact chips (OVERLINE, `text_subtle`, icons in `subtle`, `px(XS)` each, 4 px apart, a `layer[0]` hover when clickable) (colors omp puts in spans stay; an `accent` span such as `⚡ yolo` takes the Chat permission chip look), the rate chip, the cost (OVERLINE mono `subtle`; omp's warning and error tones stay), and at the end of the row the Send key chip (24 px high, at least 28 wide, `radius::MEDIUM`, a `layer[0]` fill with a `layer[1]` ring, a 12 px `CornerDownLeft` in `text_subtle` that turns `text` on hover; dimmed while nothing can be sent) or the Stop text button (24 px high, `px(M)`, META SEMIBOLD `danger_text` on `status_exited` at 8 % with a 22 % ring, 14 % on hover; its tooltip shows Esc).
  Above the card, the status row (26 px high, `space::M` at the left, 8 px above the card) has the working row (loading dots, the elapsed time in mono `text_subtle`, a `subtle` divider, the label in `text_muted` at MEDIUM; the card's Stop is the only Stop), the todo HUD, and the hud as one 24 px pill with a `layer[1]` ring and no fill (MEDIUM, 2 px inner padding) whose 20 px segments (the agent and jobs pills, each an icon and a count in mono, a `layer[0]` hover) are split by `layer[1]` dividers.
  Texts queued while omp works (`col role=omp.queue`, items `row role=omp.queue.item`) are 26 px pills (`radius::PILL`, `layer[0]` fill, META `text_muted`, a 14 px `text_subtle` icon, 4 px apart) above the card.
  When the chip row is too narrow it drops, in this order: the facts by omp's `priority` (highest number first), the cost, and last the model name truncates (not below about six characters); the model pill never shrinks and Send or Stop is never clipped.
  A dock without omp 18.13.2's roles (`omp.editor`, `omp.composer.*`, `omp.hud*`, `omp.working*`) is drawn by the generic fallback.
  Nerd Font private-use glyphs in text (spans styled `icon`) are drawn upright in the terminal font with `TERMINAL_GLYPH_FALLBACKS`, whose first entry (Symbols Nerd Font Mono) ships with the app (ADR 0116).
  A question from omp (`ask`) replaces the dock's editor and is drawn as the composer card: tab chips in its top row (answered tabs start with a check, a last Review tab, the active tab on a solid `card` background), the question in `weight::SEMIBOLD`, then one row per option with a radio circle (a check box for multi-select) filled with `accent` for the recommended one, the label, the detail muted below, a "Recommended" badge on the right and the picked row on `surface_raised` with a 2 px `accent` bar at its left; "Other..." is a row of the same list; an optional Markdown preview sits under the list.
  The Review tab shows a notice line and the table of answers.
  The bottom row has pill buttons (Hide, Note, Skip, Next or Submit; the default one in `accent` with `on_accent` text; the key hint is the tooltip) and, when the question has a timeout, a small ring with the seconds left.
  Hide folds the card to one row ("Question ...", Skip, Show).
  A click sends `select`, a double-click `activate`, a button `action`; keys still go to omp, and "Other..." opens omp's own text field.
  omp's todo (`checklist`) shows as a one-line HUD at the right of the status row above the dock (the active todo mark and the active item, else the first pending one, else "All done", then `done/total` in the terminal font, muted); a click opens the phase list in a glass panel above the row (at most 60% of the pane height, scrolling; Esc or a click outside closes it, nothing is sent to omp).
  The same phase list is the body of the todo card in the conversation (`full`) and of the todo reminder (a muted note, done phases collapsed): a header per phase with a status mark (the active todo mark while it has an active item, a `status_done` filled circle when all items are done or dropped, a muted ring otherwise), its Roman numeral, title (`text`, `text_muted` once done) and `done/count`; a click on a header folds it; items are marked active (`accent` ring and text), pending (muted ring), done (`status_done` check, muted text), dropped (muted, struck through) and blocked (`status_needs_input`, " (blocked)"), with a note as a muted second line.
  A thinking head (`omp.thinking`) has its chevron after the label.
  Top-level rows that show only one collapsed thinking section, with only hidden rows between them, show as one head: "Thought for <sum of `took`>" (whole seconds, at least 1 s), or "Thought N times" when one has no `took`; a click opens the run, a click on its head closes it (ADR 0116).
  Every top-level row that draws something has `TSP_ROW_GAP` (16 px) below it; a hidden row and a thought folded into its run's head add none. A `col` with role `omp.assistant*` has at least `space::S` between its children. A thinking head is BODY italic `text_subtle` (`text` on hover), at least 24 px high; its open body is italic `text_subtle`, indented by `space::L`. The working row is 24 px high, its label MEDIUM `text_muted`, in the text column (ADR 0117).
  The prompt (`card` role `omp.user`) is a right-aligned bubble in both the omp pane and the Chat view: at most 80 % of the column and 540 px (`CHAT_PROMPT_MAX_WIDTH`), `py(S) px(L)`, radii 12/12/4/12, `layer[1]` fill, BODY at line height 1.5. omp's head row (copy, rewind, time) shows under the bubble, right aligned in META `text_subtle`, while the prompt is hovered.
  Chat Markdown: line height 1.6 (`doc::CHAT_LINE_HEIGHT`), headings `accent` SEMIBOLD at 1.35 on their own scale (20/17/15/14), list items `space::S` apart with an `accent` dot (a nested item has a ring bullet and `text_muted` text), table cells `py(XS)` with a META MEDIUM `text_muted` head over a `border` line and `divider` lines between rows, inline code on `layer[0]`, links in `text` under a 1 px accent line at 40 %, quote bar `border` with `text_muted` text. Code lines are 13 px at 1.6 in Chat and Docs (`doc::CODE_LINE_HEIGHT`).
  A tool call (`card` role `omp.tool*`) has no box: its head is 24 px high with `space::XS` inset and a `radius::SMALL` hover fill, the chevron (`text_subtle`) shows on hover, the title is MEDIUM; open, its `ansi` and `rows` bodies sit on `code_bg` with a `layer[0]` ring and `radius::MEDIUM`. Other cards (`omp.welcome`, overlays) keep their raised frame.
- Pane menu (right-click a sidebar session row, or Shift+F10 with a terminal focused; a pane has no header to right-click): **Pin**, **Mark unread** (a finished agent goes back to Needs you until its pane is focused again, §20J; greyed otherwise), **Rename** (inline
  like F2; greyed for a run pane) and **Change color** (the workspace palette; none clears).
  The tab menu has Rename pane, Close pane, Zoom pane, Follow in Zed, Turns… and Change color for the focused pane.
  The palette has "Pane: Pin / Unpin" and "Agent: Mark unread".
  A colored pane draws a 2 px line of its color at its top; the border still shows state (ADR 0037).
- Tab: the status icon (above, and §10, Terminals).
- Sidebar session row (ADR 0152), one icon of four: an amber dot (Needs you: it asks for input, or it finished and was not viewed), the running arc (Working), a green check (Done: finished and viewed, also an agent that finished by going idle), a hollow ring (Idle).
  The title is semibold while it needs you and dimmed when done.
- Sidebar workspace header: how many sessions need you and how many work, else `idle` (§10); no token total (the Session tab shows usage).
- Agent terminal titles drop omp's leading `π` logo (ADR 0031).
- Pinned workspaces, sessions and tabs lead their lists and show a pin icon next to the name (§10 Pin);
  the order does not change a pane's status.
- Hovering a status shows its source (hook/screen) and when it last changed.

---

## §12 UI: Markdown review (inspired by Antigravity)

Read plans/specs written by agents, comment on passages, then send the comments back to the
agent session that wrote them so it edits the file **in the same conversation context**.
Off unless `[features] docs = true` (§20.0, ADR 0046): no Docs rail tab, command or "Review in Docs".

- **File list:** files matching the workspace's `review_globs` (default
  `["*.md", "docs/**/*.md", ".claude/plans/**/*.md"]`) plus `.md` files recently changed by agents.
  Show open-comment counts. A filter field at the top (`Ctrl+Shift+F`) fuzzy-filters the list by
  path; ↑ / ↓ in it show the previous / next file.
- **Rendering:** `pulldown-cmark` → GPUI elements: headings, paragraphs, lists, task lists, tables,
  code blocks, links, quotes. Toggle to source view with line numbers. Code blocks are
  highlighted by their fence language (syntect, as in the Editor); the text uses the doc
  typography of §14 (ADR 0021). ```` ```mermaid ```` blocks are drawn as diagrams (pure Rust
  renderer, theme colors); a block that cannot be drawn shows its source and the reason.
  ```` ```svg ```` blocks are drawn on the same card once `</svg>` has arrived: `currentColor` and the variables `--fg`, `--muted`, `--border`, `--surface`, `--accent`, `--success`, `--warning`, `--error` and `--c1` to `--c6` take the theme's colors.
  An SVG that is broken, larger than 4 million square px, or links to a picture outside itself shows its source and the reason (ADR 0021 addendum).
  ```` ```csv ```` and ```` ```tsv ```` blocks are drawn as tables on the code card (label `csv · N rows`, Copy copies the source; ADR 0021 addendum).
  Quotes and lists nest at most 8 deep wherever this renderer is used; what is deeper is drawn in the last level.
  The first record is the head; quoted fields may hold separators, quotes (`""`) and line breaks; short records are padded; a column whose body cells are all numbers is right-aligned; each column's width follows its longest text (4 to 40 characters).
  At most 200 rows are drawn, then "N more rows"; a block that cannot be read (an unclosed quote, no rows) shows its source and the reason.
  Diagrams and tables are drawn wherever this renderer is used: Docs, the Files preview, Chat messages (§11) and omp's native surface.
- **Comments:** pick lines (click a preview block or a source line, Shift+click extends; Shift+↓ / Shift+↑ pick the first line or block in view, then grow or shrink the pick by one line or block, scrolled into view; Esc clears it; a text field keeps its own Shift+↑/↓, ADR 0085) →
  "Add comment". Anchored by line range + quoted text (the picked source lines). Threads with
  replies, resolve, reopen. Listed in the right margin in anchor order; clicking a thread's
  lines highlights them (ADR 0006; character selection in Docs and anchor-aligned cards are
  backlog; the Editor's preview selects characters, ADR 0072).
- **Re-anchoring:** on `doc.changed`, find `quote` in the new content to update lines; if not found
  → `outdated` (still visible, never auto-deleted).
- **Send to agent:** sends all open comments of the file (or the selected ones) to one session.
  Default target = the session that most recently modified the file (attributed by the file watcher:
  sessions running in that project when the file changed); otherwise the user picks.
- **Delivery:** the daemon composes a prompt and types it into the session PTY (queued while the
  session is working). Template:

```
Update docs/plan.md according to the review comments below.
Only edit this file. When done, for EACH comment run:
  mk comment reply <id> "<what you changed, or why you did not>"

[c_01JX] lines 12–14, passage "Use Redis for caching":
  Why not an in-memory cache first? Is Redis overkill?
[c_01JY] line 40, passage "M3: deploy":
  Add a rollback step.
```

- **Agent replies:** `mk comment reply` from inside a Mkrew PTY adds a reply authored by the agent
  and moves the comment to `addressed`. The user reviews, then resolves or replies and resends.
- **See changes:** after a send, "View changes" diffs the snapshot at send time vs now (`similar`).

---

## §12A UI: Files (tree and file pane)

- **Tree** (the right panel's Files tab, ADR 0081; opens with `Ctrl+Shift+3`; its rows drag onto
  panes, §20B.5): lazily loaded per folder, respects `.gitignore` (an
  eye toggle beside the search shows ignored files; accent while they show, ADR 0110;
  the tree stays on screen: hiding is instant, showing lists the open folders again with an orbit mark at the end of the search field until all have answered),
  git status as a 6 px dot at the row end in the status color with the name tinted (modified, added or untracked, deleted; the letter M / A / D / ? is in the dot's tooltip), the same dot on folders containing changes; names `text_muted` (hover, cursor and opened rows `text`, ignored and dot files `text_subtle`), a Lucide icon by file type in `text_subtle` (`Icon::for_file`; folders `folder`), 1 px indent guides, the opened row with the selected-row tint and bar and an accent icon (ADR 0117). In a workspace with child repositories (ADR 0029) the markers come
  from the project folder's repository and from each child repository the listed folder is in
  (all of them when the root is listed). Updates live when agents create/delete/rename files.
- **File pane** (ADR 0108, replaces the Editor view): an open file is a leaf of a terminal tab's split tree.
  It is a tab in the title bar's tab area (file-type icon, file name, `●` while unsaved, × to close) or a pane inside the tab in front, inside the same frame, stripe and dim as a terminal pane (§14).
  The header is a breadcrumb (folders META `text_subtle` with `›` in `subtle`, the name BODY MEDIUM `text`), `Ln, Col` (terminal font META `text_subtle`), the Markdown mode switch, then icon buttons with tooltips and keys: Review in Docs, Save, Find, Open in Zed, close.
  There is no Editor view, no Editor chip and no file tab strip.
  A workspace has at most one pane per file across all its tabs and windows: opening a file that is open focuses its pane (its tab and window come to the front) and jumps to the line.
  A single click on a file in the tree, or Enter on it, opens the workspace's **preview tab** (italic title), which the next single click replaces while it is clean; a double click, Alt+Enter, an edit, Pin or a drag (a move of the pane) keeps it.
  A tree click keeps the keyboard in the tree.
  Every other open (palette, a terminal link, a Markdown link, a chat path pill, "New file…", Search hits) opens a kept tab right after the active tab.
  Dragging a tree row onto a pane opens the file as a split at that edge (§10 "Drops").
  The open files are saved in the tab layout (`{"file": "src/a.rs"}`, plus `task`, `md` and `preview`) and come back after a restart in the same place; their text is read when the pane is first drawn.
  A file is of one folder for good: the project's, or a task worktree's (`task`). Its read, its Reload and its Save use that folder, whatever the Files tree shows; a tree click, a drag and a note take the folder the tree shows at that moment (a new note: the project's), and a terminal link or a chat path pill takes the worktree of its agent. After a restart or a lost connection the file still reads and saves there; when that worktree is gone the pane says it cannot read the file. Choosing another worktree in the tree changes only the tree.
  A file deleted on disk shows "This file was removed." with a Close button.
- **Editor** (the text editor of a file pane; ADR 0028): the opened file with line numbers and syntax highlighting via
  `syntect` (lazy-loaded syntax set; re-highlighted 150 ms after typing stops). A plain editor:
  click places the caret, Shift+click / drag select; arrows (Ctrl = by word), Home/End
  (Ctrl = file), PgUp/PgDn, Backspace/Delete (Ctrl = word), Enter keeps the indent, Tab, Ctrl+A,
  Ctrl+Z / Ctrl+Y undo/redo, Ctrl+C/X/V. Line endings and the final newline are kept. Unsaved
  changes show a dot on the Save button; Ctrl+S or Save writes the file (`fs.write`). Images and SVGs
  open in the media view instead (below); any other file > 2 MB or binary: a read-only notice and "Open in Zed". A scroll bar on the right shows where the
  view is (only when the file is taller than the view): drag its thumb, or press the track to
  jump there.
  In a Markdown file a line wider than the pane is wrapped, after a blank where there is one (ADR 0148): only its first row has the line number, ↑ / ↓ / PgUp / PgDn go by rows, and the file gets no line breaks. Other files scroll sideways.
- **Closing and tabs** (ADR 0108, replaces the file tab strip of ADR 0080): a file's tab is a tab of the title bar (§10), so pinning, reordering, Ctrl+Tab, Ctrl+Alt+1-9, Rename, Close, Close others, Close to the right and the tab menu work as for terminal tabs.
  A file is closed with the tab's ×, the tab menu's Close pane, `Ctrl+W` or `Ctrl+Shift+X` (both close the focused file pane) or a middle click on its tab; each asks "Save / Don't save / Cancel" first for a file with unsaved text (Cancel closes nothing).
  The window's find bar belongs to the shown file pane: one find bar per file pane, searched on that file.
  `git.changed` reads the files of the shown panes; files of tabs that are not shown are read when shown.
  The worktree of every open file pane stays watched, in a shown tab or not and in the shown workspace or not, until its last file closes (unless the Files or Git view shows that worktree).
  A file of a task worktree shows the task's title in muted text after its path in the pane header, in the tab chip's tooltip and in the unsaved-changes question; the tab chip's label stays the file name.
  Moving a file (drag to an edge, to another tab, tear-off, merge) never asks.
- **Change gutter** (ADR 0047): right of each line number a thin bar marks how the line differs
  from the file's text in the git index (what the Git tab calls unstaged): added
  (`diff-add-text`), changed (`diff-mod-text`), and a short `diff-del-text` mark at the top of
  the line after removed lines. It follows unsaved typing (recomputed with the highlight, 150 ms
  after typing stops; marks on lines edited since are hidden until then) and staging/committing
  (the `git.changed` re-read). Untracked files, files outside a repository and conflicted files
  have no bars; the bar column is always there so the text never moves.
- Unsaved text is never replaced (§2.5). If the file changes on disk meanwhile (an agent), or
  Save finds another version on disk, a banner "Changed on disk: Reload · Keep mine" offers
  "Reload" (drop your changes) or "Keep mine" (Save overwrites it). Closing a pane, a tab, a window or a workspace, or quitting with unsaved changes asks "Save / Don't save /
  Cancel" (once per unsaved file). Switching workspace or tab keeps them; a preview tab with unsaved edits is kept, not replaced.
- **Markdown preview:** a `.md` file opens as a rendered preview, by the Docs renderer (§12,
  §14: the same typography tokens for light and dark, highlighted code blocks, ```` ```mermaid ````
  blocks drawn as diagrams, built off the UI thread). The header has a `Preview | Split | Source`
  switch (ADR 0083, ADR 0092); Source is the editor above. Ctrl+Shift+V toggles Preview ↔ Source
  (Split goes to Preview), Ctrl+Alt+V toggles Split ↔ Source. The mode a file is switched to is
  the mode the next `.md` file opens in (`[ui] md_mode`, default `preview`). In Preview (ADR 0072) the text can be selected with the
  mouse across blocks (Shift+click extends, double-click takes a word, Ctrl+A selects the page,
  Esc clears) and Ctrl+C copies it with its formatting (ADR 0148): as Markdown text, and on Windows
  also as HTML for apps such as Word and Teams. Whole blocks give their own source; text inside one
  code block, or in one style inside one block, has no marks in the text form. Hovering a top-level block shows ✎ at its top-right corner: its Markdown opens in a
  field in its place; Ctrl+Enter puts it back over the block's source lines (one undo step,
  unsaved like any edit), Esc or a click outside cancels; refused with a toast when the text
  changed since the field opened. The preview is built from
  the editor's text, so unsaved changes show in it and switching never loses them; it is parsed
  when the file is read, when switching to Preview or Split after an edit, and in Split after
  every edit (one build at a time per file; an edit made meanwhile is built once it lands). Find
  and "Open at a line" switch Preview to Source and keep Split. A click on a task box ticks or
  unticks it in the source (one undo step, unsaved; refused with a toast while the page is of an
  older text). The preview's links are clickable (Editor and Docs, ADR 0092): `http` and `https`
  open in a browser pane (§20M), `mailto` opens in the mail app, `#heading` scrolls to that heading (GitHub anchors), a
  relative path opens that file of the folder in a file pane (`/path` from the folder root,
  `#L12` at a line); other schemes and paths leaving the folder open nothing (a toast says so).
  GitHub alerts (`> [!NOTE]` / `TIP` / `IMPORTANT` / `WARNING` / `CAUTION`) show a colored bar
  with an icon and title; YAML front matter at the top shows as a bordered card of `key value`
  rows; code blocks show "Copy" on hover. `.md` files also offer "Review in Docs". The page is a virtual
  list (only the blocks on screen are laid out; every block's height is measured once per page)
  with the editor's scroll bar, so long files scroll smoothly; Docs shows its preview the same
  way. A re-read or edited page keeps the scroll position; another file pane (or the same file
  opened again) starts at the top, and a live font change measures the page again.
- **Markdown Split view** (ADR 0092): the editor on the left, the live page on the right, a
  divider between them. Dragging the divider resizes both sides (each keeps 20–80 %); a
  double-click puts it back at half and half; the source's share is saved as `[ui] md_split`
  (percent, default 50) when the drag ends. The page follows the editor's scroll (the block at
  the editor's top line goes to the page's top); scrolling the page moves nothing else. A press
  on the page puts the editor's caret on that block's first line (scrolled into view only when
  it is off screen). The page has its own keyboard focus (selection, Ctrl+C, Ctrl+A); ✎ works as in Preview.
- **Media preview** (ADR 0122):
  Images (`png jpg jpeg jfif webp gif bmp tif tiff ico`) and SVGs preview in Mkrew.
  Hovering a media row of the tree for half a second shows a card with the image (at most `MEDIA_THUMB_SIZE`, 240 px), its size in pixels and bytes, and its git status; the image is read after `MEDIA_HOVER_DELAY` (0.4 s), so the card is rarely empty, and a grey box and "Loading…" show while it is read.
  The card hangs beside the tree: its top-right corner is `space::S` left of the right panel's edge (right of it when the panel is on the left) and its top is level with the hovered row (kept inside the window), so it never covers the row or the rows below.
  It takes no mouse input; it goes away when the pointer leaves the row, the tree scrolls, a mouse button is pressed, the preview opens, or the tree, workspace or view changes.
  A Markdown (`md markdown`) or HTML (`html htm`) row gets the same card, `TEXT_CARD_WIDTH` (360 px) wide, showing the file's start (its first 16 KiB) clipped at `TEXT_CARD_HEIGHT` (320 px): Markdown rendered as in Docs (its first 12 blocks), HTML as highlighted source (its first 40 lines), then the file size and git status.
  A click on such a row still opens its source, as for any file (not the floating preview below, which is for media).
  An HTML row shows a globe button on hover (not in machine windows): on Windows it opens the file's `file://` page in a browser pane (ADR 0111; the system browser where pages cannot show), on macOS in the default browser.
  A single click or Enter opens the floating preview over the workspace (80 % of the window, `FLOATING_PANE_FRACTION`, the scrim behind; it enters with the shared fade and rise, none with reduce motion); it takes the keyboard; Esc, ✕ or a click outside closes it; ← / → step through the media files of its folder in tree order and stop at both ends.
  Ctrl+W, Ctrl+Shift+W and Ctrl+Shift+X in the preview close only the preview, not the file pane behind it.
  Leaving the Terminals view, a reconnect or removing the workspace closes it too.
  A double click or Alt+Enter opens a kept tab, as for any file.
  A media pane (in a tab, or floating) shows the image fitted (never enlarged), zooms 10-800 % (Ctrl+= / Ctrl+-, Ctrl+wheel around the pointer, the − % + buttons), toggles fit and actual size (0, a double click, ⤢), pans by dragging, and copies the image (Ctrl+C, ⧉).
  Zooming out stops at 10 %, or at the fit size when that is under 10 %, so it never enlarges an image.
  Copy puts the image on the clipboard: SVG, ICO and PNM go as a PNG, other formats as they are.
  Transparent images show over a checkerboard of two close shades (`media_checker_a` / `media_checker_b`, squares of `MEDIA_CHECKER`).
  The floating preview's top strip drags like a pane's: the preview steps aside, a drop on a pane or the tab strip opens the file there and closes the preview, a release elsewhere brings it back; ⇲ or Shift+Enter opens it as a kept tab (Ctrl+Enter is Run task).
  An SVG offers "Edit source" (its text in the editor, kept with the tab layout); Ctrl+Shift+V or "Show preview" goes back to the image, and Ctrl+Shift+V on the image opens its source.
  The palette lists the media commands while a media view has the keyboard, and "Toggle preview / source" for an SVG only.
  Over 64 MB, 100 megapixels or 16 384 px on a side: "Too large to preview" with Open in Zed; an animated GIF counts every frame against the 100 megapixels and, when its frames add up to more, says "Too many frames to preview (1280×720, more than 108 frames)." with Open in Zed; a broken file: "Cannot show this image."; a read error: "Cannot read this file." with Retry; a deleted file: "This file was removed." with Close.
  Zooming an SVG redraws it sharper, up to 4096 px on its longer side; an SVG larger than that shows soft when zoomed in and its size in the card and the header may be off.
  An image of another computer is read in 1 MiB chunks in a machine window (8 MiB on this computer), so a large image shows a little later there.
  A file changed on disk is shown again; the old image stays until the new one is ready, and the zoom stays when the size is the same.
  It works in machine windows (the bytes come from that computer's daemon).
- **Audio, video, PDF and AVIF** (ADR 0146):
  `mp3 wav m4a ogg opus flac`, `mp4 m4v webm mkv`, `pdf` and `avif` files hover, open, step and drag like images.
  The hover card shows the picture Explorer has of the file (a video's frame, a song's cover; none when it has none) and "<size> · Click to open".
  The preview and the pane show the file in the OS web view with its own controls; zoom, fit and copy of images do not apply.
  In the floating preview audio and video start at once and Space plays or pauses; in a tab they wait for Play, so a restored tab makes no sound.
  Closing the view stops the sound; a hidden tab plays on.
  Windows only: macOS, Linux and Windows without the WebView2 Runtime show "Open in default app", and a machine window says that the file is on the other computer.
- **Send selection from the preview** (ADR 0103): `Ctrl+Shift+L` with text selected on the page (Preview, or Split while the editor selects nothing) sends the Markdown source of the blocks the selection touches, with `path:a-b` (§20B.4).
  A selection inside one block sends that block's whole line range.
  With nothing selected on the page it sends the editor's selected lines or its caret's line, as before.
- **Palette Files scope** (`Ctrl+Shift+O`, or the "Search files…" entry at the top of the tree) fuzzy-finds files of the current workspace, in the folder the tree shows (project or task worktree) (`ignore` to walk, `nucleo-matcher` to rank).
- **Palette Search scope** (`Ctrl+Alt+Shift+F`) finds text in those files.
- "Open in Zed" opens the file at the caret's line.
- **Right-click menu** on tree rows (files and folders) and on the blank part of the tree (the
  folder the tree shows: the project, or the task worktree): "New file…" and "New folder…" (a
  name field over the tree; Enter creates it in the folder clicked, or next to the file
  clicked; `/` in the name makes subfolders; a new file opens, a new folder opens in the tree),
  "Copy path" (absolute), "Add to .gitignore" (rows only: appends `/path` or `/path/` to the
  shown folder's `.gitignore`, once), "Open in File Explorer" ("Reveal in Finder" on macOS) and "Open in Zed" (§10). The app
  does these on the local disk; the watcher's `git.changed` lists the tree again. Failures show
  in the sidebar. A click outside or Esc closes the menu.
  Shift+F10 (⌃⌘M on macOS) opens it on the cursor row (on the active tab's menu while a file pane has the keyboard).
- **Open at a line:** Ctrl+Click on a file path in a terminal (§10) opens that file in a file pane (a new tab, or the pane that already shows it) with the
  caret on the line, scrolled into view. A path in another task's worktree switches to
  that worktree (asking about unsaved text first).
- **Find & replace** (VS Code style): `Ctrl+F` (also `Ctrl+Shift+F` or "Find" in the header)
  opens the bar, `Ctrl+H` opens it with the replace row. A selection on one line becomes the
  query. Case-insensitive; matches highlighted, Enter / Shift+Enter move between them and select
  the match, Tab / Shift+Tab switch find ↔ replace. In the replace field Enter replaces the
  current match and goes to the next; Ctrl+Alt+Enter (⌥⌘↩ on macOS; in either field) or "Replace all" replaces
  every match as one undo step. Replacing does not save. Esc closes the bar and returns to the
  editor.
- **New note** (ADR 0108): the `+` row's note button, `Ctrl+Alt+N` (⌥⌘N) and the palette's "Tabs: New note" create a Markdown file in the notes folder and open it in a new tab, kept, in source mode, with the caret in the editor.
  The daemon makes it (`fs.new_note`, §7): the folder is `[notes] folder` of the daemon's own `settings.toml` (§20.0; empty = the workspace root, relative = under the root, absolute = as is), the name is `note-YYYYMMDD-HHMMSS.md` in local time, `-2`, `-3`, ... is added while the name exists, missing folders are created, the file starts empty.
  A note inside the root is stored in the layout as a root-relative path, a note in an absolute folder as its absolute path.
  Dragging the note button onto a pane creates the note and opens it at that edge.
  An error (no write access, disk full, a folder that cannot be made) shows a toast with the reason and opens nothing.
  If the notes folder setting changes while a note from the old folder is open, the pane shows the read error with its reason and Close.

## §12B UI: Git (right panel tab and Diff pane)

The Git tab of the right panel holds, top to bottom (ADR 0110): the Working / Vs. base / History tabs (a compact segmented control under the repository tabs), the filter row (field, `Viewed N/M`, "Changed by"), the list, the commit box and a footer with the branch, its upstream, Fetch and Push; as wide as the panel (240-560 px; the filter row wraps).
Group headers are sentence case with the count in a `well` chip (`Staged 0`); the empty Staged hint is a muted line; a file row is 28 px with a 16 px status chip (a tint of the letter's hue, an outline for `?`), the selected one the accent tint plus bar.
The Diff pane (ADR 0108) holds the toolbar (file, Unified / Split, Wrap, Viewed, Open in Zed, Discard, Stage file, `…`, ✕), unified / split, hunks, the comment margin and Send to agent.
It is a leaf of a tab's split tree like a file: a tab of its own in the title bar (diff icon, `Diff`) or a pane next to terminals and files.
A workspace has at most one Diff pane, across all its tabs and windows; it shows the diff of the Git list's selected file.
A click or Enter on a file of the Git list opens the Diff pane after the active tab, or focuses it where it is open; ↑ / ↓ in the list move it; `Ctrl+Shift+7` and the palette's "View: Diff" open or focus it.
The pane's ✕ or the tab's × closes it; `Esc` in the list unselects the picked lines and does not close it.
With nothing changed the pane shows the Diff empty state and stays.
A Diff pane in a detached window and one in a Space window never share scroll or layout state.

All git actions are user-initiated; Mkrew never commits or switches branches by itself.
The daemon shells out to `git` (porcelain v2, `-z` output) behind a `GitBackend` trait, so a
`gix`-based backend can replace it later without touching callers. Process spawning is slow on
Windows (tens of ms, worse with antivirus), so:

- One refresh = ONE `git status --porcelain=v2 --branch -z` call, run in parallel with the base
  lookup and (Working mode) the staged/unstaged `git diff --numstat` for the +/− counts
  (ADR 0007); Against-base mode adds `merge-base` (cached until HEAD or base moves) and one
  numstat diff since it.
- Refresh is triggered by the file watcher (debounced 300 ms, §7 `git.changed`) and when its tab or a Diff pane comes on screen; never polled.
- Diffs are computed per file on demand and cached by (path, mode, mtime/size, HEAD).
- Never run git for workspaces whose Git tab or Diff pane is not on screen, except the cheap status used for
  sidebar markers (at most once per 2 s per workspace).

- **Header:** with two or more repositories (`git.repos`, ADR 0029) a "Repo" chip row (the
  workspace name for the project folder, then the child folders; hidden while a task worktree is
  shown); then current branch, upstream, ahead/behind, and the **base** used for comparison.
  Base auto-detects `origin/HEAD` → `main` → `master`; configurable per workspace (menu or
  `mk project update <p> --base develop`). When the project folder is no repository, the first
  child repository is shown.
- **Two modes:**
    - **Working changes:** uncommitted changes grouped Staged / Unstaged / Untracked.
    - **Against base:** everything on this branch vs base, from `git merge-base HEAD <base>` to the
      working tree — like a pull request diff.
- **Changed-file list** (the Git tab) with +/− counts; selecting one shows its diff.
- **Diff viewer:** unified or split (side-by-side), hunk navigation, collapsed unchanged regions, syntax
  highlighting (12 px on 20 px lines; hunk header 24 px). Diffs > 1 MB show a summary and "Open in Zed".
- **Diff modes:** a Unified | Split toggle in the diff header (key `d`, §13) switches between one
  column (removed lines, then added lines) and two columns (old on the left, new on the right). Split
  is one virtualized list of paired rows, so one scroll handle moves both sides. In a hunk the i-th
  removed line is paired with the i-th added line and the shorter side is padded with an empty cell;
  unchanged lines show on both sides; gap and hunk-header rows span both columns. Paired rows (a line
  changed in place) use the *modified* colors, an unpaired removed / added line the delete / add
  colors; Unified shows the same pairs in the modified colors, keeping `−` then `+` signs. Hunk navigation (`n` / `p`) and
  diff comments work in both modes (comments pick new-side lines: the right column in Split). The
  mode is global (every file, every repo of the workspace, History too) and is remembered as
  `[ui] diff_mode` (§20.0).
- **Viewed files** (ADR 0065): each file row has a box (not in the History), the diff toolbar a
  "Viewed" button, key `v` (§13) and the palette "Git: Mark file as viewed / not viewed". A viewed
  row is dimmed and the selected viewed file's diff collapses to "Marked as viewed." with a
  **Show diff** button. The Git tab's filter row shows `Viewed N/M` (M = every file of the shown
  list, whatever "Changed by" and the file filter hide). The daemon keeps each mark in SQLite
  with a hash of the file's diff text; it clears by itself as soon as that text changes or the
  file stops changing (checked with every status refresh). Staging a whole viewed file keeps the
  mark; marks of Against base, a task's changes and Working changes are separate lists.
- **Stage / unstage** per file or per hunk (daemon builds the patch, runs `git apply --cached`).
- **Review flow** (ADR 0103): `v` on the selected file that is not viewed marks it and selects the next file below it that is not viewed, wrapping to the top (every file viewed: the selection stays); `v` on a viewed file only clears the mark.
  `n` past the last hunk of a file selects the next file that is not viewed and its first hunk, `p` before the first hunk the previous such file and its last hunk; there is no wrap and a file without hunks is passed on the next key.
  On a viewed file's folded diff, whose hunks are hidden, `n` / `p` go straight to the next / previous file that is not viewed; `x` there still discards the file.
- **Discard** per file or per hunk: always confirms and shows what will be lost.
  A hunk of a modified file in the Changes group has a "Discard hunk" button after "Stage hunk"; `x` with a current hunk opens the same confirmation for that hunk, else the file's.
  The daemon reverses the hunk in the working tree only (`git apply -R`); the dialog stays disabled and confirm refuses if a reload changed the hunk, and a hunk that still fails to apply shows git's text and reloads the diff.
- **Commit:** multi-line message box, Commit button (`Ctrl+Enter`), and ✦: the workspace's
  default agent writes a Conventional Commits message from the staged changes (else the
  unstaged ones) via `ai.generate` (§7); the answer replaces the draft, nothing is committed
  until the user commits. No amend in v1. With nothing staged but changes in the list, the button
  reads "Stage all & commit" (one `git.stage` of every unstaged and untracked file, then the
  commit); Ctrl+Enter first says so under the box and does it on the next Ctrl+Enter (an edit
  withdraws the offer).
- **Fetch / Push:** fetch refreshes the base; push sends the current branch to its upstream only,
  never with force. Pull, rebase, merge and branch switching are backlog.
- **History:** last 50 commits (`git log --parents`, which rewrites parents past commits a subfolder project hides;
  re-sorted so children come before parents, git's order is kept when it already is); select one to see its files and
  diffs. A lane graph left of each commit draws its dot and the lines to its children and
  parents (merges fork into a lane that ends at the fork point; lanes to commits past the 50
  run off the bottom), at most 8 lanes, colored from the workspace palette (no red or yellow);
  the expanded commit's files show its lanes running straight through.
- **Task changes:** from a Review-column task card, "View changes" opens the Git tab and the diff from
  `task.checkpoint` to now (ties into M5).
- **Diff comments → agent:** pick diff lines (click a new-side line, Shift+click extends; Shift+↓ / Shift+↑ pick the first new-side line of the current hunk (`n` / `p` choose it), then grow or shrink the pick one line, across hunks, scrolled into view; as in
  ADR 0006) → comment, reusing the M6 comment system (`context = 'diff'`, anchored to new-side
  lines + quote = the picked lines shown; not in History). Threads are listed in a margin beside
  the diff while the file has any (or lines are picked, a draft is open, or listing failed). "Send to agent" delivers them to the
  task's session (or a chosen one); the agent fixes the code and answers via `mk comment reply`.
  The prompt is the §12 template with `Fix the code in <file>` instead of `Update <file>`,
  `Line numbers are of the current file.` instead of `Only edit this file.`, and
  `code "<quote>"` instead of `passage "<quote>"`. Comments on non-Markdown files are not
  re-anchored when the code changes (backlog); `doc.list` ignores diff comments.
- **Extra tokens:** `diff-add-bg`, `diff-add-text`, `diff-del-bg`, `diff-del-text`,
  `diff-mod-bg`, `diff-mod-text` (a line changed in place, Split), `diff-hunk-header` (dark + light),
  `diff-*-gutter`, `diff-add-num`, `diff-del-num`, `hunk-bg`, `hunk-current-bg`
  in `theme.rs`. Diff backgrounds stay very subtle: the hue (`status-done`, `status-exited`, `status-needs-input`) at 7 % over `surface`; the gutter adds 8 %; line numbers are the hue at 60 % (75 % in light themes) over the gutter; changed words 26 % / 25 % over `surface`; hunk bars are the accent at 4.5 % / 9 %. Tern Dark: add row #192321, del row #261B1E, hunk #191B23; Tern Light: add row #EFF6F3, del row #FBF1F1, hunk #F6F8FE (full values in `theme.rs`).

---

## §13 UI: keyboard shortcuts

All shortcuts live in `<config>/mkrew/keymap.toml`, which the Settings dialog's Keyboard page writes
(applied at once, ADR 0073); below are defaults. While a terminal has focus,
only combinations bound in the keymap are intercepted; everything else goes to the agent. Defaults
therefore avoid plain `Ctrl+<letter>` and favor `Ctrl+Shift`/`Alt`, like Windows Terminal.
Editor-only commands may use plain `Ctrl+<letter>` (ADR 0028): the Editor context is set on a file pane's own element, so no terminal has the keyboard while it applies (ADR 0108); the
editor's own keys (arrows, Ctrl+Z/Y/A/C/X/V) are not in the keymap.
One exception on Windows and Linux: plain Ctrl+C copies while terminal text is selected (ADR 0022); without a selection it reaches the agent as ^C. Anything sent to the agent clears the selection.
Plain Ctrl+V pastes in a terminal pane; ^V reaches the program only when the clipboard holds no
text, image or files (ADR 0026).
On macOS neither exception applies (ADR 0099): Ctrl+C is always ^C and Ctrl+V is always ^V.
Cmd+C is the Copy command: it copies the selection and does nothing without one (never ^C).
Cmd+V is the Paste command. Other Cmd keys are not sent to the program.
On macOS Option+key types the layout's character by default (Option+2 is €, Option+E then E is é, German Option+L is @).
With `[terminal] option_as_meta = true` Option sends ESC plus the key (Option+B is `ESC b`, Option+Shift+B is `ESC B`), so a shell's word moves work.
Keys that are not text keep their xterm form with Option as Alt (Option+←, Option+Backspace).
The setting has no effect on Windows and Linux (ADR 0099).
The input method (macOS dead keys and Option characters, Windows Telex, CJK) types into a terminal or field as key presses: composing text is typed in place and erased and retyped when the input method revises it (by range on macOS).
On macOS printable keys reach the input method first in every input mode (Telex, VNI, Romaji, Japanese kana, Chinese, Korean); text that an input method posts in a key event (EVKey, OpenKey) is typed as posted, not as the key code's letter (ADR 0124).
Every text field of the app (task title and prompt, composer, follow-up, commit box, run setup,
comments, broadcast, peek reply, the palette, Ask AI, Settings, the filters and
find bars, the inline rename) edits like a normal text box (ADR 0075): ←/→, Ctrl+←/→ by word,
Home / End, Ctrl+Home / End, ↑/↓ between lines of a multi-line field, Shift to select; Ctrl+A
(select all: the next key replaces it), Backspace / Delete, Ctrl+Backspace / Ctrl+Delete (the
word before / after the caret: blanks, then a run of letters / digits / `_` or of punctuation,
like the Editor), Ctrl+C / Ctrl+X / Ctrl+V, and Ctrl+Z / Ctrl+Y (a typed word is one undo
step). A click puts the caret under the pointer, Shift+click or a drag selects, a double / triple
click selects the word / line. Where a field sits over a list, ↑/↓ move in the list.
In a pane's composer ↑/↓ go by the rows drawn (a wrapped line is walked row by row), and the composer, omp's too, scrolls to keep the caret in view.
Shift+Enter sends `ESC CR` (the Alt+Enter form), which agents read as a new line; Mkrew has no
kitty / win32-input keyboard mode, so this is the one form every agent gets through ConPTY.
On macOS (ADR 0098) fields and the Editor follow the Mac text keys instead: Option+←/→ by word, Cmd+←/→ to the line's start / end, Cmd+↑/↓ to the text's start / end, Option+Backspace / Option+Delete the word before / after the caret, Cmd+Backspace / Cmd+Delete to the line's start / end, Cmd+A / C / X / V / Z, Cmd+Shift+Z (and Cmd+Y) redo, Cmd+Enter or Ctrl+Enter save or send, and the Emacs keys Ctrl+A / E (line start / end), Ctrl+B / F / P / N (← → ↑ ↓), Ctrl+D (Delete), Ctrl+H (Backspace) and Ctrl+K (delete to the line's end); Ctrl+←/→ are left to macOS (Spaces).
An Option + character key types the character macOS composed (Option+B types "∫").
On macOS most defaults use Cmd where the table says Ctrl (Ctrl+Option keys stay), and never need Option with a character key (Option types characters on a Mac), Shift with a digit or symbol (macOS reports the shifted character, so such a binding never matches), an F-key or PgUp / PgDn (Fn on a MacBook); "macOS defaults" below lists every difference (ADR 0098).
Shortcut text on macOS uses ⌃ ⌥ ⇧ ⌘ in Apple's order with no separator (⇧⌘P).

| Group | Action | Default |
| --- | --- | --- |
| Global | Command palette (All scope) | Ctrl+Shift+P |
| Global | Palette on Files: find a file of the active workspace | Ctrl+Shift+O |
| Global | Palette on Search: find text in the files of the active workspace | Ctrl+Alt+Shift+F |
| Global | Open settings | Ctrl+, |
| Global | Toggle theme (System → Light → Dark) | Ctrl+Shift+J |
| Global | Select theme | Ctrl+Alt+J |
| Global | Toggle full screen | F11 |
| Global | Toggle sidebar | Ctrl+Shift+B |
| Global | Toggle compact sidebar | Ctrl+Alt+B |
| Global | Voice input: start / stop recording (§20G) | Ctrl+Shift+D |
| Global | Ask AI: a question outside every project (§20H) | Ctrl+Shift+G |
| Global | Focus the sidebar filter with the active row highlighted (shows the sidebar if hidden, widens the compact rail; again returns to the pane) | Alt+0 |
| Global | Open the context menu of what has the keyboard (the menu a right-click opens: terminal pane, file tree cursor row, editor tab, sidebar row, Board card; else the workspace menu under the switcher); again closes it | Shift+F10 (the Menu key: bind `context_menu` in Settings) |
| Settings | On the Prompts page (page keys of the dialog, not in `keymap.toml`): new prompt / save the open prompt | Ctrl+N / Ctrl+S |
| View | Toggle the right panel (Files / Session / Git tabs; keeps the tab) | Ctrl+Shift+Y |
| Workspace | Jump to workspace 1–9, counted top to bottom as the sidebar shows them (open ones, then collapsed ones, then listed empty ones) | Alt+1 … Alt+9 |
| Workspace | Next / previous workspace (same order) | Ctrl+Alt+↓ / Ctrl+Alt+↑ |
| Workspace | Add workspace (folder or clone) | Ctrl+Shift+K |
| View | Terminals / Board / Docs | Ctrl+Shift+1 / 2 / 5 |
| View | Show Git panel (right panel, the Git list gets the keyboard; ADR 0084) | Ctrl+Shift+4 |
| View | Show the diff: opens the Diff tab after the active tab, or focuses the Diff pane where it is open (ADR 0108) | Ctrl+Shift+7 |
| View | Show file tree (right panel, the tree gets the keyboard; ADR 0081) | Ctrl+Shift+3 |
| Workspace | Schedules (palette "Workspace: Schedules"; right panel, the Schedules tab; ADR 0127) | Ctrl+Shift+6 |
| Schedules tab | With the keyboard on the list: move / edit / switch on or off / run now / the row's menu | ↑ ↓ / Enter / Space / R / Shift+F10 |
| Workspace | Security (palette "Workspace: Security"; right panel, the Security tab; ADR 0138); "Security: Scan", "Security: Stop the scan" and "Security: Fix with agent" have no key | Ctrl+Shift+8 |
| Workspace | Pull requests (palette "Workspace: Pull requests"; right panel, the PRs tab; §20R). The same key while the tab is on screen opens the page of all pull requests, and on that page goes back to Terminals. "Pull requests: Connect a host" has no key | Ctrl+Shift+9 |
| Pull requests tab and page | Move / open the pull request / type in the filter / clear the filter | ↑↓ or J K / Enter / / / Esc |
| Pull request pane (Files) | Next / previous hunk; mark the file viewed; Unified / Split; Wrap; next / previous open thread; comment on the picked lines. Text fields of the pane get these keys as text | N / P, V, D, W, ] / [, C |
| Pull request pane | In a new comment or draft: add it to the review. In a reply: send it. Elsewhere in the pane: open the Submit dialog. In that dialog: submit | Ctrl+Enter |
| Pull request pane (Files) | With the keyboard on the pane: pick a line of the diff and move it, removed lines too; with Shift grow or shrink the pick on its side, inside the hunk | ↑ ↓ / Shift+↑ ↓ |
| Pull request pane | While a draft is being placed: put it on the picked line | Enter |
| Pull request pane | Stop placing a draft, else drop the picked lines | Esc |
| Pull request pane | Merge…, Checkout, Remove the worktree…, Reply, Resolve and Reopen the thread, Send the comment now, Continue and Discard the draft comment, Open in browser, Refresh, Unlock the review, Changes since my last review, Overview, Files, Commits, Show diff of the viewed file, Show all changes, Place the moved comment on a line, Fold or open the resolved thread (all "Pull request: …"). Picking one commit is the one action without a command: it happens in its list. No key merges, also in the Merge dialog | command palette only |
| Inbox | Jump to next / previous item needing attention (sessions asking for input first, then newest first) | Ctrl+Shift+I / Ctrl+Alt+I |
| Task | New task / run selected task | Ctrl+Shift+N / Ctrl+Enter |
| Board | Select a card (↑/↓ in the column, ←/→ the same row of the next column with cards) / move it one column (the same `task.move`s as a drag) | ↑↓←→ / Shift+← Shift+→ |
| Board | Open the selected card (its live session, else its edit dialog) / edit it | Enter / E |
| Board | Approve the selected Review card (also: the same ↑↓←→ and Enter move and open rows of the Jira list and Kanban; ←/→ fold a List row) | A |
| Board | Show Board while the Board is shown and Jira is set up: switch Tasks / Jira | Ctrl+Shift+2 |
| Run | Start all / restart all / stop all (§10 Run) | Ctrl+F5 / Ctrl+Shift+F5 / Ctrl+Alt+F5 |
| Tabs | New shell tab / new agent tab (pick profile) | Ctrl+Shift+T / Ctrl+Shift+A |
| Tabs | Next / previous tab (file and diff tabs are tabs like the others) | Ctrl+Tab / Ctrl+Shift+Tab |
| Tabs | Jump to tab 1–9 (9 = the last) | Ctrl+Alt+1 … Ctrl+Alt+9 |
| Tabs | Rename / close tab (a tab with unsaved files asks Save / Don't save / Cancel) | Ctrl+Shift+R / Ctrl+Shift+W |
| Tabs | Move the active tab one place left / right inside its pinned or unpinned group | Ctrl+Shift+PgUp / Ctrl+Shift+PgDn |
| Tabs | New note: creates a note file in the notes folder (§20.0 `[notes]`) and opens it in a new tab (ADR 0108) | Ctrl+Alt+N |
| Tabs | Move to new window | Shift+F4 |
| Window | Open each workspace in its own window… / Combine into one window (ADR 0115) | command palette only |
| Panel | Move the Files / Session / Git panel to the other side (`[ui] panel_side`) | command palette only |
| Panes | Split right / split down | Alt+Shift+= / Alt+Shift+- |
| Panes | Layout the active tab: 2 columns / 2 rows / 3 columns / 1 + 2 / 2 × 2 (§10) | Alt+Shift+1 / 2 / 3 / 4 / 5 |
| Panes | Equalize pane sizes (§10) | Alt+Shift+0 |
| Panes | New agent pane / new shell pane (split right with the workspace's default agent / shell; the title bar's `+` row and Ctrl+Shift+A / Ctrl+Shift+T create tabs) | Alt+Shift+A / Alt+Shift+S |
| Panes | Move focus (file and diff panes count as panes); past the outer pane (or from Board or Docs) ← enters the sidebar filter and → the right panel's file tree or Git list, only while on screen (the compact rail widens); from those ← / → come back to the center | Alt+←↑→↓ |
| Panes | Resize | Alt+Shift+←↑→↓ |
| Panes | Zoom / unzoom pane | Ctrl+Shift+M |
| Panes | Toggle Terminal / Chat of the focused agent pane (ADR 0104; works while its composer has the keys) | Ctrl+Alt+T |
| Panes | Close pane (asks if agent running) | Ctrl+Shift+X |
| Panes | Rename pane (also: double-click a tab that keeps its default name) | F2 |
| Panes | New browser pane (split right, empty, address field focused; global, also while a page has the keyboard; not offered where the browser is unavailable, §20M) | Alt+Shift+B |
| Browser pane | Focus the address field (selects all; Esc gives the keyboard back to the page) | Ctrl+L |
| Browser pane | Back, Forward, Reload, Open in system browser | command palette only |
| Database pane | Write Changes / Execute / Execute current statement / Filter in any column (§20N) | Ctrl+S / Ctrl+Enter / Ctrl+Alt+Enter / Ctrl+F |
| Meeting | Open / Start or end / Float the transcript / Keywords (§20O) | command palette only ("Meeting: …") |
| Agent Review | Open, scan and the actions on the selected finding (§20S) | command palette only ("Global: Agent Review", "Agent Review: …") |
| Meeting pane | Insert the meeting time in the notes | Ctrl+; |
| Meeting pane, list | Move / open (Enter with no search and no row picked: new meeting) / search / delete | ↑ ↓ / Enter / `/` or Ctrl+F / Delete |
| Meeting pane, transcript | Scroll / to the top / follow again / copy the selection / back to the list | ↑ ↓ PgUp PgDn / Home / End / Ctrl+C / Esc |
| E2E | Open / Run smoke / Rerun failed / Stop (§20P; all but Open only in a workspace with `e2e/`) | command palette only ("E2E: …"), no default shortcut |
| E2E pane | Move in the case list / show the case / filter / back or leave the filter | ↑ ↓ / Enter / `/` / Esc |
| Tools | Open the list, or one tool (§20T) | command palette only ("Tools: …"), no default shortcut |
| Tools pane | Copy the result / new values in Generate | Ctrl+Shift+C / Ctrl+Enter |
| Tools pane | Next or previous field and button / back to the list | Tab, Shift+Tab / Esc |
| Terminal | Copy / paste | Ctrl+Shift+C (or Ctrl+C while text is selected) / Ctrl+V or Ctrl+Shift+V |
| Terminal / Editor / Docs | Find in scrollback / in the opened file / filter the Docs list | Ctrl+Shift+F |
| Terminal | Page up / down | Shift+PgUp / Shift+PgDn |
| Terminal | Copy mode: select and copy with vi keys (§10) / label the links on screen and open one by typing its label (§10) | Alt+Shift+C / Alt+Shift+O |
| Docs | Comment on selection | Ctrl+Alt+M |
| Docs | Send comments to agent | Ctrl+Shift+S |
| Docs / Git | Pick lines: the first line or block in view (Git: the current hunk's first line), then grow / shrink the pick one line or block (Esc clears; a text field keeps Shift+↑/↓) | Shift+↓ / Shift+↑ |
| Docs | Toggle preview / source | Ctrl+Shift+E |
| Docs / Git | Select the next / previous comment thread (scrolled into view) | F8 / Shift+F8 |
| Docs / Git | Reply to / resolve or reopen the selected thread | Ctrl+Alt+R / Ctrl+Alt+Enter |
| Editor | Toggle preview / source of a Markdown file (no terminal has focus there, so Paste keeps the keys in terminals) | Ctrl+Shift+V |
| Editor | Toggle the Markdown Split view (source and live preview side by side) / back to source | Ctrl+Alt+V |
| Zed | Open workspace or current file in Zed | Ctrl+Shift+Z |
| File tree | Expand/collapse, move | ← → ↑ ↓ |
| File tree | Toggle ignored files (while the tree has the keyboard; the palette entry works anywhere in a workspace) | Ctrl+Shift+H |
| File tree | Open the tree's cursor file in a kept tab (Enter opens a transient one) | Alt+Enter |
| Editor | Save the opened file | Ctrl+S |
| Editor | Find / replace in the opened file (replace all: Ctrl+Alt+Enter in the bar, ⌥⌘↩ on macOS) | Ctrl+F / Ctrl+H |
| Editor | Close the focused file pane (asks about unsaved text; ADR 0080, 0108) | Ctrl+W |
| Media view | Close the media pane (the floating preview closes alone) | Ctrl+W |
| Media view (SVG) | Edit source (Ctrl+Shift+V on the source goes back to the image) | Ctrl+Shift+V |
| Media view | Zoom in / out (also Ctrl+wheel over the image) | Ctrl+= / Ctrl+- |
| Media view | Fit the view, or actual size (a double click on the image does the same) | 0 |
| Media view | Copy the image | Ctrl+C |
| Media view | Open the floating preview as a kept tab (Ctrl+Enter is Run task, Ctrl+Shift+Enter the composer) | Shift+Enter |
| Git | Next / previous file | ↓ / ↑ (or j / k) |
| Git | Open the selected file's diff | Enter |
| Git | Close an open menu, else unselect the picked lines, else close the diff | Esc |
| Git | Next / previous hunk (past the last / first one: the next / previous file that is not viewed) | n / p |
| Git | Stage / unstage selected file or hunk | s / u |
| Git | Toggle Working changes / Against base | b |
| Git | Toggle History | h |
| Git | Toggle Unified / Split diff | d |
| Git | Wrap long diff lines / cut them at the edge | W |
| Git | Mark the selected file viewed / not viewed (marking opens the next file that is not viewed) | v |
| Git | Focus commit message / commit | c / Ctrl+Enter |
| Git | Stage all of the selected file's group (Unstaged + Untracked when a Staged file or nothing is selected) / unstage all | Shift+S / Shift+U |
| Git | Discard the current hunk, else the selected file (asks first) / fetch / push | x / f / Shift+P |
| Git | Comment on selected lines | Ctrl+Alt+M |
| Git | Send comments to agent | Ctrl+Shift+S |
| Agent (v2) | Peek the first session that needs you (↑/↓ cycle, Alt+Y / Alt+N answer, Ctrl+O (⌘O on macOS) open the pane, Esc close); hovering a row also peeks | Ctrl+Shift+Space |
| Agent (v2) | Open the prompt composer of the focused agent pane | Ctrl+Shift+Enter |
| Agent (v2) | In a prompt box (the composer, the task dialog's Prompt), at the start of a line or after a space: pick the agent's command (§20B.7) / pick a file (§12A); Enter or Tab types the pick, Esc types the character | / / @ |
| Agent (v2) | Send selection to an agent (Editor, Markdown preview, Docs, Git diff, terminal) | Ctrl+Shift+L |
| Agent (v2) | Broadcast, prompts, follow in Zed, turns, fan-out, new pane of a chosen agent profile ("Agent: New <Profile> pane") | command palette only |
| Task / Workspace | Merge back / remove worktree of the selected task; pin, open in File Explorer (Reveal in Finder on macOS), set default agent, remove, workspace menu of the active workspace; tab pin / close others / close to the right, pane pin and reading width, workspace set default shell and move up / down, agent stop / open transcript / link plan / unlink plan (only with a linked plan) / improve prompt, run start / restart / stop of one command, Git change base (only in Against base) and switch repository, Jira all / mine, list / kanban and refresh, copy last error, dismiss notifications, History (needs a workspace), install update, sidebar "Remove idle agents and terminals (N)" (only while N is above 0) and "Collapse all workspaces" / "Expand all workspaces" (named for what the toggle does now; ADR 0106) | command palette only (the menu items also by Shift+F10, ⌃⌘M on macOS) |

**macOS defaults** (ADR 0098); a command not listed keeps the key of the table above:

| Action | Default on macOS |
| --- | --- |
| Add workspace / switch to workspace 1-9 / focus the sidebar | ⇧⌘K / ⌘1-9 / ⌘K |
| New shell tab / new agent tab / rename tab / close tab | ⌘T / ⇧⌘A / ⇧⌘R / ⇧⌘W |
| Split right / split down / split with agent / split with shell | ⌘D / ⇧⌘D / ⌥⌘A / ⌥⌘S |
| New browser pane / focus address (browser pane) | ⌥⌘B / ⌘L |
| Database pane: write changes / execute / execute current statement / filter | ⌘S / ⌘↩ / ⌥⌘↩ / ⌘F |
| Meeting pane: insert the time (meetings are Windows only, §20O) | ⌘; |
| Layouts 1-5 / equalize panes | ⌥⌘1-5 / ⌥⌘0 |
| Focus pane ← → ↑ ↓ / resize pane | ⌥⌘ arrows / ⌥⇧⌘ arrows |
| Zoom pane / close pane / rename pane | ⇧⌘M / ⇧⌘X / ⌥⌘R |
| Terminal copy / paste / page up / page down / copy mode / link hints | ⌘C / ⌘V / ⌘↑ / ⌘↓ / ⌥⌘C / ⌥⌘O |
| Find / Open in Zed / next Inbox item / peek | ⌘F / ⌥⌘E / ⌘J / ⇧⌘Space |
| Composer / chat view / send selection / Ask AI / voice input | ⇧⌘↩ / ⇧⌘T / ⇧⌘L / ⇧⌘G / ⌃⌘V |
| Terminals, Board, File tree, Git, Docs / Diff | ⌃⌘1 … ⌃⌘5 / ⌃⌘7 |
| Schedules | ⌃⌘6 |
| Pull requests / add the comment, send the reply or submit | ⌃⌘9 / ⌘↩ |
| Docs source / send comments / next / previous comment | ⇧⌘E / ⇧⌘S / ⌘] / ⌘[ |
| File tree: show ignored | ⇧⌘H |
| Media view: zoom in / out / copy | ⌘= / ⌘- / ⌘C |
| Editor: save / find / replace / close pane / preview | ⌘S / ⌥⇧⌘F / ⌥⌘F / ⌘W / ⇧⌘V |
| Media view: close / SVG source | ⌘W / ⇧⌘V |
| Editor find bar: replace all | ⌥⌘↩ |
| Search in files | ⇧⌘F |
| Quick open / new task / run task (Board) | ⌘P / ⌘N / ⌘↩ |
| Run start / restart / stop | ⌘R / ⌃⌘R / ⌘. |
| Command palette / settings / toggle theme / full screen | ⇧⌘P / ⌘, / ⇧⌘J / ⌃⌘F |
| Sidebar / right panel / context menu | ⌘B / ⇧⌘Y / ⌃⌘M |
| Move tab left / right / to a new window | ⌃⌘← / ⌃⌘→ / ⇧⌘N |
| New note | ⌥⌘N |

In a file pane, and while the Git list (or the diff, with the list hidden) has the keyboard, the terminal never has focus, so single-key shortcuts are safe there.
Alt+Shift+A / Alt+Shift+S and F2 no longer reach a focused terminal (Alt+Shift+A / S used to be
ESC A / ESC S, a readline binding); rebind `split_agent` / `split_shell` / `rename_pane` in
Settings → Keyboard if needed.
Alt+0 and Ctrl+Shift+PgUp / PgDn no longer reach a focused terminal.
In the Board, the Git tab and the file tree the single keys `a`, `w` and Alt+Enter act only while the card board, the changed-file list (or the diff, with the list hidden) or the file tree has the keyboard; a text field, a comment draft or the Editor keeps them.
Shift+F10 does not reach a focused terminal either; rebind `context_menu` if a program needs it.
Alt+Shift+C and Alt+Shift+O no longer reach a focused terminal either (`ESC C`, `ESC O`); rebind `copy_mode` / `link_hints` in Settings → Keyboard if a program needs them.
The keys of copy mode (`h j k l w b e 0 $ g G v V y`, arrows, PgUp / PgDn, Enter, Esc) and the letters of link hints are not in `keymap.toml`.
While a popover menu is open it has the keyboard (key context `Menu`, not in `keymap.toml`):
↑ / ↓ select the next / previous enabled row, wrapping.
Home / End select the first / last.
← / → move between the swatches of a color row.
Enter or Space run the row and close the menu (a multi-select row of the fan-out picker ticks and stays; Enter on its Run row runs).
A letter selects the next row starting with it.
Esc closes the menu and gives the keyboard back.
A held (auto-repeat) key does nothing.
The Board's single keys stay with the menu while it is open.

Modal dialogs (ADR 0085): Tab and Shift+Tab move through the dialog's controls and wrap inside it.
The order is the dialog's text fields first, then its options (chips, checkboxes), then its buttons left to right.
Enter or Space on a focused control clicks it; ← / → move between the chips of a row; Esc closes the dialog from anywhere in it.
Tab is not in `keymap.toml`: like the keys of the confirm prompt it only means something inside a dialog.
A destructive button (Discard changes, Remove worktree, Discard files, Git Discard) is never the first focus and does not run on the Enter that opened the dialog.
It runs when Tab moved onto it and Enter or Space is pressed; an auto-repeating key does nothing.
Turns: D shows the changes since the selected turn.
Broadcast: ↑ / ↓ move the keyboard into the session list and pick a session; Space checks it only while the list has the keyboard.
Typing leaves the list, so a space can still be typed in the message.
Run setup: Shift+Tab walks back; in its folder picker ↑ / ↓ move, → opens a folder, ← goes up, Enter takes the folder or env file under the cursor.

Invalid or duplicate bindings: report the error and fall back to defaults for that entry. The
command palette shows each command's shortcut; tooltips show shortcuts too.

The palette has scope tabs: All, Commands, Sessions, Files, Search, Branches, Commits.
Tab and Shift+Tab switch scope, Up and Down move, Enter runs, Esc closes, a click on a tab switches to it.
All lists, for a query, a section per scope except Search (five rows each, then "+N more ›" which switches to that scope); with an empty query it lists the sessions (waiting ones first) and the commands run lately.
Files asks `fs.find` (debounced 80 ms), Search asks `fs.search` from two characters, spaces at the ends not counted (150 ms, plain text, smart case), Branches asks `git.branches` and Commits asks `git.log` (500 commits) once per opening and both are filtered in the UI.
A late answer is dropped.
Branches switches with `git.checkout`; a question comes first when the repository has changed files or a live agent session runs in that folder; git's own error is shown as a toast.
Commits opens the Git view's History on the commit.
A search hit opens the file with the caret on its line.
`@` in a prompt opens the palette on Files in insert mode: Enter types the path as `composer.file_ref`, Esc types the `@`.
The theme picker (`Ctrl+Alt+J`) is the same palette without tabs.

---

## §14 UI: visual design system

Goal: simple, beautiful, easy — soft, never rigid. Feel references: Linear, Zed, Raycast.
The terminal is the hero; everything else steps back.

**Principles**

1. **Little chrome, lots of air.** Separate regions with spacing and subtle background shifts, not
   heavy lines. Borders, if any, are 1 px and faint.
2. **Soft.** Moderate corner radius; very light shadows only on floating layers (popover, dialog,
   palette). No saturated colors besides the accent and status colors. Workspace colors
   (ADR 0020) and pane colors (ADR 0037) are the exception: a small tinted letter avatar per
   workspace, and a 2 px line of its color at the top of a colored pane.
3. **One accent color** for selection, primary buttons, focus. Status colors only for agent states.
4. **Progressive disclosure.** Secondary actions on cards and rows appear on hover/focus.
5. **Gentle motion.** Panels, menus, toasts, view and tab switches, switches and new rows: 120–180 ms ease-out, then still (ADR 0130). Sizes of panes and panels, terminals and typed text never move. Nothing loops while an agent works: its mark is a still dot and its time text moves (ADR 0086); only the running arcs of the tabs and the sidebar step on the status tick (ADR 0141, ADR 0152).
   Respect the OS reduce-motion setting.
6. **Helpful empty states.** One short sentence plus one primary action with its shortcut.
7. **Keyboard = mouse.** Everything clickable has a visible focus ring; tooltips show shortcuts.

**Design tokens** — all in `crates/mkrew-ui/src/theme.rs`. No hard-coded values in components.

Restyle of 2026-10-24 (ADR 0074), retuned to Tern's grounds and tiers by ADR 0117; the sidebar session list and rail use these tokens too.
The dark grounds were softened by ADR 0128.

| Token | Dark | Light |
| --- | --- | --- |
| `bg` (content) | #151518 | #FBFBFA |
| `surface` (panel) | #1B1B1F | #FFFFFF |
| `surface-raised` | #27272B | #F4F4F2 |
| `chrome` (fields on the bar) | #202022 | #E3E3E2 |
| `sidebar` (the compact rail) | `pane-gap` | `pane-gap` |
| `card` (raised) | #1B1B1F | #FFFFFF |
| `hover` / `row-hover` (l1 over `bg`) | #252528 | #EDEEEE |
| `well` | #1D1D20 | #F4F4F2 |
| `selected` | #27272B | #E7E7E7 |
| `border` (l2) | #2C2C2F | #E7E7E7 |
| `control-border` (l3) | #38383B | #DBDCDD |
| `divider` (l1) | #252528 | #EDEEEE |
| `terminal-bg` | #151518 | #FBFBFA |
| `pane-gap` (the frame behind the panes, the sidebar, the right panel and the title bar) | #0B0B0D | #EFEFEC |
| `tab-active` | #252526 | #D6D6D4 |
| `text` (t1) | #EDEDED | #1B1C20 |
| `text-dim` | #C7C7C7 | #383A40 |
| `text-muted` (t2: names, labels, inactive tabs) | #A1A1A1 | #55575F |
| `text-subtle` (t3: meta) | #92929A | #6A6C74 |
| `text-disabled` | #707077 | #8F9198 |
| `subtle` (t4: graphics, input placeholders, counts, line numbers) | #55555C | #B3B5BB |
| `accent` | #8E8CF5 | #5452D0 |
| `accent-text` | #C2C1FA | #4A48C4 |
| `accent-bg` | #262637 | #E4E3F4 |
| `selected-ring` / `pane-focus-stripe` | #525187 | #A8A7E5 |
| `on-accent` | #0F1013 | #FFFFFF |
| `info` / `info-text` / `info-soft` | #6AA6F2 / #8DB9F5 / #93BCF6 | #2F6FC4 / #2A62AD / #2F6FC4 |
| `teal` | #74D6C4 | #1A7F70 |
| `folder` | #92929A | #6A6C74 |
| `warning-bg` / `success-bg` | #322920 / #1E2E28 | #EBE4D9 / #DDEAE2 |
| `danger-bg` | #342324 | #F3E1DE |
| `danger-text` / `success-text` | #EF8F82 / #6FD39B | #B4382A / #1E6B3A |
| `status-working` | #8E8CF5 | #5452D0 |
| `status-needs-input` (attention) | #E4A452 | #8B570D |
| `status-done` (success) | #57C78A | #23854F |
| `status-exited` (danger) | #EF7B6C | #C2412F |
| `status-idle` | #8A8A92 | #6A6C74 |
| `git-modified` / `git-untracked` (light only) | unchanged | #8F5410 |
| `diff-add-bg` / `diff-del-bg` | #1F2726 / #2A2224 | #F0F6F3 / #FBF2F0 |
| `diff-add-gutter` / `diff-del-gutter` | #23342E / #3A292A | #E0EDE6 / #F6E4E1 |
| `diff-add-num` / `diff-del-num` | #428C65 / #A75A52 | #529F75 / #CF6A5C |
| `diff-add-word-bg` / `diff-del-word-bg` | #2B483B / #503332 | #C6DFD1 / #F0D0CB |
| `hunk-bg` / `hunk-current-bg` | #202029 / #252532 | #F7F7FD / #F0EFFB |
| `diff-add-text` / `diff-del-text` | #6FD39B / #EF8F82 | #1E6B3A / #A61B1B |
| `diff-hunk-header` | #1D1D20 | #F4F4F2 |
| `code-bg` (sunken code) | #111113 | #F8F8F6 |
| `composer-fill` | #222226 | #FFFFFF |
| `layer` l1 / l2 / l3 / l4 (ink at 7 / 10 / 15 / 24 % dark, 6 / 9 / 14 / 22 % light) | white | #181A2C |
| `glass-hi` | white 5 % | white 100 % |
| `qr-dark` | #101114 | #101114 |
| `qr-light` | #FFFFFF | #FFFFFF |

`pane-gap` is darker than `terminal-bg` in dark themes when `terminal-bg` leaves room, a step darker in light themes, and always differs from `terminal-bg` by at least 1.06:1 (`theme::problems()` rule "pane gap"; Tern's own default tokens measure 1.02 to 1.05, Mkrew keeps 1.06); a generated theme derives it with a mix from `terminal-bg` toward black or `text`.

Hover is l1, pressed l2, rings l2, strong rings and scrollbar thumbs l3, check box borders l4 (ADR 0117). Text tiers: t1 content, t2 names and labels, t3 meta, t4 placeholders (the composer's too: `subtle`), line numbers and counts (`theme::problems` rule "meta text" keeps t3 at 4.5:1).

Tern Dark / Tern Light (ADR 0117) are the table above with these overrides (everything else, and `with_glass`, as Mkrew):

| Token | Tern Dark | Tern Light |
| --- | --- | --- |
| `accent` | #5A8CFF | #2F63F0 |
| `accent-text` | #9DBCFF | #2448C4 |
| `accent-bg` | #1F2638 | #DEE6F9 |
| `on-accent` | #08080A | #FFFFFF |
| `selected-ring` | #38518C | #95ADF5 |
| `pane-focus-stripe` | #3B6CFF | #3B6CFF |
| `status-working` | #5A8CFF | #2F63F0 |
| `status-needs-input` | #F5A524 | #8B570D |
| `status-done` | #3ECF8E | #167A4D |
| `status-exited` | #FF6166 | #BF3038 |
| `warning-bg` / `success-bg` / `danger-bg` | #34291A / #1B2F29 / #362023 | #F6EBD9 / #DEF0E7 / #F8E2E2 |
| `run-pill-bg` / `-border` / `-text` | #152621 / #1F523D / #3ECF8E | #E3F2EA / #B4E0CB / #167A4D |
| `success-text` / `danger-text` | #3ECF8E / #FF6166 | Mkrew Light's |
| `terminal-selection-bg` / `terminal-match-bg` | #27375E / #5D4621 | #D6E0FC / #F8DCAB |

Tints (chip and pill fills) are a color at ~14 % (dark) / ~12 % (light) alpha.

- Spacing scale 4 · 8 · 12 · 16 · 24 · 32 px. Card padding 12, gap between cards 8, main padding 16–24.
- Radius 5 (area chips, key hints), 6 (chips, segments, tree rows), 8 (buttons, inputs, rows),
  9 (segmented container), 10 (cards), 12 (dialogs, palette), 16 (the composer card, `radius::PANEL`), 999 (pills); 4 for old badges.
- Heights: controls 30, inputs 32, title bar 44 (it holds the tabs, ADR 0106, ADR 0141), the right panel tab row 44 with 28 px icon tabs (the shown one: `accent-bg` fill, `accent-text` icon), Git repo strip 42, Git section segmented control (META size) in a 47 px strip, Files tree rows 24, Git file rows 28 with a 16 px status chip, Jira rows 32 (px at 13 px body; ADR 0110).
- Cards (board, Jira and the session panel; ADR 0117): the `card` fill, `radius::CARD`, a 1 px `divider` ring at rest, `border` on hover and `accent` when selected. (The omp `card` node below is a different element and keeps `surface_raised`.)
- Tab (ADR 0141): a pill, `TAB_CHIP_HEIGHT` (26) high, radius 8 (`radius::MEDIUM`), a faint 1 px outline, 4 px between tabs, padding 14 (8 after the × of the active tab), gap 8, BODY text.
  The active tab has the `tab_active` fill, medium weight and a stronger outline; the others are transparent, at regular weight, with a hover fill.
  Its colors are `Theme.tab` (`TabColors`): fixed values in Mkrew and Tern themes, moved only as far as they need to read in the others (the "tab colors" rule of `theme::problems()`).
  The × is a 20 px button (radius 5, icon 11), the `+` a 28 px one (icon 14).
  The keyword is 10 px semibold in the terminal font; the status icon is 13 px.
  Tabs shrink to `TAB_MIN_WIDTH` (120, the active one 200 so its title still reads) before the tab area scrolls; at most they are 290 px wide, the active one 320.
  A group's label and the rename field are as high as a tab.
- Full sidebar (ADR 0152): colors in `Theme.side` (`SidebarColors`), sizes in `theme::side`.
  Mkrew Dark has fixed values on #141414; the other themes derive the same roles from their own ground and text.
  Headers are 34 px, rows 30 px with their icon under the avatar (34 px in), radius 7, 6 px between workspaces.
- Pane (ADR 0106, ADR 0108, ADR 0109): no header and no border.
  Panes fill the tab area edge to edge with square corners: no gap between them and none at the area's edge, so they touch the sidebar, the right panel and the title bar.
  Two panes meet at a 1 px `divider` line.
  The sidebar and the right panel have no line to the panes: both sit on `pane_gap`, the title bar's ground, so the step to `bg` sets them apart (ADR 0117, ADR 0149).
  The full sidebar of Mkrew Dark is the exception: its ground is #141414 (`Theme.side.bg`), almost the same as `bg` (ADR 0152).
  With the panel on the left, a 1 px line parts it from the sidebar.
  Every line on `pane_gap` (this one, the title bar's rules, the lines in the compact rail and the panel, a grip's hover) is `Theme::frame_line` (`layer[1]`), because `divider` is tuned for `bg` and vanishes there in light themes; the full sidebar's lines are in `Theme.side`.
  The panel's search fields have a `bg` fill, so their placeholder keeps 4.5:1.
  The panel's tab row has no line under it.
  A tab without panes sits on `bg`, like the Board.
  A stripe runs along the pane's full top edge: 2 px (`PANE_ACCENT_WIDTH`) for needs input and a pane color, 1 px (`BORDER_WIDTH`) for the focus.
  Its color, first match wins: `status-needs-input` while a session pane needs input, the pane's own color, `pane-focus-stripe` while the pane is focused and its tab has two or more panes, else no stripe.
  A lone pane has no stripe unless it needs input or has a color.
  A pane that is not focused, in a tab with two or more panes, is dimmed by 20 % (`unfocused_pane_dim`).
  File and diff panes use the same layout, stripe and dim as terminal panes.
  The floating media preview has the same 1 px focus stripe along the straight part of its top edge (its corners are round).
  The divider between two panes drags to resize them and shows a grip only on hover.
  A pane in a split tab has a drag handle at the centre of its top edge (ADR 0110): while the pointer is over the pane a `PANE_GRIP_BAR_WIDTH` × `PANE_GRIP_BAR_HEIGHT` (32 × 4) muted bar shows; over the handle it becomes a `PANE_GRIP_WIDTH` × `PANE_GRIP_HEIGHT` (40 × 20) `surface_raised` chip with a `grip-horizontal` icon (two rows of three dots), and dragging it moves the pane. Only the handle takes the mouse.
  Floating badges (`pane_badges`: `surface_raised` fill, 1 px `layer[1]` ring, pill radius, META text) sit in its top-right corner `space::S` from the edges, at most `PANE_BADGE_MAX_WIDTH` wide.
  The media preview (ADR 0122) uses `MEDIA_THUMB_SIZE` (240, the longest side of the hover card, which with `space::L` padding fits `TOOLTIP_MAX_WIDTH`), `MEDIA_THUMB_LOADING_HEIGHT` (180, the grey box while the card's image is read), `MEDIA_HOVER_DELAY` (400 ms before a hovered row is read), `MEDIA_CARD_DELAY` (500 ms before its card shows, the delay of a tooltip), `FLOATING_PANE_FRACTION` (0.8) and the checkerboard (`MEDIA_CHECKER`, 8 px squares, colors `media_checker_a` / `media_checker_b`: dark `#1E1E22` / `#2A2A30`, light `#FFFFFF` / `#EDEDEA`).
  The title bar uses `pane-gap` instead of `chrome`, like the sidebar and the right panel.
  The `+` row (§10) is a row of 32 px `Look::Icon` buttons: the `+` button, then the default agent's logo, `square-terminal`, `notebook-pen` and `chevron-down`, `space::XS` apart, growing in 150 ms ease-out (shown at once with reduce motion).
  The title bar's pane toggles are 32 px icon buttons (`toggle_icon_button`).
- One look per kind of control (ADR 0128): a row or check row you can click has `radius::CHIP`; a small label chip or count has `radius::TAG`;
  an icon button that stays on (Board, Docs, Chat, Reading width, Share, the panel, ignored files) is `toggle_icon_button` (`accent-bg` fill, `accent-text` icon); every check box is `check_box` (14 px, an l4 ring, an accent fill with a check);
  a failure of a view, dialog or request is an `error_note`, a field's own refusal is `danger-text` META text under it; error notes, banners, the composer's status and queue rows are marked with `circle-alert`, `triangle-alert` and `hourglass`, not text glyphs (sentences that start with `✕`, such as a pane that exited, stay text).
- Motion comes only from `shell/motion.rs` (ADR 0130; the voice pill, which follows sound, has its own): `enter` for a panel, a menu, the content of a view, right panel tab or Settings page; `arrive` for a row or card that was just added (`Arrivals`; never for a list that loads, scrolls or is filtered); `follow` for switches, segments and check boxes; `leave` for a hidden toast and the scrim of a closed dialog.
  Every animated element has an id that is unique among what is drawn.
- Edits show before the daemon answers (ADR 0129).
  At once, undone with an error toast when refused (`Shell::send_edit`): moving a card; renaming, pinning, coloring and reordering tabs and sessions; pinning, coloring and reordering workspaces, their run commands and defaults; resolving and reopening a comment; turning a schedule on or off.
  Staging and unstaging files moves them to their new group at once and queues the next ones; a commit waits until none is running.
  A sent prompt (composer, Chat, peek, card follow-up) leaves its field at once, shows "Sending…", and returns before what was typed since when the send fails; one send at a time.
  Commit, push, pull, checkout, discard, delete, archive, kill, database writes, file saves and the task dialog show the result only once the daemon confirms it.
- Shared controls (`shell/widgets.rs`): segmented control, primary / secondary / ghost / destructive
  buttons (`CONTROL_HEIGHT` 32), 32 px icon button, panel icon tab, underlined tab, search box, status pill, tinted chip, overline, key hint (18 px tall, `layer` fill and ring); the switch is 36 x 22 with a white knob; a segmented control is a `layer[0]` track whose selected segment is a lifted `surface_raised` chip with a ring.
  The terminal find bar is a glass panel (`radius::LARGE`, `layer[1]` ring, `shadow_pop`) with a `well` query field in the terminal font, a 72 px right-aligned match count (`danger_text` with no match) and a 24 px close button.
- UI font = Geist (OFL, bundled in `font/geist/` and registered at startup, ADR 0116) unless
  `[ui] font_family` is set. Sizes 11 overline, 12 meta, 13 body, 15 card
  title, 20 view title at the default `[ui] font_size = 13`; other sizes keep their ratio to body
  (ADR 0024). Weights 400/500/600. All-caps only for 11/600 overlines. UI line height 1.5 (`UI_LINE_HEIGHT`, set on every window root).
- Docs preview (ADR 0021, 0117, 0119): body 15 px, line height 1.65, headings 32/22/17/15/15/15 px with no rule (h2 `space::XXL` above, h3 `space::XL`, h4 `space::L`), code 13 px at 1.6, block gap 16, a centered column of at most 720 px (ADR 0083); paragraph and list text `text_muted` in dark themes and `text` in light, bold `text`, headings and bullets `accent`. A drawn Mermaid diagram shows "Expand" at
  its bottom-right on hover: a dialog of 90% of the window shows it as wide as fits, up to 2x
  its natural size (a tall one scrolls); Esc or Close closes it.
- Meeting pane (ADR 0132): the tokens above. The notes are a third column from `MEETING_WIDE_MIN` (900) pane width, `MEETING_NOTES_MIN_WIDTH` to `MEETING_NOTES_MAX_WIDTH` (300 to 440) wide, else a `Transcript | Notes` tab; a two-column transcript is at most `MEETING_TRANSCRIPT_WIDTH` (1120) wide and centered; the live header is one row from `MEETING_ONE_ROW_MIN` (860); below `MEETING_COMPACT_WIDTH` (480) Keywords and the list's New meeting are icons, and below `MEETING_SWITCH_WORD_MIN` (400) the translate switch has no word; search matches are marked with `terminal_match_bg`. The Keywords dialog is `KEYWORDS_DIALOG_WIDTH` by `KEYWORDS_DIALOG_HEIGHT` (640 by 600), the device menu `MEETING_MENU_WIDTH` (480). Waits: notes are saved `MEETING_NOTES_DELAY` (500 ms) after typing stops, a close waits `MEETING_CLOSE_WAIT` (2 s) for unsaved notes or keywords, a form renews its probe every `MEETING_PROBE_RENEW` (5 s), and an end without an answer is stuck after `MEETING_END_WAIT` (14 s). `MEETING_LIST_OVERDRAW` (2400 px) of rows is laid out beyond the view.
- E2E pane (ADR 0136): colors, spacing and radius from the tokens above; the case list is `E2E_LIST_WIDTH` wide, a pane under `E2E_NARROW_WIDTH` (640 px) shows the list or the case, a screenshot thumbnail is `E2E_SHOT_WIDTH` × `E2E_SHOT_HEIGHT`, program output scrolls at `E2E_MONO_MAX_HEIGHT`; status is always an icon, a color and the kit's word.
- Tools pane (ADR 0151): the tokens above. Input and output are side by side from `TOOLS_NARROW_WIDTH` (640) pane width, else one above the other; a result's labels are `TOOLS_LABEL_WIDTH` wide, the number fields of Generate `TOOLS_NUMBER_WIDTH`; a tool runs `TOOLS_RUN_DELAY` (150 ms) after the last key, and Copy says "Copied" for `TOOLS_COPIED`.
- Database pane (ADR 0123): colors, spacing and radius from the tokens above; a grid row is `DB_ROW_HEIGHT` (26 px), the row-number gutter `DB_GUTTER_WIDTH`, a cell pads `DB_CELL_PAD`, a column is `DB_COLUMN_MIN_CHARS` to `DB_COLUMN_MAX_CHARS` characters wide; the table picker is `DB_PICKER_WIDTH`, "Filter in any column" `DB_SEARCH_WIDTH`, "Go to row" `DB_GOTO_WIDTH`, the pane's password field `DB_PASSWORD_WIDTH`, the dialog's port field `DB_PORT_WIDTH`, the SQL editor at least `DB_EDITOR_MIN_HEIGHT` and the log strip at most `DB_LOG_MAX_HEIGHT` tall; a filter waits `DB_FILTER_DELAY` (200 ms) and the pane state saves after `DB_SAVE_DELAY` (1 s).
  Every grid cell, text and number, is drawn in the mono font at body size; cells are a selection surface with no hover color (mkrew-ui-design rule 11).
  The dark `syntax_keyword` is `0xB69CF8` (SQL keywords, and the Files editor).
- Terminal font defaults: JetBrains Mono → Cascadia Code → Cascadia Mono → Consolas (Windows),
  JetBrains Mono → SF Mono → Menlo
  (macOS), JetBrains Mono → DejaVu Sans Mono (Linux): the first installed one, 13 px;
  `[terminal] font_family` / `font_size` override them (a family that is not installed is
  ignored). Icons of
  Nerd Font prompts/TUIs (private-use code points) come from an installed Nerd Font "Mono"
  family (`theme::TERMINAL_GLYPH_FALLBACKS`), then the system fallback. ANSI palette
  harmonized with the theme.
- Terminal: `terminal-bg` fill, 16 px padding on every side, line height 1.75;
  bar cursor in the text color (hollow block when the pane is unfocused; a program's DECSCUSR
  shape wins); a pane has no border; the top stripe marks needs-input, a color and the focused split pane.
  Editor code rows have line height 1.5 (`code_line_height`); the editor gutter is `text_subtle` with the caret row's number `text`, the caret row has a `row_hover` band and the caret is `accent` (ADR 0117).
- Icons (ADR 0051): icon-only buttons, toggles, window controls, row actions and row chevrons
  draw Lucide SVG icons (`icon/lucide/`, `crates/mkrew-ui/src/icons.rs`) in a theme token color with stroke 1.5 (`ICON_STROKE`, ADR 0116),
  16 px in icon buttons, 14 px among text and 12 px for chevrons, tab and pin icons (`ICON_SIZE`, `ICON_SIZE_SMALL`, `TAB_ICON_SIZE`). The glyphs this
  spec names for those buttons map to Lucide: `+` plus, `▾ ▸ ‹ ›` chevrons, `⋯` ellipsis, `◷`
  history, `⌫` delete, `◐ ☀ ☾` sun-moon / sun / moon, `─ □ ❐ ✕` minus / square / copy / x, `⌕`
  search, `◫` columns-2, `◧ ◨` panel-left / panel-right, `⇤ ⇥` panel-left-close / -open,
  `↻ ■ ▶` rotate-cw / circle-stop / play, `✦` sparkles, Fetch `↓` arrow-down-to-line. A pane has no
  close button: Close pane is in the tab menu and the palette. Frequent toolbar, card and
  empty-state actions carry a 14 px icon before their text (Share, idle Run, Save, Find,
  Comment, Send to agent, Open in Zed, Push, …; the list is in ADR 0051); a `▾` after a label
  is a chevron-down icon. Dialog footers, Retry, thread actions, row actions and danger buttons
  stay text. Status icons (§11), marks in messages and the live Run label stay text.
- Phone access (ADR 0053): the palette command "Global: Phone access…" (ADR 0106 removed the title bar's `smartphone` icon button) opens the "Phone
  access" dialog (`DIALOG_WIDTH`, same frame as the other dialogs, Esc / Close). Rows, each
  with a glyph and text (§11): **Status** `○ Off` + Start, `● On` + Stop, `✕ Not running:
  <error>. Retrying…` + Stop; **Tailscale** `✓ Tailscale serve is set up`, `Tailscale doesn't
  publish Mkrew yet` + Set up (its error below), `Install and sign in to Tailscale first`; **Link**
  (only while On and the MagicDNS name is known): the QR code, the link as one line and Copy
  link, "Scan with the iPhone camera, then Share → Add to Home Screen." (`Starting…` until
  `mk web` has written `web_token`). The QR is always dark modules (`qr-dark`) on a light
  panel (`qr-light`) in both themes, `PHONE_QR_SIZE` px. The dialog re-reads `daemon.status`
  and Tailscale about once a second while open (off the UI thread). A failed Start / Stop shows in the dialog. The link carries the
  access token: it is never logged and never in a tooltip.
- Settings (Ctrl+,, palette "Global: Open settings", ADR 0073, ADR 0097, ADR 0117): a floating glass panel (`SETTINGS_DIALOG_WIDTH` 960 ×
  `SETTINGS_DIALOG_HEIGHT` 720, never larger than the window minus a margin). The left navigation (`SETTINGS_NAV_WIDTH` 232, a `well` fill, full height) starts with a
  search box (Ctrl+F focuses it) and lists the pages, each with its own icon in 30 px rows, under three sentence-case group titles: App (General, Appearance, Notifications, Voice, Features),
  Integrations (Jira, Phone, Machines) and Input (Keyboard, Prompts); the shown page is a tint plus a bar (`with_pick`). The right side is a scroll with a page head (the title in `VIEW_TITLE` and a one-sentence lead, `Tab::lead`) in a `SETTINGS_CONTENT_MAX_WIDTH` (740) column, a floating close button top right and a footer.
  With a query, the right side lists the matching settings of every page (a muted `Page › Group` breadcrumb, the label with the
  matched characters in accent and semibold, the help line and the real control); a setting matches when `palette::fuzzy` scores its label,
  help, TOML key or page name above zero; a label match always ranks above a help-only match, then by score; pages with no match are dimmed; shortcuts are not searched.
  Esc clears a non-empty query first and closes Settings on an empty one; no match shows "No setting matches “<query>”." with
  "Clear search (Esc)". Each page shows its settings in cards, one per group (`Setting::group`: an overline title and a card
  of rows with faint dividers; label and muted help on the left, the control on the right); the Keyboard page is one card of all its shortcut rows. Controls: switch (`toggle`), segmented
  choice, `dropdown_trigger` (fonts, themes) and text fields for Text and Number; Number and Text rows are
  written on Enter or when the row loses the keyboard, Esc drops the draft. Keyboard rows show a
  chip, an accent dot when changed and Reset; a click or Enter captures the next keystroke, Esc
  cancels. A refused value or duplicate keystroke shows under its row, never as a toast. A file that
  does not parse shows a banner with "Fix in Zed" and the settings controls do nothing (switches, segments and dropdowns are faded, with no hover and no pointer). The footer
  shows `v<version>`, the links `settings.toml` and `keymap.toml` (they open the files in Zed) and "Changes apply at once."; on the Prompts page the hint stays "Ctrl+N new · Ctrl+S saves · Esc closes".
- Palette (Ctrl+Shift+P, ADR 0097): a floating glass panel (`floating_panel`, `PALETTE_WIDTH` wide).
  The panel is anchored at `PALETTE_TOP_OFFSET` from the top, so it does not move when the list height changes.
  Top: the query field with a search icon, the scope's placeholder and an `esc` key cap (`search_box`).
  Below it: the scope tabs as pills (`Look::Chip`; the current one has a 1 px accent border and no fill, the others are muted and get the hover fill).
  The list is at most `PALETTE_LIST_HEIGHT` tall and scrolls.
  It has section overlines, `list_row` rows (the selected one has a `layer[0]` fill and a 2 px `PALETTE_SELECTED_BAR` accent bar inset 8 px top and bottom) and a muted "+N more ›" row; matched characters are accent and semibold, `detail` is muted after the title, `age` is right-aligned, shortcuts are `kbd` key caps.
  A scope that waits shows a muted "Loading…" and one that failed a muted error line with a `circle-alert` icon, in its own tab only.
  Footer (a foot band like a dialog's): "↑↓ navigate · ↵ run · Tab next scope" on the left and "esc close" on the right.
  The theme picker and the `@` file picker have no tabs; the theme picker keeps its muted "Dark" / "Light" text instead of key caps.
  The theme picker footer reads "↑↓ preview · ↵ save" and "esc restore".
  The `@` footer reads "↑↓ navigate · ↵ type its path" and "esc type @", under the title "Insert file · <workspace>".
- Settings → Machines (ADR 0089, this computer's window; a machine window shows only "Machines are managed in This computer's window."):
  one row per machine of `<config>/mkrew/machines.toml`: name, host (and the `mk` path), a status dot with its state in words (Connected, Connecting…, Reconnecting…, Not reachable: <reason>, Version differs: <message>, Window closed), **Open** (raises the window, or starts it), **Edit** and **Remove** (confirms, closes that window, deletes the line).
  **Connect to a computer…** (a bordered button; the filled primary one while the list is empty) and Edit open the dialog below.
  A `machines.toml` that does not parse shows its error with file and line instead of the rows (nothing is written), and is read again while the tab is open, so a fix by hand clears it.
  A line under the list: "The other computer needs Mkrew, an SSH server and this computer's SSH key."
  Palette: "Connect to a computer…" and "Machine: Open <name>".
  The tray (Windows) has one item per machine, `<name> - <state>` (Connected, Connecting…, Reconnecting…, Not reachable, Version differs, Window closed), that opens or raises its window.
  In a machine window every Settings page starts with "Retention, features and other daemon settings are <name>'s own; change them on <name>. Notifications from this window follow this computer's settings."
- Dialog "Connect to a computer" (ADR 0147; also "Edit <name>"): Host (focused), Name (follows Host without its `user@` until typed in) and, folded under Advanced, "mk path (optional)"; a refused value shows under its field.
  **Connect** checks the connection with the same `ssh … mk proxy` as the window ("Connecting…", fields locked, Cancel stays), then writes `machines.toml`, closes and opens the window.
  A failure keeps the dialog and its text and shows the reason and the hint; a missing `mk` opens Advanced; **Save anyway** then saves without a check, until a field changes.
  Cancel or Esc drops a running check: its late answer saves and opens nothing.
  Edit has **Save** for Connect and a read-only name (the window's files are stored under it).
  An edited window that runs is asked to quit and opens again with the new address if it is gone within 60 s; one this launcher did not start gets the toast "Close and reopen <name> to use the new address."
- Settings → Prompts (spec 2026-11-04, SPEC §20B.3): the prompt library `<config>/mkrew/prompts` without a file manager.
  The folder is read when the page opens and after every write; a prompt file that cannot be read shows its error in its own row.
  A machine window edits this computer's folder and says so in a line at the top.
  Left, `SETTINGS_PROMPTS_LIST_WIDTH` wide: a **New prompt** button (Ctrl+N) and one row per prompt, its `# Title` (else its name) and, when different, its name in `text-muted`; the open prompt has the raised fill and the one the keyboard is on the selected ring; ↑ / ↓ open the neighbour.
  An empty library shows "No prompts yet." and a filled **New prompt** button.
  Right: a Name field, the prompt text in a multi-line box (`SETTINGS_PROMPT_BODY_HEIGHT`, ADR 0075; the `# Title` line is part of the text), a hint naming `{file}`, `{selection}`, `{task}` and `{project}`, **Save** (Ctrl+S, or Ctrl+Enter in a field; disabled while nothing changed), **Delete** (asks first; disabled for a prompt not saved yet) and **Open folder** (in Zed).
  Tab walks the page list, the prompt list, Name, the text and the buttons; Enter in Name moves to the text.
  A refused name (empty, over 64 characters, a leading dot, one of `/ \ : * ? " < > |`, a control character, a trailing space or dot, a Windows reserved name such as `CON` or `aux.v2`, or another prompt's name in any case) shows its reason under the field; a failed write shows at the top of the page; neither closes the page.
  Renaming to another case of the same name is allowed.
  Switching prompt, New prompt and Esc ask "Save changes to …?" (Save, Don't save, Cancel) while the name or the text has unsaved changes; switching to another Settings page keeps the draft.
  Palette: "Global: Manage prompts…" (also in a machine window); the prompt picker's last row "Manage prompts…" opens the page too.
- Computer chip and reconnect banner (ADR 0089, ADR 0147) add no tokens; they reuse these.
  Chip: `well` fill, `text-muted` icon and name without an outline for this computer, `text` with an `accent` outline for another one, `radius::PILL`, `PILL_HEIGHT` (22), `ICON_SIZE_SMALL` (14), `META` text, `space::XS` between parts, `TITLE_CHIP_MAX_WIDTH` (160).
  Dot (`status_dot`, also on the Machines rows): `status-done` #57C78A / #23854F, `status-needs-input` #E4A452 / #8B570D, `status-exited` #EF7B6C / #C2412F, `text-muted` for a closed window.
  Banner: `warning-bg` #322B23 / #F4EDE2 fill, a `BORDER_WIDTH` bottom edge in `divider`, `space::M` x `space::S` padding, `META` text in `text` (the detail line in `text-muted`), **Try now** a primary button.
  Machine rows are cards (ADR 0128): `space::L` / `space::M` padding, `radius::LARGE`, the `surface` fill and a `layer[1]` ring; a broken file shows an `error_note`.
- Density: one "comfortable" density in v1 (a compact option is backlog).
- Focused pane: a 1 px stripe of `pane-focus-stripe` at its top edge when its tab has two or more panes (needs-input and a pane color win); unfocused panes dimmed ~5%.
- Focus ring (ADR 0085, amended by ADR 0117): a dialog control that has the keyboard shows a 1 px accent border, only while it was reached with the keyboard (`focus_visible`), in both themes; an accent-filled button shows a 1 px `focus-ring` (the text color) border instead, which reads on the fill. A text field, a search box, an open dropdown and the focused button of a confirm prompt add a 3 px ring of the accent at 18 % outside the border (`focus_ring`, an absolute child that never paints the interior).
  A click never shows it.
- Derived tokens (accent mixed into `bg`): `pane-focus-stripe` #49518D / #A4AAE7 (also the focus border of cards, comments and inputs);
  `terminal-selection-bg` #3A406B / #CFD2F0 (selected terminal text is drawn in `text`).
  Find matches (`status-needs-input` amber mixed into `bg`, text drawn in `text`):
  `terminal-match-bg` #3F3524 / #F6EBCF; `terminal-match-current-bg` #7A5A1F / #E9C46A.
- Workspace colors (red, orange, yellow, lime, green, teal, blue, purple, pink): dark #F87171
  #FB923C #FACC15 #A3E635 #4ADE80 #2DD4BF #60A5FA #C084FC #F472B6 / light #DC2626 #D9560B
  #A16207 #4D7C0F #15803D #0F766E #2563EB #9333EA #DB2777 (≥ 3:1 on every surface; neighbouring
  hues ≥ 12° apart).
- Update button (§20K): Lucide `circle-arrow-up` in `accent-text` in the title bar right before
  the Board icon while a newer release is known; dimmed (`opacity::DISABLED`) and not clickable
  while it downloads, with "Updating…" shown beside it.
- Pull requests (§20R): status colors also mark CI results, review results and account states, always with an icon and a text.
  In a row of a list the text of the CI mark is its tooltip.
  CI: passed `circle-check` `success_text`, failed `circle-alert` `danger_text`, running `loader-circle` `status_needs_input`, no checks nothing.
  Reviewer: approved `circle-check` `success_text`, changes requested `circle-alert` `danger_text`, waiting `clock` and commented `message-square` in `text_muted`.
  A resolved thread is `circle-check` `success_text`.
  The sidebar count of reviews that wait for the user is `git-pull-request` and a number in `accent_text`.
- In-app toasts (`crates/mkrew-ui/src/toast.rs` queue, `shell/toasts.rs` card, a `pop_surface` glass card; an error toast is ringed in `status_exited` at 40 %): bottom-right over
  the content, at most 3 (a fourth drops the oldest; the same message again restarts its toast),
  each hides after about 4 s (`TOAST_DURATION`, expired on the 500 ms status tick, so 4.0–4.5 s) or
  on its ✕; hovering a toast pauses its expiry and leaving restarts the full time. Clicking an error
  toast's text copies the full text and shows an info toast "Copied". Never blocking: no focus, no animation, only the card itself takes clicks. Two kinds,
  always icon + text: info (Lucide `info`, `accent-text`) and error (Lucide `circle-alert`,
  `status-exited`). Used for results of an action that has no place of its own (a failure after its
  dialog closed or its view moved, a failed settings write, a copy, and one-off workspace actions:
  open in Zed / File Explorer, add / remove / update a workspace, run / stop); a failure that has one (a
  dialog's error row, the commit box, a card notice) stays there; the tab strip's errors and notices are toasts (ADR 0106).
- Confirmations (`window.prompt`) are drawn in the window, never as the OS message box
  (`App::set_prompt_builder`, `shell/confirm_prompt.rs`): the modal shade, a `surface` card
  (`CONFIRM_DIALOG_WIDTH`, a `dialog_frame` with an icon tile: `CircleHelp`, or `TriangleAlert` in the danger tint for `PromptLevel::Critical`), the question as the head title,
  the detail in `text-muted`, buttons on the right with Cancel leftmost and the first
  answer rightmost (accent; the danger button for `PromptLevel::Critical`). Esc = Cancel,
  Enter/Space = the ringed button (default: the first answer), Tab/←/→ move the ring. A click
  on the shade does nothing. OS file/folder pickers stay native.
- Theme: System (follows the OS live), Light or Dark - `[ui] theme`, cycled by Ctrl+Shift+J and the palette
  (ADR 0027).
  Each slot shows a theme (ADR 0078, ADR 0101): `[ui] light_theme` (default Mkrew Light) and `[ui] dark_theme` (default Mkrew Dark).
  There are 24 built-in themes.
  Dark: Mkrew Dark, Tern Dark, One Dark, Dracula, Catppuccin Mocha, Tokyo Night, Gruvbox Dark, Nord, Solarized Dark, GitHub Dark, Rosé Pine, Kanagawa, Everforest Dark.
  Light: Mkrew Light, Tern Light, One Light, GitHub Light, Catppuccin Latte, Solarized Light, Gruvbox Light, Rosé Pine Dawn, Everforest Light, Ayu Light, Tokyo Night Day.
  Tern Dark / Tern Light (ADR 0117) are Mkrew's grounds and text with Tern's blue accent (`#5A8CFF` / `#2F63F0`), status and ANSI colors.
  A file `<config>/mkrew/themes/*.toml` adds one (`name`, `dark` and the fields of the built-in palette, all required; the folder is polled with `settings.toml`, so a saved file shows up within a second).
  A file whose name is a built-in's name, or an earlier file's name, is an error; the comparison ignores ASCII case.
  An invalid file shows its error on a card and never breaks the app; a file with poor contrast loads with a "Low contrast" badge.
  A name that is unknown, or whose file is gone, shows the slot's Mkrew theme.
  Settings → Appearance opens with the theme gallery above its cards: "Dark" and "Light" groups of cards (a small window in the theme's own colors, its name, badges), "New theme from current" and "Open themes folder" under them.
  Hovering a card for 120 ms, or focusing it with the keyboard (Tab reaches the gallery, arrows move between cards), shows the whole app in that theme; leaving the gallery, Esc or closing Settings restores; a click or Enter keeps the theme for its own slot.
  "Theme: Select theme…" (Ctrl+Alt+J) lists the same themes, previews while moving, Enter or a click on a row saves to the slot shown, Esc restores (an outside click does not close it).
  "Theme: New theme from current" and "Theme: Open themes folder" in the palette do what the two buttons under the cards do; the buttons are Tab stops with a focus ring and a tooltip.
  Settings → Appearance also has "Light mode theme" / "Dark mode theme" rows.
  In terminals the default fg/bg and ANSI 0–15 follow the theme;
  256-color 16–255 and 24-bit colors are drawn as the program
  sends them.

**Design check (every milestone with UI):** capture screenshots of new views in light and dark
into `docs/screenshots/` (if automatic capture is not possible, list them in `docs/HUMAN_CHECKS.md`)
and self-review: no hard-coded colors/spacing; hover/focus/disabled states exist; empty states
exist; body text contrast ≥ 4.5:1; status never conveyed by color alone; run action glyphs ≥ 3:1.

**Floating panels (glass), ADR 0097.**
The palette, Settings, every modal dialog and the confirm prompt share one frame, `widgets::floating_panel`.
It is a translucent fill (`glass`: `surface_raised` in dark themes and `surface` in light ones at alpha 0.96 / 0.97, raised until body text keeps 4.5:1 over a light or a dark page behind it, so a dark panel is always lighter than the page), a 1 px `glass_border` (`layer[1]`), a 1 px `glass_hi` line inside its top edge (`widgets::top_highlight`; this replaces the accent wash of ADR 0097), `shadow_modal` (dialogs, palette, Settings) or `shadow_pop` (menus, tooltips, peek, toasts, the find bar) and `radius::LARGE`.
Shadows: pop `0 18 50 -12` black 30 %; modal dark `0 28 72 -16` black 78 %, light `0 24 64 -18` black 32 % plus `0 2 6 -2` black 6 %; composer dark `0 12 30 -16` black 60 %, light `0 18 50 -14` black 28 %.
There is no real backdrop blur (gpui-pre 0.3.7 cannot blur behind one element).
The scrim behind a modal is black at 55 % (dark) or the page frame (`pane-gap`) at 50 % (light), a milky veil.
A panel fades in and rises 4 px over `motion::FAST` and disappears at once; with the OS "Animation effects" setting off (Windows) it appears at once.
No dialog builds its own panel frame: a question-and-answer dialog is `widgets::dialog_frame` on that panel (ADR 0117): a head with a 32 px icon tile (danger tint for a destructive one), the title, an optional one-line sub and a close button, a body column (`dialog_body`, gap 16, side padding 24) and a foot band (`dialog_foot`, a divider on top, buttons right-aligned, an optional `dialog_hint` on the left); the primary button is `primary_button` (at least 84 px, with a `kbd` of the key that presses it); an error is an `error_note` (`danger_bg` fill, danger ring, CircleAlert), never a `✕` row. `DIALOG_WIDTH` is 560 and floating panels are `radius::PANEL` (16).

**Pressable states, ADR 0097.**
Every element with a click or mouse-down handler gets its hover, press and disabled look from `shell/widgets.rs` and `mkrew_ui::pressable` (`Look`, `press_style`, `Pressable`).
It is either a widget (`button`, `secondary_button`, `quiet_button`, `danger_button`, `icon_button`, `segment`, `menu_item`, `row_action`, `list_row`, `toggle`, `dropdown_trigger`) or `.pressable(look, enabled, theme)` with `.on_press(enabled, handler)`.
Only `widgets.rs` and `pressable.rs` call `.hover(` and `.active(` or set `.cursor_pointer()` by hand.
`group_hover(..)`, which reveals hidden row actions, is allowed anywhere.
The looks are `Row` (list and menu rows), `Chip` (pills, tabs, small labelled controls), `Icon` (icon-only controls), `Text` (links) and `Raised` (a control on a raised surface or inside a row that is itself hovered: menu, toast, card, find bar, code block, a row action).
Board cards use `card_press`: the border lights on hover and the fill stays, so the chips inside a card keep a visible hover.
Hover fills are `theme.layer[0]` (translucent) and a press stacks `layer[1]` on it; a hover fill is never the picked fill (`accent_bg`).
An element that paints its own fill uses `.pressable_on(look, rest_fill, theme)`, which flattens the layers over that fill (gpui's hover style replaces `bg`, so the fill would vanish).
`quiet_button(id, label, theme)` has no hover argument.
A selected or active element that is still clickable keeps the pointer only (`pressable_unless(picked, look, theme)`).
A disabled element is faded (`opacity::DISABLED`), has the default cursor and no hover, no press and no click.
An element that is not clickable right now, but is not disabled, has no look at all.
Not buttons, so no hover: resize grips (they tint through `grip_hover`), terminal surfaces, drop zones and drag sources, the modal scrim, text fields (they keep their I-beam), editor and text-selection surfaces, window-drag areas, the pane title (it renames on double-click only and shows no pointer), links drawn by `InteractiveText`, and the context-menu mouse down of an element that is already pressable.
Focus rings stay with `DialogControl`.

**TSP style mapping, ADR 0107.**
Every color, space and font in an omp surface (§11) comes from `theme.rs`; omp's `t` palette message and its dark flag are ignored, and the UI tells omp its own theme.
The mapping is one table in `crates/mkrew-ui/src/tsp.rs` (`color`, `tone_color`, `span_style`, `icon`), unit tested.
The first style token of a span that has a color decides the color; an unknown token changes nothing.

| omp token (span `s`) | Drawn as |
| --- | --- |
| `accent`, `info`, `link`, `user` | `accent` |
| `muted`, `dim` | `text_muted` |
| `error` | `danger_text` |
| `warning`, `pending` | `status_needs_input` |
| `success` | `status_done` |
| `text`, `neutral` | `text` |
| `strong` | `weight::SEMIBOLD` |
| `em` | italic |
| `del` | strikethrough |
| `mark` | a highlighted background |
| `mono`, `code`, `path`, `icon` | the terminal font, with `TERMINAL_GLYPH_FALLBACKS` for private-use glyphs, upright |
| anything else (omp's own palette names, `statusLine...`) | `text`, no change |

A node's `tone` maps like this: `neutral` to `text`; `accent`, `info`, `user` to `accent`; `success` to `status_done`; `warning`, `pending` to `status_needs_input`; `error` to `danger_text`; `muted` to `text_muted`; an unknown tone to `text`.
A `gap` is `none` 0, `xs` `space::XS`, `sm` `space::S`, `md` `space::M`, `lg` `space::L`.
A `card` is `surface_raised` with `radius::MEDIUM`.
`spinner`, `elapsed`, `shimmer` and `rate` update on the 500 ms status tick; nothing loops (ADR 0086).
A `hidden` node and its subtree never keep the tick going, and the tick renders only the panes whose surface moves (ADR 0118).
The `rate` label shows one decimal below 10.0 tok/s (`3.3 tok/s`) and none from 10.0 up (`65 tok/s`).
A named `icon` node maps to a Lucide icon: `copy` Copy; `x` X; `eye` Eye; `model`, `wand` Sparkles; `chev` ChevronDown; `jobs`, `context.compaction` Layers; `job` Zap; `history` History; `link` Link; `open` ExternalLink; `rewind` Undo2; `check` Check; `lightbulb` Lightbulb; `loop` RotateCw; `back` ChevronLeft; `users`, `agents` Users; `agent` Bot; `bash` Terminal; `session` SquareTerminal; `time` Clock; `folder` Folder; `plus` Plus; `wrench` Settings; `x-circle` SquareX; `send` Send; `cache`, `input`, `output` (the token facts).
A name with no entry (`eye-off`, `pause`, `gauge`, `corner-down-right`, `list`, `message`, `activity`, ...) draws nothing and is logged once at `debug`.
A kind the UI does not know is drawn generically: the node's text-like props (`text`, `title`, `head`, `label`, `name`) as a muted line, then its children.

The omp question card (§11) draws by node `role`:

| Role | Drawn as |
| --- | --- |
| `omp.ask.questions` (`tabs`) | tab chips; the active one on `card`; an answered tab keeps its leading check |
| `omp.ask.question` | text in `weight::SEMIBOLD` |
| `omp.ask.option`, `omp.ask.other` | a radio circle, label in `weight::MEDIUM`, detail in `text_muted`; the circle is filled with `accent` when `tone` is `accent`; the picked row on `surface_raised` with a 2 px `accent` bar at its left |
| `omp.ask.check`, `omp.ask.other.check` | the same with a check box |
| the option `value` ("Recommended") | a `badge` at the right |
| `omp.ask.preview` | Markdown under the list |
| `omp.ask.notice` | a line; its `warning` span in `status_needs_input` |
| `omp.ask.answers` | the answers table |
| `omp.btn` | a pill button; `tone` `accent` is `accent` with `on_accent` text; the `kbd` child is not drawn, the node's `title` is the tooltip |
| `meter` with `style` `ring` | a small ring with its `label` |
| `omp.editor.ask.hidden` | one row: summary, Skip, Show |

The todo marks (`checklist`, §11) are: an `active` item an `accent` ring around a dot, its text in `accent`; `pending` a `text_muted` ring; `done` a `status_done` check with muted text; `dropped` muted text struck through; `blocked` text in `status_needs_input` followed by " (blocked)"; a phase with an active item the `active` mark, a phase with every item done or dropped a `status_done` filled circle, any other phase a `text_muted` ring; `done/count` in `text_muted`; the HUD popover is a `floating_panel`.

The omp dock (§11) draws by node `role`, from the Chat composer's tokens:

| Role | Drawn as |
| --- | --- |
| `omp.editor` | the composer card: `surface_raised`, `radius::PANEL`, glass border, `shadow_composer`; padding `space::M` top and right, `space::S` bottom, `space::L` left |
| `omp.composer.context` (`meter`, `style` `bar`) | the context meter: a 1 px (`CONTEXT_METER_HEIGHT`) line, `text_muted` fill, `status_needs_input` past `thresholds.warn`, `danger_text` past `bad`; `label` above the end of the fill and `total` at the right in `text_muted`; marks show while hovered |
| `omp.composer.line` | the editor line in `BODY`; placeholder upright `text_subtle`, no icon; `ghost` in `text_subtle` after the caret |
| `omp.composer.model` | the Chat model pill (1 px `border` ring, no fill, `text` at 500, chevron) |
| `omp.composer.effort`, `omp.composer.usage`, `omp.composer.rate`, `omp.composer.fact` | the effort glyph leads the model pill (label in its tooltip); usage, rate and facts are quiet mono chips in `text_subtle`, icons too (colors omp puts in spans stay; tone warning / error take `status_needs_input` / `danger_text`); an `accent` span takes the permission chip look |
| `omp.composer.send`, `omp.composer.stop` | the Send key chip (24 px high, `layer[0]` fill, `layer[1]` ring, return glyph to `text` on hover) and the Stop text button (`status_exited` at 8 / 22 / 14 % for fill, ring and hover, label `danger_text` SEMIBOLD) |
| `omp.working`, `omp.working.label`, `omp.working.stop` | the working row: dots, elapsed in mono `text_subtle`, divider, label in `text_muted`; `omp.working.stop` is the card's Stop when the bar has none |
| `omp.hud`, `omp.hud.seg` | one pill with a `border` ring and no fill, one padded cell per segment (icon, count in mono, tooltip), a `BORDER_WIDTH` divider in `border` between cells |
| `omp.hud.todo` | the todo HUD chip (§11) |

---

## §15 Non-functional requirements

| Area | Requirement |
| --- | --- |
| UI startup | first frame < 500 ms with the daemon running |
| Input latency | key press → glyph on screen < 16 ms (local), also beside busy panes and in an omp pane with a 2,000-row transcript (ADR 0114) |
| Idle CPU | UI + daemon < 1% of the machine with no output (GPUI's Windows vsync floor alone is 1–2% of one core) |
| Memory | UI < 150 MB, daemon < 50 MB with 6 sessions (agents excluded) |
| Security | IPC endpoint accessible by the current user only; the daemon has no network listener (`mk web` — started by the user, or by the daemon as a child while the user turned phone access on, ADR 0053 — listens on 127.0.0.1 by default and requires its token on every WebSocket, ADR 0052); with `[web] push = true` `mk web` also POSTs encrypted Web Push messages to the push service host (Apple, Google, Mozilla, Microsoft only) of each subscribed phone, ADR 0067; `hook.report` rejected unless the session id belongs to a live session; other computers reach it only through SSH and `mk proxy` (ADR 0089) |
| Privacy | Agent Review stores counts, times, turn numbers and file names of transcripts, never their text; an excerpt leaves the machine only when its project allows it and the user has seen the prompt (§20S) |
| Data | SQLite WAL; daily DB backup, keep 7 |
| Errors | panics logged with backtrace; UI shows an error instead of dying silently |
| History | per-session output log, rotated at 5 MB; the History dialog replays its newest 1 MiB, built off the UI thread (ADR 0088) |
| Throughput | 6 panes each receiving a continuous 50 MB output flood: UI keeps < 16 ms input latency, RAM stays flat (no unbounded growth), daemon CPU < 1 core |
| Git | status refresh on a 10,000-file repo < 150 ms on Windows |

---

## §16 Testing strategy & fake agent

- **Unit tests:** state machine, profile parsing, frame codec, task transitions, keymap parsing,
  comment re-anchoring, Markdown → render model.
- **Integration tests:** real daemon in a temp dir (`tempfile`), real socket/pipe, sessions running
  `mkrew-fakeagent`.
- **Snapshot tests (`insta`):** ANSI-stripped output, parse errors, terminal grid dumps (feed recorded
  bytes into `alacritty_terminal`, snapshot the resulting text grid).
- **No test may call a real agent or the network.**

**`mkrew-fakeagent`** — a scriptable fake agent. Reads a scenario (TOML/JSON) via
`--scenario <file|name>` or env `MKREW_FAKE_SCENARIO` (an existing file path wins, else a built-in
name: `ask` (default), `flood`, `omp` (spinner turns + quiet gaps, like Oh My Pi)), and can:
print colored output and spinners; ask "Do you want to proceed? (y/n)" and wait for input; call `mk hook fake <event>` like Claude Code would; write/edit
files; run `mk comment reply …`; exit with a given code. Ships `agents/fake.toml` and sample
scenarios in `crates/mkrew-fakeagent/scenarios/`, including a `flood` scenario that prints
high-volume colored output as fast as possible (used by the stress test, §15). Almost every acceptance criterion should be
checkable end-to-end with it.

`--tsp <fixture.jsonl>` with `--record <file>` (ADR 0107) makes it a TSP terminal peer: it sets the console to raw VT input, prints a TSP hello, records every byte it reads, waits up to 10 s for the daemon's reply, then replays the fixture's omp-to-terminal messages and prints `fake tsp done`; with no reply it prints `fake tsp: no reply` and keeps running.
`--hello-delay-ms <n>` prints a line and waits `n` ms before the hello.
The committed fixture is omp 18.13.2's own startup record (`docs/superpowers/specs/2026-11-23-omp-tsp/omp-18.13.2-startup.tsp.jsonl`).

**Automation commands** `mk send` and `mk wait` (§9) are used by e2e tests and by users' scripts.

---

## §17 Conventions & Windows notes

**Code**

- `cargo fmt`; `cargo clippy --workspace --all-targets -- -D warnings` must be clean.
- No `unwrap()/expect()` outside tests, except where provably infallible (with a comment).
- Libraries use `thiserror`; binaries use `anyhow` with context.
- Small commits that build; Conventional Commits (`feat(daemon): …`, `fix(ui): …`).
- Decisions that deviate from this spec: write `docs/decisions/NNNN-title.md` and update this spec in
  the same commit.

**Windows**

- PTY via ConPTY (`portable-pty`); support Windows 10 1809+ and Windows 11.
- ConPTY is sideloaded (ADR 0107): `conpty.dll` and `OpenConsole.exe` from the `Microsoft.Windows.Console.ConPTY` NuGet package 1.24.260710001 (MIT; nupkg SHA-256 `175640566a3b59c4b132070ee96c2c77e5ab7edd2e92732a5eb3610bbf63d90e`) sit next to `mkrew-daemon.exe`, and `portable-pty` loads that `conpty.dll`.
  Older system ConPTYs drop the APC sequences TSP needs; on Windows 11 24H2 (build 26100) the system ConPTY was observed passing TSP through (2026-11-24), but the sideload stays the supported path.
  `scripts/fetch-conpty.sh` (and `.ps1`) download the pinned package once into a cache, check the SHA-256 of the package and of both files, and copy them into `target/debug` and `target/release`; `scripts/verify.sh`, `scripts/verify.ps1` and `scripts/package-setup.ps1` call it, and `packaging/mkrew.iss` installs both files into `{app}\bin`.
  The first run needs the network to fill the cache (so a Windows verify needs one online run); later runs use the cache.
  The files apply to every PTY the daemon opens (shells, Claude, Codex), not only omp's.
  Without them the daemon runs on the system ConPTY, logs `conpty = "system"` once at start, and an omp pane falls back to the terminal grid 10 s after its first output (the wait is long because resumed and concurrent omp starts need over 2 s to send the hello; a hello that still comes within 60 s of the first output switches the pane to the native surface); with them it logs `conpty = "sideloaded"`.
- Agent commands are often `.cmd`/`.ps1` shims — honor `PATHEXT`.
- Named pipe restricted to the current user.
- Paths: `dunce::canonicalize` (no `\\?\` prefix); case-insensitive comparison on Windows.
- Daemon starts with no console window.
- CI: GitHub Actions on `windows-latest` and `ubuntu-latest` from M1.

---

## §18 Milestones & acceptance criteria

Thirteen milestones, strictly in order: M0–M8 = v1, M9–M11 and M13 = v2 (§20); M12 was dropped (ADR 0013) and its number is not reused. A milestone is done only when all criteria are checked and
`scripts/verify` is green on the current OS (CI covers the other). M0 is a risk spike and the only
**blocking human gate**: if GPUI fails, switch the UI to Tauri before investing further.

### M0 — Terminal-in-GPUI spike

Temporary binary `spike-term`: a GPUI window with one terminal running a shell via `portable-pty`
+ `alacritty_terminal`. Code is later moved into `mkrew-ui` or deleted.

- [ ] Runs `claude` (or `codex`) in the window; TUI renders with correct colors, no broken frames.
- [ ] Typing, arrows, Ctrl+C, multi-line paste work.
- [ ] Window resize redraws the TUI correctly.
- [ ] Works on native Windows.
- [ ] Automated: grid-dump snapshot test fed with recorded agent output.
- [ ] Measure on Windows and record in the ADR: idle RAM of the GPUI window with one terminal,
      key-to-glyph latency, and CPU while `spike-term` renders a high-volume output flood.
- [ ] Record findings + recommendation (GPUI vs Tauri) in `docs/decisions/0001-ui-framework.md`;
      add the visual checks to `docs/HUMAN_CHECKS.md`; set loop status to `WAITING_HUMAN`.

### M1 — Daemon & CLI, no UI

- [ ] `mk daemon start` runs detached; `status`/`stop` work; starting twice never yields two daemons.
- [ ] `mk project add/list` persist to SQLite.
- [ ] Sessions spawn from TOML profiles; `mk attach` is fully interactive; `Ctrl+]` detaches, agent keeps running.
- [ ] Re-attaching restores the screen instantly from the daemon snapshot.
- [ ] Binary output frames + backpressure (§7); PTY reader threads + headless emulator (§8).
- [ ] Broken profile TOML → clear error with file and line; daemon does not crash.
- [ ] `mkrew-fakeagent` + `agents/fake.toml` exist; `mk send` and `mk wait` work with it.
- [ ] E2E test: real daemon in a temp dir, fake agent, `mk send` an answer, `mk wait` until done.
- [ ] CI workflow for Windows + Linux.

### M2 — UI: workspaces & terminals

- [ ] UI spawns the daemon if needed.
- [ ] Workspace sidebar; add workspace via folder picker or by cloning a Git URL (ADR 0076).
- [ ] Many terminal tabs per workspace; split panes vertically/horizontally; agent or shell panes.
- [ ] Tabs and split layout persist across UI restarts and daemon restarts.
- [ ] Workspace/tab/pane/copy/paste/search shortcuts from §13 work; unbound keys reach the agent
      (verify Ctrl+C, Ctrl+R, Esc inside Claude Code).
- [ ] Close and reopen UI: sessions still alive and re-attached.
- [ ] "Open in Zed" works.
- [ ] Design tokens in `theme.rs`; design check from §14 done.
- [ ] UI idle with 3 workspaces, 6 sessions: < 150 MB RAM.
- [ ] Terminal rendering follows the §10 performance rules; stress test (fake agent `flood` in
      6 panes) meets §15 throughput.
- [ ] Default agent per workspace used for new agent panes.

### M3 — Agent state, inbox, notifications

After M3 Mkrew is usable day to day (it can replace a plain terminal multiplexer).

- [ ] `mk integration install claude` and `codex` work: backup, idempotent, uninstall.
- [ ] Claude Code asks for approval → within 2 s the session is needs_input, Inbox has an entry, OS notification fires.
- [ ] Clicking the OS notification brings the app up focused on that pane.
- [ ] Per-session status correct on tab icon and sidebar (§11); the tab tooltip gives the status in words.
- [ ] omp (screen detection) transitions correctly between working and idle.
- [ ] Unit tests for the state machine; e2e tests with the fake agent for every transition.

### M4 — Task board

- [ ] Create/edit/delete tasks; drag between columns; order persists.
- [ ] Run spawns the right agent (task's, else workspace default) in the right folder; prompt delivered per `prompt_mode`.
- [ ] Task status follows session state (§5 transitions): needs_input, running, review on finish.
- [ ] Task card opens its session's terminal.
- [ ] Follow-up input on running cards sends via `session.send`.
- [ ] `mk task add/list/run` share data with the UI.

### M5 — Resume, checkpoints, conflicts, history

- [ ] Stop and restart the daemon: running Claude/Codex tasks resume the right conversation.
- [ ] Before Run in a git repo: store HEAD in `task.checkpoint` (only the project folder's repository counts; child repositories of ADR 0029 get no checkpoint); "Undo task" shows the diff to be
      discarded and only runs `git restore`/`git clean` after explicit confirmation.
- [ ] Two sessions in one project edit the same file within 60 s → `conflict.detected`, UI warns on both cards.
- [ ] Watcher ignores `.git`, `node_modules`, `target` and respects `.gitignore`.
- [ ] Per-session output logs; history of finished sessions viewable after a daemon restart.
- [ ] Daily DB backups, keep 7.

### M6 — Markdown review

- [ ] Docs view lists files by `review_globs` + md files agents just changed; preview renders
      headings, lists, task lists, tables, code blocks correctly.
- [ ] Comment on a selection; threads with reply, resolve, reopen; persisted in SQLite.
- [ ] External edits (e.g. in Zed) refresh the preview and re-anchor comments; deleted passages → `outdated`.
- [ ] "Send to agent" types the prompt into the right session; queued while working.
- [ ] Agent runs `mk comment reply` → reply appears in the thread, comment becomes `addressed`.
- [ ] "View changes" diffs send-time snapshot vs current file.
- [ ] E2E with the fake agent: plan written, 2 comments sent, both edited and answered.

### M7 — Files & Git

- [ ] Files view: lazy tree, respects `.gitignore`, git markers; viewer/editor with syntax
      highlighting; large/binary files handled.
- [ ] The palette's Files scope fuzzy-finds files in a 10,000-file repo in < 100 ms.
- [ ] Git view header: branch, upstream, ahead/behind; Working changes grouped Staged/Unstaged/Untracked.
- [ ] Against base uses `merge-base` correctly; base auto-detects `origin/HEAD` → `main` → `master`
      and is configurable per workspace (UI and `mk project update --base`).
- [ ] Unified diff; stage/unstage per file and per hunk; discard always confirms.
- [ ] Commit from the UI; push current branch to upstream (never force); fetch.
- [ ] History of 50 commits with per-commit diffs.
- [ ] "View changes" on a task card shows the diff since the task checkpoint.
- [ ] Diff-line comments sent to an agent; agent fixes and replies via `mk comment reply`
      (e2e test with the fake agent).
- [ ] Integration tests run real `git` on temp repos (`tempfile`): status, diff, hunk staging,
      commit, merge-base.
- [ ] `GitBackend` trait; status refresh meets §15 on a generated 10,000-file repo.

### M8 — Polish & packaging

- [ ] Full command palette; keymap customization via `keymap.toml` with duplicate detection.
- [ ] Dev server per workspace: run `dev_command` in its own tab; optional auto-start after daemon start.
- [ ] Windows setup .exe (per-user, no admin), macOS app zip, Linux tar.gz.
- [ ] README: install, configure agents, uninstall.
- [ ] Non-functional checks from §15 measured and recorded in `docs/decisions/` or the README.

### M9 — Attention (§20.0, §20A)

- [ ] `settings.toml` (§20.0): defaults when missing, parse errors reported in `daemon.status`
      with the last good settings kept, re-read after the file changes; unit tests.
- [ ] `session.read` returns the last screen lines; the peek popover shows them for a sidebar row,
      and its quick reply answers a fake agent's "(y/n)" without leaving the view (e2e
      for the request + manual check for the popover).
- [ ] Turns start and end as §20A.3 defines; a fake agent that edits 2 files in one turn produces
      `session.turn` with both paths (+/− counts arrive in M11); the tab tooltip shows the summary.
- [ ] `notify.needs_input` / `notify.done` / `notify.sound` switches are respected (unit tests on
      the decision; manual check for the sound).
- [ ] Keep awake: inhibitor held while an agent works and released ≤ 5 s after the last one
      stops (fake inhibitor test); real backends per OS; manual check (`powercfg /requests`).
- [ ] Broadcast sends one text to every checked session; each result is shown.
- [ ] ~~Inbox rows show the last non-blank screen line~~ removed with the Inbox card (ADR 0036).

### M10 — Instructing (§20B)

- [ ] Composer: a multi-line send arrives as one bracketed paste; `@` inserts `file_ref`-formatted
      paths; drafts survive switching panes.
- [ ] Send queue: `session.send` returns `{send_id, queued}`, `session.queue` events, `session.unqueue`;
      e2e with the fake agent: a text queued while working and removed is never typed.
- [ ] Prompt library: samples seeded on first run, variables rendered (unit tests), insertable from
      the palette, the composer and the task dialog.
- [ ] Send selection from the Editor (also a Markdown preview selection), Docs, Git diff and a terminal opens the right session's composer, prefilled.
- [ ] Dropping files types their paths; pasting an image stores it via `attachment.save` and types
      the path; attachments of sessions ended > 7 days ago are deleted.
- [ ] "Run with…" on a Todo/Review card updates the task's agent and runs it.

### M11 — Reviewing per turn (§20C)

- [ ] A turn snapshot is taken at each turn start without changing HEAD, branches, the index or
      any file (real-git test asserts all four); the `hook.report` reply for a turn-start hook waits for it.
- [ ] `turn.list`, `turn.restore_preview`, `turn.restore`: preview lists changed/created/deleted
      files; restore only with `confirm` and a matching fingerprint; e2e with the fake agent over 2 turns.
- [ ] Snapshot on the generated 10,000-file repo < 300 ms on Windows (perf test like §15).
- [ ] Git view: "Changes since turn n" (`since` accepts a turn's tree) and the "Changed by" session filter.
- [ ] Follow in Zed: debouncer unit-tested; manual check with a real agent.

### M13 — Isolation & usage (§20E)

- [ ] Worktree task: Run creates the worktree and `mkrew/…` branch from HEAD, copies
      `.worktreeinclude` entries, runs the agent inside; the main folder's branch, HEAD, index and
      files are unchanged (real-git test). Resume after a daemon restart uses the worktree.
- [ ] The file tree, the Editor and the Git view work on a task worktree; Merge only when both sides are clean and aborts
      cleanly on conflict; Remove keeps an unmerged branch (real-git tests).
- [ ] Fan-out runs 2–5 agents in their own worktrees; Compare and Pick work; e2e with fake profiles.
- [ ] Usage: fixture transcripts in the current Claude and Codex formats give the expected
      input/output/context tokens, read incrementally; shown in the composer, on cards and sidebar.
- [ ] M9–M11 and M13 manual checks listed in HUMAN_CHECKS.

---

## §19 Risks, open questions, backlog

| Risk | Impact | Mitigation |
| --- | --- | --- |
| GPUI sparse docs, API churn, young Windows support | M0/M2 slow or blocked | M0 is a gate; on failure switch UI to Tauri + React + xterm.js, keep daemon/CLI/protocol |
| Home-made terminal rendering bugs (wide unicode, emoji, cursor, selection) | Agent TUIs render wrong | Test with real Claude Code/Codex/omp from M0; study how Zed uses `alacritty_terminal` |
| Claude Code / Codex hook formats change | State less precise | Screen detection fallback; `mk integration status` reports hook version |
| Wrong screen patterns | False needs_input/idle | Patterns live in TOML, fixable without rebuild |
| Daemon crash | All agents die | Logs + resume on restart; consider a separate PTY host process if crashes recur |

**Open questions (owner: user)**

- [x] Name: **Mkrew**, CLI `mk`.
- [x] GPUI straight away vs Tauri first — **GPUI** (M0 gate, ADR 0001).
- [x] Optional per-task worktree — yes, opt-in per task (§20E, M13).
- [ ] Comments on unchanged code files (diff-line comments exist since M7)?
- [ ] License if the repo goes public.

**Backlog after v2:** compact density; `gix` git backend; pull/rebase/branch switching and
conflict resolution in-app; issue → task (GitHub, GitLab); money
estimates from token usage.

---

## §20 v2: working with agents (M9–M11, M13)

Goal: make the daily loop with agents fast — notice who needs you, answer without switching
views, instruct precisely, review and undo per turn, and isolate parallel work when asked.
Inspired by herdr (peek), Zed's agent panel (queue, follow, per-turn checkpoints, keep awake) and
Orca (worktrees, fan-out, usage). §1 non-goals still hold: no editor, no LLM API calls, no cloud,
no native mobile app (a browser client exists, ADR 0052). Phone push (ADR 0067) is opt-in and
end-to-end encrypted.

Every v2 feature keeps §2: agent differences live in TOML profiles; the daemon owns state; it
works on native Windows; nothing touches the user's branch, index or files without a confirmed
action (ADR 0010).

### §20.0 Shared pieces

**Settings file** `<config>/mkrew/settings.toml` (`Paths::settings_file()`), read by the daemon
at start and re-read after it changes (the daemon watches its own config dir, debounced 300 ms).
Missing file = all defaults. A parse error keeps the last good settings and is reported in
`daemon.status` (`settings_error`) and by the palette like keymap errors. The UI reads it the
same way and re-reads it within 500 ms of a change (fonts apply live, ADR 0024). Palette
`Global: Open settings` (Ctrl+,) opens the Settings dialog (§14, ADR 0073), which writes this file one
key at a time; the UI applies a dialog change at once. Its "Edit settings.toml in Zed" creates the
commented file if missing and opens it in Zed. Unknown keys
are errors (same rule as profiles). Full shape with defaults:

```toml
[notify]
needs_input = true          # OS notification on needs_input
done = true                 # OS notification on done
schedules = true            # §8, ADR 0127; OS notification when a schedule starts or fails
pull_requests = true        # §20R; OS notification for a pull request that needs you
sound = true                # notification plays the OS default sound
flash_taskbar = true        # §20J; Windows: the taskbar button flashes, macOS: the Dock icon bounces, while a session needs input and the window is not focused

[awake]
keep_awake = true           # §20A.5

[composer]
file_ref = "@{path}"        # §20B.1; how a picked file is typed; "{path}" alone for agents without @

[zed]
follow_debounce_ms = 1500   # §20C.4

[notes]                     # §10, §12A; where New note saves its file (ADR 0108)
folder = ""                 # §10, §20.0; '' = the workspace root, relative = under the root, absolute = as is (not ~; no ..); one folder for every workspace (ADR 0108); the daemon reads it

[ui]
font_family = ""            # §14; "" = system UI font; other UI sizes keep their ratio to it
font_size = 13              # px, 8–32
theme = "system"            # §14; "system" | "light" | "dark"; Ctrl+Shift+J and Settings write it
light_theme = "Mkrew Light" # §14; a built-in theme name or the name of a file in themes/, shown in Light mode / a light OS
dark_theme = "Mkrew Dark"   # §14; the same for Dark mode / a dark OS
diff_mode = "unified"       # §12B; "unified" | "split"; the Git diff header toggle writes it
inspector_width = 300       # §10; px, the right panel's width (dragging its edge writes it; kept 240–560)
right_panel = "hidden"      # §10; "files" | "session" | "git" | "schedules" | "security" | "hidden"; the right panel's toggle and tabs write it
sidebar_width = 280         # §10; px, the workspace sidebar's width (dragging its edge writes it; kept 200–480)
close_to_tray = true        # §20J, §20L; Windows: ✕ of the last Space window hides every window to the tray icon; macOS: ✕ hides the app (false: ✕ quits the UI)
window_mode = "single"      # §10 Window modes; "single" (one window, sidebar) | "per_workspace" (a window per workspace, no sidebar)
open_workspace = "ask"      # §10 Window modes; per_workspace only: opening a workspace without a window "ask" | "new_window" | "replace"
panel_side = "right"        # §10; "right" | "left": the Files / Session / Git panel's side of the panes
run_button = false          # §10; true: the title bar shows the Run pill
board_all_workspaces = false # §10; the Board shows every workspace's tasks; its `This workspace | All workspaces` switch writes it
md_mode = "preview"         # §12A; preview | split | source: how the next .md file opens; switching a file's mode writes it
md_split = 50               # §12A; the source's share of the Markdown Split view, percent (kept 20-80); dragging the divider writes it
chat_default = false         # §11; agent panes without a saved mode open in Chat (Claude, Codex, omp); each pane's Terminal | Chat switch overrides it and is also written here as the last pick
# widget_bar, widgets_hidden: retired (ADR 0106). A file that still has them loads; they are ignored and never written.

[terminal]
font_family = ""            # §14; "" = first installed of the platform list; use a monospace family
font_size = 13              # px, 8–32; also the Editor and Git code views
option_as_meta = false      # macOS: true = Option sends Esc + the key (Meta); false = Option types the layout's characters (ADR 0099)

[voice]                     # §20G, ADR 0045
base_url = "https://api.groq.com/openai/v1"  # OpenAI-compatible; POST {base_url}/audio/transcriptions
model = "whisper-large-v3-turbo"
api_key_env = "GROQ_API_KEY"  # env var holding the key ("" = no key, local server); never the key itself
language = ""               # "" = detected per recording; "vi" | "en" forces one
prompt = "Mkrew, Claude Code, Codex, commit, branch, merge, refactor, test, bug. Sửa lỗi này rồi chạy test lại nhé."
max_seconds = 120           # 1–600; a recording stops by itself after this
[meeting]                   # §20O, ADR 0132: the New meeting form's last choices (the form writes them)
output_device = ""          # "" = the Windows default
input_device = ""           # "" = the Windows default
translate = true
record = false              # ADR 0133; save the audio
recording_folder = ""       # a full path; "" = <data>/recordings (set in Settings, not by the form)
hide_from_sharing = true    # ADR 0153; set in Settings, not by the form

[security]                  # §20Q, ADR 0137
osv_offline = false         # true: look packages up in OSV-Scanner's local database, not at osv.dev
rules_dir = ""              # a folder with more Opengrep rules
opengrep = ""               # your own programs, full paths; empty = the ones Mkrew downloads
osv_scanner = ""
gitleaks = ""
[features]                  # ADR 0046; optional modules, off by default
docs = false                # §12 Docs view, "Review in Docs"; applies live
turns = false               # §20C.1–2 turn snapshots + "Turns…"; read when a session starts
share = false               # ADR 0106; the pane's Share button (title bar toggle, Follow in Zed); applies live
[web]                       # ADR 0053; phone access
enabled = false             # the daemon runs `mk web` while true; the Phone access dialog writes it
push = false                # ADR 0067; mk web notifies phones that opted in (sends while `mk web` runs); the Phone access dialog writes it
[jira]                      # §20I, ADR 0066; "" site = off
site = ""                   # "acme.atlassian.net"
email = ""
api_token_env = "JIRA_API_TOKEN"  # env var holding the API token; never the token itself
mine = false                      # the Board's All | Mine filter (it writes this)
layout = "list"                   # the Board's List | Kanban switch (it writes this)
```

**Phone access** (ADR 0053). While `[web] enabled = true` the daemon supervises `mk web` as a
windowless child (`mk.exe` next to `mkrew-daemon.exe`, else on PATH; stderr's last line is the
`error`; a child that exits is started again after 1, 2, 4 … 60 s; `enabled = false` kills it).
`daemon.status.web` reports `{enabled, running, error?}`. The Phone access dialog (§14) writes the
key and shows the link; `mk web --new-token` still revokes old links.

**Phone notifications** (ADR 0067). While `[web] push = true`, `mk web` watches `session.state` on its
own daemon connection and, for each session entering `needs_input` or `done` (subject to
`[notify] needs_input` / `done` and one per session per 30 s), sends a Web Push message
(RFC 8291 `aes128gcm`, VAPID RFC 8292) to every phone that tapped the bell on the page. Title
`<session> · <workspace>`, body `needs you` / `done`; tapping it opens the page on that session.
No notification payload carries the access token; the manifest `start_url` does (the iOS Home
Screen app stores it). Subscriptions and the VAPID key live in `<config>/web_push.json`; a push
service answer 404 / 410 removes a subscription; `mk web --new-token` empties the list. Only Apple,
Google, Mozilla and Microsoft push hosts are accepted. The page needs HTTPS (`tailscale serve`), and
on iPhone iOS 16.4+ with the page added to the Home Screen.

**Turn.** One request→answer cycle of an agent session. A turn **starts** when the session
enters `working` from `starting`, `idle`, `done` or `needs_input` after user input; it **ends** at
the next `done`, `idle`, `needs_input` or `exited`. A `needs_input` → `working` resume (approval)
continues the same turn. Turns are numbered per session from 1. Pure model in
`mkrew_core::turn` (unit-tested on state sequences); the daemon's actor owns one per session.

**Profile keys added in v2** (all optional; unknown keys stay errors):

```toml
[usage]                        # §20E.3
format = "claude_jsonl"        # "claude_jsonl" | "codex_jsonl" | "omp_jsonl"; absent = no usage
context_window = 200000        # tokens, for the % shown
```

`tsp` (bool, §6, ADR 0107) is also an optional top-level profile key; absent means on for a profile whose `[usage] format` is `omp_jsonl`.

### §20A Attention (M9)

1. **Peek + quick reply.** Hovering a sidebar session row for 300 ms (full-width sidebar; the compact rail shows a tooltip instead, ADR 0040), or `Ctrl+Shift+Space`
   (first session that needs you; ↑/↓ cycles those sessions, Esc closes; the row is shown first: its workspace opens and the filter clears), opens a popover with the last 8 non-blank
   screen lines (monospace plain text, ADR 0012), the state and its age, and a one-line input. Enter sends
   the text with submit (`session.send`); for a `needs_input` session the popover also shows
   buttons `y` and `n` (Alt+Y / Alt+N) that send that letter with submit. Ctrl+O opens the session's pane and
   closes the popover. After a send, a popover with the keyboard moves on to the next session that needs
   you (it closes when there is none). Focus returns where it was. Data comes
   from the new request `session.read` (below), never from attaching.
2. **Sound.** OS notifications (§8) play the OS default sound when `notify.sound` (notify-rust
   `sound_name` on macOS, a hint on Linux; the toast's `<audio>` on Windows). `notify.needs_input` / `notify.done` switch each kind
   off. The 30 s per-session limit stays.
3. **Turn summary.** When a turn ends the daemon broadcasts `session.turn` with `n`, `started_at`,
   `ended_at` and `files` = paths attributed to the session during the turn (the hook-reported
   edits and file-watcher batches already attributed in M5, deduplicated, relative). From M11 each
   file also carries `added`/`removed` (numstat between the turn's start and end snapshots).
   The tab tooltip of a `done` session shows `Done · 3 files · 4m` (no files → `Done · 4m`;
   durations as everywhere else, ADR 0011). The summary text is UI-side; the event carries the data.
4. **Last line.** (Removed with the Inbox card, ADR 0036: no list shows it any more; the peek popover shows the last 8 lines.)
5. **Keep awake.** While at least one agent session (not shell) is `working` and
   `awake.keep_awake`, the daemon holds a sleep inhibitor; it releases it 5 s after the last one
   leaves `working`. Display sleep and screen lock stay allowed.
   A live meeting (§20O) holds the inhibitor too, whatever `awake.keep_awake` says, because sleep would end the recording. Windows:
   `SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED)` on a dedicated thread (the flag is
   per thread); macOS: child `caffeinate -i -w <daemon pid>`; Linux: child
   `systemd-inhibit --what=idle:sleep --why=Mkrew --mode=block sleep infinity` (missing tool → log
   once, continue). Behind a small `Inhibitor` trait so tests use a fake.
6. **Broadcast.** Palette command "Broadcast to agents…": a dialog lists the workspace's live agent
   sessions with checkboxes (all checked), a text input, Send = one `session.send` per checked
   session (submit). Each row shows sent / queued / failed. No daemon request.

**Protocol (M9):**

| Method / event | Params | Returns / data |
| --- | --- | --- |
| `session.read` | `session_id`, `lines` (1–200, default 20) | `lines[]` (plain text, last non-blank rows of the emulator screen, top to bottom), `state`, `state_changed_at` — works for live sessions only (`invalid_state` otherwise) |
| event `session.turn` | – | `session_id`, `n`, `started_at`, `ended_at`, `files[]` (`path`, `added?`, `removed?`) |

`daemon.status` gains `settings_error?`.

### §20B Instructing (M10)

1. **Prompt composer.** `Ctrl+Shift+Enter` on a focused agent pane opens a composer docked at the
   pane's bottom: a multi-line text box (Enter = newline, Ctrl+Enter = send, Esc = hide and keep
   the draft; these keys are local to the composer like dialog keys, so they never reach the
   terminal or Run task).
   Send = `session.send` with submit; multi-line text already goes as one bracketed paste (§7).
   Typing `@` or `/` at the start of a line or after whitespace opens a picker; in the middle of a word (`a@b.com`, `src/main.rs`) they type as they are.
   `@` opens the palette on its Files scope in insert mode (§13); the pick inserts `composer.file_ref` with `{path}` = the project-relative path, `/` separators, quoted with `"` if it contains spaces.
   `/` opens the agent's command picker (§20B.7).
   Drafts are kept per session in UI memory (lost on UI restart, which is fine).
   In a pane in Chat mode (§11) the composer is always shown: Enter sends, Shift+Enter is a new line, Esc moves the keys to the chat list instead of hiding it (ADR 0104).
   In Chat the composer is a floating card (ADR 0105, ADR 0116): a context meter on its top edge (the rail and fill are `text` at 9 % and 42 %, the percent above the end of the fill and the window at the right; the warning color from `WARNING_PERCENT`; hidden without a window). The card is `composer_fill` with a 1 px `layer[1]` ring, a `glass_hi` top line and `shadow_composer`, `space::L` above the pane bottom. It holds the field with the session title in quotes as its placeholder (`subtle`, upright, no icon), and a chip row: the model as a `layer[0]` pill (a click switches the pane to Terminal and types `/model` + Enter, so the agent's own picker opens), the permission chip with a lightning icon, the effort chip, the branch chip (only at the workspace root, `name *N` changed files), then the context tokens (`74K`, database icon), `102 tok/s`, the elapsed time and the local time the last turn ended (`09:44:27`, clock icons) in the terminal font, all quiet (OVERLINE `text_subtle`, icons `subtle`), or the status line while it shows, ✦, "Prompts…" and the Send key chip (24 px, `layer[0]` fill, `layer[1]` ring, return glyph that turns `text` on hover; dimmed while the draft is blank or busy) whose tooltip holds the key hint.
   A narrow pane drops chips from the right: the end time, stats, permission, effort, branch; the model chip and the send button stay.
   When the chat list is scrolled up, a quiet 28 px chevron button (no frame or shadow, a `layer[0]` hover) floats above the composer at the column's right edge and scrolls to the end; the omp transcript has the same button.
   While the pane has no keyboard and the draft, the queue and the error are empty, the card is a one-line pill with the placeholder; a click opens it.
   In the `/` picker `/model` shows the current model and `/compact` the context share.
   ✦ (shown while the composer has the keyboard and the draft is not blank) sends the draft to
   the session's own agent profile via `ai.generate` (`enhance_prompt`, §7). The agent may read
   the project folder for context. The rewrite replaces the draft, and the user still sends it.
   Typing waits until the answer arrives; picked prompts or files, selections and pastes made
   meanwhile are added after it. A failure keeps the draft and shows why.
   The task dialog's prompt (Board "New task", edit task) is edited the same way: `@` picks a file, `/` an agent command,
   "From prompt…" inserts a library prompt, and ✦ "Improve" rewrites it with the task's
   agent (the workspace default when none is picked), with the same waiting and failure rules;
   saving waits for the answer.
   Ctrl+V with an image saves it as a project attachment (§20B.5) and types its path, as in the composer.
   OS files dropped on the Prompt box type their absolute paths as on a pane (§20B.5).
   The Board follow-up input reuses the same multi-line text box.
2. **Send queue visible.** While a send waits (session working), the composer lists queued texts
   (first line each) with ✕ to remove. Daemon: each queued text gets a `send_id`; `session.send`
   returns `{send_id, queued: bool}`; `session.unqueue` removes a not-yet-written text (`not_found`
   once written); event `session.queue` carries the session's current queue after every change
   (an exiting session announces it empty). A floating badge in the pane shows an hourglass icon and `2 queued`.
3. **Prompt library.** Markdown files in `<config>/mkrew/prompts/*.md`; file stem = name; optional
   first line `# Title`. Variables: `{file}` (current file of the Editor/Git, project-relative),
   `{selection}` (picked lines, as quoted text), `{task}` (task title), `{project}` (name). An unknown
   or unavailable variable renders as empty and is listed in a muted note under the preview. Pure
   `mkrew_core::prompt::render(template, vars)`. Entry points: palette "Insert prompt…" (into the
   open composer, else opens one on the focused agent pane), a "Prompts" menu in the composer,
   and a "From prompt…" menu in the task dialog (one modal picker).
   Three samples are seeded on first run if the dir is missing: `review.md`, `explain.md`, `fix-tests.md`.
   Read and written by the UI directly (config, not state); a machine window uses this computer's folder.
   The picker's last row "Manage prompts…" and the palette's "Global: Manage prompts…" open Settings → Prompts (§14), where prompts are added, edited, renamed and deleted with `mkrew_core::prompt::{validate_name, create, save, rename, delete, read}`.
   A name is at most 64 characters and cannot be empty, start with a dot, contain `/ \ : * ? " < > |` or a control character, end in a space or a dot, or be a Windows reserved name (`CON`, `PRN`, `AUX`, `NUL`, `COM1`-`COM9`, `LPT1`-`LPT9`, also before a first dot); it is unique ignoring case, except that a prompt may be renamed to a new case of its own name.
   `save` writes a temp file in the folder and renames it over the target.
4. **Send selection to agent.** `Ctrl+Shift+L` in a file pane (a Markdown preview's selection as its blocks' source lines; else the editor's selected lines, else the caret's line), Docs (the comment selection), Git diff (picked new-side
   lines) and a terminal (selected text) opens a session picker (default: the task's session for
   Git task changes, else the workspace's most recently active agent session; same list as
   §12's send dialog), then that session's composer prefilled with
   `` `<path>:<a>-<b>` `` + a fenced block of the text (terminal: fenced block only). The user edits
   and sends.
5. **Drop files / paste images.** Dropping files from the OS onto an agent or shell pane (gpui
   `ExternalPaths`) types their absolute paths, each quoted with `"` if needed, separated by spaces,
   with no Enter. The whole pane accepts the drop (terminal, composer, and the drag handle at the top). While the pane's
   composer is shown, the paths go into its draft instead of the terminal. `Ctrl+V` /
   `Ctrl+Shift+V` with an image on the clipboard (gpui `ClipboardEntry::Image`; a BMP image is
   re-encoded as PNG) saves it through `attachment.save` and types the returned path the same
   way; copied files type their paths. Text clipboard behaves as before.
   **Drag from the file tree** (ADR 0108).
   Dragging a row of the file tree (§12A) onto an agent pane's composer inserts `composer.file_ref` with the path relative to the tree's folder (the project, or the task worktree); a folder inserts its path ending with `/`, then one space; no Enter.
   A composer that is not shown takes no drop.
   With `Ctrl` held (`Cmd` on macOS) at the drop, a file or folder row dropped anywhere on a session pane types the same text: into the composer while it is shown, else into the omp composer field, else into the terminal; a shell gets the bare path (ADR 0142).
   Without it, a row dropped on a terminal types nothing.
   The composer shows an accent ring while a row hovers it.
   A file row dropped on a pane (terminal, file or diff) opens the file there, at the edge under the pointer: the pane splits and the new file pane takes that side (§10 "Drops").
   A folder row is accepted only by a composer, or by a session pane with `Ctrl` held.
   **Drops on file and diff panes.**
   OS files dropped on a file or diff pane open each file that is inside the workspace root or the notes folder as a new tab.
   Folders and files outside both are skipped, and one error toast says "Only files inside the workspace or the notes folder open in Mkrew".
   A terminal pane keeps typing the dropped paths, as above.
   **Task dialog.** The Prompt box of the task dialog takes the same inputs (ADR 0095).
   A pasted image is saved with `attachment.save` and owner `project` (the dialog's project), because a new task has no id and no session yet.
   Dropped OS files type their absolute paths as on a pane, quoted and separated the same way.
   While a drag is over the box it shows the accent ring (accent border plus a faint tint).
   A machine window refuses OS files as on a pane.
   File tree rows cannot be dragged onto the box: the dialog's modal shade covers the tree, so no drag can start.
   `type_into_pane` keeps ignoring drops while a dialog is open: the box handles its own.
6. **Run with…** A task card's menu offers "Run with…" (pick a profile): updates the task's agent,
   then runs it. Only for Todo or Review cards without a live session.
7. **Slash picker.** Typing `/` at the start of a line or after whitespace in the composer or the task dialog's Prompt opens a picker that lists what typing `/` lists in the agent's own terminal, with the same names, descriptions and order (ADR 0094).
   The daemon builds the list on the machine that runs the agent (`slash.list`, §7): the CLI's built-in commands from a table pinned to a CLI version (`crates/mkrew-core/slash/<cli>.toml`), plus the skills, command files and plugin commands that CLI finds on disk by its documented rules.
   The CLI is never started.
   Which CLI an agent runs comes from the profile's `cli` (§6); a profile with no known CLI shows a note and a button that opens its file.
   The folder scanned is the session's project (its task worktree when the task has one) for a composer, the project folder for a new task, and the task's worktree (else the project folder) for an edited task.
   The agent is the session's profile in a composer, the dialog's Agent (else the workspace default) in the task dialog; with none, `/` types as it is.
   The last answer per (agent, project, worktree) is cached for the connection: reopening shows it at once and refreshes it.
   An empty filter lists the rows in the CLI's order; a filter ranks by fuzzy score on the name, ties in the CLI's order.
   Each row shows `/name`, its argument hint, a one-line description and a source chip (`built-in`, `project`, `user`, `managed`, `plugin: <name>`, `profile`).
   ↑ ↓ move, Enter or Tab types `/name ` into the box, Esc types `/` and what was typed after it.
   In omp the `skill:` row stands for its skills and expands when the filter starts with `skill:`; a group row types nothing.
   Not listed: MCP prompts (the footer says so for Claude), Codex skills (its `$` popup), omp extension and TypeScript commands (add them with `[[slash.add]]`), rows that depend on the user's plan or login (hide them with `[slash] hide`).
   Files that cannot be read are counted in the footer, with the list in a tooltip.

**Protocol (M10):**

| Method / event | Params | Returns / data |
| --- | --- | --- |
| `session.send` (changed) | as before | `send_id`, `queued` |
| `session.unqueue` | `session_id`, `send_id` | ok |
| event `session.queue` | – | `session_id`, `items[]` (`send_id`, `text`) |
| `attachment.save` | `owner` (`{"session": id}` or `{"project": id}`), `ext` (`png`/`jpg`/`gif`/`webp`), `data` (base64, ≤ 10 MiB) | `path`: `<data>/mkrew/attachments/<session_id>/<ulid>.<ext>`, or `<data>/mkrew/attachments/projects/<project_id>/<ulid>.<ext>` for a project; an unknown session or project is `not_found` |

Attachments of sessions that ended more than 7 days ago are deleted by the hourly backup check (§8).
A project attachment is deleted by the same check when it is more than 7 days old (counted from the ULID in its file name) and no task of that project has a prompt containing its file name unless that task has been done for more than 7 days.

### §20C Reviewing per turn (M11)

Snapshots and "Turns…" need `[features] turns = true` (§20.0, ADR 0046); off, turns are recorded
without trees, like outside git.

1. **Turn snapshots.** At each turn start (§20.0) in a git repo (the project folder's repository
   only; child repositories of ADR 0029 are not snapshotted), the daemon records a tree of the
   whole working state without touching the user's index, HEAD or branches: copy `.git/index` to
   a temp file, then with `GIT_INDEX_FILE=<temp>` run `git add -A` and `git write-tree`, delete the
   temp index. Untracked-but-ignored files are not included. The tree stays reachable through
   `refs/mkrew/turns/<session_id>/<n>` (`git update-ref`, a ref outside `refs/heads`, so no branch);
   refs of sessions ended > 7 days ago are deleted at startup. A turn's **end snapshot** is the next
   turn's start snapshot, or one taken when the turn ends with the session done/idle/exited.
   Snapshots run in `spawn_blocking`, one at a time per project (later requests wait). For a hook
   turn start (`UserPromptSubmit`) the `hook.report` reply is sent after the snapshot, so the agent
   has not edited yet; screen-detected starts are best effort (the snapshot may include the first
   edits — documented in ADR 0010).
2. **Restore to before turn n.** The tab menu's "Turns…" lists the session's turns (n, time,
   files, +/−). "Restore before turn n" opens a preview like task undo (§5, ADR 0005):
   files to restore/delete and the diff, then confirm. Restore = `git read-tree` into a temp index +
   `git checkout-index -f` of the paths under the project folder that differ from the start tree
   (ADR 0014), and deletes files created since the snapshot
   that the preview listed (still new). Refused while the session is `working`. The user's real
   index is untouched. `turn.restore` uses the same fingerprint check as `task.undo`.
3. **Diff per turn.** The Git view gains a mode chooser entry "Since turn…" (from the pane menu or
   the Turns dialog): base mode with `since` = the turn's start tree (git diffs between a tree and
   the working tree work like a commit). Header shows `Since turn 3 of claude #2`.
4. **Changed by.** The Git view's file list gains a filter "Changed by: All | <session>…" listing
   sessions that have `files_changed`/hook edits in this project in the last 24 h; it keeps only
   files attributed to that session (data: `session.files`, below). `session.files` is read once when the Git view is refreshed (shown, or after the user's own git action) or moves to a repository `git.repos` picked, when the filter's menu opens, on the first `session.edited` of a session it does not list yet, and with each `git.status` only while the menu is open or a session is picked; never for `git.changed` alone.
5. **Follow in Zed.** The tab menu's "Follow in Zed" (also a palette command, and the `Share` toggle in the title bar with `[features] share`). While on, each
   hook-reported edit by that session runs `zed <path>:<line?>` (line from the hook payload when
   present), debounced by `zed.follow_debounce_ms` (the last path wins). Off by default; resets on
   UI restart. UI-side; it reacts to the `session.edited` event.

**Protocol (M11):**

| Method / event | Params | Returns / data |
| --- | --- | --- |
| `turn.list` | `session_id` | `Turn[]`: `n`, `started_at`, `ended_at?`, `start_tree?` (absent outside git), `end_tree?`, `files[]` |
| `turn.restore_preview` | `session_id`, `n` | like `task.undo_preview` (checkpoint = `start_tree`) |
| `turn.restore` | `session_id`, `n`, `confirm: true`, `created[]`, `fingerprint` | ok — rules as `task.undo` |
| `session.files` | `project_id`, `since_ms` | `{session_id → paths[]}` |
| `git.status` / `git.diff` (changed) | `since` also accepts a tree id | as before |
| event `session.edited` | – | `session_id`, `path` (project-relative), `line?` — sent for every hook-reported edit |

Migration `0008_turns.sql`:

```sql
CREATE TABLE turn (
  session_id TEXT NOT NULL REFERENCES session(id),
  n          INTEGER NOT NULL,
  started_at INTEGER NOT NULL,
  ended_at   INTEGER,
  start_tree TEXT,            -- NULL outside a git repo
  end_tree   TEXT,
  files      TEXT NOT NULL DEFAULT '[]',  -- JSON [{path, added?, removed?}]
  PRIMARY KEY (session_id, n)
);
```

Turns are recorded from M9 in memory; M11 persists them (M9's `session.turn` does not need the table).

### §20D Leaving agents running — dropped

Removed with M12 (ADR 0013): webhook, rate-limit auto-continue, task chains, agent-driven CLI
(`mk session read/spawn --prompt`, `mk --skill`, task `created_by`). Not planned; section letters
and milestone numbers are not reused.

### §20E Isolation & usage (M13)

1. **Task worktrees (opt-in).** The task dialog gets "Run in a worktree" (default off; per task).
   On Run in a git repo: `git worktree add -b mkrew/<slug>-<short ulid> <data>/mkrew/worktrees/<project_id>/<task_id> HEAD`
   (slug = task title, ASCII lowercase, `-` separated, ≤ 30 chars). The user's checkout, branch,
   index and files stay untouched. Then every path in `<repo>/.worktreeinclude` (one literal
   relative path per line, `#` comments; must exist and be git-ignored, else skipped with a warning
   in the session's first output line) is copied into the worktree. An entry is also skipped when its
   destination, or a folder above or inside it in the worktree, is a symlink or junction. The session runs with `cwd` =
   the worktree (the project's subfolder of it when the project is a repo subfolder);
   `task.checkpoint` = HEAD as before. Resume uses the same folder. Outside a git repo the task
   runs in the project folder, saying so in the first output line (ADR 0010). Child repositories
   (ADR 0029) are not isolated: a task worktree holds the project folder's repository only, and
   the Git view's repo chooser is hidden while a worktree is shown.
   - The task card shows `⎇ mkrew/<branch>`. The file tree and the Git view gain a target chooser
     "Project | <task worktree>…" — all §12A/§12B features work on a worktree (the daemon resolves
     `project_id` + `worktree_task_id?` to a folder).
   - **Merge back** (card menu, Review/Done cards): allowed only when the worktree has no
     uncommitted changes and the main checkout has none either; the user must commit inside the
     worktree first (Git view on the worktree). Runs `git merge --no-ff --no-edit <branch>` in
     the main checkout after a confirmation that shows the commit list; on conflict runs
     `git merge --abort` and reports the conflicting files. Never on a detached HEAD.
   - **Remove worktree** (card menu, confirm): `git worktree remove` (refused with uncommitted
     changes — the dialog shows them, discard is a separate confirmed step), then
     `git branch -d` (never `-D`; an unmerged branch is kept and named in the result).
   - Deleting a task with a worktree requires removing the worktree first.
2. **Fan-out & compare.** Task menu "Run with several agents…" (pick 2–5 profiles): creates one
   child task per profile (`fanout_of` = the original, same title + ` · <agent>`, worktree on), runs
   them, and moves the original to Running as a group card showing its children's states. When all
   children are in Review, "Compare" opens a view: one column per child with files changed, +/−,
   run time, and a button to open its Git view. "Pick" on one child = Merge back that child
   (rules above) and offers to remove the others' worktrees; the original moves to Review.
3. **Usage.** For profiles with `[usage]`, the daemon finds the session's transcript file by
   `native_session_id` — `claude_jsonl`: `<CLAUDE_CONFIG_DIR or ~/.claude>/projects/*/<id>.jsonl`;
   `codex_jsonl`: `<CODEX_HOME or ~/.codex>/sessions/**/*<id>*.jsonl`; `omp_jsonl`:
   `<PI_CODING_AGENT_DIR or ~/.omp/agent>/sessions/**/*<id>*.jsonl` (the file, never the
   sub-agent folder next to it: omp totals leave out sub-agent tokens) — and reads only appended
   bytes on each turn end (no file watching, nothing while a turn runs). It sums the tokens of the
   session and takes the context size and the model name of the newest message (field names
   checked against the CURRENT formats when implementing; fixtures recorded from real files).
   The counts add up (ADR 0035): `input` = fresh input, cache excluded (Claude
   `input_tokens`; Codex `input_tokens` − `cached_input_tokens`); `cache_read` (Claude
   `cache_read_input_tokens`; Codex `cached_input_tokens`); `cache_write` (Claude
   `cache_creation_input_tokens`; Codex has none, 0); `output`. Total tokens = `input` +
   `cache_read` + `cache_write` + `output`. Context = Claude: `input_tokens` + both cache counts of
   the newest non-sidechain message; Codex: `last_token_usage.total_tokens`. `model` = Claude
   `message.model` of the newest non-sidechain, non-`<synthetic>` assistant line; Codex `model` of
   the newest `turn_context` line. Event `session.usage` (`input`, `output`, `cache_read`,
   `cache_write`, `context`, `context_window?`, `model?`, `transcript?` (the located transcript file's absolute path, sent again when it changes)); the composer shows `ctx 62%` (warning
   color ≥ 80 %), task cards show total tokens (the workspace row shows a session summary, ADR 0036). No money estimate.
   omp (per API call, summed): `message.usage` `input` (already fresh), `cacheRead`, `cacheWrite`,
   `output` of `type: "message"` assistant lines; context = `input` + `cacheRead` + `cacheWrite` of the
   newest call; `model` = `message.model` of the newest call (`model_change` lines are not
   trusted). A call with no tokens (aborted) changes neither. omp's file does not hold the
   context window: `context_window` in the profile is the only source.
   Unknown/changed format → no usage, one warning in the log.
4. **Agent limits (ADR 0102).** Limits belong to the account, so the daemon keeps the newest `AgentLimits` per agent in memory (`observed_at` wins, a tie goes to the later report) and announces each change as `agent.limits`; `limits.get` returns them.
   Codex: `UsageReader` reads `payload.rate_limits` of each `token_count` line (also while `info` is null): `primary` / `secondary` with `window_minutes` 300 are the 5-hour window and 10080 the weekly one, any other length is ignored, `used_percent` and `resets_at` are taken as written, `observed_at` is the line's timestamp; the `track` task passes them on at each turn end.
   Claude: `mk statusline` reads Claude Code's status line JSON from stdin (at most 1 MB), takes `rate_limits.five_hour` and `rate_limits.seven_day` (`used_percentage`, `resets_at` in Unix seconds) and sends `limits.report` within 300 ms; a failure is silent.
   It then runs the user's own status line, saved by `mk integration install claude` in `claude-statusline.json` next to `settings.json`, through the shell with the same stdin and a 5 s timeout, and prints its output; any failure prints nothing and exits 0.
   Install sets `statusLine` to the `mk` path followed by `statusline`, in a form both Git Bash and PowerShell parse (see ADR 0102); uninstall puts the saved line back or removes the key.
   `mk integration status claude` says "partly installed" when the hooks are in but the status line is not.
   omp and Copilot record no limits.

**Protocol (M13):** `task.create/update` accept `worktree: bool`; Task carries `worktree`,
`worktree_path?`, `branch?`, `fanout_of?`; new `task.merge` (`task_id`, `confirm: true`) →
`merged: bool`, `conflicts[]`; `task.remove_worktree` (`task_id`, `confirm: true`) → `branch_kept: bool`;
`task.fanout` (`task_id`, `agent_profiles[]`, `cols`/`rows` default 120×30 for the children's
terminals) → child Task[] (git repos only; if a child fails to start the call errors naming it,
the others keep running and the original moves to Running if any started; the original itself
can no longer be run); `fs.*` and `git.*` accept
`worktree_task_id?` (not `git.set_base`: the base is per project) and `git.changed` carries it;
event `session.usage`; request `session.usage` (`project_id`) → the newest usage of each session
of the project (kept as `session_event` kind `usage`, so totals survive reconnects and restarts).
Since protocol 33 `input` excludes the cache and `cache_read`, `cache_write` and `model?` are
new; an event stored before it reads back with both cache fields 0, no model and its old `input`
(cache included) until the session's next turn end.

Migration `0009_worktrees.sql`:

```sql
ALTER TABLE task ADD COLUMN worktree INTEGER NOT NULL DEFAULT 0;
ALTER TABLE task ADD COLUMN worktree_path TEXT;
ALTER TABLE task ADD COLUMN branch TEXT;
ALTER TABLE task ADD COLUMN fanout_of TEXT REFERENCES task(id);
```

### §20F Testing v2

- `mkrew-fakeagent` gains steps: `edit_files { paths = [...] }` (writes files and reports
  `PostToolUse` hooks), and honors `--prompt`/positional prompt as today.
- Real-git tests (temp repos) for snapshots, restore, worktree add/merge/remove, always asserting
  that HEAD, branch, index and untouched files are unchanged.
- No test calls the network or a real agent: keep-awake through the fake `Inhibitor`, usage
  through fixture transcripts.

### §20G Voice input (outside the milestones, ADR 0045)

Speak instead of typing, in Vietnamese or English (mixed and accented speech included).

1. **Start / stop.** `Voice input` (Ctrl+Shift+D, palette "Global: Voice input (start / stop)")
   records the default microphone, and the same key stops it. It works everywhere, also while a
   terminal, a text field or a dialog has the keyboard. A recording stops by itself after
   `[voice] max_seconds` (§20.0). While transcribing, the key does nothing.
2. **Recording pill.** While recording, a pill floats centered at the bottom of the window
   content. It fades and slides in over `theme::motion::SLOW`. It holds a steady dot, a
   seven-bar waveform, `m:ss`, and `Ctrl+Shift+D stops`. The waveform follows the microphone
   loudness, smoothed: quick up, slow down. A wave runs across the bars, and in silence they keep a
   low breath, so a live microphone never looks still. It is redrawn every
   `theme::VOICE_METER_TICK`. While transcribing, the pill shows the loading dots and
   `Transcribing`, and after that it disappears. It never takes a click or the keyboard.
   The field or terminal pane that has the keyboard gets an accent ring over its border. The ring
   breathes while recording and holds steady while transcribing. Under reduce motion, the ring
   and the wave stand still, and the bars still follow the loudness.
   The sidebar footer (the title bar while the sidebar is hidden, and the rail) shows only the
   steady dot or the loading dots. Errors and notes (`✕ Voice: …`) show there and stay until
   the next start.
3. **Speech to text.** One `POST {base_url}/audio/transcriptions` (OpenAI-compatible: Groq by
   default, OpenAI, or a local server) carries the recording as 16-bit mono WAV in multipart form
   data, with `model`, `response_format=json`, `temperature=0`, and `language` / `prompt` when set.
   The timeout is 60 s. The key is read from the environment variable that `api_key_env` names
   (never from `settings.toml`) and sent as `Authorization: Bearer`; an empty `api_key_env` sends
   no key. Recordings under 0.3 s, or with less than 0.15 s of sound above 1 % of full scale (RMS
   over 30 ms), are not sent ("too short", "heard nothing"), because Whisper invents text for
   silence, and the shortcut's own key click must not count as speech. API errors show the API's
   `error.message`.
4. **Where the text goes.** Whitespace collapses to single spaces, because a line break would be
   Enter and send the text to an agent. When the text arrives, it is typed into the text field
   that has the keyboard exactly like an IME commit (every field of §13 and the Editor). If
   a terminal pane has focus instead, it is pasted there like a paste (bracketed when the program
   asked for it, never followed by Enter). If neither has focus, it goes to the clipboard and the
   footer says so.
5. Nothing is recorded or sent unless the user starts a recording, and audio is never stored.

### §20H Ask AI (outside the milestones, ADR 0061)

Ask an agent any question that is not about a project, without opening a terminal.

1. **Open.** `Ask AI` (Ctrl+Shift+G, palette "Global: Ask AI…") opens a modal dialog, also
   without a workspace.
2. **Agent.** A chip per installed agent profile that can answer (`ask` or `oneshot`, §6);
   the active workspace's default agent is picked first, else the first one. None: a line
   says what to add to a profile.
3. **Web search.** Off / On chips, shown when the picked agent has `ask_web` (else a line names
   the key to add). The choice is kept in memory for the next question.
4. **Question.** A multi-line field: Enter = new line, Ctrl+Enter or "Ask" sends
   `ai.generate` `ask` (§7), Esc or Close closes. One question at a time: "Asking…" and
   `◌ Thinking…` while waiting; no history, each question stands alone.
5. **Answer.** Rendered as Markdown like the Docs preview (scrolls past
   `theme::ASK_ANSWER_HEIGHT`); "Copy answer" puts the Markdown on the clipboard. A failure
   shows `✕` and the reason. The question stays, so it can be edited and asked again.

### §20I Jira on the Board (outside the milestones, ADR 0066)

Pick a Jira ticket on the Board and start a task from it. Jira Cloud only (`*.atlassian.net`,
email + API token); the UI calls Jira's REST API v3 itself, the daemon never does (§1: with
speech to text, this is the second user-configured use of the network, and only when
`[jira] site` is set).

1. **Switch.** With `[jira] site` set (§20.0), a `Tasks | Jira` switch heads the Board; an empty
   `site` shows no switch (a hand edit of `settings.toml` applies within about a second). The
   choice and the loaded issues are kept per workspace in memory until the app restarts (Refresh
   reloads); the first switch to Jira in a workspace loads once.
2. **Keys.** The workspace's Jira project keys are `project.jira_keys` (§5, §7). Without keys,
   the Jira side shows "Link this workspace to Jira projects", a field (`PROJ, BILL`, focused)
   and Save; Enter also saves, Esc clears the text. A daemon error shows under the field as
   `✕ <message>` (e.g. a key that is not letters, digits and `_`). Save sends `project.update`
   `jira_keys` (the daemon trims and upper-cases, so `proj` becomes `PROJ`) and then loads the
   issues. With keys the header reads `PROJ, BILL · Edit · All | Mine · List | Kanban · Refresh`: Edit shows the
   same field pre-filled (Esc on an empty field leaves it), `All | Mine` picks every open issue
   or only the user's and searches again; the choice is `[jira] mine` (default `false` = `All`),
   one for every workspace, saved at once and kept across restarts (other workspaces' lists are
   dropped and load again on Refresh or the next switch to Jira). `List | Kanban` picks the
   layout below; the choice is `[jira] layout` (default `list`), one for every workspace, saved
   at once, and keeps the loaded issues (ADR 0077). Refresh searches again.
3. **List.** One search, `POST /rest/api/3/search/jql`, fields `summary,status,issuetype,parent`,
   `maxResults` 50 per page; while an answer has `nextPageToken` and not `isLast: true`, the next
   page is asked with that token, up to 10 pages (the first 500 issues; an empty page also
   stops; no polling). The list shows once every page arrived. JQL `project in (PROJ, BILL) AND
   statusCategory != Done ORDER BY updated DESC`; `Mine` adds `AND assignee = currentUser()`
   before `statusCategory`. While it runs:
   "Loading Jira issues…" with loading dots. A row (32 px, a selected one with the accent tint and bar): issue type, key, summary (one line, cut with
   `…`), status and, when a task is linked, that task's column (`Todo`, `Running`, `Review`,
   `Done`) as a chip. Nothing found: "No open issues in PROJ, BILL" (`Mine`: "No open issues
   assigned to you in PROJ, BILL"). The "Filter issues" field keeps the issues whose key or
   summary contains its text (ignoring case); none left: `No issues match "<text>"`.
   - **List layout:** a tree, depth first: each issue under its parent (epic > task >
     sub-task), indented one step per level. Roots come in the order their first issue appears
     in the search, children in search order. A parent outside the results (done, or not the
     user's) shows as a header row from the `parent` field: type, key and summary in muted text,
     no status; a click opens it like any row. A row with children has a chevron that folds
     them (kept per workspace in memory until the app restarts). With a filter, a row shows when
     it or a row under it matches, and folded rows open.
   - **Kanban layout:** one column per status: `In Progress` first, `To Do` second, other
     statuses after in first-seen order; each column heads with its status icon, name and
     count and scrolls on its own; the board scrolls sideways below the column width. A card:
     summary (two lines at most), type icon, key, area chip, the linked task's chip and, when
     the issue has a parent, the parent's key and summary. Read only: cards do not drag.
4. **Open.** A task belongs to issue `PROJ-123` when it is in the workspace and its title starts
   with `PROJ-123 ` (the key and one space; `PROJ-12` does not match `PROJ-123 x`; no column,
   ADR 0066). Click a row with a linked task: the Board switches to `Tasks` and the task's edit
   dialog opens; no second task is made. Click a row without one: the row shows loading dots
   while `GET /rest/api/3/issue/PROJ-123?fields=summary,description` runs, then the New task
   dialog opens with title `PROJ-123 <summary>`, the workspace's default agent, "Run in a
   worktree" off (the dialog's own choice), and the prompt
   `PROJ-123: <summary>\nhttps://<site>/browse/PROJ-123`, then `\n\n<description>` when there is
   one. Save creates a Todo task as usual; the row then shows `Todo`. A reply that arrives
   after another dialog opened, or after the workspace changed, is dropped (click the row
   again); a click on another row meanwhile replaces the first.
5. **Text.** The description arrives as Atlassian Document Format and becomes plain text:
   `text` → its text; `hardBreak` → a line break; `paragraph` and `heading` → the text followed
   by a blank line; `bulletList` / `orderedList` items → `- ` / `1. ` lines (nested lists
   indented); `codeBlock` → a ``` fenced block; `mention` → its `attrs.text`; `inlineCard` and
   `blockCard` → `attrs.url`; any other node → its children; a node without `content` → nothing;
   a `null` description → nothing.
6. **Errors.** The Jira side shows `Cannot load Jira issues.`, the reason and a Retry button;
   a failed issue fetch shows `✕ <reason>` under its row. Nothing is retried automatically.

   | Cause | Message |
   |---|---|
   | `email` empty | `Set [jira] email in settings.toml` |
   | Token variable unset or blank | `Set the environment variable <NAME> to your Jira API token` |
   | 401 / 403 | `Jira rejected the login: check [jira] email and the API token` |
   | 400 | Jira's `errorMessages`, joined (e.g. an unknown project key) |
   | 404 on an issue | `PROJ-123 no longer exists or you cannot see it` |
   | Other status | `Jira answered <status>: <first 200 chars of the answer>` |
   | Network / timeout (20 s) | `Cannot reach https://<site>: <error>` |
7. **Token.** Basic auth `email:token`; the token is read, on every call, from the environment
   variable `[jira] api_token_env` names (default `JIRA_API_TOKEN`), never from `settings.toml`,
   and never appears in a message or a log. `site` may be a bare host or a URL; every request
   goes over `https://`, whatever scheme `site` had, except to `127.0.0.1` / `localhost`
   (tests).

### §20J Tray, taskbar badge and mark unread (outside the milestones, ADR 0064)

Notice who needs you with the window minimized, hidden or behind others. "Needs you" is the
sidebar chip's count (§10, ADR 0036): needs input, plus finished and not yet viewed.

1. **Taskbar badge (Windows).** Every Space window's taskbar button shows an overlay icon with that
   count (`ITaskbarList3::SetOverlayIcon`; amber, `9+` from 10; description "3 need you");
   cleared at 0. macOS: the Dock icon's badge shows the same count (`99+` from 100, §20L). Linux: nothing.
2. **Flash (Windows).** When a session enters `needs_input` while the window is not focused, the
   taskbar button flashes until the window is focused (`FlashWindowEx`); it stops on focus and when
   nothing needs you any more. `[notify] flash_taskbar = false` turns it off (applies live). macOS:
   the Dock icon bounces once (§20L); Linux: nothing.
3. **Tray icon (Windows).** Owned by the UI process, shown while it runs. Icon: always Mkrew's own, plain while
   nothing works or waits, with a dot at its bottom right in the working color while an agent works and in the needs-input
   color while something needs you (ADR 0144); tooltip `Mkrew · 2 need you · 1 working`. Right-click menu: up to
   8 sessions that need you (asking for input first, then newest first), `agent · workspace — state, age` (a click shows the window
   and opens that pane); a greyed `● N working`; `Open Mkrew`; `Quit UI (agents keep running)`; `Restart Mkrew`; `Quit Mkrew` (item 8). A
   left click opens the window.
4. **Close to tray (Windows; macOS in §20L).** `[ui] close_to_tray = true` (default): ✕ and Alt+F4 hide the window
   instead of closing it (no pane is attached while hidden, §10). The tray menu, an OS notification click and
   starting Mkrew again (same exe, same daemon socket) show it. `false`, or no tray icon: ✕ quits the UI as before
   (unsaved Editor changes ask first). `Quit UI` shows the window if unsaved Editor changes need an
   answer, then ends the UI; the daemon and every agent keep running (§2.2).
5. **Mark unread.** Pane menu (right-click a sidebar session row, or Shift+F10 with a terminal focused; a pane has no header to right-click) **Mark
   unread** and palette "Agent: Mark unread" (no key) put a finished agent session (done, or idle
   after work) back into Needs you — chip, row tint, Inbox, badge, tray — until its pane is focused
   again in the active window or its state changes. Greyed for a session that already needs you,
   works, or is a terminal. Saved with "viewed" (below).
6. **Cost.** Counts come from the sessions the UI already holds; the badge, the icon and the menu
   are updated only when the count (or the listed set) changes, never per frame.
7. **Viewed is kept.** Which finishes were seen, which idle agents went quiet after work and which
   sessions were marked unread survive a UI restart in `<data_dir>/ui_viewed.json`, written only
   when it changes and pruned to the listed sessions. A missing or corrupt file is an empty state;
   the daemon never reads it.
8. **Quit Mkrew and Restart Mkrew (ADR 0134).**
   In the tray menu, the palette ("Global: Quit Mkrew", "Global: Restart Mkrew", no key) and the macOS menu (§20L); not in a machine window.
   Unlike `Quit UI`, they stop the daemon and every session.
   Unsaved work is asked about first; then, if sessions run, one confirmation says how many agents and terminals stop; then a live meeting asks "End meeting" or Cancel.
   Cancel at any question stops nothing more.
   The last saves are sent (at most 2 s), the daemon stops (§8), then the UI ends; Restart starts the same exe again once the old process is gone.
   Agents resume as after any daemon stop (§8); shells and run commands without autostart do not.
   If the daemon does not stop, Mkrew stays open and a toast says why.
   Other computers' daemons (ADR 0089) are not stopped.

### §20K In-app update (outside the milestones, ADR 0071)

A tag push publishes a release; a running Mkrew offers it and installs it in place.

1. **Release.** `v*` tag whose number equals the root `Cargo.toml` `version` (the workflow
   refuses others). The Release workflow publishes (no draft) `mkrew-<v>-x64-setup.exe`,
   `mkrew-<v>-macos-arm64.zip` (`Mkrew.app`, Developer ID signed and notarized when the repository
   has the Apple secrets, else ad-hoc signed; §20L) and the Linux tar.gz.
   Windows and Linux are required.
   If the macOS job fails (GitHub may have no runner to give), the release goes out without the zip, and re-running the failed jobs adds it.
2. **Check.** The UI asks `https://api.github.com/repos/tungmk97/mkrew/releases/latest` at window
   open and every 6 h (10 s timeout, background executor), and on palette "Global: Check for
   updates" (no key). Only a plain `a.b.c` tag strictly greater than the running version counts.
   404, network or parse errors show nothing (one log line); the palette check answers with a
   toast ("… is up to date", "… is available", or the error). A newer version shows the update
   button (§14) and one info toast "Mkrew <v> is available".
3. **Install kind.** Windows: `<exe dir>/../unins000.exe` exists → Inno setup, per-user when the
   exe is under `%LOCALAPPDATA%`. macOS: the exe is `<X>.app/Contents/MacOS/mkrew` → app bundle;
   a Gatekeeper-translocated copy (read-only, under `AppTranslocation/`) maps to the real bundle
   it mounts (`statfs` `f_mntfromname`), so a quarantined app opened from Downloads updates too.
   Anything else (dev build, MSI install, Linux, Intel Mac, no matching asset): the button opens
   the release page.
4. **Apply.** Unsaved Editor changes are asked about first. A confirmation (`window.prompt`):
   "Update to Mkrew <v>?", detail "Mkrew closes, installs and reopens. Agent panes resume their
   conversation." + "N agents are working; their current turn stops." when any is + "Shells and
   run commands without autostart do not come back."; Update / What's new (opens the release page,
   then asks again) / Cancel. The asset is downloaded to
   `<temp>/mkrew-update/` (its name must be a plain file name, its length the release's `size`).
   Windows: the setup runs detached with `/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /LAUNCH=1` +
   `/CURRENTUSER` or `/ALLUSERS` (UAC only then), the UI quits; setup stops the daemon, installs
   and reopens Mkrew as the logged-in user (`runasoriginaluser`). Setup force-closes whatever still
   runs from the install folder (`CloseApplications=force`) and always writes
   `%TEMP%\Setup Log <date> #<n>.txt`; when it fails after stopping the daemon, it reopens the
   installed Mkrew and shows a message with the log's path. macOS: `ditto` unpacks beside
   the bundle, the bundle's `mk daemon stop`, the bundle is renamed `.old` (put back on failure),
   the new one moved in, its `mkrew` started directly (keeps the environment, so `PATH`), the UI
   quits; `.old` and the unpack folder are removed at the next start. Editor edits made while it
   downloaded are asked about before the installer runs. A failure
   before the quit shows an error toast and keeps the app running.
5. **What survives.** The new UI starts a new daemon, which resumes agent panes and tasks (§8).
   No checksum or signature beyond HTTPS.

### §20L macOS app integration (outside the milestones, ADR 0100)

What a Mac user expects of an app around its windows and the Dock.
macOS only unless a line says "every OS".

1. **Menu bar.**
   `Mkrew`: About Mkrew (the standard panel, from the bundle's Info.plist), Settings…, Check for Updates… (not in a machine window), Services, Hide Mkrew, Hide Others, Show All, Quit UI (Agents Keep Running), Restart Mkrew, Quit Mkrew (a machine window has only Quit Mkrew, which closes that window).
   `Edit`: Copy, Paste.
   `View`: Enter Full Screen.
   `Window`: Minimize, Zoom.
   Settings, Copy, Paste and Enter Full Screen are the keymap's own commands (`open_settings`, `copy`, `paste`, `toggle_full_screen`), so the menu shows the user's keys.
   Quit (Cmd+Q), Hide (Cmd+H), Hide Others (Option+Cmd+H) and Minimize (Cmd+M) are menu-only keys; a key bound in `keymap.toml` wins.
   Copy and Paste act in terminals only: the Files editor and text fields take key events, not menu actions (their keys work).
2. **Quit.**
   Restart Mkrew and Quit Mkrew stop the daemon too (§20J item 8).
   Cmd+Q and Quit UI run "Quit UI" (§20J): unsaved Files changes and prompt drafts are asked first, the machine windows are asked to quit, the daemon and the agents keep running.
   Dock → Quit and log-out end Mkrew without a question (gpui cannot veto them): the window places are saved, the machine windows are asked to quit, unsaved Files changes are lost.
3. **Close.**
   While `[ui] close_to_tray` is on (default), the red button hides the app like Cmd+H; a click on the Dock icon, or Cmd+Tab, shows it again with its state (panes, unsaved Files changes, detached windows).
   The Dock badge and bounce keep working while hidden.
   `false`, or a machine window: the red button asks about unsaved changes and quits.
4. **Window place (every OS).**
   Each Space window's restore rect, maximized and full screen state are kept in `<data>/windows.json` (`spaces`, ADR 0115; a machine window: `windows-<key>.json`) and restored at the next start; a place on a monitor that is gone moves to the primary display; the size is never below 1100 x 560; a missing or broken file opens one window centered at 1200 x 760 as before.
   A detached window keeps full screen too (`fullscreen` in `windows.json`; absent = false).
   New and restored windows are kept inside a display's visible area (menu bar and Dock excluded).
5. **Traffic lights.**
   Centered on the title bar at any `[ui] font_size` (y = (bar height - 14) / 2, set when the size changes); no left gap for them in full screen.
6. **Dock.**
   The badge shows the Needs-you count (§20J), `99+` from 100, cleared at 0.
   When a session enters `needs_input` while no Mkrew window is active and `[notify] flash_taskbar` is on, the icon bounces once.
7. **PATH.**
   The first program lookup asks the login shell (`$SHELL -l -i -c`, `/bin/zsh` if unset, 5 s limit) for its environment and puts its `PATH` before the process's own; the process environment is not changed.
   The `PATH` is handed explicitly to: agents and shells and the AI helper commands the daemon starts (`launch::command`), every `git` the daemon runs (found on it first, so a Homebrew git wins; its hooks, gpg, git-lfs and credential helpers get it), the `ssh` of a machine connection (a `ProxyCommand` naming a Homebrew tool works), and `zed`; `lookup::find` uses it for `zed`, `tailscale` and agent commands.
   The agents, shells and AI helper commands the daemon starts get the whole login environment (ADR 0126), so a variable exported in `.zshrc` (`ANTHROPIC_API_KEY`, `ANTHROPIC_BASE_URL`) reaches an agent started from the + button as it does in a terminal; the profile's `env` and Mkrew's own variables win over it.
   Other programs the UI starts by name (`open`, `ssh` itself) live in `/usr/bin`; the daemon and `mk` are started by full path, and the daemon warms its own login `PATH` at start.
   The default shell is started as a login shell.
   If the shell fails or times out, the process's own `PATH` is used.
8. **`mk` command.**
   Palette "Global: Install mk command" (listed only in `Mkrew.app`) links `/usr/local/bin/mk`, else `~/.local/bin/mk`, to the bundle's `mk`; a toast names the link and says when its folder is not on `PATH`.
   When `/usr/local/bin` holds an older link of ours that cannot be replaced (root-owned), the install falls back to `~/.local/bin` and the toast says the older link shadows the new one and gives `sudo ln -sf '<mk>' /usr/local/bin/mk` to fix it.
   A translocated copy (§20K) links the real bundle's `mk`; it is refused only when that bundle could not be found (the path still holds `/AppTranslocation/`), as the link would dangle.
   A link already pointing at that `mk` is left as it is; a link to anything but a bundle's `Contents/MacOS/mk`, or a real file named `mk`, is never replaced.
   The error hint is `sudo mkdir -p /usr/local/bin && sudo ln -s '<mk>' /usr/local/bin/mk`.
9. **Packaging.**
   `Mkrew.app` has an icon (`Mkrew.icns`) and leaves the Windows-only profiles out of its `agents/` copy.
   The release job signs with Developer ID (hardened runtime, microphone entitlement), notarizes and staples when the repository has the secrets `MACOS_CERTIFICATE_P12`, `MACOS_CERTIFICATE_PASSWORD`, `MACOS_SIGN_IDENTITY`, `APPLE_ID`, `APPLE_APP_PASSWORD` and `APPLE_TEAM_ID`; otherwise it signs ad-hoc, and Gatekeeper blocks the first open (README: Open Anyway on macOS 15 and later, or `xattr -dr com.apple.quarantine`).
10. **Not done.**
    Single instance (LaunchServices reuses a running bundle; a terminal launch shares the daemon), a Dock menu, raising a running machine window from the launcher, and a veto of Dock Quit / log-out.
    To verify on a Mac: AppKit lists the open windows in the Window menu by itself (gpui registers our Window menu as the system windows menu), and View shows exactly one Enter Full Screen; if AppKit adds its own next to ours, ours is dropped on macOS.
    Each `mkrew --machine` window is its own process with its own Dock icon (ADR 0089).

### §20M Browser pane (outside the milestones, ADR 0111)

A web page as a fourth kind of pane, next to sessions, files and the diff (§5, §10).
Windows and macOS show the page with the OS web view; Linux and machines without it use the system browser.

1. **Opening.**
   A web link (`http` or `https`) in a Chat message, a Markdown preview, a Docs page, a terminal (Ctrl+Click, Cmd+Click on macOS) or link hints opens in a browser pane; `mailto` and other schemes go to the OS as before.
   If the tab shown in the window has a browser pane, the link loads there (the first one in tree order) and focuses it; a zoomed neighbour is unzoomed first.
   Otherwise the link splits right of the pane it came from (the tab's focused pane when it is not known).
   A link in a view with no tab (Docs) opens a new tab and brings Terminals to the front.
   Hovering `+` shows a Browser item (Agent, Shell, Note, Browser, `▾`): a click opens a new tab with an empty browser and its address field focused, a drag splits a pane at the drop edge; the `▾` menu has a "Browser" row.
   `Alt+Shift+B` (`⌥⌘B`) splits right with an empty browser; its palette label is "Panes: New browser pane".
2. **Look.**
   A browser pane has the frame of every pane (stripe, dim, grip, divider, drop overlay); the dim covers the toolbar only, because GPUI cannot paint above the native page.
   Its tab chip shows the globe and the page title, else the URL, else "New browser".
   The toolbar is one row: back, forward, reload (stop while loading), the address field, Open in system browser, close.
   Back and forward are enabled whenever the pane has a page and disabled when it has none; the platform's history is not queried.
   A 2 px accent line under the toolbar shows while the page loads, without animation.
   An empty pane shows "Type an address or paste a link" below the toolbar.
   Load errors (no server, no DNS) are the platform's own error page.
3. **Address field.**
   Enter loads the typed text, Esc restores the URL and gives the keyboard back to the page, `Ctrl+L` (`⌘L`) focuses it and selects all.
   Empty: nothing loads.
   A scheme (`https:`, `http:`, `file:`, `about:`): kept as typed.
   `localhost`, an IPv4 or bracketed IPv6 address, with or without a port and a path: `http://` in front.
   No space and a dot in the host part: `https://` in front.
   Anything else: a Google search of the text.
4. **Pages.**
   The leaf's `web` field follows the page and is saved when a load finishes, so a restart brings the pane back on its last page; back / forward history is not kept across a restart, cookies and logins are.
   A page that asks for a new window loads in the same pane.
   Windows keeps its data in `<data>/mkrew/WebView2` (shared by all panes, apart from the system browser); macOS uses the app's default data store.
   F12 opens the platform inspector; on Windows the page follows Mkrew's theme (`prefers-color-scheme`), on macOS it follows the app appearance.
   Downloads, permission prompts and file pickers are the platform's.
5. **Native view.**
   The view is a native child of the window (`wry` 0.57) below the toolbar; it paints above GPUI, so Mkrew hides it with every overlay: palette, dialog, menu, the `+` menu, a peek popover and any drag (the title card, the page's title and URL, shows in its place), with a tab or view change, a zoomed neighbour and while it is off screen.
   Moving a browser pane to another window (tear-off, Move back, a drag, a closing detached window) rebuilds the page there on the same URL, so back / forward history is lost; `wry` 0.57 `reparent` keeps the first parent's keyboard target, and macOS would need `unsafe`.
   On Windows `GPUI_DISABLE_DIRECT_COMPOSITION=1` is set at the start of `main()` unless the user set it or the WebView2 Runtime is missing, because gpui-pre-windows 0.3.7 draws through a topmost DirectComposition visual that covers child windows; it is removed from the environment of the daemon, Zed, the updater and machine windows.
   The first build of a page pumps messages inside GPUI's borrow, so a click or key in the first ~400 ms may be dropped (accepted).
6. **Keys.**
   A click in the page gives it the keyboard and focuses its pane in Mkrew (stripe, tab chip and the palette's pane commands follow).
   An initialization script gives back every combo with Ctrl, Alt or Cmd (and F-keys) of a global binding or of the browser context (`Ctrl+L`); `Ctrl+` / `Cmd+` A, C, V, X, Y and Z, every key without a modifier and a lone Alt stay in the page.
   So `Alt+←` / `Alt+→` move pane focus, not page history; the page's history is the toolbar, the mouse buttons and the palette.
   F5, Ctrl+R, F12 and zoom keys work in the page; on macOS Cmd+R and Cmd+0 are Mkrew's own bindings, so the page gives them back.
   When focus moves to another pane or an overlay opens, the keyboard goes back to Mkrew.
   The key list follows the keymap (ADR 0073).
   A page is not trusted: only a page on screen in the active window can claim focus or post keys, and a key reaches only global and browser-context commands (a page can fake those, never a Git, Board, editor or terminal command).
7. **Where it is not available.**
   Linux and Windows without the WebView2 Runtime use the system browser: links call the OS, with one toast per run ("Web pages open in your browser: <reason>").
   The `+` row has no Browser item, `Alt+Shift+B` does nothing and the palette lists no "Panes: New browser pane", "Browser: Focus address", "Back", "Forward" or "Reload" (only "Open in system browser" stays on a browser pane).
   A browser pane already in a layout (written on another machine, or restored) stays and shows the reason and an "Open in system browser" button.
   If building a view fails on a machine that has the Runtime, the pane shows the error and the button; the next link or Enter in the address field tries again.
   A `localhost` page is the UI machine's localhost, not a remote daemon's.
8. **Not done.**
   Picture in picture cards, agents reading or driving the page, an element picker, screenshots into the composer, a browser on Linux, port forwarding of a remote machine, back / forward history across a restart, a setting that sends links to the system browser, find in page, bookmarks, a tab strip inside the pane and a download panel.

### §20N Database pane (outside the milestones, ADR 0123)

A database connection as a fifth kind of pane, next to sessions, files, the diff and web pages (§5, §10).
Part 1 has two engines, SQLite and PostgreSQL; the daemon runs the drivers and the UI draws the pane.
Spec: `docs/superpowers/specs/2026-12-02-db-pane-design.md`.

1. **Opening.**
   Hovering `+` shows a database item after Browser (tooltip "New database pane"); the `▾` menu has a "Database" row.
   A click opens a menu of the workspace's connections (kind icon, name, host or path) and "New connection…"; a connection opens a new tab (a split in a detached window), a drag splits at the drop edge.
   With no connection saved, the click opens the connection dialog.
   The palette has "Database: New connection…" and one "Database: Open <name>" per connection of the workspace, besides Write changes, Revert changes, Execute, Execute current statement, Stop, Filter in any column, Refresh, Show Browse and Show Execute.
   The dialog has `SQLite · PostgreSQL`, a name, then a path with Browse… and Read-only (SQLite), or host, port (5432), database, user, password source, SSL and Read-only (PostgreSQL).
   Password source is Password (not on Linux), From env var, Full URL from env var, or None; the user is required unless the source is the full URL.
   "Test connection" shows its result on one line, "Save" stores the connection; a detached window's dialog opens in the Space window.
   A tab chip shows the database icon and the connection name; the layout key is the pane's `id`.
2. **The pane.**
   Header: the database icon, the muted host or folder and the database name, a `Browse · Execute` control, Revert, "Write Changes · N" (disabled with nothing staged) and a `⋯` menu (Refresh schema, Edit connection, Disconnect).
   Browse: a table / view picker, Refresh, Clear filters (while a filter is set) and "Filter in any column"; a grid with a row-number gutter, column names (sort cycles ascending, descending, off), one filter field per column, numbers right-aligned, `NULL` muted and italic, `<blob 1.2 KB>` for blobs; a footer with first, previous, next, last, `1 - 500 of 12,480` and "Go to row".
   Execute: SQL tabs (`SQL 1`, `+`), an editor with SQL highlighting, Execute (Ctrl+Enter runs the selection or the whole text), Execute current statement (Ctrl+Alt+Enter, Cmd+Alt+Enter on macOS), Stop while a query runs, "Results · N rows" over a read-only grid, and a log strip with one line per statement and "Execution finished without errors." at the end.
   The log of a failure starts with the error and names the line of the failing statement; a statement that was cut says "showing first 10,000 rows".
   States: "Connecting to <name>…", a failure with Retry and Edit connection, "Enter the password for <name>." (keyring entry gone), "No tables in this database.", "Connection removed." with Close.
   Layout, spacing and colors follow §14.
   The wheel scrolls the grid's rows only; Shift+wheel or the bar under the grid scrolls it sideways.
   The row of the selected cell is tinted, a column filter in use has an accent ring, and the footer says "Loading…" while a page is on its way.
3. **Data flow.**
   One connection per pane, opened on the first request and closed with the pane; the next request after a drop opens it again.
   Pages are 500 rows, ordered by the sort column then the key (or `rowid`), by the column's own type; a filter waits 200 ms and a reply older than the newest request is dropped.
   A pane has one `db.page` in flight: a filter or sort changed meanwhile is sent once, when that one answers.
   Filters: `abc` contains (case-insensitive), `=x`, `!=x`, `>x`, `<x`, `>=x`, `<=x`, `a~b` between, `NULL`, `!NULL`; `%` and `_` match literally; a value the database refuses shows its error in the grid.
   PostgreSQL selects every column as text and casts back on write.
   The count of a page shows `of many` when it takes more than 2 s (both engines); a PostgreSQL page and count run in a transaction with `SET LOCAL statement_timeout` (30 s and 2 s).
   Execute splits the text into statements (quotes, comments and `$tag$` bodies are understood), runs them in order with autocommit and no timeout, and reads at most 10,000 rows per statement and 8 MiB per reply: a statement that got no rows from the budget says "rows not sent (reply size limit)".
   At the row or byte cap PostgreSQL reads and discards the rest instead of cancelling.
   Stop cancels the running request and every request already waiting for the connection, and the log says "Stopped." in a neutral color.
   A cell is at most 16 KiB; a longer one arrives as a read-only `Long` cell.
   A page or write refuses while an Execute transaction has written something (PostgreSQL 10 or newer: `txid_current_if_assigned()`); a transaction that has written nothing is ended by the page, so its snapshot, advisory locks and `SET LOCAL` values are lost.
4. **Writing.**
   Double-click or Enter opens the editor in a cell; it commits on blur (Enter too, Esc cancels); Tab and Shift+Tab commit and move right and left; a cleared number cell is NULL.
   A staged cell has an accent tint and a mark; the cell menu has Set NULL and Revert cell.
   A cell is read only, with a tooltip saying why, in a view, a table without a key, a blob or long cell, a multi-line text cell, a read-only connection, and a key column ("Key columns are read only"; SQLite `rowid` too).
   Write Changes (Ctrl+S) sends every staged edit in one transaction; each `UPDATE` checks the loaded value (`IS NOT DISTINCT FROM`); one conflict rolls all back, the cell turns red with "Changed since loaded: now <value>" and two actions, "Reload row" and "Keep mine"; the page reloads after a write.
   Revert drops every staged edit and asks first.
   Closing a pane, a tab or a workspace with staged edits asks "Discard {n} unsaved changes?"; quitting the app loses them.
   A read-only connection opens SQLite read-only and sets `default_transaction_read_only=on` for PostgreSQL.
   PostgreSQL read-only guards against mistakes; a read-only database role enforces it.
5. **Storage and secrets.**
   Connections are rows of `db_connection` (migration 0024); `db_pane` keeps a pane's SQL tabs and Browse state, saved 1 s after typing and when a pane leaves or the app quits, and restored after a restart.
   The daemon deletes `db_pane` rows no saved layout references at start and daily; removing a connection deletes its pane rows and keyring entry; archiving a workspace keeps them.
   Secret sources: the OS keyring (service `mkrew`, user `db/<id>`; Windows Credential Manager and macOS Keychain, not Linux), a variable of the workspace env file (`env_password`), a whole URL in one (`env_url`), or none.
   A secret is never in the store, the layout, `db.list`, a log, a toast or an error; an error shows `<scheme>://***` or `key=***` only.
   SQLite opens without creating the file ("File not found: <path>") and waits 5 s on a lock.
   SSL: `disable` never uses TLS; `prefer` tries TLS and retries once without it after a failed handshake; `require` never falls back and does not verify the certificate.
   Connect times out after 10 s.
   `mk web` refuses every `db.*` request.
6. **Not done.**
   MySQL and SQL Server, MongoDB, the Structure area and Pragmas, New Record, deleting rows, export to CSV or JSON, undo after Write, certificate verification (`verify-full`), a keyring on Linux, saving staged edits across a quit.

### §20O Meetings (outside the milestones, ADR 0132)

A live transcript, translation, notes and keywords for an online call on this computer.
Spec: `docs/superpowers/specs/2026-12-23-meetings-live-design.md`.

1. **Sources.**
   The daemon captures two sources: the chosen output device in loopback ("Client") and the chosen microphone ("Me"), each `""` for the Windows default.
   The microphone is opened first, because it can switch Bluetooth headphones to their call mode.
   Audio is 16 kHz, mono, 16-bit, in blocks of 100 ms on one clock; a quiet device becomes silence.
   A default device that goes away is opened again; a named one needs the user.
   Windows only: elsewhere `meeting.devices` answers `available: false` and `meeting.start` is refused.
2. **Provider.**
   Each source has one Soniox real-time stream (`stt-rt-v6`); the client stream has speaker diarization and, while translation is on, translation to Vietnamese.
   Connecting races the provider's addresses (RFC 8305), so an address that does not answer costs 250 ms.
   A dropped connection resumes within 10 s without loss; else a new stream gets at most the last 5 minutes of audio.
   A live stream is replaced after 290 minutes, and a stream is also replaced when translation or keywords change; a change during an outage waits for the stream.
   A wrong key or no credit stops sending and the status shows the provider's reason; a new key or a settings change tries again.
3. **Transcript.**
   A row is one stretch of speech by one speaker, and is split after 240 characters at a sentence end once its translation is there.
   A `gap` row marks sound that never became text (audio that fell out of the buffer, a sleeping computer, a failed provider) and time of 1 s or longer without a device.
   A `speakers_reset` row marks where speaker numbers start again.
   These marks come with the first answer of the next stream; time without a device is marked when a device opens again or the meeting ends.
   Only final text is saved, every 500 ms; unfinished text is in `meeting.update.pending`.
4. **Lifecycle.**
   One meeting is live at a time, and a start or a stop refuses every other start, stop and change until it is done.
   Ending waits at most 12 s for the last text.
   Closing the UI does not end a meeting.
   `project.archive` of the live meeting's workspace is refused ("End the meeting first."), and no meeting starts for a removed workspace.
   A new version installed by hand while a meeting goes on cuts it as a daemon stop does; its saved text stays.
   A daemon stop or crash leaves it `interrupted`, ending at its last saved row; recording never starts again by itself.
   **Forgotten meeting:** silence is streamed and paid for too, so the daemon looks for new text from either source.
   After 10 minutes without any it shows an OS notification, and after 15 minutes it ends the meeting as End does and says so.
   Time counts only while the provider hears the meeting: an outage, a refused key and a sleeping computer do not count.
   After 4 hours one notification reminds the user; a meeting with speech is never ended by itself.
5. **Keywords.**
   They belong to the workspace: a description and terms, each with an optional Vietnamese term; at most 8,000 characters as sent.
6. **Privacy.**
   The key lives in the OS keyring (service `mkrew`, user `soniox`).
   The key and the text of a meeting never reach a log; the log filter keeps the WebSocket library at `info` also with `MKREW_LOG=trace`.
   Audio is written to disk only when the user turned on "Save the audio" for that meeting (item 11).
   What an agent answers or prints for a summary is not logged either.
7. **Tests.**
   `MKREW_MEETING_AUDIO=fake` gives a fake audio device, `MKREW_MEETING_URL` a provider on `ws://127.0.0.1:<port>` (no other address is accepted), and `MKREW_SECRETS=memory` keeps secrets out of the keyring.
8. **Pane.**
   A Meeting pane is offered on Windows, outside machine windows: the `+` row, its `▾` menu and the palette.
   It shows one of three pages; the tab's title is the meeting's title, else "Meeting".
   - **List:** the workspace's meetings, newest first (the live one says "Live"), with a search over title, transcript, translation, notes and summary, Keywords and New meeting.
     With no search and no row picked, Enter opens the New meeting form.
     A meeting opened from a search shows its first matching row, with the matches of text and translation marked until Esc.
     "Text file", "Audio file" and Delete show on hover and focus of an ended meeting; Delete asks first.
     The first two show the file in File Explorer (item 11); a meeting without a recording says so in a toast.
   - **New meeting:** title ("Meeting 15:34", selected), client sound and microphone with a loudness meter each, the translate switch, the "Save the audio" switch (off by default, remembered) and Start; the reason stands beside a disabled Start.
     The API key block shows while there is no key, or after "Replace API key"; "Get a key" opens https://console.soniox.com, and without a key the caret starts in the key field.
     A saved key is tested at once, and Start is refused while the last test found the key refused (a network failure does not count).
   - **A meeting:** English left and Vietnamese right, one row per segment; the Vietnamese column is hidden while translation is off and no row has a translation.
     A name and time line shows when the speaker changes, after a mark and at a new minute; "Me" rows are muted; unfinished words are subtle, where the final row will be.
     Live: a header with the running time, both meters, the translate switch, Keywords and End, and one line for each problem of a source with its action.
     End asks first.
     While Mkrew has no daemon, the time is faded and End and the translate switch are off.
     "Change key" on a refused key shows the key field alone ("Change API key") with "Back to the meeting".
     The page follows new text; scrolling up stops that and shows "Back to live".
     Finished: the date and length, title editing by a click, Delete, "Show as a text file", "Show the audio file" for a recorded one, and the tabs Transcript and Summary (a narrow pane adds Notes).
     A copy button in both headers copies the whole conversation: title, date, and each final row as `[12:20] Client 1: words` with its translation under it.
   Notes are one plain text field per meeting beside the transcript, saved after typing stops, when the pane closes or shows something else, and on End; `Ctrl+;` writes the time of a live meeting (`[12:20] `).
   After a reconnect the notes that were being typed get the keyboard back before any other pane; keys of a detached window meanwhile are dropped.
   Text that the daemon has not confirmed outlives the pane and is sent again after a reconnect.
   A click or double click in a transcript cell selects text there; while English words are selected, the header's Keywords button is "Add keyword" and takes them widened to whole words.
9. **Keywords dialog.**
   Opens from the pane's headers and the palette: the description and a table of English and Vietnamese terms; pasted lines `term = meaning` add rows; Alt+Delete removes a row.
   During a live meeting of the workspace, "Save and apply now" (Ctrl+Enter) also gives the meeting the new keywords.
10. **Leaving Mkrew.**
    Quit (tray, palette) and closing the last window when that ends the app ask in one order: an unsaved prompt draft, unsaved keywords, unsaved files, notes that did not reach the daemon, and last the live meeting.
    An update asks the first four.
    Cancel at any question stops the whole way out and takes back the earlier choices to leave without notes or to keep transcribing; files already saved or dropped stay so.
    Live meeting: "Keep transcribing" (the default; Mkrew closes, the daemon goes on, and the title bar shows the meeting at the next start), "End meeting" or Cancel.
    "End meeting" shows "Ending the meeting…" with "Stay open" and closes Mkrew only once the meeting is saved; a failed end keeps Mkrew open and says why.
    "Stay open" keeps Mkrew; the meeting still ends.
    Without an answer to `meeting.stop` for 14 s the dialog asks "Keep waiting" (the default) or "Close anyway", a later Quit asks the same, and the header's End can be pressed again.
    Hiding the window to the tray asks nothing.
    An update is refused while a meeting is live ("End the meeting before the update."), checked again before the installer starts.
    Removing a workspace with a live meeting is refused.
    While the daemon is away, the title bar chip says "Not connected"; a meeting that comes back `interrupted` is said in a toast.
    A Windows log-off or shutdown cannot ask; it ends the daemon too, so the next start marks the meeting `interrupted`.
11. **Audio file (ADR 0133).**
    With `record`, both sources are mixed into one WAV file (16 kHz, mono, 16-bit, about 115 MB per hour) named `Meeting <date> <time>.wav` in `[meeting] recording_folder`, else `<data>/recordings`.
    The live header says "Recording"; a disk error ends the recording, shows one line, and the meeting goes on.
    A crash leaves a file that plays up to the last second.
    **Text file:** the text of a meeting lives in the database; "Text file" writes title, date, summary, notes and transcript to `<data>/meetings/<id>/Meeting <date> <time>.txt`, over an older one, and shows it.
    It is a copy: edits to it do not come back, and deleting the meeting deletes that folder.
12. **Summary (ADR 0133).**
    "Summarize" on a finished meeting has the workspace's default agent, or the first installed one with an `ask` or `oneshot` command, write minutes in English from the transcript and the notes: Summary, Key points, Decisions, Next actions (owner, due date), Questions and answers, Open questions.
    The daemon runs it in the scratch folder for at most 5 minutes and saves the Markdown; closing the UI does not stop it.
    A failed try says why and keeps the summary there is; "Write again" replaces it.
13. **Floating transcript (ADR 0153).**
    A button in the live header and "Meeting: Float the transcript" open one small window above all others, without taking the keyboard; the same again closes it.
    It shows the words only: no notes, meters or End. The translation stands under the original, and a button goes through both, the original and the translation; a row without a translation shows its original.
    Pin is on at each opening. "Back to the pane" brings the meeting's pane to the front, also out of the tray, or opens one, and closes the window.
    When the meeting ends the words stay, with "Open meeting"; a deleted meeting closes it.
    It stays when Mkrew goes to the tray and never keeps Mkrew alive. Its place and language are kept in `windows.json` (`meeting_float`); it does not open by itself.
    `[meeting] hide_from_sharing` (default true) leaves it out of screen sharing and screenshots; if Windows refuses, the window says so.
14. **Not done.**
    Free questions about a meeting, names for speakers, macOS and Linux, echo cancellation.

### §20P E2E pane (outside the milestones, ADR 0136)

A pane that shows the runs of a workspace's Playwright harness from the `e2e-kit` skill, hands a failure to an agent and starts runs.
The kit owns the runner, the case format and the pass rules; Mkrew reads its reports and stores nothing of its own.
Spec: `docs/superpowers/specs/2026-12-26-e2e-pane-design.md` (its section 15 lists what changed while building).

1. **Target and harness.**
   A pane works on the project folder or on the worktree of a task.
   The harness exists when `<target>/e2e/e2e.config.ts` exists.
   Reports are in `e2e/reports/` of the main git worktree (the kit's `sharedDir()` rule), else of the target's own `e2e/`.
2. **Runs.**
   A run is a folder named `yyyy-mm-dd-HHMMSS-<label>` with a `results.json`; the newest 50 are listed.
   Neither the run folder nor `results.json` may be a link or a junction.
   A report over 8 MiB, one that cannot be read, or one with a `schema` above 1 stays in the list with the reason; no `schema` means 1.
   A report is refused as a whole when a case ID, or a feature that is not empty, is not `^[A-Za-z0-9][A-Za-z0-9-]*$`.
   A screenshot path that is not a plain `shots/**.png` path is dropped, and so is a trace path with characters a shell reads inside double quotes.
   Error text over 20,000 characters is cut, with a note.
   The pane shows the runs of the target's branch, and unreadable ones; "All branches" shows all.
3. **Watch.**
   The daemon watches the reports folder without its subfolders, or `e2e/` while there is no `reports/`, and renews the watch at each `e2e.runs`.
   A full (not `brief`) `e2e.runs` also keeps the target's folder watched for `git.changed`, also without a live session.
   `e2e.release` ends both.
   The Files and Git views share the folder watch: it stays while either they or an E2E pane hold it, and a task worktree's removal ends it.
   On `git.changed` for its target a pane on screen asks `e2e.runs` again, and a hidden one when it is shown; one request is out at a time, with one more after it when an event came meanwhile.
   A commit, or a branch switch that changes no file, in a task worktree or in a project below the repository root raises no event.
4. **Screenshots.**
   `e2e.file` serves only a `.png` that, with links followed, is under the run's `shots/`.
   Traces, videos and logs can hold typed passwords and are never sent.
   The UI keeps screenshots in the media cache (§12A) under `e2e-run://` keys.
5. **Running.**
   `e2e.start` opens a `shell` session in `<target>/e2e/`, titled `e2e:<scope>`, and types `node lib/cli.ts run <scope…> --name mkrew-<id>` with an exit after it.
   "Keep data" adds `--no-reset` and "All viewports" adds `--all-viewports`; both hold for every run started from that pane until it closes, and the header says so while one is on.
   A scope is at most 200 plain names and 4,000 typed characters; `e2e/node_modules` must exist.
   The session is not a run command: it is not in the Run tab, does not start with the daemon and is not resumed.
   Mkrew starts one run at a time per reports folder; the kit's own lock refuses a run that overlaps one started elsewhere.
   A run that ends without a report is shown as "The run ended without a report" with the last 20 lines of its terminal, "Run again here" (it starts in the pane's own folder) and "Dismiss".
   Stop sends one Ctrl+C, so the kit can write its report; a second Stop does nothing.
   A session that has not exited 2 s after the report is there, or 10 s after Stop, is killed (its pseudoconsole is closed, then its shell terminated; the process tree is not walked).
6. **Pane.**
   The `+` row item and the palette's "E2E: Open" are in every workspace; "Run smoke", "Rerun failed" and "Stop" need a harness (no default shortcuts).
   Without a harness the pane says so and has one button, "Set up with agent" (item 7).
   "Open" shows the pane that already has this target.
   The header has the target (only with task worktrees), the run, "Rerun failed (n)", "Run smoke" (the view's one primary button) and "More": "Fix all failed" when two or more cases failed, "Run all", "Keep data", "All viewports", "Show environment" and one row per feature.
   A run button that cannot start is disabled with the reason.
   Under it are the kit's counts, the duration, the branch, commit and "dirty" of every repository in the report (those in the same state together), and "Code changed since this run" when the target has another commit, or files changed after the run ended (seen while the pane is open; a change of the git state alone does not count).
   The newest run is selected when it arrives; after the user picked another one, "New results" shows instead.
   A run started from the pane is selected when its report arrives, unless the user picked a run after starting it.
   Features come from `e2e/cases/*.yaml` and `*.yml`.
   **Environment:** "Show environment" lists the app's URL, each repository with branch, commit and path, the services, the browser and whether a run resets the test data (`e2e.env`), with Refresh and Close; it is read only and never loads by itself.
   **Case list:** failures first, then the report's order; "Failed only" and a filter over ID, title and feature.
   **Case:** its status, "Fix with agent" (failing cases), "Run this case", "Copy trace command", the viewports when there are several, the expected lines with their mark and screenshot, other screenshots, the note, the failed step and error with Copy, and folded diagnostics.
   The report keeps line marks for one viewport, so other viewports show their shots without marks.
   When no viewport failed and their statuses differ, no viewport shows marks.
   A screenshot opens in the floating preview (§12A), where Left and Right go to the other shots of the case.
   Under 640 px the pane shows the list or the case, with Back.
   A status that is not one of the kit's words is shown as text and counts as failed, like FAIL, INCOMPLETE and NOT RUN.
   "Rerun failed" names the failed cases, or their features when there are more than 200.
   "Copy trace command" copies `node "<workspace>/e2e/node_modules/@playwright/test/cli.js" show-trace "<trace>"`; it is disabled for a workspace path a shell would not take literally.
7. **Fix with agent.**
   The draft holds the case file, the spec when it exists, the run, the viewport, the expected lines with their marks, the error (at most 4,000 characters, marked as data), the failure screenshot, the trace and the rules (fix the application, do not weaken the case).
   Title, note, each expected line and the trace path are cut at 500 characters, and at most 50 expected lines are shown, then how many more.
   "Fix all failed" writes one draft for at most 10 cases.
   Control characters of the report are removed.
   The agents offered are the live agent sessions that work in the target folder, the last active first, then "New agent session" (project folder only); with exactly one, the button uses it.
   The text goes into omp's own field while Mkrew edits it (§11), at the caret after a blank line; else it is added after the composer's draft.
   An omp session that was not shown since the app started has no field copy yet, so its draft goes to the composer.
   It is never typed into a terminal and never sent; the user sends it.
   "Set up with agent" offers the same agents and hands over a draft the same way: it asks for the `e2e-kit` skill's bootstrap mode, and to stop when the skill is not installed.
   Mkrew has no form of its own, because the skill reads the code and then asks for the rest.
   The pane shows the harness when the agent has written it (`git.changed`).
8. **Phone access.**
   `mk web` refuses every `e2e.*` request and drops `e2e.changed`.
9. **Not done.**
   Live progress per case, comparing runs, flaky cases, a Board badge, traces or videos inside Mkrew, an `e2e/` folder below the workspace folder.

### §20Q Security scan (outside the milestones, ADR 0137, ADR 0138)

Finds problems in the source, packages and secrets of a workspace; design: `docs/superpowers/specs/2026-12-26-security-scan-design.md`.

1. **Scanners.** Opengrep, OSV-Scanner and Gitleaks, downloaded into `<data>/scanners` after `security.install`.
   A download with a wrong SHA-256 is deleted, with no way around it.
   `[security]` can name the user's own programs.
2. **Scan.** One at a time per daemon; others wait.
   Each repo of the workspace is scanned, a submodule as a repo of its own; files that Git ignores are left out, and each scanner has 10 minutes and 64 MB of output.
   Removing a task's worktree stops its scan first.
   Stop, a timeout and the end of the daemon end the whole process tree.
   Source files over 300 KB are not scanned; they and files that cannot be opened are named, and the scan is Partial.
   Minified files and the folders of other people's code are left out without a word.
3. **States.** Done, Partial (something was not read, even with exit code 0, or the repo's `.gitleaksignore` hides secrets), Nothing to check, Failed.
   A scan needs one installed scanner; one that is missing is Failed.
   An empty result says which frameworks and languages the rules cover, in the tab and in `mk`.
   "No findings" is said only when no scanner is Partial or Failed, and what was not there to check is named: code in a language without a rule is not clean code.
4. **Findings.** Source: one place and CWE. Package: one per lockfile with all its advisories. Secret: one match.
   Each has a severity and the impact of its fix; the impact of a package update is estimated from the version numbers and is never "None".
5. **New in this branch.** Compared with the merge base, scanned in a temporary checkout under `<data>/security`.
   The checkout runs no hook and no content filter of the repo.
   Without a base the list says why; a problem in a file the base scan could not read counts as neither old nor new.
6. **Fixed** is set by a scan only: the scanner finished, ran the rules of the finding, read its file (or the file is gone), and no file changed meanwhile.
   A finding that comes back opens again; an ignored package opens again with a new advisory.
   The list of a task shows what the scan of its worktree saw; "fixed" in the workspace does not count there.
7. **Privacy.** Source code stays on the machine. Package names and versions go to osv.dev unless `osv_offline` is on.
   No source text or secret reaches the database, logs or events, and `mk web` refuses every `security.*` request.
   A rule from `rules_dir` is shown by its name, because its message can quote source.
8. **Rules** are files in `security-rules/mkrew` and `security-rules/third-party` beside the programs.
   Tests score Mkrew's own against sample sets when `MKREW_TEST_OPENGREP` names an Opengrep program.
   `MKREW_SECURITY_RULES` names another folder, and `MKREW_FAKE_SCANNER` turns `mkrew-fakeagent` into the scanners.
9. **Security tab.** It covers the workspace folder; a task's worktree is scanned with `mk security scan --task`.
   Before the first scan it lists the scanners with version and size, says that package names go to osv.dev, and **Download and scan** starts a scan when the download ends; **Cancel** stops the download.
   Then: Scan or Stop, the categories of the next scan, the age of the results, "Code changed" when Git reported a change after the scan while the app ran, a filter by words and one by categories, and the open findings, new in this branch first, then the worst.
   A row has the severity (icon, color and word), the impact of the fix and the place; the footer opens the fixed and the ignored ones.
   Old results stay during a scan. A scan that is not complete says what was not read and offers Retry, or the download when a scanner is missing.
   Keys: ↑ ↓ move, Enter opens, `/` filters.
10. **Finding pane.** One per workspace (`{ "finding": id }` in the layout); another finding replaces it.
   It shows severity, impact, confidence and place, then Problem with the data path, Code, Fix, Impact on functionality and History; Open file, Rescan, and Ignore with a reason or Reopen.
   The code is read from the file when it is shown; the daemon does not send it. If a finding says that the file holds a secret or a hard-coded credential, no line of it is shown: after an edit the secret is in another line than the scan found.
11. **Fix with agent.** One or more open findings go to one agent in one turn (`security.fix`, ADR 0145).
   They are picked with their check boxes, Space, the box of a group, or Ctrl+A for all that the filter shows; the bar under the list has the number, Clear and Fix with agent.
   Mkrew creates one task with its own worktree and runs it.
   When a picked file is not committed or lies in a repo of its own, a worktree would not hold its code: the agent then works in the workspace folder, and the dialog says so.
   A finding that an agent works on is refused for a second one.
   The prompt names place, rule and target version, never source text or a secret; texts of rules and advisories are one line each in a marked block.
   A secret or a hard-coded credential needs the user's consent first.
   After every turn of that agent Mkrew scans its folder: "Fixed in task" and "Still there after the fix" come from this scan, and the finding becomes Fixed only by a scan of the workspace after the merge.
   Problems that only the task has are listed in the Finding pane.
12. **Categories** (ADR 0150).
   Every finding has one: Injection, XSS, Files & paths, SSRF & redirect, XML & deserialization, Crypto & TLS, Auth & session, Web config, Dependencies, Secrets or Other.
   For source it follows from the CWE; a CWE without a category, or none, is Other.
   A scan can be limited to some of them; an empty choice is everything, and the next scan keeps the choice of the last one.
   A limited scan runs only the scanners and shipped rules it needs, names its categories, says when some code has no rule in them, and never changes findings of the others.
   A task's worktree is always scanned for everything.
   The rules in `rules_dir` run in every scan of source, and matches of other categories are dropped.
   Rescan in the Finding pane adds the category of its finding; the scan after "Fix with agent" looks for everything.
   The list has a filter by category with counts. It works together with the words and does not change the next scan.

### §20R Pull requests (outside the milestones, ADR 0139)

Reviews GitHub pull requests and GitLab merge requests inside Mkrew; design: `docs/superpowers/specs/2026-12-26-pull-requests-review-design.md`.
"PR" means both.
The engine (items 1 to 15) and the UI (items 16 to 22) are implemented.

1. **Accounts.** A host, a login and a token; one host can have several.
   `forge.connect` takes a token, or a login of `gh` (github.com only), and asks the host who it is before anything is saved.
   A GitHub account is for `https://github.com` only (and loopback, for tests): GitHub Enterprise is not supported.
   A `gh` or `ssh` call that does not end within 15 s is ended.
   It refuses a token that shows its scopes without `repo` (GitHub) or `api` (GitLab).
   The token is in the OS keyring under `forge/<account id>`; a `gh` account stores none and asks `gh auth token` when needed.
   The same login of the same host keeps its account.
   Removing an account with unsent comments needs `confirm`; it deletes the token and, as far as git allows, the account's refs.
2. **Requests.** Only https to the account's own host (http on loopback, for tests).
   Certificates are checked against the operating system's store, and there is no option to skip the check.
   10 s to connect and 30 s in total; redirects are followed for reads on the same origin only.
   At most 4 requests of one account run at a time.
   A token is never part of an error, a log line or a message to a client.
3. **Repositories.** The daemon reads the remotes of each repository of a workspace and resolves SSH aliases with `ssh -G`.
   The saved remote is used, else `upstream`, `origin`, then name order, among remotes on a connected host.
   The saved account is used, else one that could read the repository.
   `forge.link` saves both choices.
4. **Account states.** `ok`, `offline`, `signed_out`, `limited`, `untrusted`.
   A change sends `forge.changed`.
5. **Refresh.** Every 30 s a background task looks at the unarchived workspaces and loads each list that is 5 min old.
   It then loads the changed PRs that concern the user: a review is asked, the PR is theirs, or they wrote in a thread of the cached copy.
   `forge.list` and `forge.pr` answer from the cache; with `refresh` they ask the host unless the data is younger than 10 s.
   A load that fails answers with the cached data.
   A round in which no account is due (none, or all waiting after a failure or a rate limit) runs no git.
   After a failure the background task waits 30 s, 1 min, 2 min, then 5 min for that account.
   A rate limit holds every request until the time the host names; a signed-out account waits for a new sign-in.
6. **Diffs.** `forge.files` and `forge.diff` fetch the PR's head into `refs/mkrew/pr/` with the user's git credentials, when a commit is missing (ADR 0010).
   The diff goes from the merge base to the head; `since` compares from a commit, `commit` shows one commit of the PR.
   A viewed mark falls when the diff text of its file changes.
7. **Unsent review.** One per account and PR, in SQLite until the user submits: summary, verdict and comments.
   The daemon fills the line counters of a comment from its own diff and never takes them from a client.
   A comment body has at most 60,000 characters.
   Loading the files re-anchors the comments on new commits: a comment whose quoted lines are not found exactly once becomes outdated.
   The states are `draft`, `sending`, `unknown` and `partial`; comments cannot be edited while `sending` or `unknown`.
8. **Submit rule.** `forge.submit` sends nothing when a comment is unfinished or outdated, when the head on the host is not the head on screen, or when the host does not allow the verdict.
   A summary is required for a Comment without comments, and on GitHub for every Comment and Request changes.
   On GitLab it also sends nothing when more web drafts are pending than `other_drafts`, or when they cannot be counted.
   GitHub gets one request. GitLab gets draft notes one by one, then one publish, then the verdict.
   Every step is saved before the next request.
9. **Lost answers.** A lost answer, also a 5xx answer to a write, makes the review `unknown`; so does a daemon start that finds it `sending`.
   The next submit first asks the host what arrived and sends only what is missing, on the commits the review was written for.
   Nothing is concluded absent or sent again until 60 s after the loss.
   `forge.unlock` (also after 60 s) makes an `unknown` review a draft again; this can post a comment twice.
   `partial` = the comments are public and the verdict is not.
   The design, section 9.2, has the exact rules and the accepted cases of a double post.
10. **Single writes.** Send now (`forge.comment`), `forge.reply`, `forge.resolve` and `forge.merge` are sent once, never again by themselves.
    A comment on lines is refused when the head moved or the lines are not in the diff.
    A reply to a GitHub conversation comment is posted as a new comment.
    A merge loads the PR again and is refused when the head moved, the target branch changed or the host does not allow it now.
    A GitHub branch is deleted after a merge only while it is still at the merged commit.
    A reply or resolve is refused, without a request, for a thread that is not in the cached PR.
    A 2xx answer to a write counts only with the field the host documents (such as `id`); else the answer is lost.
11. **What the user may do** comes from `PrLimits`, with a reason for each refusal; a client does not check the kind of host.
    Own PRs cannot be approved on GitHub or get "request changes" on either host; GitLab needs 16.9 for "request changes".
    On GitLab the host says whether the user may approve, also their own; where it does not say, their own cannot be approved.
12. **Checkout.** For the repository of the workspace folder only: a task "Review #12: <title>" (`!12` on GitLab) with a worktree on a new `mkrew/…` branch at the PR's head.
    A second checkout returns the same task while it has its worktree, and never moves it.
    When a checkout ends, the UI opens the worktree only if the pane still has the keyboard of the active window and no field of it is being typed in; else a toast says that the worktree is ready.
13. **News.** A review is asked, someone answers a thread the user wrote in, the user's PR gets "changes requested", or its checks start to fail.
    The first load of a list or PR and the user's own actions are not news.
    What one refresh of an account finds is one OS notification, under `[notify] pull_requests` (default on) and `sound`.
    It belongs to the first unarchived workspace with that repository.
    A click carries the PR and thread (`mkrew://pr` link or `forge.clicked`, §7), and the UI opens them.
    An open dialog or confirmation keeps the keyboard when a link or a click opens a pane under it.
    The PR that a client has focused gets no notification: the client tells the daemon with `forge.viewing`, from its active window.
14. **Cache.** Lists and PRs are kept in SQLite, so loaded data and drafts stay usable offline.
15. **Limits.** `mk` has no command for PRs and `mk web` refuses every `forge.*` request.
    This prevents accidents and is not a security boundary: an agent runs as the user.
    The GitLab client was written from the documentation and has not run against a real server (HUMAN_CHECKS).
16. **PRs tab.** A tab of the right panel (`Ctrl+Shift+9`): a filter, then "Needs my review", "Mine" and "Others".
    The sidebar shows the number of reviews that wait per workspace, in the header beside its chips and on the avatar in the compact rail, and such a workspace is not parked with the empty ones.
    Every 60 s the UI asks again for the lists and open PRs of every window that is not minimized or hidden.
    The daemon keeps the repository links of a workspace for 5 min, so a changed git remote shows at the latest 5 min later, or at once with Refresh.
    "Connect" on the tab fills in the host of the repository's remote, with the port of an http or https remote and with `http://` for a plain http one; an ssh port is never used.
17. **PR pane.** A leaf of the split tree with Overview, Files and Commits.
    A PR has one pane per workspace, not per window: opening it again focuses that pane.
    The Overview is a list that draws only what is on screen; Tab and Shift+Tab walk it item by item and bring each one into view.
    A push that changes the file on screen keeps the reading position, at the nearest line number.
    Quotes and lists in a comment or description nest at most 8 deep (§12).
    A pane whose account was removed says so and keeps the typed replies, with Copy and Discard.
    When the same login of the same host was connected again while the app runs, "Open again" shows the PR in the same tab; it opens or focuses another tab when that pane has typed replies or another pane already shows the PR.
    Else the pane offers "Connect", which opens the form for the host of the removed account.
    After a restart the account is not known, so the form takes the host of the repository's remotes, and only when they are all on one; else a toast sends the user to Settings.
    An unchanged line belongs to the new side, so a range on the old side starts and ends on removed lines.
    A click on a diff line picks it and opens the comment field under it, with the keyboard in it.
    Shift+click extends the pick, and the field moves there with its text.
    A field with nothing in it leaves no draft; text typed for another line stays in its own field.
    After a push or a reconnect the diff goes to the field being typed in only when it was on screen.
    The pane draws a ring at its edge while it holds the keyboard itself.
    "Fold or open" of the palette takes the topmost resolved card on screen, and the next one down on a further press.
    The Overview also lists the threads of files that are not in the diff and the typed replies whose thread is gone.
    `forge.diff` and `forge.set_viewed` carry the head on screen, so a viewed mark is never saved for changes that were not on screen.
18. **Unsent text.** Replies, and the summaries and draft comments that the daemon does not have as typed, are kept in `<data>/replies.json` (a machine window: `replies-<key>.json`), so a restart does not lose them.
    A file that cannot be read is renamed to `….bad` and not written over.
    A draft that went out with a Submit is not saved or sent again until a loaded review no longer lists it.
    A "Send now" whose answer was lost, or that the app quit during, stays an unfinished draft, and Mkrew asks before it sends that text again.
    This text is UI state: it stays on this computer and a second client does not see it.
19. **Submit and Merge.** The Submit dialog stays locked until `forge.review` has answered, and a failed answer offers Retry.
    A comment that is being sent with "Send now" blocks Submit.
    The Merge dialog asks `forge.review` too, to warn about an unsent or unknown review; when that fails, it says so and still allows the merge.
    "Open worktree" uses the workspace of the checkout task.
20. **All pull requests page.** "Needs my review", "Mine" and "All", grouped by repository.
    A row opens in the workspace on screen when it has the repository, else in the last used one.
    Mkrew keeps "last used" in memory only, so after a start the first workspace of the sidebar order wins.
21. **Machine windows.** All views work there with the accounts of that machine, and the connect dialog says that the token is stored on that machine.
22. **Late answers.** A jump that waits for loading (a link, a notification click) is dropped when the user opens or changes something after it.

### §20S Agent Review (outside the milestones, ADR 0135)

Reads the recent transcripts of omp, Claude Code and Codex, and shows what goes wrong repeatedly.
One Agent Review pane per workspace (leaf `{"review": true}`) shows it; all of them share one state.

1. **Scan.**
   Starts on a click, for 7, 14 or 30 days, one at a time, and can be cancelled.
   A session is a main transcript with its subagents; it belongs to the period when its last activity does, and it is counted whole.
   Its project is the workspace of its folder (a task worktree belongs to its workspace), else the folder itself.
   Sessions without a user (`claude -p`, `codex exec`, Mkrew's scratch folder) are not counted.
   A scan also reads the 30 days before every applied finding, up to 90 days back.
2. **Groups.**
   Hidden failures: checks piped to `tail` or `head`; a suspect is one that looks failed and is followed by a commit with no clean check.
   Repeated review: 3 review prompts in one session.
   Long sessions: over 400 messages, or prompts on 3 days.
   Heavy files: `.md` and `.txt` files of 16 KB or more, read in half of the project's sessions (at least 5).
   Commit without verify: commits of code with no check after the last edit; it needs the project's verify commands. Commits with only a narrower check are counted apart.
   Unclear answers: 3 prompts in 2 sessions that ask to explain again or shorter.
   A finding belongs to one project, or to all when 2 projects have it; a heavy file always belongs to its project.
3. **Assess.**
   The prompt holds the numbers, at most 20 masked excerpts (24 KB) and the file to change (64 KB).
   The agent runs in the scratch folder for at most 5 minutes and answers in JSON: verdict, reason, target file, and a diff or a checklist.
   An answer that cannot be read, or a target that is outside the project, a folder or in `.git`, changes nothing.
   A finding with an answer stays in the list when it is no longer found, until the user marks it, dismisses it or deletes the answer.
4. **Apply.**
   Opens a session "Apply suggestion" with the proposal beside the pane; Mkrew writes no file.
   Its agent is the workspace's default one, else the one picked on the Assess page; the button's tooltip names it.
   A finding about all projects asks in which workspace.
   Repeated review and long sessions give a checklist to copy instead.
   The user marks the finding as applied; that is the date of the comparison.
5. **Before and after.**
   The average per session of the 30 days before the date and of the time after it, without sessions across the date.
   Fewer than 5 sessions on a side: not enough data. Under 20%: no clear change.
6. **Pane.**
   "Global: Agent Review" opens it as a tab, or focuses the one of the workspace.
   The header has the period of the next scan, the project filter, what the results cover, and Scan or Cancel.
   The list groups the findings, each with its number and state; under it stand the groups that were not measured and the number of projects without a verify command.
   The right side shows the finding: what was counted, the suggestion, before and after, the actions, then the sessions and turns (at most 20 sessions with 12 turns each, and how many more).
   Under 760 px the pane shows the list or the right side; every page and the narrow right side have a back button.
   A turn of a session Mkrew knows opens that session, in the Chat view at that turn when it has one, and says why when it cannot; the name of any other session goes to the clipboard.
   The Assess page shows the agents, each excerpt with a check box, and the whole prompt; only "Send to agent" sends it.
   The Projects page filters the list and has per project "Allow excerpts" and the verify commands, and "Clear all data" with a question.
   Saving other verify commands scans again, because the old facts are gone.
   Keys: Up and Down select, Enter shows the finding in a narrow pane, Esc goes back, Tab reaches every control; every action is also a palette command "Agent Review: …".
7. **Not done.**
   `mk` commands, the phone page, scheduled scans, Codex file reads (it reads through shell commands).

### §20T Tools pane (outside the milestones, ADR 0151)

Small developer tools in a pane, so that a task such as formatting JSON does not need a web page or another app.
Spec: `docs/superpowers/specs/2026-12-30-dev-tools-design.md`.
Part 1 has seven tools; part 2 (Convert, QR code, Cron, Regex, Diff, Text, and files and HMAC in Hash) is not built.

1. **Opening.**
   The palette has "Tools: Open" for the list and one entry per tool.
   An entry uses the Tools pane of the shown tab, else splits right of the focused pane, else opens a tab.
   The `+` row and its `▾` menu make a new pane.
   A pane belongs to a workspace, so there is no entry without one.
2. **Pane.**
   The list has a search and the tools by group; Up, Down and Enter pick one.
   A tool has a header with its choices, the input and the output; Esc goes back to the list.
   The result follows the input after a pause of 150 ms, at once after a paste or a choice.
   An error names its line and column, and "Go to" puts the caret there; the last good result then fades with "From the earlier input" and cannot be copied.
3. **Tools.**
   - **JSON:** format, minify, escape, unescape.
     Only white space between tokens changes: key order, duplicate keys and the digits of numbers stay.
   - **Base64:** both alphabets, padding on or off; decoding reads all of them, and bytes that are not text show as hex.
   - **URL encode:** a component, or a form where a space is `+`.
   - **JWT decode:** header, payload, and `iat`, `nbf`, `exp` in local time; the signature is never verified, and the pane says so.
   - Base64, URL encode, JSON escape and Hash have a choice of LF or CRLF line ends, because the input keeps only the lines.
   - **Hash:** SHA-256, SHA-512, SHA-1 and MD5 of the UTF-8 text, and a field to compare with an expected value.
   - **Generate:** UUID v4 and v7, ULID, and secrets as hex, base64url or letters and digits, 1 to 100 at a time, from the operating system's random source.
   - **Timestamp:** Unix time (its unit follows from its size, or is chosen) or a date, in both directions; a date without an offset is local time.
4. **Limits.**
   An input is at most 5 MiB and a result at most 20 MiB; both refusals say so.
   Tools run off the UI thread, one run per tool of a pane at a time, and an older result is dropped.
5. **Privacy.**
   No tool uses the network or starts a program.
   What is typed stays in memory: it is not in the layout, a log, a toast or an error message, and it is gone when the pane closes or Mkrew quits.
6. **Not done.**
   Part 2, an HTTP client, tools on selected text, guessing the tool from the clipboard, history, and the tools in `mk` and `mk web`.
