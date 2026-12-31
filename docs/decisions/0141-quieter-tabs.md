# 0141 - Quieter tabs with a status icon

- Date: 2026-12-28
- Status: accepted (SPEC §10, §11, §14; replaces the tab chip of ADR 0106 and ADR 0116, amends ADR 0086 for tabs)
- Protocol: none. Migration: none.

## Context

The user found the tab chips too loud: every omp tab repeated the omp logo, the keyword badge was as strong as the title, and the tab said nothing about an agent that was idle, done or failed.
The user gave the measurements and colors of a flat design, and called the keyword the workspace key.
After seeing it, the user kept everything but the square, touching tabs: each tab is a pill again.
A window's strip holds the tabs of one workspace, so a real workspace key would be the same on every tab.

## Decision

- Each tab is a rounded pill with a faint outline and a gap to the next, in a title bar of 44 px. The active one has a fill, a stronger outline and medium weight.
- A status icon leads each tab with an agent: running, needs you, done, failed, idle. `TabStatus` gains `Done`, `Failed` and `Idle`.
- An agent's logo shows only while the window's tabs hold agents of more than one profile.
- The keyword on a tab is plain text in a color of its own: a fixed list gives common keywords the color of their topic, a hash picks any other's. The list comes from the keywords of the user's past sessions; codes of one project stay out of it. The status icon now carries the state, so the keyword's color no longer has to.
- The agent rows of the full sidebar have the same look (asked for after the tabs were done): pill, status icon, logo rule, keyword and ×, with the time at the right. `Theme::card_tab` moves the tab colors onto the card's ground. Terminal and RUN rows and the compact rail stay as they were.
- The × of an inactive tab lies over the end of its title on hover, so it takes no room at rest.
- The running arc turns one of 8 places per status tick (500 ms), one turn in 4 s.
  It steps with reduce motion on too, as the loading dots and the orbit mark do: it is a changing picture, not a transition.

## Rejected

- Square tabs that fill the bar with a separator between them: built first, and the user preferred pills.
- A smooth turn once a second, as first asked: each frame draws the whole window for as long as an agent works, which ADR 0086 removed. The user chose the stepped arc.
- A colored line along the active tab's top edge, as first asked: a straight line does not fit a round pill, and it repeated the keyword's color. The user found it unnecessary and left the choice open.
- The keyword in the workspace's color: every tab of a window would look the same.
- The given colors in every theme: they are made for a dark ground. Mkrew Light has darker ones, and derived themes move each color until it reads.

## Consequences

- While an agent works in a tab or a sidebar row on screen, the window redraws on every status tick.
  Corrected by ADR 0155: that tick notified the whole shell, so the cached panes did not reuse their paint; since then the arc redraws only the window's chrome and the sidebar.
- A tab that needs the user has no tinted fill any more; the icon alone says it.
- gpui 0.3.7 has no letter spacing, so the keyword has none.
