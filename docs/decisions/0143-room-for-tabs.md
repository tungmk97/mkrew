# 0143 - Room for tabs: a short "need you" chip and an optional Run button

- Date: 2026-12-28
- Status: accepted (SPEC §10, §20.0; amends ADR 0054 and ADR 0115)
- Protocol: none. Migration: none.

## Context

With a window per workspace the title bar holds the tabs and the right group.
The "need you" chip (`● 2 need you · 3 workspaces`) and the Run button took room the user wants for tabs.

## Decision

- The "need you" chip is a bell and a number. Its tooltip has the old text, and a click still lists the sessions.
- `[ui] run_button` shows the Run button. It is off by default, with a switch on Settings → General, and applies live.
- Hidden means hidden: the button does not come back while commands run. The command palette has Start all, Restart all, Stop all, Show Run tab and Setup, and the sidebar keeps its RUN group.

## Consequences

- After the update the Run button is gone for everyone until it is switched on.
- With a window per workspace there is no sidebar, so with the button hidden only the Run tab shows that commands run.
