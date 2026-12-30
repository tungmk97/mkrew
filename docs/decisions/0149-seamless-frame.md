# 0149 - One frame around the page

- Date: 2026-12-30
- Status: accepted (SPEC §10, §14; amends ADR 0109 and ADR 0117 for the right panel, ADR 0147 for this computer's chip)
- Protocol: none. Migration: none.

## Context

The user found that the sidebar, the middle, the right panel and the tab bar did not read as one window.
The sidebar and the title bar were on the frame color, but the right panel was on the page color behind a line, so the frame was open on the right.
The tabs started right after the workspace name, above the sidebar, and lined up with nothing.

## Decision

- The right panel sits on the frame color, like the sidebar and the title bar.
  It has no line to the panes and none under its icon tabs.
- With the panel on the left, a 1 px line parts it from the sidebar, because both have the same color.
- A tab without panes is on the page color, not on the frame color, so the frame is visible there too.
- Lines on the frame use `Theme::frame_line` (`layer[1]`), not `divider`: in light themes `divider` on the frame reads 1.01 to 1.06:1.
- The panel's search fields are filled with the page color: `text_subtle` on a translucent fill over the frame falls to about 4.0:1 in light themes.
- While the full sidebar is open, the tabs start at its right edge and follow it when it is dragged.
  A left group wider than the sidebar pushes the tabs on; no text is cut for the alignment.
- The rule before the tabs is not drawn while the full sidebar is open.
- On this computer the computer chip shows its icon only, with the words in its tooltip, so the left group fits in the default sidebar.
  Another computer's chip keeps its name, outline and dot.
- The contrast rules check the panel's text on the frame color.

## Rejected

- One flat color with lines only: the terminal would stand out less.
- Three floating panels with gaps: ADR 0109 removed those gaps at the user's request.
- An active tab that joins the terminal: the user kept the pills of ADR 0141.
- A flat sidebar without cards: the user kept the cards of ADR 0062.

## Consequences

- The tabs lose the room they had above the sidebar.
- The panel's edge has the contrast of the sidebar's edge, 1.08:1 in Mkrew Dark.
- A theme file whose meta text, git or severity colors do not read on its frame color now gets the "Low contrast" badge.
