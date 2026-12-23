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
