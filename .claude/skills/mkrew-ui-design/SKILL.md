---
name: mkrew-ui-design
description: Visual design system and UI quality checklist for the Mkrew GPUI app — design tokens, spacing, radius, typography, status display, empty states, motion. Use for ANY change under crates/mkrew-ui (or the M0 spike UI), any new view, component, panel, dialog, or when the user mentions UI, design, theme, colors, layout, or "make it look good".
---

# Mkrew UI design

Full spec: `docs/SPEC.md` §14 (design system), §11 (status display), §13 (shortcuts).
Feel: simple, calm, soft, never rigid — Linear / Zed / Raycast. The terminal is the hero.

## Hard rules

1. Every color, spacing, radius, font size and duration comes from `theme.rs` tokens. No literals in components.
2. Spacing only from the scale 4 · 8 · 12 · 16 · 24 · 32. Radius 4 / 8 / 12.
3. One accent color. Status colors only for agent states, always paired with an icon + text.
4. Separate regions with spacing and subtle surface shifts; borders 1 px, faint, only if needed.
5. Secondary actions appear on hover/focus; every interactive element has hover, focus (visible ring), active, disabled states.
6. Every list/view has an empty state: one short sentence + one primary action showing its shortcut.
7. Motion 120–180 ms ease-out; respect reduce-motion. Only through `shell/motion.rs` (`enter`, `arrive`, `leave`, `follow`), with an id unique among what is drawn; nothing loops, no pane or panel size moves (ADR 0130).
8. Both themes (dark/light) must work; follow the OS setting.
9. Text contrast ≥ 4.5:1 for body text.
10. Tooltips show keyboard shortcuts; the command palette lists every action.
11. Every element with `.on_click(` or `.on_mouse_down(` is a widget from `shell/widgets.rs` or uses `.pressable(look, enabled, theme)` plus `.on_press(enabled, handler)`.
    Never call `.hover(`, `.active(` or `.cursor_pointer()` on a component outside `shell/widgets.rs` and `pressable.rs`; `group_hover(..)` is allowed anywhere.
    Looks: `Row`, `Chip`, `Icon`, `Text`, `Raised` (on a raised surface), `card_press` (board cards).
    A selected row uses `.pressable_unless(picked, look, theme)`, never `enabled = false` (that fades it).
    Exempt, no hover: resize grips (`grip_hover`), the terminal, drop zones, the scrim, text fields, text-selection surfaces, data grid cells (a selection surface, no per-cell hover), the media view's pan surface (ADR 0122).

## Before committing UI work

- Capture screenshots of the changed view in dark and light into `docs/screenshots/<milestone>-<view>-<theme>.png`
  (on Windows with `scripts/smoke.ps1`: `start -Theme dark`, drive the view, `shot -Out <file>`, `stop`)
  if you can do it automatically; otherwise add "check <view> visually (dark/light)" to
  `docs/HUMAN_CHECKS.md` → "To verify".
- Ask the `ui-reviewer` subagent (if available) to check the diff against this list.
- grep your diff for hex colors or raw numeric pixel values outside `theme.rs`; fix any hit.
- grep your diff for `.hover(`, `.active(` and `.cursor_pointer()` outside `shell/widgets.rs` and `pressable.rs` (the `ui-reviewer` check 9 has the exact regex); a hit is a bug: convert it to a widget or `.pressable(..)`.
