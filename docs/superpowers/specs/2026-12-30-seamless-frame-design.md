# Seamless frame: design

- Date: 2026-12-30
- Status: approved by the user
- Protocol: none. Migration: none. Settings: none.
- ADR: the next free number when the work merges (0149 today)

## 1. Goal

The user finds that the sidebar, the middle, the right panel and the tab bar do not read as one window.
After this change they read as one frame around one bright page, and the terminal stays the main thing on screen.

Success:

- The sidebar, the title bar and the right panel have the same ground.
- With the full sidebar open, the first tab starts at the left edge of the main area.
- Nothing that works today is lost, in every built-in theme.

## 2. Causes in the current UI

1. The sidebar and the title bar use `pane_gap` (`#0B0B0D` in Mkrew Dark), but the right panel uses `bg` (`#151518`) and a 1 px line (`render_right_panel` in `shell/inspector.rs`).
   The dark frame is an L that is open on the right.
2. The tabs start right after the workspace name, so the first tab sits above the sidebar and lines up with nothing below it.

## 3. What the user decided

- Direction A: one frame, one page of content.
- The tabs stay the pills of ADR 0141. The active tab does not join the terminal.
- The sidebar stays as it is: workspace cards (ADR 0062, ADR 0128) and outlined session pills (ADR 0141).
- On this computer the title bar's computer chip (ADR 0147) shows its icon only, so the left group fits in the default sidebar.
  Its tooltip says "This window works on this computer".
  Another computer's chip keeps its name, outline and dot.

## 4. Right panel

File: `crates/mkrew-ui/src/shell/inspector.rs`.

- The panel's ground is `theme.sidebar`, which equals `pane_gap` in every theme.
- The line between the panel and the panes is removed, on both sides (`[ui] panel_side`).
  The step from the frame to the page separates them, as it does for the sidebar.
- The line under the panel's icon tabs is removed, so the panel runs up into the title bar.
- With the panel on the left and the sidebar drawn (full or compact), a 1 px `divider` line separates the sidebar from the panel, because both have the same ground.
  With no sidebar there is no line.
- The resize grip keeps its place, size and hover look.
- The content of the Files, Session, Git, Schedules and Security tabs does not change, including the lines and fills inside them.

## 5. Title bar

File: `crates/mkrew-ui/src/shell/chrome.rs`, `render_title_bar`.

The left group holds the computer's name (when shown), the sidebar toggle and the workspace switcher.

| State | Where the tabs start |
| --- | --- |
| Full sidebar, left group fits in its width | At the sidebar's right edge |
| Full sidebar, left group is wider | Right after the left group; no text is cut to make room |
| Compact sidebar, hidden sidebar, or one window per workspace | As today |
| Detached window | As today |

- The alignment is a least width on a box around the left group, so the layout handles a wider group by itself.
  The width counts the macOS traffic light inset and the bar's own gap, so the first pill's left edge is the sidebar's right edge.
- The tabs follow while the sidebar is dragged.
- The rule before the tabs is not drawn while the full sidebar is open.
  In the other states it stays.
- The free room between the workspace switcher and the tabs drags the window, and a double click there acts as on the rest of the bar.
  It stays live while a dialog is open, like the existing drag area.
- With the panel on the left, the tabs still align with the sidebar, not with the panel's far edge.
- The right group and the window controls do not change.

The tabs lose the room they had above the sidebar: about 150 px in the user's screenshot.
They already shrink to `TAB_MIN_WIDTH` and then scroll, and that does not change.

## 6. Colors

No token changes its value unless a check below fails.

The panel's text now sits on `sidebar`, so `theme::problems()` also checks these on that ground:

- `text_subtle` (rule "meta text"), 4.5:1;
- `git_modified`, `git_untracked`, `diff_add_text` and `danger_text` (rule "diff lines"), 4.5:1;
- the `severity` colors (rule "severity"), 4.5:1.

If a built-in theme fails, only the failing color of that theme moves, by the least amount that passes.
For a generated theme this means that `sidebar` joins the grounds its color is made readable on.
A user's own theme file may now get the "Low contrast" badge; it still loads and works.

## 7. Not in scope

- The look of the sidebar, the tabs, the terminal, the Board and Docs.
- New settings, tokens, animations or shortcuts.
- Aligning the title bar's right group with the panel.

## 8. Risk

The frame and the terminal ground differ by only 1.08:1 in Mkrew Dark, so the panel's edge may be faint on a dim screen.
The sidebar's edge has the same contrast today.
If the screenshots show that the edge is hard to see, propose a line on both sides to the user; do not add one alone.

Another session may change `render_title_bar` for the computer chip (ADR 0147).
Read the current code again before the edit and before the merge.

## 9. Tests and checks

The app is native and has no `e2e/` folder, so there are no e2e case IDs.

Unit tests:

- The least width of the left group: full sidebar, full sidebar with the macOS inset, compact, hidden, and one window per workspace.
- `theme::problems()` stays empty for every built-in theme with the added grounds.

Smoke test with `scripts/smoke.ps1` on the hidden desktop, with screenshots in `docs/screenshots/`:

- Mkrew Dark and Mkrew Light: full sidebar with the panel on the right.
- The panel on the left, with the full sidebar and with the sidebar hidden.
- The compact sidebar.
- The narrowest sidebar (200 px) with a long workspace name: no text is cut by the alignment.
- In the first case, the first pill and the main area start at the same x, within 1 px.

The macOS inset and the window drag on macOS cannot be checked on this machine; they go to `docs/HUMAN_CHECKS.md`.

Then run the full verify script.

## 10. Documents changed with the code

- A new ADR that amends ADR 0109 and ADR 0117 for the right panel's line and ground.
- SPEC §10: where the tabs start.
- SPEC §14: the panel's ground, the removed lines, and the `sidebar` and `pane-gap` rows of the token table.
- `docs/HUMAN_CHECKS.md` and `docs/PROGRESS.md`.
