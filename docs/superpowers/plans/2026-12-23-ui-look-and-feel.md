# UI look and feel polish Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make every area of Mkrew look calmer and more consistent without changing what anything does.

**Architecture:** Change the shared layer first (dark grounds in `theme.rs`, four shared widgets in `widgets.rs`), so most screens improve through their existing calls.
Then fix the screens that draw their own version of a shared control.
Handlers, element ids, key bindings and pure models stay as they are.

**Tech Stack:** Rust, GPUI, theme tokens in `crates/mkrew-ui/src/theme.rs`, Lucide icons in `crates/mkrew-ui/src/icons.rs`.

**Spec:** No separate spec. The source is the user's request of 2026-12-23: "scan whole application and improve look and feel everywhere, just change the UI, don't change functionality; no need to rebuild and test; no need to follow the current original design". The current design system is `docs/SPEC.md` section 14.

## Global Constraints

- Visual changes only: no handler, element id, key binding, protocol, setting or pure-model behavior changes.
- **No build and no tests** (user's instruction, drive C: is nearly full). Never run `cargo build`, `check`, `clippy`, `test`, `insta`, `scripts/verify.*` or `scripts/smoke.ps1`, and do not start rust-analyzer: each of them writes to `target/`.
- The only allowed checks are `cargo fmt --all -- --check` (it parses the files and writes nothing), `grep` and reading the diff.
- The code is therefore not compiled by this plan. Every report must say so.
- Do not touch `crates/mkrew-ui/src/chat.rs` or `src/shell/chat_view.rs`. (`thread_panel.rs` was off limits too until its session committed in `4f21b39b`; Task 9 changes one chevron in it.)
- Every color, spacing, radius and font size comes from `theme.rs`. Spacing scale 4 / 8 / 12 / 16 / 24 / 32.
- Never call `.hover(`, `.active(` or `.cursor_pointer()` outside `shell/widgets.rs` and `pressable.rs`. `group_hover` is allowed.
- Body and meta text keep at least 4.5:1 contrast in all 24 built-in themes.
- ADR number is **0128**: `docs/superpowers/plans/2026-12-20-schedules.md` already reserves 0127.
- Never use an em dash in new text. Put each full sentence of Markdown on its own line.
- Commit as `tungnv975@gmail.com`, no co-author line, only the files of the task. Never push.

## Review Focus

No test is run, so each line is pinned by a manual check that Task 10 adds to `docs/HUMAN_CHECKS.md`.

1. A long git or hook error in the narrow right panel: `error_note` wraps, nothing is cut or pushed out.
2. `[ui] font_size = 18`: check boxes, header rows and the zoom badge grow with the text and do not clip.
3. The sidebar at its 200 px minimum with a pinned workspace that has a working and a waiting agent: the name truncates, the marks stay whole.
4. A disabled check row (worktree locked, broadcast busy): still reads as disabled with the new filled box.
5. A light theme and a palette theme such as Nord: the borderless workspace card still stands apart from the sidebar.

## File Map

| File | Responsibility in this plan | Task |
| --- | --- | --- |
| `crates/mkrew-ui/src/theme.rs`, two theme snapshots, `terminal_runs` snapshot | Softer dark grounds | 1 |
| `crates/mkrew-ui/src/shell/widgets.rs` | `toggle_icon_button`, `check_box`, icon in `empty_state`, icon in `pin_mark` | 2 |
| `sidebar.rs`, `inspector.rs`, `pane_render.rs` | Navigation, badges, panel | 3 |
| `cards.rs`, `jira.rs`, `docs.rs`, `file_pane.rs` | Board, Jira, Docs and Files | 4 |
| `git_render.rs`, `git_rows.rs`, `comments.rs`, `cards.rs` | Errors and marks | 5 |
| `db_grid.rs`, `db_execute.rs` | Database pane | 6 |
| `composer.rs`, `slash.rs`, `navigation.rs` | Pickers and palette | 7 |
| `task_dialog.rs`, `ports.rs`, `phone_access.rs`, `phone_dialog.rs`, `machines.rs`, `history.rs` | Dialogs and Settings | 8 |
| the files listed in Task 9 | One look for rows, chips, toggles and errors | 9 |
| `docs/HUMAN_CHECKS.md`, `docs/PROGRESS.md` | Checks for the human, final review | 10 |

Paths without a folder are in `crates/mkrew-ui/src/shell/`, except `phone_dialog.rs`, which is in `crates/mkrew-ui/src/`.

In the diffs, `-` lines are the exact current code and `+` lines the replacement.
Line numbers are those of commit `9f31a93a`.

**Rejected after checking:** a `warning_bg` fill for the limits chip and the sidebar's `? N` mark.
The amber text would read 4.18:1 on Nord, 4.29:1 on Everforest Dark and 4.37:1 on Dracula, below 4.5:1.

---

### Task 1: Softer dark grounds

Today's frame is almost pure black (`050506`), which makes the sidebar look like a hole beside the panes.
The new steps are `0B0B0D` frame, `151518` page, `1B1B1F` panel, `27272B` raised.
Everything mixed from a ground is recomputed with the rules in `theme.rs`.
A script with the formulas of `theme::problems` found no broken rule for Mkrew Dark or Tern Dark (frame against page 1.079:1, floor 1.06:1).
Palette themes and both light themes do not change.

**Files:**
- Create: `docs/decisions/0128-calmer-look.md`
- Modify: `crates/mkrew-ui/src/theme.rs:291-296,1390-1500,1609-1653,3350`
- Modify: `crates/mkrew-ui/src/snapshots/mkrew_ui__theme__tests__mkrew_dark.snap`
- Modify: `crates/mkrew-ui/src/snapshots/mkrew_ui__theme__tests__tern_dark.snap`
- Modify: `crates/mkrew-ui/tests/snapshots/terminal_runs__snapshot_and_output_batch_into_runs.snap`
- Modify: `docs/SPEC.md:1905-1995` (section 14 tables)

**Interfaces:**
- Consumes: nothing.
- Produces: the same `Theme` fields with new values. No field is added or removed.

- [ ] **Step 1: Set the Mkrew Dark tokens** in `Theme::dark()` (the hex columns) and in `mkrew_dark.snap` (the decimal columns)

| Token | Old | New | Old in `.snap` | New in `.snap` |
| --- | --- | --- | --- | --- |
| `bg` | `0x0F0F12` | `0x151518` | 986898 | 1381656 |
| `surface` | `0x161619` | `0x1B1B1F` | 1447449 | 1776415 |
| `surface_raised` | `0x232327` | `0x27272B` | 2302759 | 2565931 |
| `sidebar` | `0x050506` | `0x0B0B0D` | 328966 | 723725 |
| `chrome` | `0x19191B` | `0x202022` | 1644827 | 2105378 |
| `card` | `0x161619` | `0x1B1B1F` | 1447449 | 1776415 |
| `tab_active` | `0x1E1E1F` | `0x252526` | 1973791 | 2434342 |
| `hover` | `0x202023` | `0x252528` | 2105379 | 2434344 |
| `selected` | `0x232327` | `0x27272B` | 2302759 | 2565931 |
| `border` | `0x27272A` | `0x2C2C2F` | 2565930 | 2894895 |
| `divider` | `0x202023` | `0x252528` | 2105379 | 2434344 |
| `pane_gap` | `0x050506` | `0x0B0B0D` | 328966 | 723725 |
| `terminal_bg` | `0x0F0F12` | `0x151518` | 986898 | 1381656 |
| `control_border` | `0x333336` | `0x38383B` | 3355446 | 3684411 |
| `row_hover` | `0x202023` | `0x252528` | 2105379 | 2434344 |
| `well` | `0x17171A` | `0x1D1D20` | 1513242 | 1908000 |
| `diff_hunk_header` | `0x17171A` | `0x1D1D20` | 1513242 | 1908000 |
| `code_bg` | `0x0C0C0D` | `0x111113` | 789517 | 1118483 |
| `composer_fill` | `0x1D1D21` | `0x222226` | 1908001 | 2236966 |
| `text_subtle` | `0x8A8A92` | `0x92929A` | 9079442 | 9605786 |
| `accent_bg` | `0x212132` | `0x262637` | 2171186 | 2500151 |
| `selected_ring` | `0x4F4E84` | `0x525187` | 5197444 | 5394823 |
| `pane_focus_stripe` | `0x4F4E84` | `0x525187` | 5197444 | 5394823 |
| `warning_bg` | `0x2D241B` | `0x322920` | 2958363 | 3287328 |
| `success_bg` | `0x192923` | `0x1E2E28` | 1648931 | 1977896 |
| `danger_bg` | `0x2E1E1F` | `0x342324` | 3022367 | 3416868 |
| `diff_add_bg` | `0x1B2221` | `0x1F2726` | 1778209 | 2041638 |
| `diff_add_gutter` | `0x202F29` | `0x23342E` | 2109225 | 2307118 |
| `diff_add_num` | `0x418A63` | `0x428C65` | 4295267 | 4361317 |
| `diff_add_word_bg` | `0x274436` | `0x2B483B` | 2573366 | 2836539 |
| `diff_del_bg` | `0x251D1F` | `0x2A2224` | 2432287 | 2761252 |
| `diff_del_gutter` | `0x352525` | `0x3A292A` | 3482917 | 3811626 |
| `diff_del_num` | `0xA55950` | `0xA75A52` | 10836304 | 10967634 |
| `diff_del_word_bg` | `0x4C2F2E` | `0x503332` | 4992814 | 5255986 |
| `diff_mod_bg` | `0x24201D` | `0x292523` | 2367517 | 2696483 |
| `diff_mod_gutter` | `0x332B21` | `0x382F27` | 3353377 | 3682087 |
| `hunk_bg` | `0x1B1B23` | `0x202029` | 1776419 | 2105385 |
| `hunk_current_bg` | `0x21212D` | `0x252532` | 2171181 | 2434354 |

In `mkrew_dark.snap` also change `glass: 589506549` to `glass: 656878581`.
Replace whole `name: value` lines, because several tokens share a value.

- [ ] **Step 2: Set the Tern Dark tokens** in `Theme::tern_dark()` (rows marked "yes") and in `tern_dark.snap` (every row)

| Token | Written in `tern_dark()` | Old | New | Old in `.snap` | New in `.snap` |
| --- | --- | --- | --- | --- | --- |
| `bg` | no (inherited) | `0x0F0F12` | `0x151518` | 986898 | 1381656 |
| `surface` | no (inherited) | `0x161619` | `0x1B1B1F` | 1447449 | 1776415 |
| `surface_raised` | no (inherited) | `0x232327` | `0x27272B` | 2302759 | 2565931 |
| `sidebar` | no (inherited) | `0x050506` | `0x0B0B0D` | 328966 | 723725 |
| `chrome` | no (inherited) | `0x19191B` | `0x202022` | 1644827 | 2105378 |
| `card` | no (inherited) | `0x161619` | `0x1B1B1F` | 1447449 | 1776415 |
| `tab_active` | no (inherited) | `0x1E1E1F` | `0x252526` | 1973791 | 2434342 |
| `hover` | no (inherited) | `0x202023` | `0x252528` | 2105379 | 2434344 |
| `selected` | no (inherited) | `0x232327` | `0x27272B` | 2302759 | 2565931 |
| `border` | no (inherited) | `0x27272A` | `0x2C2C2F` | 2565930 | 2894895 |
| `divider` | no (inherited) | `0x202023` | `0x252528` | 2105379 | 2434344 |
| `pane_gap` | no (inherited) | `0x050506` | `0x0B0B0D` | 328966 | 723725 |
| `terminal_bg` | no (inherited) | `0x0F0F12` | `0x151518` | 986898 | 1381656 |
| `control_border` | no (inherited) | `0x333336` | `0x38383B` | 3355446 | 3684411 |
| `row_hover` | no (inherited) | `0x202023` | `0x252528` | 2105379 | 2434344 |
| `well` | no (inherited) | `0x17171A` | `0x1D1D20` | 1513242 | 1908000 |
| `diff_hunk_header` | no (inherited) | `0x17171A` | `0x1D1D20` | 1513242 | 1908000 |
| `code_bg` | no (inherited) | `0x0C0C0D` | `0x111113` | 789517 | 1118483 |
| `composer_fill` | no (inherited) | `0x1D1D21` | `0x222226` | 1908001 | 2236966 |
| `text_subtle` | no (inherited) | `0x8A8A92` | `0x92929A` | 9079442 | 9605786 |
| `accent_bg` | yes | `0x1A2133` | `0x1F2638` | 1712435 | 2041400 |
| `selected_ring` | yes | `0x354E89` | `0x38518C` | 3493513 | 3690892 |
| `warning_bg` | yes | `0x2F2415` | `0x34291A` | 3089429 | 3418394 |
| `success_bg` | yes | `0x162A23` | `0x1B2F29` | 1452579 | 1781545 |
| `danger_bg` | yes | `0x311A1E` | `0x362023` | 3217950 | 3547171 |
| `diff_add_bg` | yes | `0x192321` | `0x1D2827` | 1647393 | 1910823 |
| `diff_add_gutter` | yes | `0x1C312A` | `0x20352F` | 1847594 | 2110767 |
| `diff_add_num` | yes | `0x309066` | `0x329168` | 3182694 | 3314024 |
| `diff_add_word_bg` | yes | `0x204637` | `0x244A3C` | 2115127 | 2378300 |
| `diff_del_bg` | yes | `0x261B1E` | `0x2B2024` | 2497310 | 2826276 |
| `diff_del_gutter` | yes | `0x372124` | `0x3C2529` | 3612964 | 3941673 |
| `diff_del_num` | yes | `0xAF474C` | `0xB1494E` | 11487052 | 11618638 |
| `diff_del_word_bg` | yes | `0x50292C` | `0x542D31` | 5253420 | 5516593 |
| `diff_mod_bg` | yes | `0x26201A` | `0x2A251F` | 2498586 | 2762015 |
| `diff_mod_gutter` | yes | `0x372B1B` | `0x3A2F1F` | 3615515 | 3813151 |
| `hunk_bg` | yes | `0x191B23` | `0x1E2029` | 1645347 | 1974313 |
| `hunk_current_bg` | yes | `0x1C212E` | `0x212533` | 1843502 | 2172211 |

In `tern_dark.snap` also change `glass: 589506549` to `glass: 656878581`.

- [ ] **Step 3: Correct the comments that quote old values** in `theme.rs`

```diff
-/// screenshot. 1.06 keeps the frame visible: Mkrew Dark `050506` under `0F0F12` reads 1.065:1.
+/// screenshot. 1.06 keeps the frame visible: Mkrew Dark `0B0B0D` under `151518` reads 1.079:1.
```
```diff
-            // Tern's `--page` darkened to clear `PANE_GAP_MIN_CONTRAST` (1.065:1 under `bg`).
+            // Clears `PANE_GAP_MIN_CONTRAST` (1.079:1 under `bg`) without going near black (ADR 0128).
```
```diff
-            // Spec §10, over `surface` (0x161619): hue at 7 % (row), +8 % (gutter), 60 % over the
+            // Spec §10, over `surface` (0x1B1B1F): hue at 7 % (row), +8 % (gutter), 60 % over the
```
```diff
-            // Tern's l2 / ink 12 % over the bar.
+            // Ink 10.5 % over the bar.
```
```diff
-        // Blue is at most 4 over red and green on every ground (Tern's grounds are +3, `232327` +4).
+        // Blue is at most 4 over red and green on every ground.
```

- [ ] **Step 4: Update the terminal snapshot**

In `terminal_runs__snapshot_and_output_batch_into_runs.snap` replace every `0F0F12` with `151518`, and `949495` with `979798` (the dim text, 60 % of `EDEDED` over the new ground).

- [ ] **Step 5: Write the ADR**

```markdown
# 0128 - Calmer look

- Date: 2026-12-23
- Status: accepted (SPEC §10, §14)
- Protocol: none. Migration: none.

## Context

The dark frame (`050506`) was almost pure black, so the sidebar and the title bar looked cut out of the window.
Several screens drew their own check boxes, toggles, error lines and icons next to the shared ones.
The user asked for a nicer look everywhere, with no change in behavior, and allowed leaving the earlier design.

## Decision

- **Dark grounds.** Mkrew Dark and Tern Dark step from `0B0B0D` (frame) over `151518` (page) and `1B1B1F` (panel) to `27272B` (raised); the mixed tokens follow by the rules of ADR 0117. Light and palette themes do not change.
- **Workspace cards** lose their border: the `card` fill on the sidebar is enough, and the border plus the picked header drew a box in a box. This amends ADR 0062.
- **One control, one look.** An active title bar toggle has the `accent_bg` fill, check boxes are `check_box`, failures are `error_note`, mode switches are `segmented`.
- **Icons, not glyphs.** Pins, empty states, badges, Stop and Close draw Lucide icons. The color emoji pin is gone.
- **Pickers** use `dialog_frame` like every dialog, and the palette's key hints sit in a foot band.

## Consequences

The changes were written without a build or tests, at the user's request.
The first build must run the full verify script, and the visual checks are in HUMAN_CHECKS.
```

- [ ] **Step 6: Update the SPEC section 14 tables**

In the "Dark" column of the main table and the "Tern Dark" column of the override table, write the new hex values from Steps 1 and 2.
SPEC names use `-` for `_` (`surface_raised` is `surface-raised`).
Below the main table's introduction add the sentence: "The dark grounds were softened by ADR 0128."

- [ ] **Step 7: Check that no old ground is left**

Run: `grep -nE '0x(0F0F12|161619|232327|050506|19191B|1E1E1F|202023|17171A|0C0C0D|1D1D21|27272A|333336)' crates/mkrew-ui/src/theme.rs`
Expected: no output.

Run: `grep -cE ': (986898|1447449|2302759|328966|589506549),' crates/mkrew-ui/src/snapshots/mkrew_ui__theme__tests__mkrew_dark.snap crates/mkrew-ui/src/snapshots/mkrew_ui__theme__tests__tern_dark.snap`
Expected: `0` for both files.

Run: `cargo fmt --all -- --check`
Expected: no output.

- [ ] **Step 8: Commit**

```bash
git add docs/decisions/0128-calmer-look.md docs/SPEC.md crates/mkrew-ui/src/theme.rs crates/mkrew-ui/src/snapshots/mkrew_ui__theme__tests__mkrew_dark.snap crates/mkrew-ui/src/snapshots/mkrew_ui__theme__tests__tern_dark.snap crates/mkrew-ui/tests/snapshots/terminal_runs__snapshot_and_output_batch_into_runs.snap
git commit -m "feat(ui): soften the dark grounds"
```

---

### Task 2: Shared widgets

**Files:**
- Modify: `crates/mkrew-ui/src/shell/widgets.rs:37-70,622,1755-1760`
- Modify: `crates/mkrew-ui/src/theme.rs:2801-2805,2883`
- Modify (callers): `pane_render.rs:174,322,510,1024,1043,1071`, `chrome.rs:226`, `git_render.rs:705`, `board.rs:776`, `docs.rs:242`, `sidebar.rs:1201`, `inspector.rs:810-830`, `db_connect.rs:798`, `dialogs.rs:504`, `run.rs:663`, `task_dialog.rs:377`, `window_mode.rs:574,842`, `menu_render.rs:112-121`
- Modify: `docs/SPEC.md:903,948,963,1031,1379`

**Interfaces:**
- Consumes: nothing.
- Produces:
  - `toggle_icon_button(id: impl Into<gpui::ElementId>, glyph: Icon, on: bool, theme: &Theme) -> gpui::Stateful<gpui::Div>`
  - `check_box(checked: bool, theme: &Theme) -> gpui::Div`
  - `empty_state(theme: &Theme, glyph: Option<Icon>, title: Option<&'static str>, sentence: SharedString, detail: Option<SharedString>) -> gpui::Div`
  - `pin_mark(theme: &Theme) -> gpui::Div`
  - `theme::EMPTY_STATE_ICON: f32`

- [ ] **Step 1: Add the two widgets** to `widgets.rs`, after `icon_button_in`

```rust
/// An [`icon_button`] for something that stays on (a view, a pane mode): the `accent_bg` fill
/// and an `accent_text` icon while `on`, like the right panel's tabs.
pub(crate) fn toggle_icon_button(
    id: impl Into<gpui::ElementId>,
    glyph: Icon,
    on: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let color = if on {
        theme.accent_text
    } else {
        theme.text_muted
    };
    icon_button_in(id, glyph, color, theme).when(on, |el| el.bg(rgb(theme.accent_bg)))
}

/// A check box: a `layer[3]` ring; checked, an accent fill with a check. Only the box: the row
/// around it takes the press.
pub(crate) fn check_box(checked: bool, theme: &Theme) -> gpui::Div {
    div()
        .flex_none()
        .size(theme::rems_px(theme::ICON_SIZE_SMALL))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius::SMALL))
        .border(px(theme::BORDER_WIDTH))
        .border_color(if checked {
            rgb(theme.accent)
        } else {
            gpui::rgba(theme.layer[3])
        })
        .when(checked, |el| {
            el.bg(rgb(theme.accent)).child(icon_svg(
                Icon::Check,
                theme::CHECK_MARK_SIZE,
                theme.on_accent,
            ))
        })
}
```

- [ ] **Step 2: Give `empty_state` an icon**

`theme.rs`, after `EMPTY_STATE_TILE`:
```rust
/// The icon in an empty state's tile.
pub const EMPTY_STATE_ICON: f32 = 20.0;
```
`widgets.rs`:
```diff
-/// A calm empty state (ADR 0027): an optional glyph in a circle (`VIEW_TITLE` size, the 20 px of
-/// the spec), an optional title, one muted sentence and an optional smaller detail, centered in
+/// A calm empty state (ADR 0027): an optional icon in a circle (`EMPTY_STATE_ICON`), an
+/// optional title, one muted sentence and an optional smaller detail, centered in
```
```diff
-    glyph: Option<&'static str>,
+    glyph: Option<Icon>,
```
```diff
-                    .text_size(font_size::VIEW_TITLE)
-                    .text_color(rgb(theme.text_subtle))
-                    .child(glyph),
+                    .child(icon_svg(glyph, theme::EMPTY_STATE_ICON, theme.text_subtle)),
```
Callers that pass a glyph:

| Place | Old | New |
| --- | --- | --- |
| `pane_render.rs:510` | `Some(">_"),` | `Some(Icon::SquareTerminal),` |
| `chrome.rs:226` | `Some(">_"),` | `Some(Icon::AppWindow),` |
| `git_render.rs:705` | `Some("✓"),` | `Some(Icon::Check),` |

Two main empty views get an icon as well.
`board.rs:776`:
```diff
-            let shown = message(theme, None, sentence.into(), None)
+            let shown = empty_state(theme, Some(Icon::SquareKanban), None, sentence.into(), None)
```
`docs.rs:242`:
```diff
-                return empty(
-                    "No Markdown files to review yet.",
-                    Some("Plans and docs written by agents show up here.".into()),
-                )
+                return empty_state(
+                    theme,
+                    Some(Icon::FileText),
+                    None,
+                    "No Markdown files to review yet.".into(),
+                    Some("Plans and docs written by agents show up here.".into()),
+                )
+                .flex_1()
```

- [ ] **Step 3: Draw the pin as an icon**

```diff
-pub(crate) fn pin_mark() -> gpui::Div {
-    div()
-        .flex_none()
-        .text_size(font_size::META)
-        .child(theme::PIN_GLYPH)
-}
+pub(crate) fn pin_mark(theme: &Theme) -> gpui::Div {
+    div()
+        .flex_none()
+        .child(icon_svg(Icon::Pin, theme::PIN_ICON_SIZE, theme.text_muted))
+}
```
In `sidebar.rs:1201` and `pane_render.rs:322` change `pin_mark()` to `pin_mark(theme)`.
In `theme.rs` delete `PIN_GLYPH` with its three-line doc comment.
In `docs/SPEC.md` lines 903, 948, 963, 1031 and 1379 replace `📌` with "a pin icon".

- [ ] **Step 4: Use `toggle_icon_button`** in `pane_render.rs`

```diff
-        icon_button_in(
+        toggle_icon_button(
             SharedString::from(format!("view-{}", target.title())),
             glyph,
-            if on { theme.accent } else { theme.text_muted },
+            on,
             theme,
         )
```
```diff
-                icon_button_in(
+                toggle_icon_button(
                     SharedString::from(format!("pane-chat-{session}")),
                     Icon::MessageSquare,
-                    if chat { theme.accent } else { theme.text_muted },
+                    chat,
                     theme,
                 )
```
```diff
-                icon_button_in(
+                toggle_icon_button(
                     SharedString::from(format!("pane-reading-{session}")),
                     Icon::AlignCenter,
-                    if reading {
-                        theme.accent
-                    } else {
-                        theme.text_muted
-                    },
+                    reading,
                     theme,
                 )
```
```diff
-                icon_button_in(
+                toggle_icon_button(
                     SharedString::from(format!("pane-share-{session}")),
                     Icon::Share2,
-                    if following {
-                        theme.accent
-                    } else {
-                        theme.text_muted
-                    },
+                    following,
                     theme,
                 )
```

- [ ] **Step 5: Replace the six drawn check boxes**

Each place holds this block (indentation and the condition differ):
```rust
            .child(
                div()
                    .size(px(space::M))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(radius::SMALL))
                    .border(px(theme::BORDER_WIDTH))
                    .border_color(rgb(theme.control_border))
                    .text_size(font_size::META)
                    .text_color(rgb(theme.accent))
                    .child(if checked { "✓" } else { "" }),
            )
```
Replace the whole `.child(...)` with:

| Place | New |
| --- | --- |
| `db_connect.rs:798` | `.child(check_box(checked, theme))` |
| `dialogs.rs:504` | `.child(check_box(row.checked, theme))` |
| `run.rs:663` | `.child(check_box(checked, theme))` |
| `task_dialog.rs:377` | `.child(check_box(dialog.worktree, theme))` |
| `window_mode.rs:574` | `.child(check_box(ask.remember, theme))` |
| `window_mode.rs:842` | `.child(check_box(picker.is_ticked(id), theme))` |

In `inspector.rs`, `plan_row`, replace the statement `let check = div() ... ;` (lines 810-830) with:
```rust
    let check = check_box(row.done, theme).mt(px(space::XS / 2.0));
```

- [ ] **Step 6: Draw the menu's check mark as an icon** in `menu_render.rs`

```diff
                     .flex_none()
-                    .w(px(space::M))
-                    .text_color(rgb(theme.accent_text))
-                    .child(if checked { "✓" } else { "" }),
+                    .w(theme::rems_px(theme::ICON_SIZE_SMALL))
+                    .when(checked, |el| {
+                        el.child(icon_svg(
+                            Icon::Check,
+                            theme::ICON_SIZE_SMALL,
+                            theme.accent_text,
+                        ))
+                    }),
```

- [ ] **Step 7: Check for leftovers**

Run: `grep -rnE 'PIN_GLYPH|pin_mark\(\)|Some\(">_"\)|Some\("✓"\)|\{ "✓" \} else' crates/mkrew-ui/src`
Expected: no output.

Run: `cargo fmt --all -- --check`
Expected: no output.

- [ ] **Step 8: Commit**

```bash
git add docs/SPEC.md crates/mkrew-ui/src/theme.rs crates/mkrew-ui/src/shell/{widgets,pane_render,chrome,git_render,board,docs,sidebar,inspector,db_connect,dialogs,run,task_dialog,window_mode,menu_render}.rs
git commit -m "feat(ui): share check boxes, toggles and icon marks"
```

---

### Task 3: Sidebar, right panel and pane badges

**Files:**
- Modify: `sidebar.rs:79,319,554,734,848,1041,1107,1192,1234,1420`
- Modify: `inspector.rs:303,407`
- Modify: `pane_render.rs:859,884`
- Modify: `docs/SPEC.md:901-903`

**Interfaces:**
- Consumes: `error_note`, `message`, `status_pill`, `icon_text`, `grip_hover` as they are in `widgets.rs` today.
- Produces: nothing new.

- [ ] **Step 1: Remove the box in a box** in `workspace_card`, and size the name to its rows in `workspace_row`

```diff
         .bg(rgb(theme.card))
-        .border(px(theme::BORDER_WIDTH))
-        .border_color(rgb(theme.divider))
         .children(color.map(|color| {
```
```diff
             .truncate()
-            .text_size(font_size::CARD_TITLE)
+            .text_size(font_size::BODY)
             .font_weight(FontWeight(weight::SEMIBOLD))
             .text_color(rgb(theme.text))
             .child(row.name),
```
In `docs/SPEC.md:901-903` change "`card` fill, faint border, radius 8" to "`card` fill, no border (ADR 0128), radius 10" and "bold name (card-title size)" to "semibold name (body size)".

- [ ] **Step 2: Use the shared pill for working agents**

```diff
-        Some(
-            div()
-                .flex_none()
-                .flex()
-                .items_center()
-                .gap(px(space::XS))
-                .px(px(space::S))
-                .rounded_full()
-                .bg(rgb(theme.accent_bg))
-                .text_size(font_size::META)
-                .text_color(rgb(theme.accent_text))
-                .child(status_dot(theme.status_working, false))
-                .child(format!("{} working", row.working)),
-        )
+        Some(status_pill(
+            format!("{} working", row.working),
+            theme.status_working,
+            false,
+            theme.accent_text,
+            rgb(theme.accent_bg),
+        ))
```

- [ ] **Step 3: Quiet the group captions**, keep the folded ports at their size, round the empty-workspaces line

In `group_label`:
```diff
-            .rounded(px(radius::SMALL))
+            .rounded(px(radius::CHIP))
             .pressable(Look::Row, true, theme)
-            .text_size(font_size::META)
-            .font_weight(FontWeight(weight::MEDIUM))
-            .text_color(rgb(theme.text_muted))
+            .text_size(font_size::OVERLINE)
+            .font_weight(FontWeight(weight::SEMIBOLD))
+            .text_color(rgb(theme.text_subtle))
```
In `render_run_group`:
```diff
                     .font_family(theme.terminal_font_family.clone())
+                    .text_size(font_size::META)
                     .font_weight(FontWeight(weight::REGULAR))
                     .text_color(rgb(theme.status_done))
```
In `render_empty_workspaces`:
```diff
             .px(px(space::S))
-            .rounded(px(radius::SMALL))
+            .rounded(px(radius::CHIP))
             .text_size(font_size::META)
```

- [ ] **Step 4: Stop the session pin reading as a warning** (amber means "needs input")

```diff
-                icon_svg(Icon::Pin, theme::PIN_ICON_SIZE, theme.status_needs_input)
+                icon_svg(Icon::Pin, theme::PIN_ICON_SIZE, theme.text_muted)
```

- [ ] **Step 5: Finish the notices** in `sidebar.rs`

```diff
                 div()
-                    .px(px(space::M))
+                    .px(px(space::S))
                     .pb(px(space::S))
-                    .text_size(font_size::META)
-                    .text_color(rgb(theme.text_muted))
-                    .child(format!("✕ {error}"))
+                    .child(error_note(error, theme))
```
```diff
                         .py(px(space::XS))
-                        .text_size(font_size::META)
-                        .text_color(rgb(theme.text_muted))
                         .tooltip(tooltip(theme, error, ""))
-                        .child("✕")
+                        .child(icon_svg(
+                            Icon::CircleAlert,
+                            theme::ICON_SIZE_SMALL,
+                            theme.danger_text,
+                        ))
```
```diff
                 list.push(
-                    div()
-                        .px(px(space::S))
-                        .py(px(space::XS))
-                        .text_size(font_size::META)
-                        .text_color(rgb(theme.text_muted))
-                        .child("No sessions match.")
-                        .into_any_element(),
+                    message(theme, None, "No sessions match.".into(), None).into_any_element(),
                 );
```

- [ ] **Step 6: Right panel** in `inspector.rs`

```diff
-        let grip = div()
-            .id("inspector-grip")
+        let grip = grip_hover(div().id("inspector-grip"), theme)
             .absolute()
```
```diff
-                            vec![meta_line(theme, "No session focused".into()).into_any_element()]
+                            vec![
+                                message(theme, None, "No session focused".into(), None)
+                                    .into_any_element(),
+                            ]
```

- [ ] **Step 7: Even out the pane badges** in `pane_render.rs`

```diff
-                    .child(format!("⧗ {queued} queued"))
+                    .child(icon_text(
+                        Icon::Hourglass,
+                        format!("{queued} queued"),
+                        theme.text_muted,
+                    ))
```
```diff
-                    .child("⤢ Pane zoomed")
+                    .child(icon_text(Icon::Maximize2, "Pane zoomed", theme.text_muted))
```
```diff
+                        .h(theme::rems_px(theme::CHIP_HEIGHT))
                         .px(px(space::S))
-                        .py_0()
+                        .rounded(px(radius::PILL))
                         .text_size(font_size::META)
```

- [ ] **Step 8: Check and commit**

Run: `cargo fmt --all -- --check`
Expected: no output.

Run: `git diff -U0 -- crates/mkrew-ui/src/shell | grep -E '^\+.*(\.hover\(|\.active\(|\.cursor_pointer\(\)|0x[0-9A-Fa-f]{6})'`
Expected: no output.

```bash
git add docs/SPEC.md crates/mkrew-ui/src/shell/{sidebar,inspector,pane_render}.rs
git commit -m "feat(ui): calm the sidebar, the right panel and the pane badges"
```

---

### Task 4: Board, Jira, Docs and Files

**Files:**
- Modify: `crates/mkrew-ui/src/theme.rs:345-347`
- Modify: `cards.rs:58,70`, `jira.rs:1012`, `docs.rs:594-629`, `file_pane.rs:529`

**Interfaces:**
- Consumes: `count_chip(count: usize, theme: &Theme) -> gpui::Div` (`git_rows.rs`), `segmented`, `segment`, `tinted_chip` (`widgets.rs`).
- Produces: `mode_toggle` keeps its signature.

- [ ] **Step 1: Line up the board columns** (the Todo header holds a 32 px button, the others were 28 px high)

`theme.rs`:
```diff
-pub const BOARD_COLUMN_HEADER_HEIGHT: f32 = 28.0;
+pub const BOARD_COLUMN_HEADER_HEIGHT: f32 = CONTROL_HEIGHT;
```
`cards.rs`:
```diff
-                .min_h(px(theme::BOARD_COLUMN_HEADER_HEIGHT))
+                .min_h(theme::rems_px(theme::BOARD_COLUMN_HEADER_HEIGHT))
```
```diff
-                .child(
-                    div()
-                        .text_size(font_size::META)
-                        .text_color(rgb(theme.text_muted))
-                        .child(count.to_string()),
-                )
+                .child(count_chip(count, theme))
```

- [ ] **Step 2: Match the Jira linked-task chip to its neighbours** in `jira.rs`

```diff
-            div()
-                .flex_none()
-                .px(px(space::S))
-                .rounded(px(radius::SMALL))
-                .bg(rgb(theme.surface_raised))
-                .text_size(font_size::META)
-                .child(board::column_title(task.status))
+            tinted_chip(board::column_title(task.status), theme.text_muted, theme)
```

- [ ] **Step 3: Draw Preview / Split / Source as the shared segmented control**

Replace the body of `mode_toggle` in `docs.rs` with:
```rust
        segmented(theme).children(segments.into_iter().enumerate().map(|(index, item)| {
            let target = item.mode;
            let active = target == mode;
            let fg = if active { theme.text } else { theme.text_muted };
            let switch = switch.clone();
            segment((id, index), active, theme)
                .px(px(space::S))
                .tooltip(tooltip(theme, item.tip, item.keys))
                .on_press(
                    !active,
                    cx.listener(move |shell, _, window, cx| {
                        switch(shell, target, window, cx);
                    }),
                )
                .map(|el| match item.icon {
                    Some(icon) => el.child(icon_svg(icon, theme::ICON_SIZE, fg)),
                    None => el.child(item.label),
                })
        }))
```

- [ ] **Step 4: Make "Changed on disk" a warning band** in `file_pane.rs`

```diff
                     .px(px(space::L))
-                    .pb(px(space::S))
+                    .py(px(space::S))
+                    .bg(rgb(theme.warning_bg))
+                    .child(icon_svg(
+                        Icon::TriangleAlert,
+                        theme::ICON_SIZE_SMALL,
+                        theme.status_needs_input,
+                    ))
                     .child(
                         div()
                             .flex_1()
                             .min_w_0()
                             .text_size(font_size::META)
                             .text_color(rgb(theme.text))
-                            .child("⚠ Changed on disk: Reload · Keep mine"),
+                            .child("Changed on disk: Reload · Keep mine"),
                     )
```

- [ ] **Step 5: Check and commit**

Run: `cargo fmt --all -- --check`
Expected: no output.

```bash
git add crates/mkrew-ui/src/theme.rs crates/mkrew-ui/src/shell/{cards,jira,docs,file_pane}.rs
git commit -m "feat(ui): align the board and share the mode switch"
```

---

### Task 5: Git, comments and follow-up messages

**Files:**
- Modify: `git_render.rs:215,285,954,1012-1018`, `git_rows.rs:615`, `comments.rs:761-800`, `cards.rs:838-860`

**Interfaces:**
- Consumes: `error_note(text: impl Into<SharedString>, theme: &Theme) -> gpui::Div`, `meta_line(theme: &Theme, text: SharedString) -> gpui::Div`.
- Produces: `git_error_line` is deleted.

- [ ] **Step 1: Git errors** in `git_render.rs`

```diff
                     .children(view.refresh_error.clone().map(|text| {
-                        git_error_line(format!("✕ Refresh failed: {text}"), theme).px(px(space::M))
+                        div()
+                            .px(px(space::M))
+                            .child(error_note(format!("Refresh failed: {text}"), theme))
                     })),
```
```diff
-                    .map(|text| git_error_line(format!("✕ {text}"), theme)),
+                    .map(|text| error_note(text, theme)),
```
```diff
-            .children(draft.error.clone().map(|error| {
-                div()
-                    .text_size(font_size::META)
-                    .text_color(rgb(theme.text))
-                    .child(format!("✕ {error}"))
-            }))
+            .children(draft.error.clone().map(|error| error_note(error, theme)))
```
Delete the function `git_error_line` and its doc comment at the end of the file.

- [ ] **Step 2: The all-viewed mark** in `git_rows.rs`

```diff
-                el.child(
-                    div()
-                        .text_size(font_size::META)
-                        .text_color(rgb(theme.accent))
-                        .child("✓"),
-                )
+                el.child(icon_svg(Icon::Check, theme::ICON_SIZE_SMALL, theme.accent))
```

- [ ] **Step 3: The comment draft's state** in `comments.rs`

```diff
         let status = if draft.busy {
-            Some(("…", theme.text_muted, "Saving".to_owned()))
+            Some(meta_line(theme, "Saving…".into()))
         } else {
-            draft
-                .error
-                .clone()
-                .map(|error| ("✕", theme.status_exited, error))
+            draft.error.clone().map(|error| error_note(error, theme))
         };
```
```diff
-            .children(status.map(|(icon, color, text)| {
-                div()
-                    .flex()
-                    .gap(px(space::XS))
-                    .text_size(font_size::META)
-                    .child(div().text_color(rgb(color)).child(icon))
-                    .child(div().text_color(rgb(theme.text)).child(text))
-            }))
+            .children(status)
```

- [ ] **Step 4: The follow-up's state** in `cards.rs`

```diff
         if draft.busy {
-            Some(("↑", theme.text_muted, "Sending…".to_owned()))
+            Some(meta_line(theme, "Sending…".into()))
         } else {
-            draft
-                .error
-                .clone()
-                .map(|error| ("✕", theme.status_exited, error))
+            draft.error.clone().map(|error| error_note(error, theme))
         }
```
```diff
-        .children(status.map(|(icon, color, text)| {
-            div()
-                .flex()
-                .gap(px(space::XS))
-                .text_size(font_size::META)
-                .child(div().text_color(rgb(color)).child(icon))
-                .child(div().text_color(rgb(theme.text)).child(text))
-        }))
+        .children(status)
```

- [ ] **Step 5: Check and commit**

Run: `grep -rn 'git_error_line' crates/mkrew-ui/src`
Expected: no output.

Run: `cargo fmt --all -- --check`
Expected: no output.

```bash
git add crates/mkrew-ui/src/shell/{git_render,git_rows,comments,cards}.rs
git commit -m "feat(ui): show failures as one kind of note"
```

---

### Task 6: Database pane

**Files:**
- Modify: `db_grid.rs:180-190,363,468`, `db_execute.rs:54`

**Interfaces:**
- Consumes: `theme.well`, `icon_svg`.
- Produces: nothing new.

- [ ] **Step 1: Set the header and the row numbers apart from the data**

In `db_grid_header` (not in `db_grid_filters`, which has the same lines):
```diff
         let (id, sortable) = (spec.id, spec.kind == GridKind::Browse);
         div()
             .flex()
             .flex_none()
             .h(theme::rems_px(theme::DB_ROW_HEIGHT))
             .w_full()
+            .bg(rgb(theme.well))
             .border_b(px(theme::BORDER_WIDTH))
```
In `db_grid_row`:
```diff
             .pr(px(theme::DB_CELL_PAD))
+            .bg(rgb(theme.well))
             .border_b(px(theme::BORDER_WIDTH))
```

- [ ] **Step 2: Draw the pending mark as an icon**

```diff
-                el.child(
-                    div()
-                        .flex_none()
-                        .text_size(font_size::META)
-                        .text_color(rgb(if conflict {
-                            theme.danger_text
-                        } else {
-                            theme.accent
-                        }))
-                        .child("✎"),
-                )
+                el.child(icon_svg(
+                    Icon::Pencil,
+                    theme::TAB_ICON_SIZE,
+                    if conflict {
+                        theme.danger_text
+                    } else {
+                        theme.accent
+                    },
+                ))
```

- [ ] **Step 3: Round the SQL tab's close hover** in `db_execute.rs`

```diff
                 .size(theme::rems_px(theme::ICON_SIZE))
+                .rounded(px(radius::SMALL))
                 .pressable(Look::Icon, true, theme)
```

- [ ] **Step 4: Check and commit**

Run: `cargo fmt --all -- --check`
Expected: no output.

```bash
git add crates/mkrew-ui/src/shell/{db_grid,db_execute}.rs
git commit -m "feat(ui): give the database grid a header step"
```

---

### Task 7: Pickers and palette

**Files:**
- Modify: `composer.rs:637-727`, `slash.rs:452-519`, `navigation.rs:1506-1526`
- Modify: `docs/SPEC.md:2084`

**Interfaces:**
- Consumes: `dialog_frame(panel, head: DialogHead, close, body, foot, theme)`, `dialog_body()`, `dialog_foot(theme)`, `dialog_hint(text, theme)`, `message(..)`.
- Produces: nothing new.

- [ ] **Step 1: Frame the prompt picker** in `composer.rs`

```diff
         let panel = floating_panel("prompt-picker", theme)
             .w(px(theme::DIALOG_WIDTH))
-            .flex()
-            .flex_col()
-            .gap(px(space::M))
-            .p(px(space::XL))
-            .font_family(theme.ui_font_family.clone())
             .track_focus(&self.dialog_focus)
-            .on_key_down(cx.listener(Self::prompt_picker_key_down))
-            .child(
-                div()
-                    .text_size(font_size::CARD_TITLE)
-                    .font_weight(FontWeight(weight::SEMIBOLD))
-                    .text_color(rgb(theme.text))
-                    .child("Insert prompt"),
-            )
+            .on_key_down(cx.listener(Self::prompt_picker_key_down));
+        let body = dialog_body()
+            .gap(px(space::M))
             .when(empty, |el| {
```
Everything from `.when(empty, |el| {` to the `.when(unreadable > 0, ..)` block stays, now on `body`.
Its end changes:
```diff
                 )
-            })
-            .child(muted(into.to_owned()));
+            });
+        let panel = dialog_frame(
+            panel,
+            DialogHead {
+                icon: Icon::Library,
+                tone: DialogTone::Normal,
+                title: "Insert prompt".into(),
+                sub: None,
+                wrap: false,
+            },
+            None,
+            Some(body),
+            Some(dialog_foot(theme).child(dialog_hint(into, theme))),
+            theme,
+        );
         Self::modal_shade("prompt-picker-shade", panel, cx)
```

- [ ] **Step 2: Frame the slash picker** in `slash.rs`

```diff
         let panel = floating_panel("slash-picker", theme)
             .w(px(theme::DIALOG_WIDTH))
-            .flex()
-            .flex_col()
-            .gap(px(space::M))
-            .p(px(space::XL))
-            .font_family(theme.ui_font_family.clone())
             .track_focus(&self.dialog_focus)
             .on_key_down(cx.listener(Self::slash_picker_key_down))
             .relative()
-            .child(self.typing(&self.dialog_focus, Self::slash_picker_key_down, cx))
-            .child(
-                div()
-                    .overflow_hidden()
-                    .text_ellipsis()
-                    .whitespace_nowrap()
-                    .text_size(font_size::CARD_TITLE)
-                    .font_weight(FontWeight(weight::SEMIBOLD))
-                    .text_color(rgb(theme.text))
-                    .child(format!("Insert command · {}", picker.scope().0)),
-            )
+            .child(self.typing(&self.dialog_focus, Self::slash_picker_key_down, cx));
+        let body = dialog_body()
+            .gap(px(space::M))
             .child(caret_field(
```
```diff
             .children(note)
-            .child(muted(keys.to_owned()))
             .when(picker.cli() == Some(mkrew_protocol::Cli::Claude), |el| {
```
```diff
             });
+        let panel = dialog_frame(
+            panel,
+            DialogHead {
+                icon: Icon::Terminal,
+                tone: DialogTone::Normal,
+                title: format!("Insert command · {}", picker.scope().0).into(),
+                sub: None,
+                wrap: false,
+            },
+            None,
+            Some(body),
+            Some(dialog_foot(theme).child(dialog_hint(keys, theme))),
+            theme,
+        );
         Self::modal_shade("slash-picker-shade", panel, cx)
```

- [ ] **Step 3: Give the palette a foot band and a centred empty state** in `navigation.rs`

```diff
             .when(empty, |el| {
-                el.child(
-                    div()
-                        .text_size(font_size::META)
-                        .text_color(rgb(theme.text_muted))
-                        .child(match palette.query().trim() {
-                            "" => palette.scope().empty().to_owned(),
-                            query => format!("Nothing matches “{query}”."),
-                        }),
-                )
+                let text = match palette.query().trim() {
+                    "" => palette.scope().empty().to_owned(),
+                    query => format!("Nothing matches “{query}”."),
+                };
+                el.child(message(theme, None, text.into(), None))
             })
             .child(
-                div()
-                    .flex()
-                    .items_center()
-                    .justify_between()
+                // Edge to edge: it cancels the panel's padding.
+                dialog_foot(theme)
+                    .mx(px(-space::L))
+                    .mb(px(-space::L))
                     .text_size(font_size::META)
-                    .text_color(rgb(theme.text_muted))
-                    .child(hint)
+                    .text_color(rgb(theme.text_subtle))
+                    .child(dialog_hint(hint, theme))
                     .child(close),
             );
```
In `docs/SPEC.md:2084` change "Footer:" to "Footer (a foot band like a dialog's):".

- [ ] **Step 4: Check and commit**

Run: `cargo fmt --all -- --check`
Expected: no output.

```bash
git add docs/SPEC.md crates/mkrew-ui/src/shell/{composer,slash,navigation}.rs
git commit -m "feat(ui): frame the pickers and the palette footer"
```

---

### Task 8: Dialogs and Settings

**Files:**
- Modify: `task_dialog.rs:311-326`, `ports.rs:178,200,241,261`, `phone_access.rs:169-178`, `machines.rs:13-14,338-354`, `history.rs:534,691,759`
- Modify: `crates/mkrew-ui/src/phone_dialog.rs:56,66-75`

**Interfaces:**
- Consumes: `icon_text`, `overline`, `row_action`, `message`, `meta_line`, `status_dot`.
- Produces: `phone_dialog::Mark::glyph` is deleted; the enum stays.

- [ ] **Step 1: Agent chips of New task** in `task_dialog.rs`

```diff
-                            .rounded(px(radius::SMALL))
+                            .rounded(px(radius::CHIP))
                             .border(px(theme::BORDER_WIDTH))
                             .text_size(font_size::BODY)
-                            .when(choice.selected, |el| {
-                                el.border_color(rgb(theme.accent))
-                                    .text_color(rgb(theme.text))
-                                    .font_weight(FontWeight(weight::MEDIUM))
-                                    .child(format!("✓ {}", choice.label))
-                            })
-                            .when(!choice.selected, |el| {
-                                el.border_color(rgb(theme.border))
-                                    .text_color(rgb(theme.text_muted))
-                                    .child(choice.label)
+                            .map(|el| {
+                                if choice.selected {
+                                    el.bg(rgb(theme.accent_bg))
+                                        .border_color(rgb(theme.accent))
+                                        .text_color(rgb(theme.text))
+                                        .font_weight(FontWeight(weight::MEDIUM))
+                                        .child(icon_text(
+                                            Icon::Check,
+                                            choice.label,
+                                            theme.accent_text,
+                                        ))
+                                } else {
+                                    el.border_color(gpui::rgba(theme.layer[1]))
+                                        .text_color(rgb(theme.text_muted))
+                                        .child(choice.label)
+                                }
                             })
```

- [ ] **Step 2: Ports** in `ports.rs`

```diff
             list = list.child(
-                div()
+                overline(&group.title, theme)
+                    .px(px(space::S))
                     .pt(px(space::S))
-                    .text_size(font_size::OVERLINE)
-                    .font_weight(FontWeight(weight::SEMIBOLD))
-                    .text_color(rgb(theme.text_muted))
-                    .child(group.title),
             );
```
```diff
                             .py(px(space::XS))
-                            .rounded(px(radius::SMALL))
+                            .rounded(px(radius::CHIP))
                             .text_size(font_size::BODY),
```
```diff
-                        div()
-                            .id(SharedString::from(format!("port-stop-{index}")))
-                            .px(px(space::XS))
-                            .rounded(px(radius::SMALL))
-                            .text_color(rgb(theme.danger_text))
-                            .pressable(Look::Raised, true, theme)
+                        row_action(
+                            SharedString::from(format!("port-stop-{index}")),
+                            icon_svg(
+                                Icon::CircleStop,
+                                theme::ICON_SIZE_SMALL,
+                                theme.danger_text,
+                            ),
+                            theme,
+                        )
                             .tooltip(tooltip(theme, "Stop", "Delete"))
                             .on_press(
                                 true,
                                 cx.listener(move |shell, _, window, cx| {
                                     cx.stop_propagation();
                                     shell.ask_port_stop(stop.clone(), window, cx);
                                 }),
-                            )
-                            .child("■"),
+                            ),
```
```diff
-        let muted = |text: &'static str| div().text_color(rgb(theme.text_muted)).child(text);
         let body = if !dialog.loaded {
-            muted("Loading…").into_any_element()
+            meta_line(theme, "Loading…".into()).into_any_element()
         } else if dialog.rows.is_empty() {
-            muted("No ports are listening.").into_any_element()
+            message(theme, None, "No ports are listening.".into(), None).into_any_element()
         } else {
```

- [ ] **Step 3: Phone access marks of one width** in `phone_access.rs`

```diff
             div()
                 .flex_none()
-                .text_color(rgb(match mark {
-                    Mark::On | Mark::Done => theme.accent,
-                    Mark::Down => theme.status_exited,
-                    Mark::Off | Mark::Wait => theme.text_muted,
-                }))
-                .child(mark.glyph())
+                .w(theme::rems_px(theme::STATUS_MARK_WIDTH))
+                .flex()
+                .items_center()
+                .justify_center()
+                .child(match mark {
+                    Mark::On => status_dot(theme.accent, false).into_any_element(),
+                    Mark::Off | Mark::Wait => status_dot(theme.text_muted, true).into_any_element(),
+                    Mark::Done => icon_svg(Icon::Check, theme::ICON_SIZE_SMALL, theme.accent)
+                        .into_any_element(),
+                    Mark::Down => icon_svg(Icon::X, theme::ICON_SIZE_SMALL, theme.status_exited)
+                        .into_any_element(),
+                })
```
In `src/phone_dialog.rs` delete the whole `impl Mark { pub fn glyph .. }` block and change the enum's doc comment to:
```rust
/// The mark before a row's text (status is never color alone, SPEC §11).
```

- [ ] **Step 4: Machines as cards** in `machines.rs`

```diff
             .gap(px(space::M))
-            .p(px(space::S))
-            .rounded(px(radius::MEDIUM))
+            .px(px(space::L))
+            .py(px(space::M))
+            .rounded(px(radius::LARGE))
+            .bg(rgb(theme.surface))
+            .border(px(theme::BORDER_WIDTH))
+            .border_color(gpui::rgba(theme.layer[1]))
             .child(
```
```diff
                             .text_size(font_size::BODY)
+                            .font_weight(FontWeight(weight::MEDIUM))
                             .text_color(rgb(theme.text))
                             .child(machine.name.clone()),
```
```diff
-/// One left edge for the page: the text of a machine row sits `space::S` in (the row's padding),
-/// so every other block gets the same inset.
+/// The blocks around the machine cards sit `space::S` in, like the titles of the other Settings
+/// pages.
```

- [ ] **Step 5: Centre the empty lists** in `history.rs`

```diff
-                muted("No turns yet: they are recorded as the agent works.".into())
-                    .into_any_element()
+                message(
+                    theme,
+                    None,
+                    "No turns yet: they are recorded as the agent works.".into(),
+                    None,
+                )
+                .into_any_element()
```
```diff
-                vec![muted("No finished sessions in this workspace yet.".into()).into_any_element()]
+                vec![
+                    message(
+                        theme,
+                        None,
+                        "No finished sessions in this workspace yet.".into(),
+                        None,
+                    )
+                    .into_any_element(),
+                ]
```
```diff
-            (Log::Empty, Some(_)) => Some(muted("No output was logged.".into()).into_any_element()),
+            (Log::Empty, Some(_)) => Some(
+                message(theme, None, "No output was logged.".into(), None)
+                    .flex_1()
+                    .into_any_element(),
+            ),
```

- [ ] **Step 6: Check and commit**

Run: `grep -rn 'mark.glyph()\|child("■")' crates/mkrew-ui/src/shell/ports.rs crates/mkrew-ui/src/shell/phone_access.rs`
Expected: no output.

Run: `cargo fmt --all -- --check`
Expected: it may list `ports.rs` (the method chain after `row_action` moves one level left); run `cargo fmt --all`, then confirm with `git status --short` that only this task's files and the three files of the other session are listed.

```bash
git add crates/mkrew-ui/src/phone_dialog.rs crates/mkrew-ui/src/shell/{task_dialog,ports,phone_access,machines,history}.rs
git commit -m "feat(ui): finish the dialogs and the Machines page"
```

---

### Task 9: Consistency pass

Added after a second review of the whole UI (2026-12-23).
The rules, which also go into `docs/SPEC.md` section 14:

| What | One look |
| --- | --- |
| A row or check row you can click | `radius::CHIP` |
| A small label chip or count in a row | `radius::TAG` |
| An icon button that stays on | `toggle_icon_button` |
| A failure of a view, dialog or request | `error_note` |
| A field's own refusal under it | `danger_text`, META |
| Error, warning, waiting marks | `CircleAlert`, `TriangleAlert`, `Hourglass` |
| Any check box | `check_box` |

**Files:**
- Modify: `composer.rs`, `slash.rs`, `dialogs.rs`, `send_dialog.rs`, `prompts_render.rs`, `run.rs`, `db_connect.rs`, `task_dialog.rs`, `window_mode.rs`, `git_render.rs`, `git_rows.rs`, `git_diff.rs`, `docs.rs`, `files_render.rs`, `inspector.rs`, `comments.rs`, `worktrees.rs`, `peek.rs`, `settings.rs`, `machines.rs`, `navigation.rs`, `thread_panel.rs`
- Modify: `docs/SPEC.md` section 14

**Interfaces:**
- Consumes: `check_box`, `toggle_icon_button` (Task 2), `error_note`.
- Produces: `composer_status` returns `Option<(Option<Icon>, u32, String)>`; `viewed_box` is deleted.

- [ ] **Step 1: One radius for clickable rows**: change `radius::SMALL` to `radius::CHIP` in the element with this id

| File | Element |
| --- | --- |
| `composer.rs` | prompt picker row (`.id(id)`, `with_pick`) |
| `slash.rs` | picker row (`with_pick`) |
| `dialogs.rs` | `broadcast-row` |
| `send_dialog.rs` | `send-{session_id}` |
| `prompts_render.rs` | `prompt-row-{}` and the ring around the list |
| `run.rs` | check rows (`.id(id)`), `run-picker-entry` |
| `db_connect.rs` | the Read-only row |
| `task_dialog.rs` | `task-worktree` |
| `window_mode.rs` | `open-ask-remember` |
| `git_render.rs` | the row at line 600 |

- [ ] **Step 2: One radius for label chips**: change `radius::SMALL` to `radius::TAG` in `count_chip` (`git_rows.rs`), the "N open" chip (`docs.rs`), the source chip (`slash.rs`) and "no newline at end of file" (`git_diff.rs`)

- [ ] **Step 3: The other two toggles**

`files_render.rs`:
```diff
-        let ignored = icon_button_in(
+        let ignored = toggle_icon_button(
             "files-ignored",
             if showing_ignored {
                 Icon::Eye
             } else {
                 Icon::EyeOff
             },
-            if showing_ignored {
-                theme.accent
-            } else {
-                theme.text_muted
-            },
+            showing_ignored,
             theme,
         )
```
`inspector.rs`:
```diff
-    /// The title bar's panel toggle: a gray icon showing the panel's side, on a raised fill
-    /// while the panel is open.
+    /// The title bar's panel toggle: an icon showing the panel's side, on while the panel is
+    /// open.
```
```diff
-        icon_button_in(
-            "toggle-inspector",
-            glyph,
-            if open { theme.text } else { theme.text_muted },
-            theme,
-        )
-        .when(open, |el| el.bg(rgb(theme.surface_raised)))
+        toggle_icon_button("toggle-inspector", glyph, open, theme)
         .tooltip(tooltip(
```

- [ ] **Step 4: One check box in Git too**

```diff
-                    .child(viewed_box(on, theme))
+                    .child(check_box(on, theme))
                     .child("Viewed"),
```
```diff
-                    .child(viewed_box(viewed, theme)),
+                    .child(check_box(viewed, theme)),
```
Delete `viewed_box` and its doc comment from `git_rows.rs`.

- [ ] **Step 5: Failures and marks**

`comments.rs`:
```diff
-                        .child(notice(
-                            theme.text,
-                            format!("✕ Cannot load comments: {error}"),
-                        ))
+                        .child(error_note(format!("Cannot load comments: {error}"), theme))
```
`slash.rs`:
```diff
                 .child(
                     div()
                         .flex_1()
                         .min_w_0()
-                        .flex()
-                        .gap(px(space::XS))
-                        .text_size(font_size::META)
-                        .child(div().text_color(rgb(theme.status_exited)).child("✕"))
-                        .child(div().text_color(rgb(theme.text)).child(error.to_owned())),
+                        .child(error_note(error.to_owned(), theme)),
                 )
```
```diff
                         .tooltip(tooltip(theme, &unreadable.join("\n"), ""))
-                        .child(div().text_color(rgb(theme.status_needs_input)).child("⚠"))
+                        .child(icon_svg(
+                            Icon::TriangleAlert,
+                            theme::ICON_SIZE_SMALL,
+                            theme.status_needs_input,
+                        ))
```
`composer.rs`:
```diff
                         .text_size(font_size::META)
-                        .child(div().text_color(rgb(theme.status_needs_input)).child("⚠"))
+                        .child(icon_svg(
+                            Icon::TriangleAlert,
+                            theme::ICON_SIZE_SMALL,
+                            theme.status_needs_input,
+                        ))
```
```diff
-                    .child(
-                        div()
-                            .flex_none()
-                            .text_color(rgb(theme.text_muted))
-                            .child("⧗"),
-                    )
+                    .child(icon_svg(
+                        Icon::Hourglass,
+                        theme::ICON_SIZE_SMALL,
+                        theme.text_muted,
+                    ))
```
```diff
-    ) -> Option<(&'static str, u32, String)> {
+    ) -> Option<(Option<Icon>, u32, String)> {
         if draft.busy {
-            Some(("↑", theme.text_muted, "Sending…".to_owned()))
+            Some((
+                Some(Icon::ArrowUp),
+                theme.text_muted,
+                "Sending…".to_owned(),
+            ))
         } else if draft.prompt.rewriting() {
-            Some(("✦", theme.text_muted, "Improving the prompt…".to_owned()))
+            Some((
+                Some(Icon::Sparkles),
+                theme.text_muted,
+                "Improving the prompt…".to_owned(),
+            ))
         } else if let Some(error) = &draft.error {
-            Some(("✕", theme.status_exited, error.clone()))
+            Some((Some(Icon::CircleAlert), theme.danger_text, error.clone()))
         } else {
-            (focused && with_hint).then(|| ("", theme.text_muted, composer::hint().to_owned()))
+            (focused && with_hint).then(|| (None, theme.text_muted, composer::hint().to_owned()))
         }
```
```diff
-                                    .when(!icon.is_empty(), |el| {
-                                        el.child(
-                                            div().flex_none().text_color(rgb(color)).child(icon),
-                                        )
-                                    })
+                                    .children(
+                                        icon.map(|icon| {
+                                            icon_svg(icon, theme::ICON_SIZE_SMALL, color)
+                                        }),
+                                    )
```
```diff
-                .when(!icon.is_empty(), |el| {
-                    el.child(div().flex_none().text_color(rgb(color)).child(icon))
-                })
+                .children(icon.map(|icon| icon_svg(icon, theme::ICON_SIZE_SMALL, color)))
```
`worktrees.rs`:
```diff
-                            el.child(div().text_color(rgb(theme.status_exited)).child("✕"))
+                            el.child(icon_svg(
+                                Icon::CircleAlert,
+                                theme::ICON_SIZE_SMALL,
+                                theme.danger_text,
+                            ))
```
`navigation.rs`:
```diff
-                        el.child(icon_svg(Icon::X, theme::ICON_SIZE_SMALL, theme.danger_text))
+                        el.child(icon_svg(
+                            Icon::CircleAlert,
+                            theme::ICON_SIZE_SMALL,
+                            theme.danger_text,
+                        ))
```
`peek.rs`:
```diff
-            .children(peek.error.clone().map(|error| {
-                div()
-                    .text_size(font_size::META)
-                    .text_color(rgb(theme.status_exited))
-                    .child(error)
-            }));
+            .children(peek.error.clone().map(|error| error_note(error, theme)));
```
Field refusals:
```diff
                 .text_size(font_size::META)
-                .text_color(rgb(theme.status_exited))
+                .text_color(rgb(theme.danger_text))
                 .child(error)
         }))
         .children(self.list_pick_view(dialog, row, typing, theme, cx))
```
```diff
-                            .text_color(rgb(theme.status_exited))
+                            .text_color(rgb(theme.danger_text))
                             .child(invalid.message.clone())
```
```diff
-                    .text_color(rgb(theme.status_exited))
+                    .text_color(rgb(theme.danger_text))
                     .child(message.clone())
```

- [ ] **Step 6: The last empty list and text chevron**

`docs.rs`:
```diff
-                        el.child(
-                            div()
-                                .px(px(space::S))
-                                .text_size(font_size::META)
-                                .text_color(rgb(theme.text_muted))
-                                .child("No files match the filter."),
-                        )
+                        el.child(message(
+                            theme,
+                            None,
+                            "No files match the filter.".into(),
+                            None,
+                        ))
```
`thread_panel.rs`:
```diff
+                                    .flex()
+                                    .items_center()
+                                    .gap(px(space::XS))
                                     .text_size(font_size::META)
                                     .text_color(rgb(theme.text_muted))
                                     .pressable(Look::Text, true, theme)
+                                    .child(icon_svg(
+                                        if open {
+                                            Icon::ChevronDown
+                                        } else {
+                                            Icon::ChevronRight
+                                        },
+                                        theme::TREE_CHEVRON_SIZE,
+                                        theme.chevron_color(),
+                                    ))
                                     .child(format!(
-                                        "{} +{} tool call{}",
-                                        if open { "▾" } else { "▸" },
+                                        "+{} tool call{}",
                                         calls.len(),
```

- [ ] **Step 7: Write the rules into `docs/SPEC.md` section 14**, check and commit

Run: `cargo fmt --all -- --check`
Expected: no output after `cargo fmt --all`.

```bash
git commit -m "feat(ui): use one look for rows, chips, toggles and errors"
```

---

### Task 10: Static review and human checks

**Files:**
- Modify: `docs/HUMAN_CHECKS.md` (first entry under "To verify (non-blocking)"), `docs/PROGRESS.md` (first note)

**Interfaces:**
- Consumes: the commits of Tasks 1 to 9.
- Produces: the list the human works through on the next build.

- [ ] **Step 1: Read the whole diff once** (`git diff 9f31a93a..HEAD -- crates`) and confirm for every hunk:
  - every `.id(..)`, `.on_press(..)`, `.on_click(..)`, `.tooltip(..)` and `.track_focus(..)` of the old code is still there, unless the hunk is one of the glyph or text elements listed in this plan;
  - every changed signature (`empty_state`, `pin_mark`) has all its callers changed;
  - no variable or closure is left unused (`muted` in `ports.rs`), because clippy runs with `-D warnings`;
  - `chat.rs` and `chat_view.rs` are not in the diff.

- [ ] **Step 2: Add the checks** to `docs/HUMAN_CHECKS.md`

```markdown
### To verify - 2026-12-23 calmer look (ADR 0128, plan docs/superpowers/plans/2026-12-23-ui-look-and-feel.md)

Written without a build or tests, at the user's request (drive C: was full).

- [ ] **First build:** `sh scripts/verify.sh` is green (compile, clippy, the theme contrast tests, the three edited snapshots).
- [ ] **Dark grounds:** in Mkrew Dark and Tern Dark the sidebar and title bar are dark grey, not black, and the page, panel and raised fill still read as steps.
- [ ] **Sidebar:** workspace cards have no border and still stand apart in Mkrew Light and Nord; at 200 px width a pinned workspace with a working and a waiting agent truncates its name and keeps its marks whole.
- [ ] **Title bar:** Board, Docs, Chat, Reading width and Share have an accent fill while on.
- [ ] **Font size 18:** check boxes, board column headers and the "Pane zoomed" badge grow with the text and nothing clips.
- [ ] **Check boxes:** New task (also with the worktree locked), Run setup, Broadcast, Open workspaces in windows and the database dialog; a disabled row still looks disabled.
- [ ] **Errors:** a failed Push with a long message wraps in the narrow Git panel; the same for a failed commit hook and a failed comment.
- [ ] **Files and Docs:** Preview / Split / Source is one segmented control and fits a narrow pane; "Changed on disk" is an amber band.
- [ ] **Database:** the header and the row numbers are a step off the data in dark and light; a pending cell shows a pencil.
- [ ] **Pickers and palette:** the prompt and `/` pickers have a head and a foot like a dialog, typing and the arrow keys work as before; the palette's foot line runs edge to edge.
- [ ] **Dialogs:** Ports, Phone access, Turns, History when empty, and Settings → Machines.
```

- [ ] **Step 3: Add the note** at the top of "Notes for the next session" in `docs/PROGRESS.md`

```markdown
- 2026-12-23 calmer look (plan docs/superpowers/plans/2026-12-23-ui-look-and-feel.md, ADR 0128, no protocol or migration): softer Mkrew Dark / Tern Dark grounds, `toggle_icon_button`, `check_box`, icons in `empty_state` and `pin_mark`, failures as `error_note`, pickers in `dialog_frame`. Not compiled and not tested, at the user's request: run `sh scripts/verify.sh` on the next build. Checks in HUMAN_CHECKS "2026-12-23 calmer look".
```

- [ ] **Step 4: Final check and commit**

Run: `cargo fmt --all -- --check`
Expected: no output.

Run: `git status --short`
Expected: only the three files of the other session, plus the two files of this task.

```bash
git add docs/HUMAN_CHECKS.md docs/PROGRESS.md docs/superpowers/plans/2026-12-23-ui-look-and-feel.md
git commit -m "docs(ui): record the calmer look and its checks"
```
