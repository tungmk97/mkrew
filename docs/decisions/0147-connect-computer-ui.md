# 0147 - Connect to another computer from the workspace switcher

- Date: 2026-12-30
- Status: accepted (amended by ADR 0149: this computer's chip is an icon only)
- Milestone: none (outside the milestone loop)

## Context

ADR 0089 gave Mkrew one window per computer over SSH, but the only ways to add one were Settings → Machines and a palette entry, and the user did not find them.
Save opened the machine's window without a check, so an SSH error showed away from the form that caused it.
Only a machine window named its computer, and the title set while drawing dropped even that name.

## Options

1. The workspace switcher - pros: it already answers "where do I work", nothing new in the title bar / cons: one click deep, hidden without a workspace; chosen.
2. A server icon in the title bar - pros: always visible / cons: a permanent control for a rare action; rejected.
3. A section in the sidebar - pros: the state is always in view / cons: takes session space and suggests that remote workspaces open in this window; rejected.

## Decision

- The switcher lists the other computers and ends with "Connect to a computer…"; the sidebar's empty state has the same button.
- One dialog serves the switcher, the empty state, the palette and Settings → Machines (also for Edit); the inline form is gone.
- The dialog checks the connection before it saves; "Save anyway" shows after a failure, for a computer that is off.
- Each check has its own id, so the answer to a cancelled one is dropped.
- An edit cannot change the name: the window's layout and viewed state are stored under it.
- An edited window that runs is asked to quit and opens again only if it is gone within 60 seconds: later, the user kept it open to work and closing it means closing it.
- Every window names its computer, in a chip that leads the title bar and in the OS title.

## Consequences

- No protocol change, no migration, no new theme token.
- A check starts the daemon on the other computer if none runs there, as every connection does.
- A cancelled check's `ssh` ends when its attempt returns (at most about 10 s for an unreachable host).
- To rename a computer, remove it and connect again.
- The smallest detached window is `TITLE_CHIP_MAX_WIDTH` wider, so its tabs keep the room they had without the chip.
- SPEC §10 and §14, README "Work on another computer" and HUMAN_CHECKS follow.
