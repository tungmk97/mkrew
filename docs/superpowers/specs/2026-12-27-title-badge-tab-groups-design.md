# Title badge and tab groups

Status: approved by the user on 2026-12-27. Changed while planning: a group may have no color (gray), unpinning never lands inside a group, `tab.arrange` replaces `tab.move`, and GitHub CI is offered for the compile and the tests.

## 1. Goal

The user runs many agent tabs at once and wants to scan them faster.

1. A title such as `USAGE: Brainstorm the pane` shows `USAGE` as a badge, colored by the agent's status, in the tab area and in the left sidebar.
2. Tabs can be put in named, colored groups that collapse, as in Chrome and Edge.

Decided by the user on 2026-12-27:

- The badge color shows the agent status, not the keyword.
- Groups appear in the top tab area only, not in the sidebar.
- No app build and no test run on this machine, because drive C: is almost full. The user tests after the release.

## 2. Title badge

### 2.1 What counts as a keyword

A pure function `title_badge(title) -> Option<(&str, &str)>` splits a title into the keyword and the rest.
It matches when all of these hold:

- the text before the first `:` is 2 to 12 characters, starts with `A-Z` and holds only `A-Z`, `0-9`, `-` and `_`;
- a space follows the `:`;
- the rest is not blank after trimming.

Every other title is drawn as today: `Fix: login`, `http://localhost`, `USAGE:`, `A: b`.
The stored title never changes, so rename, search, tooltips and the drag chip keep the full text.

### 2.2 Where it shows

- Tab chips, in Space windows and detached windows, when the label is a session title or a name the user gave the tab. File, Diff, browser, database, meeting and E2E labels never get a badge.
- Agent rows of the full sidebar. Terminal rows keep `powershell · title`, and the compact rail has no titles.

### 2.3 Look

Order: icon, badge, rest of the title.
The badge drops the `:`.
It uses `font_size::META`, weight `MEDIUM`, `space::XS` side padding and the radius 4 token.
Its fill is `theme.tint(color)`, its 1 px border is `color`, and its label is `theme.text`, so the label stays readable in every theme.

| State | Color token |
|---|---|
| Working | `status_working` |
| Needs input | `status_needs_input` |
| Finished, not viewed yet | `status_done` |
| Everything else (idle, viewed, exited) | `text_subtle` |

A tab uses the status `tab_icons` already computes for its chip; a sidebar row uses `SessionRow::mark()`, plus `unseen` for finished.
The icon and the tooltip still state the status, so color is never the only signal.
The rest of the title truncates first, then the badge.

## 3. Tab groups

### 3.1 Behavior

- A group belongs to one workspace. It has a name (may be blank), one of the nine `WORKSPACE_COLORS` or no color (gray, the first swatch of every color row), and a collapsed flag.
- Its tabs always sit side by side. A group without tabs does not exist.
- The strip draws a label chip in the group color before the first tab, and a 2 px line in that color under the group's tabs. A blank name draws a colored dot.
- Clicking the label collapses or expands the group. Collapsed, the label shows the name and the number of tabs.
- The active tab stays drawn when its group is collapsed, so the strip always shows where the user is.
- A collapsed label shows the most urgent status of its hidden tabs: needs input, then finished, then working.
- Next / previous tab and "go to tab N" skip tabs hidden by a collapsed group.
- Pinning a tab takes it out of its group. Pinned tabs cannot join one.
- A new tab or a fork placed between two tabs of a group joins that group. Placed after the last one, it stays outside.

### 3.2 Menus

Tab menu, for unpinned tabs in a Space window:

- `Add to new group`: creates the group with the first color no group of the workspace uses, then edits its name inline.
- `Add to <name>`: one row per other group of the workspace. A blank name reads `Unnamed group`.
- `Remove from group`: for a grouped tab. It moves right after the group.

Group menu (right-click the label): `Rename`, `Collapse` / `Expand`, color swatches, `Ungroup`, `Close group`.
`Close group` uses the same close flow as `Close others`, including its question about running panes.

Command palette: `Tab: Add to new group`, `Tab: Remove from group`, `Tab: Collapse / Expand group`.

### 3.3 Drag and drop

The tab under the pointer decides, using the drop line that exists today:

- dropped beside a grouped tab, the dragged tab joins that group at that place;
- dropped beside an ungrouped tab, it is ungrouped;
- on a label, the left half means before the group and the right half means first in the group.

Dragging a label moves the whole group. It never lands inside another group: it goes to the nearer side.
"Move tab left / right" follows the same rules: a step past the edge of a group leaves it, and a step onto a group enters it.

### 3.4 Data

`TerminalTab` gains `group: Option<TabGroup>` with `#[serde(default)]`, where `TabGroup` is `{ id, name, color, collapsed }`.
Migration `0030_tab_group.sql` adds the nullable column `terminal_tab.tab_group`, holding that value as JSON.

One new request covers moving a tab, joining, leaving, moving a group, renaming, recoloring and collapsing.
It replaces `tab.move`, which only the UI used:

`tab.arrange { project_id, tabs: [{ tab_id, position, group }] }`

- It runs in one transaction and returns the changed tabs, each also broadcast as `tab.updated`.
- It is refused as `invalid_request`, with nothing written, when a tab is pinned and `group` is set, a tab is not in the project, or the color is unknown.
- When it writes a group, every tab of the project with the same group id gets the same name, color and collapsed flag. Two windows can therefore not leave a group half renamed.

Rules the store keeps:

- `set_tab_pinned(true)` clears the group. Unpinning keeps the position, except when that is inside a group: then the tab goes right after the group.
- `create_tab` with a position strictly between two tabs of one group gives the new tab that group.

The UI sorts unpinned tabs by the lowest position in their group, then by group id, then by position.
Groups therefore stay side by side whatever the stored positions are.

### 3.5 Alternatives not taken

- A `tab_group` table with its own list, requests and events: closer to a textbook schema, but it needs a second load path and a rule for deleting empty groups.
- Groups saved only by the UI in `windows.json`: no protocol change, but forks and new tabs made by the daemon could not join a group, and a second window could disagree.

### 3.6 Errors and edges

- Every edit shows at once through `Shell::send_edit` and goes back if the daemon refuses, with a toast.
- Group JSON that cannot be read loads as no group, with a warning in the log.
- A tab in a detached window keeps its group. Detached strips draw no labels, and the tab is not counted in the main strip's label.

## 4. Files

| Area | Files |
|---|---|
| Protocol 76 | `crates/mkrew-protocol/src/message.rs` |
| Store | `crates/mkrew-store/migrations/0030_tab_group.sql`, `crates/mkrew-store/src/lib.rs` |
| Daemon | `crates/mkrew-daemon/src/server.rs` |
| UI models | `crates/mkrew-ui/src/tabs.rs`, `optimistic.rs`, `palette.rs`, `context_menu.rs` |
| UI drawing | `crates/mkrew-ui/src/theme.rs`, `shell/pane_render.rs`, `shell/sidebar.rs`, `shell/widgets.rs`, `shell/reorder.rs`, `shell/menus.rs`, `shell/tabs.rs`, `shell/navigation.rs` |
| Docs | `docs/SPEC.md` §7, §10, §11, §14, `docs/decisions/0140-tab-groups.md`, `docs/HUMAN_CHECKS.md`, `docs/PROGRESS.md` |

The pull requests engine took protocol 75, ADR 0139 and migration 0029 while this was built, so this work has 76, 0140 and 0030.
The three numbers are checked again before the merge.

## 5. Checks

Tests are written with the code but not run here:

- `title_badge`: every example of 2.1;
- `Tabs`: groups stay side by side, joining and leaving by drop, moving a whole group, skipping collapsed tabs, pinning;
- store: migration on a populated database, group fields kept equal, a refused request writes nothing, a tab created inside a group joins it;
- protocol: round trip, and a tab without `group` still loads.

On this machine only `cargo fmt --all --check` and a read-through of the whole diff are done.
Neither proves that the code compiles.
The first compile is the release build, so a compile error would fail the release and need a fix and a new run.

After the release the user checks, in dark and light:

1. A title with a keyword shows the badge in the tab and in the sidebar, and its color follows working, needs input, finished and idle.
2. Create, name, recolor, collapse, ungroup and close a group.
3. Drag a tab in and out, and drag a whole group.
4. Restart Mkrew: groups, colors and collapsed state are back.

This is a native app without `e2e/e2e.config.ts`, so there are no e2e cases.

## 6. Not included

- Groups in the sidebar, in detached windows or across workspaces.
- Saved groups that can be reopened after closing.
- Automatic grouping by keyword.
- A setting for the keyword pattern.
