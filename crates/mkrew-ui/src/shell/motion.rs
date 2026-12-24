//! Every motion of the window (SPEC §14): short, ease-out, then still. gpui draws the end state
//! at once when the OS asks for less motion. Each id must be unique among what is drawn: two
//! springs with one id and different targets would repaint for ever.

use gpui::{Animation, AnimationElement, AnimationExt as _, SpringAnimation, ease_out_quint};

use crate::*;

fn fast() -> Animation {
    Animation::new(theme::motion::FAST).with_easing(ease_out_quint())
}

/// Fades `el` in while it rises `PANEL_RISE`: a panel, a menu, the content of a view or tab. It
/// plays when `id` is first drawn, so the id names what is shown.
pub(crate) fn enter<E: Styled + IntoElement + 'static>(
    id: impl Into<gpui::ElementId>,
    el: E,
) -> AnimationElement<E> {
    el.with_animation(id, fast(), |el, delta| {
        el.opacity(delta)
            .relative()
            .top(px(theme::PANEL_RISE * (1.0 - delta)))
    })
}

/// [`enter`] from the left, for what opens to the right of its button.
pub(crate) fn enter_left<E: Styled + IntoElement + 'static>(
    id: impl Into<gpui::ElementId>,
    el: E,
) -> AnimationElement<E> {
    el.with_animation(id, fast(), |el, delta| {
        el.opacity(delta)
            .relative()
            .left(px(-theme::PANEL_RISE * (1.0 - delta)))
    })
}

/// A row or card that is new (`fresh`, from `Arrivals`) fades in; others are drawn as they are.
/// `id` stays in the element's path either way: gpui keeps a pressed mouse button under that
/// path, so a row that stopped being new between press and release would lose the click.
pub(crate) fn arrive(
    id: impl Into<gpui::ElementId>,
    fresh: bool,
    el: impl Styled + IntoElement + 'static,
) -> gpui::AnyElement {
    let id = id.into();
    if !fresh {
        return follow(id, true, el, |el, _| el).into_any_element();
    }
    el.with_animation(id, fast(), |el, delta| el.opacity(delta))
        .into_any_element()
}

/// Fades `el` out and leaves it invisible until the caller drops it. It must take no clicks.
pub(crate) fn leave<E: Styled + IntoElement + 'static>(
    id: impl Into<gpui::ElementId>,
    el: E,
) -> AnimationElement<E> {
    el.with_animation(id, fast(), |el, delta| el.opacity(1.0 - delta))
}

/// Draws `el` at a value that follows `on` (0 to 1) on a spring: it moves only when `on`
/// changes, never when it is first drawn.
pub(crate) fn follow<E: IntoElement + 'static>(
    id: impl Into<gpui::ElementId>,
    on: bool,
    el: E,
    draw: impl FnOnce(E, f32) -> E + 'static,
) -> impl IntoElement {
    let target = if on { 1.0_f32 } else { 0.0 };
    el.with_spring(
        id,
        SpringAnimation::new(theme::motion::SPRING)
            .with_epsilon(theme::motion::SPRING_EPSILON)
            .to(target),
        move |el, value| draw(el, value.clamp(0.0, 1.0)),
    )
}
