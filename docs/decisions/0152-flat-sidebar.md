# 0152 - A flat sidebar

- Date: 2026-12-31
- Status: accepted (SPEC §10, §11, §13, §14; replaces the cards and stripes of ADR 0062 and the sidebar rows of ADR 0141, amends ADR 0020, ADR 0064, ADR 0106 and ADR 0149 for the sidebar)
- Protocol: none. Migration: none.

## Context

The full sidebar was cards inside cards: a workspace card with a colored stripe, and a bordered pill for every agent in it.
The titles had little room.
Every keyword had a color of its own that meant nothing, and a session that needed the user looked almost like one that was done.
The user gave a flat design with its measurements and colors.

## Decision

- The full sidebar is one flat list (`Sidebar::place`, `Placed::items`, `SidebarItem`) drawn with GPUI's `list`.
  Open workspaces come first, then a line, then the collapsed ones and the "N empty workspaces" row.
  Alt+1 to 9, ↑/↓ and Next / Previous workspace walk the same order.
- A workspace's color shows on its avatar only.
  Keys were one grey; since 2027-01-01 a key has the color it has on a tab (`TabColors::keyword`), because the user wants a session to look the same in both places.
- A row's icon has one meaning (`RowStatus`): amber dot for needs you (asks for input, or finished and not viewed), arc for working, check for finished and viewed, ring for idle.
  An agent that finishes by going idle counts as finished, also after it was viewed.
- A workspace's header counts what needs the user and what works, else says `idle`. Under the pointer it shows New session, Pin and More instead.
- The row's time is one unit (`24m`, `3h`, `1d`) in every state. The exact time is in its tooltip.
- The search field always shows. The footer's button opens the next session that needs the user, and hides without one.
  It shows its shortcut only when that is short (⌘J): `Ctrl+Shift+I` would cut the label at the default width, so there it is in the tooltip.
- The design's colors are `SidebarColors::DARK`, used by Mkrew Dark. Every other theme derives the same roles from its own ground and text.
- On macOS the search is ⌘K and the next session is ⌘J, instead of ⌘0 and ⇧⌘I.

## Rejected

- An Archive button: a session has no archive, only `session.remove`. The user chose Close only.
- Ctrl+K and Ctrl+J on Windows and Linux: a terminal needs both (delete to the line's end, new line). The user kept Alt+0 and Ctrl+Shift+I.
- A smooth arc, one turn a second: ADR 0141 already turned it down, because each frame draws the window for as long as an agent works. The user kept the stepped arc.

## Consequences

- An agent's logo no longer shows in the full sidebar; the peek names the agent.
- Terminals have no group label; their rows read `powershell · title`.
- A session that exits leaves the list (ADR 0033), so only run commands show the failed look.
- In Mkrew Dark the sidebar (#141414) is lighter than the frame of ADR 0149, the title bar and the right panel (#0B0B0D), and almost the same as the page (#151518).
  In every other theme it is on the frame.
- The design's greys for times and counts read between 3:1 and 4.5:1 in Mkrew Dark. Derived themes reach 4.5:1.
- The compact rail is unchanged.
- gpui 0.3.7 has no letter spacing, so the keys have none.
