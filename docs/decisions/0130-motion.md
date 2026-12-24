# 0130 - Short motion everywhere, none that loops

- Date: 2026-12-23
- Status: accepted (SPEC §14; keeps ADR 0086 and ADR 0118)
- Spec: `docs/superpowers/specs/2026-12-23-motion-optimistic-design.md` section 4
- Protocol: none. Migration: none.

## Context

Only dialogs, the media preview, the `+` row and the voice pill moved.
Views, menus, toasts and new rows appeared at once, and edits that show before the daemon answers (ADR 0129) made that more visible.
The user asked for motion everywhere and chose the level where every motion ends.

## Decision

- `shell/motion.rs` holds every effect: `enter` (fade and 4 px rise), `enter_left`, `arrive` (a new row fades in), `leave` (fade out) and `follow` (a value on a spring that follows a state).
  All end within `motion::SLOW`; gpui draws the end state when the OS asks for less motion.
- `mkrew_ui::arrivals::Arrivals` knows which rows were just added to a list, so loading, scrolling and filtering play nothing.
- Widths and pane sizes change in one step: a pane's width resizes its terminal, so a moving sidebar would send an agent a resize per frame.
- A closed dialog goes at once and only its scrim fades: its state is gone, and its buttons would act on nothing.
- Terminals, omp surfaces, typed text, the database grid and diff lines never move.

## Consequences

- `arrive` keeps its id in the element path after the fade: gpui stores a pressed mouse button under that path, and a path that changed between press and release lost the click.
- A Git file that changed while the panel was hidden fades in when the panel opens again.
- An animated element needs an id that is unique among what is drawn.
  Two springs with one id and different targets would repaint for ever, which is why `check_box` takes an id.
- A motion drawn by a Space window or the sidebar repaints that view for up to 180 ms; the cached panes reuse their paint (ADR 0114).
- A new list whose rows should fade in needs a line in `Shell::note_arrivals` and an `arrive` around its row.
