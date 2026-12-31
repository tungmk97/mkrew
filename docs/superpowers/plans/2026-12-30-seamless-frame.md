# Seamless Frame Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The sidebar, the title bar and the right panel read as one frame around the terminal, and the first tab starts where the main area starts.

**Architecture:** The right panel takes the frame color the sidebar and the title bar already have, and loses its two outer lines.
The title bar puts its left group in a box that is at least as wide as the full sidebar, so the layout lines the tabs up and lets a wider group push them on.
The contrast rules learn the panel's new ground, and derived themes make their meta text readable on it.

**Tech Stack:** Rust, GPUI 0.3.7, `insta` snapshots, `scripts/smoke.ps1`.

**Spec:** `docs/superpowers/specs/2026-12-30-seamless-frame-design.md`

## Global Constraints

- Load skill `mkrew-ui-design` before any edit under `crates/mkrew-ui`.
- No new setting, token, animation or shortcut. No protocol change, no migration.
- Every color and size comes from `crates/mkrew-ui/src/theme.rs`.
- The sidebar's cards and session pills, and the shape and colors of the tabs, do not change.
- The four snapshots of `the_mkrew_themes_never_change` must not change.
- Use a plain dash, never an em dash. In long Markdown files, one sentence per line.
- Do not push. Do not add the agent as a co-author.
- Other sessions share this repository: commit only the files a task names, and only your own lines.
- Smoke tests stay on the hidden desktop: never pass `-Visible`, never start a dev `mkrew.exe` yourself.
- Line numbers below are from commit `9ea69d2b`. Find the code by its text if they moved.

## Review Focus

1. The left group is wider than the sidebar (a long workspace name, a machine name, a large `[ui] font_size`): the tabs start right after it and nothing overlaps. Smoke check in Task 4, step 4.
2. A detached window while the main window has the full sidebar: its tabs start after the computer chip as today, with the rule. Smoke check in Task 4, step 6.
3. The panel on the left with the sidebar hidden: no stray line at the window's left edge. Smoke check in Task 4, step 5.
4. A dialog is open: the new empty room in the title bar still drags the window. It sits outside the covered group in Task 3; HUMAN_CHECKS has the manual check.
5. A light theme derived from a palette: the panel's meta text still reads. Tests in Task 1.

## Files

| File | Change |
| --- | --- |
| `crates/mkrew-ui/src/theme.rs` | contrast rules on `sidebar`; `meta_grounds` gets `pane_gap` |
| `crates/mkrew-ui/src/shell/inspector.rs` | the panel's ground and lines |
| `crates/mkrew-ui/src/sidebar.rs`, `sidebar/tests.rs` | `tabs_start`, the pure width rule |
| `crates/mkrew-ui/src/shell/chrome.rs` | the aligned left group and `drag_space` |
| `docs/decisions/0149-seamless-frame.md` | new ADR |
| `docs/SPEC.md`, `docs/HUMAN_CHECKS.md`, `docs/PROGRESS.md` | documentation |

---

### Task 1: Contrast rules for the panel's new ground

**Files:**
- Modify: `crates/mkrew-ui/src/theme.rs` (`from_palette` near 2328, `problems` near 3180-3310)
- Test: `crates/mkrew-ui/src/theme.rs` (`mod tests`)

**Interfaces:**
- Consumes: nothing.
- Produces: no new names. After this task `text_subtle`, `git_modified`, `git_untracked`, `diff_add_text`, `danger_text` and `severity` read at 4.5:1 on `Theme::sidebar` in every built-in theme.

- [ ] **Step 1: Write the failing test**

Add after `body_text_is_checked_on_the_sidebar_itself`:

```rust
    /// The right panel sits on the frame: its meta text, git letters and findings are checked
    /// there, not only on `bg`.
    #[test]
    fn panel_text_is_checked_on_the_frame() {
        let t = Theme::dark();
        let on_frame = |theme: &Theme, rule: &str| {
            let ground = format!(" on {:06X} ", theme.sidebar);
            problems(theme)
                .iter()
                .any(|p| p.rule == rule && p.detail.contains(&ground))
        };
        let meta = Theme {
            text_subtle: t.sidebar,
            ..t.clone()
        };
        assert!(on_frame(&meta, "meta text"));
        for broken in [
            Theme {
                git_modified: t.sidebar,
                ..t.clone()
            },
            Theme {
                git_untracked: t.sidebar,
                ..t.clone()
            },
            Theme {
                diff_add_text: t.sidebar,
                ..t.clone()
            },
            Theme {
                danger_text: t.sidebar,
                ..t.clone()
            },
        ] {
            assert!(on_frame(&broken, "diff lines"));
        }
        let severity = Theme {
            severity: [t.sidebar; 4],
            ..t.clone()
        };
        assert!(on_frame(&severity, "severity"));
    }
```

- [ ] **Step 2: Run it to see it fail**

Run: `cargo test -p mkrew-ui --lib panel_text_is_checked_on_the_frame`
Expected: FAIL at the "meta text" assertion.

- [ ] **Step 3: Add the frame to the rules**

In `problems`, replace the "meta text" loop's comment and list:

```rust
    // Meta text (timestamps, placeholders, counts, tree rows) reads on every ground it sits on;
    // the right panel is on the frame (`sidebar`).
    for bg in [
        t.bg,
        t.surface,
        t.card,
        t.terminal_bg,
        t.surface_raised,
        t.composer_fill,
        t.sidebar,
    ] {
        check("meta text", t.text_subtle, bg, 4.5);
    }
```

In the "diff lines" list, after `(t.git_untracked, t.selected),` add:

```rust
        // The same letters and tinted names on the right panel, which is the frame.
        (t.git_modified, t.sidebar),
        (t.git_untracked, t.sidebar),
        (t.diff_add_text, t.sidebar),
        (t.danger_text, t.sidebar),
```

Replace the "severity" loop's ground list:

```rust
        for bg in [t.bg, t.surface, t.hover, t.selected, t.sidebar] {
```

- [ ] **Step 4: Run the theme tests**

Run: `cargo test -p mkrew-ui --lib theme::`
Expected: `panel_text_is_checked_on_the_frame` passes.
`every_built_in_theme_meets_every_contrast_rule` FAILS with "meta text" on a derived light theme.
Computed before this plan: Catppuccin Latte 4.43, Solarized Light 4.42, Rosé Pine Dawn 4.49, Everforest Light 4.48 and Ayu Light just under 4.5.

- [ ] **Step 5: Make derived meta text readable on the frame**

In `from_palette`:

```rust
        // Meta text (t3) reads on the grounds of the "meta text" rule only; the diff tints
        // would pull it up onto `text_muted`.
        let meta_grounds = [p.bg, p.surface, surface_raised, composer_fill, pane_gap];
```

In `a_derived_palette_splits_the_text_tiers_and_keeps_meta_readable`, check the frame too:

```rust
            for ground in [t.bg, t.surface, t.surface_raised, t.composer_fill, t.sidebar] {
```

In `an_edge_palette_reads_or_is_flagged`, do the same:

```rust
        let reads = [t.bg, t.surface, t.surface_raised, t.composer_fill, t.sidebar]
```

- [ ] **Step 6: Run the theme tests again**

Run: `cargo fmt --all` and then `cargo test -p mkrew-ui --lib theme::`
Expected: PASS, with no snapshot change.
If another color fails, move only that color of that theme by the least amount that passes (spec section 6).

- [ ] **Step 7: Commit**

```bash
git add crates/mkrew-ui/src/theme.rs
git commit -m "fix(ui): check panel text on the window frame's color"
```

---

### Task 2: The right panel on the frame

**Files:**
- Modify: `crates/mkrew-ui/src/shell/inspector.rs` (`render_right_panel`)
- Create: `docs/decisions/0149-seamless-frame.md`
- Modify: `docs/SPEC.md` (§14)

**Interfaces:**
- Consumes: the contrast rules of Task 1; `Shell::sidebar_drawn(&self) -> bool`.
- Produces: nothing other tasks call.

This task only changes how the panel is painted, so it has no unit test; Task 4 checks it on screen.

- [ ] **Step 1: Remove the line under the icon tabs**

In `render_right_panel`, replace the comment over `let tabs = div()`:

```rust
        // The tab row is as high as the title bar and has its ground, with no line under it: the
        // panel runs up into the bar (ADR 0149). Icon tabs on the left, Tern style (ADR 0110);
        // the title is in the tooltip.
```

In the same chain delete these two lines, the ones between `.px(px(space::S))` and `.children(`:

```rust
            .border_b(px(theme::BORDER_WIDTH))
            .border_color(rgb(theme.divider))
```

- [ ] **Step 2: Put the panel on the frame**

In the `div()` at the end of the function, replace the two `.when(side == ..)` calls, `.border_color(..)` and `.bg(..)` with:

```rust
            // The step from the frame to the page sets the panel apart from the panes, as it does
            // for the sidebar. Beside the sidebar both are the frame, so a line parts them.
            .when(side == PanelSide::Left && self.sidebar_drawn(), |el| {
                el.border_l(px(theme::BORDER_WIDTH))
                    .border_color(rgb(theme.divider))
            })
            .bg(rgb(theme.sidebar))
```

- [ ] **Step 3: Write the ADR**

Run `ls docs/decisions | tail -3` first.
If 0149 is taken, use the next free number here, in the code comments and in the later tasks.

`docs/decisions/0149-seamless-frame.md`:

```markdown
# 0149 - One frame around the page

- Date: 2026-12-30
- Status: accepted (SPEC §10, §14; amends ADR 0109 and ADR 0117 for the right panel)
- Protocol: none. Migration: none.

## Context

The user found that the sidebar, the middle, the right panel and the tab bar did not read as one window.
The sidebar and the title bar were on the frame color, but the right panel was on the page color behind a line, so the frame was open on the right.
The tabs started right after the workspace name, above the sidebar, and lined up with nothing.

## Decision

- The right panel sits on the frame color, like the sidebar and the title bar.
  It has no line to the panes and none under its icon tabs.
- With the panel on the left, a 1 px line parts it from the sidebar, because both have the same color.
- While the full sidebar is open, the tabs start at its right edge and follow it when it is dragged.
  A left group wider than the sidebar pushes the tabs on; no text is cut for the alignment.
- The rule before the tabs is not drawn while the full sidebar is open.
- On this computer the computer chip shows its icon only, with the words in its tooltip (amends ADR 0147), so the left group fits in the default sidebar.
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
```

- [ ] **Step 4: Update SPEC §14**

Replace the sentence that starts with "Two panes meet at a 1 px `divider` line; the right panel keeps the same line" with:

```markdown
  Two panes meet at a 1 px `divider` line.
  The sidebar and the right panel have no line to the panes: both sit on `pane_gap`, the title bar's ground, so the step to `bg` sets them apart (ADR 0117, ADR 0149).
  With the panel on the left, a 1 px `divider` line parts it from the sidebar.
  The panel's tab row has no line under it.
```

Replace the sentence "The title bar uses `pane-gap` instead of `chrome`; the sidebar and the right panel keep their colors." with:

```markdown
  The title bar uses `pane-gap` instead of `chrome`, like the sidebar and the right panel.
```

In the token table, change the name cell of the `pane-gap` row to:

```markdown
`pane-gap` (the frame behind the panes, the sidebar, the right panel and the title bar)
```

- [ ] **Step 5: Check and commit**

Run: `cargo fmt --all` and then `cargo clippy -p mkrew-ui --all-targets -- -D warnings`
Expected: no warning.

```bash
git add crates/mkrew-ui/src/shell/inspector.rs docs/decisions/0149-seamless-frame.md docs/SPEC.md
git commit -m "feat(ui): put the right panel on the window frame (ADR 0149)"
```

---

### Task 3: Tabs start at the sidebar's edge

**Files:**
- Modify: `crates/mkrew-ui/src/sidebar.rs` (after `width_from_pointer`)
- Test: `crates/mkrew-ui/src/sidebar/tests.rs`
- Modify: `crates/mkrew-ui/src/shell/chrome.rs` (`render_title_bar`)
- Modify: `docs/SPEC.md` (§10)

**Interfaces:**
- Consumes: `Shell::sidebar_drawn(&self) -> bool`, `Layout::compact(self) -> bool`, `theme::title_bar_inset(os, fullscreen) -> f32`.
- Produces: `pub fn tabs_start(drawn: bool, compact: bool, sidebar_width: f32, inset: f32) -> Option<f32>` in `mkrew_ui::sidebar`; `Shell::drag_space(cx: &mut Context<'_, Self>) -> gpui::Div`.

- [ ] **Step 1: Write the failing test**

In `sidebar/tests.rs`, after `the_sidebar_width_follows_the_pointer_within_the_limits`:

```rust
#[test]
fn the_tabs_start_at_the_edge_of_the_full_sidebar_only() {
    let gap = theme::space::S;
    // Inset, box and the bar's gap add up to the sidebar's width.
    assert_eq!(tabs_start(true, false, 280.0, 12.0), Some(268.0 - gap));
    // Room for the macOS traffic lights comes out of the box, also at the narrowest.
    let mac = theme::MAC_TRAFFIC_LIGHTS_WIDTH;
    let narrow = tabs_start(true, false, theme::SIDEBAR_MIN_WIDTH, mac);
    assert_eq!(narrow, Some(theme::SIDEBAR_MIN_WIDTH - mac - gap));
    // The compact rail: the tabs stay after the left group.
    assert_eq!(tabs_start(true, true, 280.0, 12.0), None);
    // Hidden, or one window per workspace (no sidebar is drawn).
    assert_eq!(tabs_start(false, false, 280.0, 12.0), None);
}
```

- [ ] **Step 2: Run it to see it fail**

Run: `cargo test -p mkrew-ui --lib the_tabs_start_at_the_edge`
Expected: FAIL to compile, "cannot find function `tabs_start`".

- [ ] **Step 3: Write the function**

In `sidebar.rs`, after `width_from_pointer`:

```rust
/// Least width of the title bar's left group, so that the tabs after it start at the right edge
/// of the full sidebar (ADR 0149): `inset` is the bar's left padding, and the bar's gap follows
/// the group. `None` beside the compact rail or no sidebar: the tabs follow the group.
pub fn tabs_start(drawn: bool, compact: bool, sidebar_width: f32, inset: f32) -> Option<f32> {
    (drawn && !compact).then(|| sidebar_width - inset - theme::space::S)
}
```

- [ ] **Step 4: Run it to see it pass**

Run: `cargo test -p mkrew-ui --lib the_tabs_start_at_the_edge`
Expected: PASS.

- [ ] **Step 5: Share the drag space**

In `chrome.rs`, add this method before `render_title_bar`'s doc comment:

```rust
    /// Empty room of the title bar: it moves the window, and a double click acts as on the OS's
    /// own bar.
    fn drag_space(cx: &mut Context<'_, Self>) -> gpui::Div {
        div()
            .flex_1()
            .h_full()
            .window_control_area(WindowControlArea::Drag)
            .when(cfg!(target_os = "macos"), |el| {
                el.on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, event: &MouseDownEvent, window, _| {
                        if event.click_count == 2 {
                            window.titlebar_double_click();
                        } else {
                            window.start_window_move();
                        }
                    }),
                )
            })
    }
```

In `render_title_bar`, replace the whole `let drag = div()...;` statement and its comment with:

```rust
        // The tab area is a sibling of the drag spaces, so a click on a tab never moves the
        // window. This one always remains: the tab area shrinks first.
        let drag = Self::drag_space(cx).min_w(px(space::XXL));
```

- [ ] **Step 6: Align the left group**

After `let has_tabs = tab_area.is_some();` add:

```rust
        let inset = theme::title_bar_inset(Os::CURRENT, window.is_fullscreen());
        // Under the full sidebar the group is at least as wide as it is, so the tabs start with
        // the main area; a wider group pushes them on.
        let align = sidebar::tabs_start(
            self.sidebar_drawn(),
            self.sidebar_layout.compact(),
            self.sidebar_width,
            inset,
        )
        .filter(|_| main && has_tabs);
        let left = left.when(covered, |el| el.relative().child(cover_layer(cover, cx)));
        let left = match align {
            // The room after the group is outside the cover: it moves the window under a dialog too.
            Some(width) => div()
                .flex_none()
                .min_w(px(width))
                .h_full()
                .flex()
                .items_center()
                .child(left)
                .child(Self::drag_space(cx)),
            None => left,
        };
```

In the `bar` chain replace the padding, the left child and the rule:

```rust
            .pl(px(inset))
```

```rust
            .child(left)
            // A rule sets the left group apart from the tabs (never a drag or press target). Under
            // the full sidebar its edge does that.
            .when(has_tabs && align.is_none(), |el| el.child(title_rule(theme)))
```

`sidebar` is `mkrew_ui::sidebar`, which `chrome.rs` already has through `use crate::*;`.

In the doc comment of `render_title_bar`, replace "A 1 px rule sets each group apart (left, tab area, right)" with "A 1 px rule sets each group apart (left, tab area, right), except before the tabs while they line up with the full sidebar (ADR 0149)".

- [ ] **Step 6b: Show only the icon for this computer**

In `computer_chip`, delete `let name = machine.unwrap_or(mkrew_ui::machines::THIS_COMPUTER);` and replace the child that holds the name with:

```rust
            .children(machine.map(|name| {
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .child(name.to_owned())
            }))
```

In its doc comment replace "This computer is muted without an outline" with "This computer is a muted icon alone, so the tabs can start at the sidebar's edge (ADR 0149)".
In SPEC §10 replace the line "This computer: Lucide `monitor`, "This computer" in `text-muted`, no outline, no dot." with "This computer: Lucide `monitor` in `text-muted` alone, no name, no outline, no dot; the tooltip says "This window works on this computer" (ADR 0149)."
This is layout only, so Task 4 checks it on screen: with the default sidebar (280 px) the first tab lines up in this computer's window.

- [ ] **Step 7: Update SPEC §10**

After the sentence that starts with "A rule is never a drag or press target" add:

```markdown
  While the full sidebar is open, the tab area starts at the sidebar's right edge and follows it when it is dragged (`sidebar::tabs_start`, ADR 0149); the rule before it is not drawn then, and the room after the workspace name drags the window.
  A left group wider than the sidebar pushes the tab area on.
  With the compact rail, a hidden sidebar, a window per workspace or a detached window, the tab area follows the left group.
```

In the tab area's bullet replace "Only the drag space moves the window, so a click on a tab never does." with "Only empty room of the bar moves the window, so a click on a tab never does."

- [ ] **Step 8: Check and commit**

Run: `cargo fmt --all`, then `cargo clippy -p mkrew-ui --all-targets -- -D warnings`, then `cargo test -p mkrew-ui --lib sidebar::`
Expected: no warning, all pass.

```bash
git add crates/mkrew-ui/src/sidebar.rs crates/mkrew-ui/src/sidebar/tests.rs crates/mkrew-ui/src/shell/chrome.rs docs/SPEC.md
git commit -m "feat(ui): start the tabs at the sidebar's edge (ADR 0149)"
```

---

### Task 4: Check on screen, verify, record

**Files:**
- Create: `docs/screenshots/seamless-frame-*.png`
- Modify: `docs/HUMAN_CHECKS.md`, `docs/PROGRESS.md`

**Interfaces:**
- Consumes: the finished UI of Tasks 1 to 3.
- Produces: nothing.

- [ ] **Step 1: Build and start the sandbox**

```bash
cargo build -p mkrew-ui -p mkrew-daemon -p mkrew-cli -p mkrew-fakeagent --bins
powershell -File scripts/smoke.ps1 start -Theme dark
powershell -File scripts/smoke.ps1 keys -Keys "^+t"
powershell -File scripts/smoke.ps1 keys -Keys "^+y"
powershell -File scripts/smoke.ps1 shot -Out docs/screenshots/seamless-frame-dark.png -Width 1400 -Height 860
```

`^+t` opens a shell tab and `^+y` the right panel.
If the build says "Access is denied" for an exe, move that exe aside and build again.
If the machine draws at more than 100 %, use `-Width 2100 -Height 1290` so the window is not under its least size.

Look at the picture: the sidebar, the title bar and the panel have one color; no line stands left of the panel or under its icons; no text overlaps.

- [ ] **Step 2: Measure the alignment**

Save this as `$env:TEMP\frame-edge.ps1` (throwaway, never committed):

```powershell
param([string]$File)
Add-Type -AssemblyName System.Drawing
$b = New-Object System.Drawing.Bitmap (Resolve-Path $File).Path
function At($x, $y) { $b.GetPixel($x, $y).ToArgb() -band 0xFFFFFF }
# The main area is the first page-colored pixel (Mkrew Dark, 151518) of a row in the middle.
$y = [int]($b.Height / 2)
$edge = 0; while ((At $edge $y) -ne 0x151518) { $edge++ }
# The first pill is the first pixel off the frame (0B0B0D) near that edge, in the bar's middle.
$scale = [System.Drawing.Graphics]::FromHwnd([IntPtr]::Zero).DpiX / 96
$bar = [int](22 * $scale)
$tab = $edge - 6; while ((At $tab $bar) -eq 0x0B0B0D) { $tab++ }
"width $($b.Width) main area $edge first tab $tab difference $($tab - $edge)"
$b.Dispose()
```

Run: `powershell -File "$env:TEMP\frame-edge.ps1" docs/screenshots/seamless-frame-dark.png`
Expected: a difference of -1, 0 or 1.
If the scale the script reads is wrong (it is not DPI aware), read the bar's middle from the picture and set `$bar` by hand.

- [ ] **Step 3: The compact rail and the hidden sidebar**

```bash
powershell -File scripts/smoke.ps1 keys -Keys "^%b"
powershell -File scripts/smoke.ps1 shot -Out docs/screenshots/seamless-frame-compact-dark.png
powershell -File scripts/smoke.ps1 keys -Keys "^%b"
```

Expected: in the picture the tabs follow the workspace name, with the rule before them, as before this change.

- [ ] **Step 4: The narrowest sidebar with a long name**

Add a workspace with a long name:

```bash
powershell -File scripts/smoke.ps1 mk project add "$TEMP/mkrew-sandbox/ws/api/docs" --name a-workspace-with-a-long-name
powershell -File scripts/smoke.ps1 shot -Out "$TEMP/long.png"
```

Click its row in the sidebar with `smoke.ps1 click -FromX <x> -FromY <y>`, the position as fractions read from `long.png`, and open a tab with `keys -Keys "^+t"`.
Then drag the sidebar's edge to the left.
`E` is the "main area" number of step 2 less 2, divided by the picture's width:

```bash
powershell -File scripts/smoke.ps1 drag -Phase down -FromX E -FromY 0.5
powershell -File scripts/smoke.ps1 drag -Phase move -FromX E -FromY 0.5 -ToX 0.08 -ToY 0.5
powershell -File scripts/smoke.ps1 drag -Phase up -ToX 0.08 -ToY 0.5
powershell -File scripts/smoke.ps1 shot -Out docs/screenshots/seamless-frame-narrow-dark.png
```

Expected: the sidebar is at its least width; the tabs start right after the workspace name; nothing overlaps; the name is cut only at its usual widest size (`TITLE_CHIP_MAX_WIDTH`), as with the sidebar hidden (`keys -Keys "^+b"`, compare, and press it again).

- [ ] **Step 5: The panel on the left**

In `$TEMP/mkrew-sandbox/config/settings.toml` add the line `panel_side = "left"` right under `[ui]`; the app reads the file again by itself.

```bash
powershell -File scripts/smoke.ps1 shot -Out docs/screenshots/seamless-frame-left-dark.png
powershell -File scripts/smoke.ps1 keys -Keys "^+b"
powershell -File scripts/smoke.ps1 shot -Out docs/screenshots/seamless-frame-left-hidden-dark.png
powershell -File scripts/smoke.ps1 keys -Keys "^+b"
```

Expected: the first picture has one line between the sidebar and the panel, and the tabs line up with the sidebar's edge when the left group fits.
The second has no line at the window's left edge.

- [ ] **Step 6: A detached window**

Drag the tab out of the window: `drag -Phase down` on the tab, `move` to `-ToX 0.5 -ToY 0.6`, and look at a shot; a drop on a pane splits instead.
If the drop does not detach on the hidden desktop, run "Tab: Move to new window" from the palette (`keys -Keys "^+p"`, then its name, then `{ENTER}`).

Run: `powershell -File scripts/smoke.ps1 shot -Out "$TEMP/detached.png" -AllWindows`
Expected: the detached window's tabs follow the computer chip, with the rule between them.

- [ ] **Step 7: Light theme**

```bash
powershell -File scripts/smoke.ps1 stop
powershell -File scripts/smoke.ps1 start -Theme light
powershell -File scripts/smoke.ps1 keys -Keys "^+t"
powershell -File scripts/smoke.ps1 keys -Keys "^+y"
powershell -File scripts/smoke.ps1 shot -Out docs/screenshots/seamless-frame-light.png -Width 1400 -Height 860
powershell -File scripts/smoke.ps1 stop
```

Expected: as in step 1, and the panel's file names and counts are easy to read.
Delete `$env:TEMP\frame-edge.ps1`, `long.png` and `detached.png`.

If the panel's edge is hard to see in either theme, do not add a line: report it to the user with the picture (spec section 8).

- [ ] **Step 8: Record**

Under `## To verify (non-blocking)` in `docs/HUMAN_CHECKS.md`, after its introduction:

```markdown
### To verify - 2026-12-30 Seamless frame (ADR 0149)

Checked on the sandbox in Mkrew Dark and Mkrew Light (screenshots `docs/screenshots/seamless-frame-*`).

- [ ] **Your screen:** the right panel's edge against the terminal is easy enough to see without a line, in your theme.
- [ ] **Drag:** the empty room between the workspace name and the first tab moves the window, and a double click there maximizes it, also while a dialog is open.
- [ ] **Resize:** drag the sidebar's edge: the first tab follows it without a jump.
- [ ] **macOS:** the first tab lines up with the main area, in a window and in full screen; the empty room drags the window.
```

As the first note under `## Notes for the next session` in `docs/PROGRESS.md`:

```markdown
- 2026-12-30 seamless frame (spec docs/superpowers/specs/2026-12-30-seamless-frame-design.md, plan docs/superpowers/plans/2026-12-30-seamless-frame.md, ADR 0149, no protocol or migration, SPEC §10, §14): the right panel is on `theme.sidebar` without outer lines, `sidebar::tabs_start` and `Shell::drag_space` line the tabs up with the full sidebar, `theme::problems()` checks panel text on the frame. Checks in HUMAN_CHECKS "2026-12-30 Seamless frame". Outside the milestone loop.
```

- [ ] **Step 9: Full verify**

Run: `sh scripts/verify.sh`
Expected: `verify: OK`.
If rustc crashes on the `mkrew-ui` test build (STATUS_STACK_BUFFER_OVERRUN), run `cargo test --workspace -j 4` for the test part.

- [ ] **Step 10: Commit**

```bash
git add docs/screenshots/seamless-frame-*.png docs/HUMAN_CHECKS.md docs/PROGRESS.md
git commit -m "docs(ui): record the seamless frame checks"
```
