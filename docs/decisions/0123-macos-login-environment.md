# 0123 - Login shell environment for agents on macOS

- Date: 2026-12-05
- Status: accepted (SPEC §20L, amends ADR 0100 item 7)
- Protocol: unchanged. Migration: none.

## Context

An app opened from Finder or the Dock gets launchd's environment, not the terminal's.
ADR 0100 took only the login shell's `PATH` and gave it to the agents the daemon starts.
A variable the user exports in `.zshrc`, such as `ANTHROPIC_API_KEY` or `ANTHROPIC_BASE_URL`, never reached an agent started with the + button.
The same agent typed in a Mkrew shell worked, because that shell is a login shell and runs `.zshrc` itself.
On Windows the user's variables live in the registry and every process inherits them, so the bug was macOS only.

## Decision

- The one login-shell probe (`mkrew_core::login_path`) prints the whole environment (`/usr/bin/env -0` between markers) instead of `$PATH`.
- `PWD`, `OLDPWD`, `SHLVL`, `_` and the probe's own flags are dropped; `PATH` is merged before the process's own as before.
- `launch::command` sets every variable of that environment on the agents, shells and AI helper commands the daemon starts.
  The profile's `env` and Mkrew's session variables are set after it, so they win.
- Every other caller still gets only the `PATH` (`login_path::path`).
- When the shell fails or times out, nothing is set and the process's own environment is used, as before.

## Consequences

- Agents started from the + button see the same variables as in Terminal, as VS Code and Zed do for their terminals and tasks.
- A variable the rc files derive from a terminal (for example `GPG_TTY=$(tty)`) holds the probe's value; a Mkrew shell runs its rc files again and sets its own.
- Variables the user changes in `.zshrc` reach new agents after Mkrew restarts, as with `PATH`.
