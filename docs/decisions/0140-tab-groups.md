# 0140 - Tab groups

- Date: 2026-12-27
- Status: accepted (SPEC §5, §7, §10, §11, §14)
- Protocol: 75 to 76 (`tab.arrange` added, `tab.move` removed). Migration: `0030_tab_group.sql`.

## Context

A workspace with many agent tabs has one long strip.
Tabs can be reordered and pinned, but not kept together by topic.
The user asked for groups as in Chrome and Edge.

## Decision

- The whole group (`id`, `name`, `color`, `collapsed`) is stored on each of its tabs, as JSON in `terminal_tab.tab_group`.
  A group without tabs does not exist, so nothing has to delete an empty one.
- `tab.arrange` sets the place and the group of several tabs, all or nothing.
  It covers moving, joining, leaving, renaming, recoloring and collapsing, and replaces `tab.move`, which only the UI used.
- The store keeps the copies equal: a group value written through one tab goes to every tab of that group.
- The store keeps groups whole: a new tab placed between two tabs of a group joins it, and a tab unpinned into the middle of one goes right after it. Pinning takes a tab out of its group.
- The tab under the pointer decides the group of a dropped tab. A dragged label moves its whole group and never splits another one.
- The active tab stays drawn when its group is collapsed. Chrome moves to another tab instead; here the running agent the user looks at must not vanish.

## Rejected

- A `tab_group` table with its own list, requests and events: a second load path, and a rule for empty groups.
- Groups saved by the UI only: a fork or a new tab made by the daemon could not join one, and two windows could disagree.

## Consequences

- Changing a group sends one `tab.updated` per tab of it.
- A group belongs to one workspace. The strip of a detached window draws no labels; its tabs keep their group and show it again when they come back.
