<picture>
  <source media="(prefers-color-scheme: dark)" srcset="icon/mkrew-1-lanes/lockup-dark.svg">
  <img alt="Mkrew" src="icon/mkrew-1-lanes/lockup-light.svg" height="48">
</picture>

# Mkrew

A lightweight native desktop app to dispatch tasks to many coding agents (Claude Code, Codex,
Oh My Pi, …) across many projects, watch their state, and know instantly which agent needs you.
Reading and editing code happens in [Zed](https://zed.dev); Mkrew only orchestrates.

Mkrew has three programs that must sit in the same folder:

| Program | What |
| --- | --- |
| `mkrew` | the desktop app |
| `mkrew-daemon` | runs the agents (PTYs, state, database); started by `mkrew`, or with `mk daemon start` |
| `mk` | command-line client; agent hooks call it too, so it must be on your `PATH` |

Agents keep running when you close the window: they live in the daemon.

## Install

You need the agents you want to use (`claude`, `codex`, `omp`) installed and logged in, and
optionally Zed with its `zed` command on your `PATH` (for "Open in Zed").

### Windows (setup .exe)

Run `mkrew-<version>-x64-setup.exe`. The first page asks:

- **Install for me only**: no admin password; installs to `%LOCALAPPDATA%\Programs\Mkrew\` and
  adds `bin\` to your user `PATH`.
- **Install for all users**: asks for an admin password (UAC); installs to
  `C:\Program Files\Mkrew\` and adds `bin\` to the system `PATH`.

Both create a Start Menu shortcut "Mkrew" and an entry in Settings → Apps for uninstalling. Setup
and uninstall stop a running daemon first. Silent install: add `/VERYSILENT` plus `/CURRENTUSER`
or `/ALLUSERS`. Open a new terminal afterwards so the new `PATH` applies.

### macOS (app)

Unzip `mkrew-<version>-macos-arm64.zip` and drag `Mkrew.app` to `/Applications`.
Run it from `/Applications` rather than Downloads: macOS runs a quarantined app from a read-only temporary copy there. Mkrew follows that copy to the real app, so the update and the `mk` link still work, but opening it from `/Applications` is the simplest.
Releases built with an Apple Developer ID are signed and notarized, so they open with a double-click.
A build without it (a fork, or a release made before the repository had its Apple secrets) is ad-hoc signed, and Gatekeeper blocks the first open.
Run `xattr -dr com.apple.quarantine /Applications/Mkrew.app`, or open the app once and go to System Settings → Privacy & Security → Open Anyway.
On macOS 15 and later "right-click → Open" no longer works for this; on macOS 14 and older it does.
Mkrew asks your login shell for its `PATH` (the list Terminal has), so `claude`, `codex` and `zed` are found when you open the app from Finder or the Dock.
For `mk` in a terminal use the palette entry "Global: Install mk command": it links `/usr/local/bin/mk`, or `~/.local/bin/mk` when that folder is not writable.
Cmd+Q quits Mkrew.
The red button only hides it (like Cmd+H) and the Dock icon brings it back; set `[ui] close_to_tray = false` to make the red button quit.

### Linux (tar.gz)

```bash
tar -xzf mkrew-<version>-<os>-<arch>.tar.gz
mkdir -p ~/.local/opt && mv mkrew-<version>-<os>-<arch> ~/.local/opt/mkrew
# Add the bin folder to PATH (put this line in ~/.bashrc, ~/.zshrc, …):
export PATH="$HOME/.local/opt/mkrew/bin:$PATH"
mkrew
```

The archive holds `bin/{mkrew,mk,mkrew-daemon}`, `agents/*.toml` (reference copies of the sample
profiles) and this README.

### Updates

Mkrew checks GitHub for a new release when it opens and every 6 hours. A new version shows an
arrow button in the title bar: click it, confirm, and Mkrew installs it, reopens, and agent panes
resume their conversation (shells do not come back). Windows needs no admin for a "for me only"
install. An old MSI install cannot update itself: uninstall it and run the setup once.

### From source

Needs stable Rust (selected by `rust-toolchain.toml`). Windows: the MSVC toolchain and
Visual Studio Build Tools with "Desktop development with C++". Linux: the system libraries GPUI
needs (the same ones as building Zed).

```bash
cargo install --locked --path crates/mkrew-ui       # mkrew
cargo install --locked --path crates/mkrew-cli      # mk
cargo install --locked --path crates/mkrew-daemon   # mkrew-daemon
```

All three land in `~/.cargo/bin`, which rustup already puts on your `PATH`. Release packages:
`bash scripts/package.sh` (tar.gz; `--app` on macOS for the app zip) or
`pwsh scripts/package-setup.ps1` (setup .exe, needs Inno Setup 6).

### Releasing

Bump `version` in the root `Cargo.toml`, build once (`cargo build`) so `Cargo.lock` follows, commit
both, then `git tag vX.Y.Z` and push the commit and the tag (the release build uses `--locked`).
The Release workflow builds the Windows setup, the macOS app and the Linux tar.gz and publishes
the release; running copies of Mkrew offer it within 6 hours.
Agents do all of this with the `mkrew-release` skill (`.claude/skills/mkrew-release`).

### Work on another computer

The other computer needs Mkrew installed, an SSH server and this computer's public key in its `authorized_keys`.
SSH server: Windows: Settings → System → Optional features → OpenSSH Server; macOS: Remote Login; Ubuntu: `sudo apt install openssh-server`.
Add the key with `ssh-copy-id`, or append it by hand; Tailscale SSH also works.
`ssh <host> mk --version` must work from this computer without a password prompt.
Linux: `~/.bashrc` often skips non-interactive shells, so set the machine's *mk path* (for example `~/.local/opt/mkrew/bin/mk`) under Advanced in the dialog below, or later with Edit in Settings → Machines.
Keep Mkrew (or `mk daemon start`) running at login on the other computer, so its daemon has your full `PATH` for agents.
Then open the workspace menu in the title bar → Connect to a computer….

## Configure agents

### Agent profiles

Each agent is a TOML file in the agents folder of the config directory (see
[Files and folders](#files-and-folders)); the file name is the profile id. On first start the
daemon writes the samples `claude.toml`, `codex.toml`, `omp.toml`, `copilot.toml`, `shell.toml`
and `fake.toml` (a fake agent for tests) there. It never overwrites a file you edited, but recreates
a deleted sample on every start. Profiles are read each time a session starts, so edits apply to
the next session.

A new agent needs only a new file, e.g. `aider.toml`:

```toml
name = "Aider"
command = "aider"
args = []
prompt_mode = "type"     # "arg": prompt as last argument · "type": typed in when ready · "none"
env = {}
resume = ""              # e.g. "claude --resume {session_id}"; empty = no resume

[state]
mode = "screen"          # "hook" | "screen" | "hook+screen"
idle_after_ms = 3000
needs_input_patterns = ['(?i)\(y/n\)']
```

Unknown keys and invalid regexes are errors. `kind = "shell"` makes a plain shell profile
(omit `command` to use `%COMSPEC%` / `$SHELL`). The full format is in
[SPEC §6](docs/SPEC.md#6-agent-profiles--agent-state).

### Hooks (exact status for Claude Code, Codex, Oh My Pi and Copilot)

Without hooks Mkrew guesses the state from the screen. With hooks the agent reports "working",
"needs input" and "done" itself, and its session id, so a pane can resume its conversation after
`mk daemon stop` or a reboot:

```bash
mk integration install claude    # adds hooks to ~/.claude/settings.json
mk integration install codex     # sets notify in ~/.codex/config.toml
mk integration install omp       # writes ~/.omp/agent/extensions/mkrew.ts
mk integration install copilot   # writes ~/.copilot/hooks/mkrew.json
mk integration status claude
```

If your own profile has no `resume` line, `install` prints the line to add.

`CLAUDE_CONFIG_DIR` and `CODEX_HOME` move those files as usual. Install backs the file up
(timestamped `.bak`), merges instead of overwriting and can run again safely. Codex runs only
one `notify` program, so install refuses when `notify` is already set to another one; remove it
first. The omp and Copilot files belong to Mkrew: install writes the whole file (a different one
is backed up first) and uninstall deletes it; `PI_CODING_AGENT_DIR` and `COPILOT_HOME` move them.
The hooks call `mk hook …`, which does nothing when the agent runs outside Mkrew.

### Limits chip

When one of your Claude or Codex limit windows (5 hours or weekly) is at 80% or more, a chip shows in the top bar, for example `⚠ Claude 5h 84%`.
It is amber from 80% and red from 95%.
Hover it to see every window with its reset time; click it to open Settings.
With nothing at 80% there is no chip.
Codex limits come from its transcript after a turn.
Claude limits need its status line: `mk integration install claude` sets Claude Code's `statusLine` to `mk statusline`, which reports the limits to Mkrew and then runs the status line you had before (saved as `claude-statusline.json` next to `settings.json`; `mk integration uninstall claude` puts it back).
Without a Claude subscription login (an API key), or with an older Claude Code, Claude sends no limits and the chip stays absent for Claude.
Run `mk integration install claude` again after updating Mkrew to get the status line.

### Workspaces, default agent and Run button

- Add a project folder as a workspace: "Add workspace" in the sidebar (`Ctrl+Shift+K`) or
  `mk project add <path> [--name N]`.
- Default agent: in the workspace menu pick "Default agent for new panes". New agent panes and
  tasks without their own agent use it.
- Run button (in the top bar, before Board; hidden until you switch it on in Settings > General > Run button, the command palette has the same Run commands): the first click opens "Run setup", where each command
  gets a name, a folder (relative to the workspace), the command, an optional env file (e.g.
  `.env`) and extra `KEY=VALUE` lines. After that one click runs every command, each in its own
  pane of the "run" tab; ↻ restarts, ■ stops, ▾ controls one command. Ports the servers print
  (`http://localhost:5180`, `port 8080`) show on the button. `mk project update <project>
  --run-autostart on` runs them whenever the daemon starts.
  From a terminal: `mk project run <project> [name]`, `mk project restart <project> [name]`,
  `mk project stop <project> [name]`.

## Daily use

- **Sidebar**: workspaces with each session's status; `Ctrl+Shift+I` jumps to the next session
  that needs you.
- **Terminals** (`Ctrl+Shift+1`): tabs split into panes, each an agent, a shell, a file or the diff. New agent tab
  `Ctrl+Shift+A`, shell tab `Ctrl+Shift+T`, new note `Ctrl+Alt+N`, split `Alt+Shift+=` / `Alt+Shift+-`.
  Hover the `+` after the tabs for the quick row (agent, shell, note, more).
  Drag a file, a tab, a pane or a `+` item onto any edge of a pane to split it there.
- **Chat view**: an agent pane (Claude Code, Codex, Oh My Pi) has a `Terminal | Chat` switch in its header; `Ctrl+Alt+T` flips it.
  Chat shows the conversation as messages, tool calls that open to their arguments and result, the plan, a question card and the running subagents, with the composer under it (Enter sends, Shift+Enter adds a line).
  The terminal keeps running underneath. `[ui] chat_default = true` opens agent panes in Chat.
- **Task board** (`Ctrl+Shift+2`): new task `Ctrl+Shift+N`, run it `Ctrl+Enter`.
- **File tree** (`Ctrl+Shift+3`, in the right panel), the **file pane** (a click opens a file as a tab, a drop on a pane opens it there) and **Git**
  (`Ctrl+Shift+4`, its diff opens as a tab or pane, `Ctrl+Shift+7`): browse files, diff against the base
  branch, stage, commit, comment on diff lines. Find a file `Ctrl+Shift+O`, search the text of the files `Ctrl+Alt+Shift+F`; "Open in Zed"
  `Ctrl+Shift+Z`.
- **Docs** (`Ctrl+Shift+5`): review Markdown plans, comment on passages and send the comments
  back to the agent session that wrote them.
- **Palette** `Ctrl+Shift+P`: every command, your sessions, files, text in files, branches (switch) and commits, with scope tabs (Tab / Shift+Tab); plus actions without a shortcut.
- **macOS**: the shortcuts use Cmd (⇧⌘P for the palette, ⌘, for settings); Settings → Keyboard shows every key, and SPEC §13 "macOS defaults" lists them.
- **Prompt boxes** (the composer, `Ctrl+Shift+Enter`, and the New task Prompt):
  type `/` at the start of a line or after a space to pick one of the agent's own commands, skills and plugin commands (Claude Code, Codex, Oh My Pi, Copilot), as its terminal would list them.
  Type `@` to pick a file.
  If an agent's CLI is not recognised, set `cli = "claude"` (or `codex`, `omp`, `copilot`) in its profile; `[slash] hide` and `[[slash.add]]` fix single rows.
  Prompts: Settings → Prompts (`Ctrl+,`, or the palette's "Global: Manage prompts…") adds, edits, renames and deletes your prompt library.
  Insert one from the composer's Prompts menu or the New task dialog's "From prompt…".
- **Tools**: small developer tools in a pane: JSON format and check, Base64, URL encode, JWT decode, hashes, UUID, ULID and secrets, timestamps.
  Open one from the palette (`Tools: …`) or the `+` row. They work without a network, and nothing you type there is saved.
- **Shortcuts**: `Ctrl+,` opens Settings; its Keyboard page lists every command and rebinds it, applied at once.
  Your choices are saved in `keymap.toml` in the config directory.
  Defaults: [SPEC §13](docs/SPEC.md#13-ui-keyboard-shortcuts).
- **Themes**: Settings → Appearance shows every theme as a card; hover to preview, click to keep.
  To add your own, save a `.toml` file in the `themes/` folder of the config directory (the page has "New theme from current" and "Open themes folder"); it shows up within a second.
- **Without the UI** (also over SSH):

  ```bash
  mk daemon start                      # the app starts it for you; without the UI, start it here
  mk session list
  mk attach <session-id>               # detach with Ctrl+]
  mk task add <project> "Fix the flaky test" --prompt "Fix tests/flaky.rs" --agent claude
  mk task run <task-id>
  mk daemon status                     # also prints the data directory
  ```

  All commands: `mk --help` and [SPEC §9](docs/SPEC.md#9-cli-mk).

## Use Mkrew from your phone

`mk web` serves a small page for your phone (or any browser) to see which sessions need you,
answer them and start new agents, while the agents keep running on this PC. It uses
[Tailscale](https://tailscale.com) (the free Personal plan is enough) so nothing is open to the
internet.

1. Install Tailscale on this PC and on the phone, signed in to the same account. In the
   Tailscale admin console, under DNS, turn on MagicDNS and HTTPS Certificates.
2. In Mkrew open the command palette (`Ctrl+Shift+P`) and pick "Global: Phone access…", then click **Start**. The first time, also click **Set up**: it runs
   `tailscale serve --bg 8787`, which Tailscale remembers across reboots.
3. Scan the QR code with the iPhone camera (or click **Copy link** and send the link to yourself,
   e.g. in Notes). On iPhone: Share → Add to Home Screen.

Phone access comes back whenever the Mkrew daemon starts, which opening Mkrew does, and it keeps
running when the Mkrew window is closed. To have it right after you log on, without opening
Mkrew, add a Task Scheduler task: trigger "At log on", action `mk.exe daemon start`. Do not
schedule `mk.exe web` itself: it fights the daemon's own `mk web` for port 8787 and **Stop** does
not stop it. **Stop** in the same dialog cuts the phone off at once. The phone never changes a
session's size. The view button on a session cycles **Fit** (the font shrinks to the width),
**Zoom** (the rows fill the height; pan sideways) and **Read** (the text, wrapped to the phone).
Lost the phone or shared the link by mistake? Click **Stop**, run `mk web --new-token` and stop it
again with `Ctrl+C`, then click **Start**: old links stop working.

### Notifications on the phone

Want a notification when an agent needs you while you are away from the desk?

1. In the Phone access dialog, next to **Phone notifications**, click **Turn on**. With this on, this PC
   sends a short, encrypted message to your phone's push service (Apple on iPhone, Google on Android
   Chrome) when an agent needs you or finishes. Only your phone can read it.
2. On the iPhone (iOS 16.4 or newer): remove the old Mkrew icon from the Home Screen if it is there, open
   the link in Safari, then Share → Add to Home Screen, and open Mkrew **from that icon**. The bell only
   works in that Home Screen app, not in a Safari tab.
3. Tap the bell at the top of the Sessions list and allow notifications.

The same `[notify]` switches and the 30-second limit as the desktop notification apply.
`mk web --new-token` also forgets all phones.

## Uninstall

1. Remove the agent hooks (only Mkrew's entries are removed and a `.bak` copy is kept; the omp and
   Copilot files belong to Mkrew and are deleted):

   ```bash
   mk integration uninstall claude
   mk integration uninstall codex
   mk integration uninstall omp
   mk integration uninstall copilot
   ```

2. Stop the daemon (this ends running agent sessions): `mk daemon stop`.
3. Remove the programs:
   - Windows: Settings → Apps → Installed apps → Mkrew → Uninstall (removes the files, the
     `PATH` entry and the shortcut).
   - tar.gz: delete the extracted folder and its `PATH` line.
   - macOS: drag `Mkrew.app` to the Trash, and delete the `mk` link if you made one (`rm -f /usr/local/bin/mk ~/.local/bin/mk`).
   - From source: `cargo uninstall mkrew-ui mkrew-cli mkrew-daemon`.
4. Optionally delete your data and settings (below).

## Files and folders

| | Windows | Linux | macOS |
| --- | --- | --- | --- |
| Config (`agents/`, `keymap.toml`, `themes/`) | `%APPDATA%\mkrew\` | `~/.config/mkrew/` | `~/Library/Application Support/mkrew/` |
| Data (`mkrew.db`, `logs/`, `sessions/`, `backups/`) | `%APPDATA%\mkrew\` | `~/.local/share/mkrew/` | `~/Library/Application Support/mkrew/` |

`MKREW_CONFIG_DIR` and `MKREW_DATA_DIR` override them. The daemon listens on the named pipe
`\\.\pipe\mkrew-<username>` (Windows) or `$XDG_RUNTIME_DIR/mkrew.sock` (else in the data
directory).

## Performance

Measured on Windows 11 with release builds (`bash scripts/measure.sh`, Windows:
`pwsh scripts/measure.ps1`); details in
[`docs/decisions/0009-non-functional-measurements.md`](docs/decisions/0009-non-functional-measurements.md).

| | Target | Measured |
| --- | --- | --- |
| Window first frame (daemon running) | < 500 ms | 370 ms |
| Idle CPU, 6 sessions open | < 1% of the machine | 0.14% of 16 threads: UI ~2% of one core (an empty GPUI window alone is 1.25–2%), daemon 0% |
| Memory, 6 sessions open | UI < 150 MB, daemon < 50 MB | UI 60–109 MiB, daemon 19–24 MiB |
| 6 panes flooding output | input < 16 ms, flat RAM, daemon < 1 core | p95 0.5 ms round trip / 8.5 ms per output batch, flat RAM, 0.8 core |
| Git status, 10,000-file repo | < 150 ms | 98 ms |

## Development

The full spec is [`docs/SPEC.md`](docs/SPEC.md). This repository is built by coding agents, one
task per session: see [`docs/BUILD_KIT.md`](docs/BUILD_KIT.md) for how the loop works and
`AGENTS.md` for the conventions. Checks: `bash scripts/verify.sh` (Windows:
`pwsh scripts/verify.ps1`).
