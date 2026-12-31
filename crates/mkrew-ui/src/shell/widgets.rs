//! Shared widgets: buttons, text fields, menus, status marks, tooltips.

use crate::*;
pub(crate) use mkrew_ui::pressable::{
    Look, PressStyle, Pressable, apply_press, press_style, press_style_on,
};
use mkrew_ui::window_mode::Cover;

/// A filled control (primary button, switch): the fill stays, it dims on hover and press.
fn filled_press(
    el: gpui::Stateful<gpui::Div>,
    enabled: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let style = PressStyle {
        hover_bg: None,
        pressed_bg: None,
        hover_fg: None,
        active_opacity: if enabled { opacity::ACTIVE } else { 1.0 },
        ..press_style(Look::Chip, enabled, theme)
    };
    apply_press(el, style).when(enabled, |el| {
        el.hover(|style| style.opacity(opacity::HOVER))
    })
}

/// A centered message: optional title, one sentence, optional smaller detail (an
/// [`empty_state`] without a glyph).
pub(crate) fn message(
    theme: &Theme,
    title: Option<&'static str>,
    sentence: SharedString,
    detail: Option<SharedString>,
) -> gpui::Div {
    empty_state(theme, None, title, sentence, detail)
}

/// A calm empty state (ADR 0027): an optional icon in a circle (`EMPTY_STATE_ICON`), an
/// optional title, one muted sentence and an optional smaller detail, centered in
/// a narrow column. An action under it adds `.mt(px(space::XS))` itself.
pub(crate) fn empty_state(
    theme: &Theme,
    glyph: Option<Icon>,
    title: Option<&'static str>,
    sentence: SharedString,
    detail: Option<SharedString>,
) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(space::M))
        .p(px(space::XL))
        .font_family(theme.ui_font_family.clone())
        .when_some(glyph, |el, glyph| {
            el.child(
                div()
                    .size(theme::rems_px(theme::EMPTY_STATE_TILE))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(radius::PILL))
                    .bg(gpui::rgba(theme.layer[0]))
                    .border(px(theme::BORDER_WIDTH))
                    .border_color(gpui::rgba(theme.layer[1]))
                    .child(icon_svg(glyph, theme::EMPTY_STATE_ICON, theme.text_subtle)),
            )
        })
        .children(title.map(|title| {
            div()
                .text_size(font_size::EMPTY_TITLE)
                .font_weight(FontWeight(weight::SEMIBOLD))
                .text_color(rgb(theme.text))
                .child(title)
        }))
        .child(
            div()
                .max_w(px(theme::EMPTY_STATE_MAX_WIDTH))
                .text_center()
                .text_size(font_size::BODY)
                .text_color(rgb(theme.text_subtle))
                .child(sentence),
        )
        .children(detail.map(|detail| {
            div()
                .max_w(px(theme::READABLE_WIDTH))
                .text_center()
                .text_size(font_size::META)
                .text_color(rgb(theme.text_subtle))
                .child(detail)
        }))
}

/// A one-line notice, shortened to fit; `color` sets errors apart from warnings.
pub(crate) fn notice(color: u32, text: String) -> gpui::Div {
    div()
        .min_w_0()
        .overflow_hidden()
        .text_ellipsis()
        .whitespace_nowrap()
        .text_size(font_size::META)
        .text_color(rgb(color))
        .child(text)
}

/// The shared frame of [`button`], [`quiet_button`] and [`danger_button`]: a control-height
/// row, no colors, no hover (gpui allows one `hover` per element). `label` is text or an
/// [`icon_svg`].
pub(crate) fn button_frame(
    id: impl Into<gpui::ElementId>,
    label: impl IntoElement,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(space::S))
        .h(theme::rems_px(theme::CONTROL_HEIGHT))
        .px(px(space::M))
        .rounded(px(radius::MEDIUM))
        .whitespace_nowrap()
        .text_size(font_size::BODY)
        .child(label)
}

/// A small text button: primary (accent fill, `on_accent` text, MEDIUM, `glass_hi` line) or ghost.
pub(crate) fn button(
    id: &'static str,
    label: impl IntoElement,
    theme: &Theme,
    primary: bool,
) -> gpui::Stateful<gpui::Div> {
    if primary {
        filled_press(
            button_frame(id, label)
                .relative()
                .bg(rgb(theme.accent))
                .text_color(rgb(button_fg(theme, true)))
                .font_weight(FontWeight(weight::MEDIUM))
                .child(accent_highlight(theme, radius::MEDIUM)),
            true,
            theme,
        )
    } else {
        quiet_button(id, label, theme)
    }
}

/// The keyboard focus halo (ADR 0085, amended by ADR 0117): a ring of the accent at
/// `FOCUS_HALO_ALPHA`, `FOCUS_HALO_SPREAD` wide, just outside the 1 px border of the box it is
/// a child of (`radius` is that box's corner radius). It is an absolute child of a `.relative()`
/// parent, so it never paints the interior (a spread shadow would, under a see-through fill).
pub(crate) fn focus_ring(accent: u32, radius: f32) -> gpui::Div {
    // An absolute child is placed from inside the parent's border.
    let out = px(-(theme::FOCUS_HALO_SPREAD + theme::BORDER_WIDTH));
    div()
        .absolute()
        .top(out)
        .bottom(out)
        .left(out)
        .right(out)
        .rounded(px(radius + theme::FOCUS_HALO_SPREAD))
        .border(px(theme::FOCUS_HALO_SPREAD))
        .border_color(gpui::rgba(theme::with_alpha(
            accent,
            theme::FOCUS_HALO_ALPHA,
        )))
}

/// The ring of a danger button, an error note and a destructive dialog's icon tile.
pub(crate) fn danger_ring(theme: &Theme, mix: f32) -> u32 {
    theme::mix(theme.danger_bg, theme.status_exited, mix)
}

/// A pill in the bottom row of an omp `ask` card (TSP, spec 7.6), its id built per node. `accent`
/// fills it with `accent` and `on_accent` text, and it dims on hover like a primary [`button`];
/// the neutral one is a raised fill whose hover is the step above it, the label staying `text`.
pub(crate) fn pill_button(
    id: impl Into<gpui::ElementId>,
    label: impl IntoElement,
    accent: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let pill = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .h(theme::rems_px(theme::PILL_HEIGHT))
        .px(px(space::M))
        .rounded(px(radius::PILL))
        .whitespace_nowrap()
        .text_size(font_size::META)
        .child(label);
    if accent {
        filled_press(
            pill.bg(rgb(theme.accent)).text_color(rgb(theme.on_accent)),
            true,
            theme,
        )
    } else {
        pill.bg(rgb(theme.surface_raised))
            .text_color(rgb(theme.text))
            .pressable_on(Look::Raised, theme.surface_raised, theme)
    }
}

/// The label color of [`button`]: `on_accent` on the primary fill, else `text_muted`. An
/// [`icon_text`] inside a button takes the same color (an svg does not inherit it).
pub(crate) fn button_fg(theme: &Theme, primary: bool) -> u32 {
    if primary {
        theme.on_accent
    } else {
        theme.text_muted
    }
}

/// Press feel for a control that is itself filled with `layer[0]` (the model pill, the Send
/// chip): the plain looks hover to `layer[0]`, which would not show on it, so this one hovers
/// to `layer[1]`. `enabled` false dims it with no hover and no pointer.
pub(crate) fn lift_press(
    el: gpui::Stateful<gpui::Div>,
    enabled: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let hover = gpui::rgba(theme.layer[1]);
    el.when(enabled, |el| {
        el.cursor_pointer()
            .hover(move |style| style.bg(hover))
            .active(|style| style.opacity(opacity::ACTIVE))
    })
    .when(!enabled, |el| el.opacity(opacity::DISABLED))
}

/// The composer's Send as a key chip (Tern): `COMPOSER_PILL_HEIGHT` tall, at least
/// `SEND_CHIP_MIN_WIDTH` wide, `radius::MEDIUM`, a `layer[0]` fill with a `layer[1]` ring and a
/// `SEND_GLYPH_SIZE` return glyph in `text_subtle` that turns `text` on hover (an svg does not
/// inherit its parent's color: through the id group). Dimmed with no hover while `enabled` is
/// false. Attach the handler with `.on_press(enabled, ..)`.
pub(crate) fn send_key_chip(
    id: &'static str,
    enabled: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let lit = theme.text;
    let glyph = icon_svg(
        Icon::CornerDownLeft,
        theme::SEND_GLYPH_SIZE,
        theme.text_subtle,
    )
    .when(enabled, |svg| {
        svg.group_hover(id, move |style| style.text_color(rgb(lit)))
    });
    lift_press(
        div()
            .id(id)
            .group(id)
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .h(theme::rems_px(theme::COMPOSER_PILL_HEIGHT))
            .min_w(theme::rems_px(theme::SEND_CHIP_MIN_WIDTH))
            .rounded(px(radius::MEDIUM))
            .bg(gpui::rgba(theme.layer[0]))
            .border(px(theme::BORDER_WIDTH))
            .border_color(gpui::rgba(theme.layer[1]))
            .child(glyph),
        enabled,
        theme,
    )
}

/// The Stop button of an omp pane's dock (Tern): a text button "Stop", `COMPOSER_PILL_HEIGHT`
/// tall, `px(M)`, `radius::MEDIUM`, META SEMIBOLD `danger_text` on `status_exited` at 8 % with a
/// 22 % ring; hover 14 %. Dimmed with no hover or pointer while `enabled` is false. Attach the
/// tooltip (with its key) and `.on_press(enabled, ..)`.
pub(crate) fn stop_text_button(
    id: &'static str,
    enabled: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let tint = |alpha: f32| gpui::rgba(theme::with_alpha(theme.status_exited, alpha));
    let hover = tint(theme::STOP_HOVER_ALPHA);
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .h(theme::rems_px(theme::COMPOSER_PILL_HEIGHT))
        .px(px(space::M))
        .rounded(px(radius::MEDIUM))
        .bg(tint(theme::STOP_FILL_ALPHA))
        .border(px(theme::BORDER_WIDTH))
        .border_color(tint(theme::STOP_RING_ALPHA))
        .text_size(font_size::META)
        .font_weight(FontWeight(weight::SEMIBOLD))
        .text_color(rgb(theme.danger_text))
        .when(enabled, |el| {
            el.cursor_pointer()
                .hover(move |style| style.bg(hover))
                .active(|style| style.opacity(opacity::ACTIVE))
        })
        .when(!enabled, |el| el.opacity(opacity::DISABLED))
        .child("Stop")
}

/// The scroll-to-the-end button of a transcript list: a quiet `SCROLL_END_BUTTON_SIZE` icon button
/// with no fill, no frame and no shadow (so the `Look::Icon` hover, `layer[0]`, shows), a 16 px
/// chevron in `text_subtle` that turns `text` on hover (through the id group: an svg does not
/// inherit its parent's color). It floats over the list, so it takes the mouse itself: only the
/// wheel passes through.
pub(crate) fn scroll_end_button(id: &'static str, theme: &Theme) -> gpui::Stateful<gpui::Div> {
    let lit = theme.text;
    div()
        .id(id)
        .group(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(theme::rems_px(theme::SCROLL_END_BUTTON_SIZE))
        .rounded(px(radius::MEDIUM))
        .block_mouse_except_scroll()
        .pressable(Look::Icon, true, theme)
        .child(
            icon_svg(Icon::ChevronDown, theme::ICON_SIZE, theme.text_subtle)
                .group_hover(id, move |style| style.text_color(rgb(lit))),
        )
}

/// A button label with a leading icon: `glyph`, then `text`, on one line, both in `color`.
pub(crate) fn icon_text(glyph: Icon, text: impl IntoElement, color: u32) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(space::XS))
        .child(icon_svg(glyph, theme::ICON_SIZE_SMALL, color))
        .child(text)
}

/// A secondary button: `surface_raised` fill, 1 px `layer[1]` ring, `glass_hi` line, `text` label
/// MEDIUM; hover steps the fill up and the ring to `layer[2]`.
pub(crate) fn secondary_button(
    id: &'static str,
    label: impl IntoElement,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let style = PressStyle {
        hover_border: Some(gpui::rgba(theme.layer[2])),
        ..press_style_on(Look::Row, true, theme, Some(theme.surface_raised))
    };
    apply_press(
        button_frame(id, label)
            .relative()
            .bg(rgb(theme.surface_raised))
            .border(px(theme::BORDER_WIDTH))
            .border_color(gpui::rgba(theme.layer[1]))
            .text_color(rgb(theme.text))
            .font_weight(FontWeight(weight::MEDIUM))
            .child(top_highlight(theme, radius::MEDIUM)),
        style,
    )
}

/// A ghost [`button`]: muted label, the `Look::Icon` hover (a layer step, the label to `text`).
pub(crate) fn quiet_button(
    id: impl Into<gpui::ElementId>,
    label: impl IntoElement,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    button_frame(id, label)
        .text_color(rgb(theme.text_muted))
        .pressable(Look::Icon, true, theme)
}

/// A [`button`] that cannot be used right now: faded, no hover, no click.
pub(crate) fn disabled_button(
    id: &'static str,
    label: impl IntoElement,
    theme: &Theme,
    primary: bool,
) -> gpui::Stateful<gpui::Div> {
    let base = div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(space::S))
        .h(theme::rems_px(theme::CONTROL_HEIGHT))
        .px(px(space::M))
        .rounded(px(radius::MEDIUM))
        .whitespace_nowrap()
        .text_size(font_size::BODY)
        .child(label);
    if primary {
        // A muted fill, not a faded accent: it must not read as the next step.
        base.bg(rgb(theme.border))
            .text_color(rgb(theme.text_disabled))
            .font_weight(FontWeight(weight::MEDIUM))
    } else {
        base.text_color(rgb(theme.text_muted))
            .pressable(Look::Row, false, theme)
    }
}

/// A ghost [`button`] that discards work (Discard, Undo's confirm): `danger_bg` fill with a 1 px
/// ring and `danger_text`; hover lifts the fill and strengthens the ring. Give it
/// `focusable_bordered`, not `focus_stop` (which would clear its ring at rest).
pub(crate) fn danger_button(
    id: &'static str,
    label: impl IntoElement,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let style = PressStyle {
        hover_border: Some(rgb(danger_ring(theme, theme::DANGER_RING_HOVER_MIX))),
        hover_fg: None,
        ..press_style_on(Look::Row, true, theme, Some(theme.danger_bg))
    };
    apply_press(
        button_frame(id, label)
            .bg(rgb(theme.danger_bg))
            .border(px(theme::BORDER_WIDTH))
            .border_color(rgb(danger_ring(theme, theme::DANGER_RING_MIX)))
            .text_color(rgb(theme.danger_text)),
        style,
    )
}

/// Keyboard focus for the controls of a modal dialog (ADR 0085, amended by ADR 0117). gpui keeps
/// the focus handle of an element that has a tab index in its element state, so a control needs
/// no field on `Shell`. Every control here is a `Stateful<Div>` ([`button`], [`secondary_button`],
/// [`quiet_button`], [`danger_button`], [`icon_button`], [`segment`], chips, check rows).
/// A style refinement cannot add an outer ring (that needs a child, and gpui has no group focus
/// style), so these show the accent border only; fields, search boxes and the confirm prompt,
/// which know they are focused, draw [`focus_ring`] as well.
pub(crate) trait DialogControl: Sized {
    /// A Tab stop that shows the accent border while the keyboard has it. It keeps a 1 px
    /// border, transparent at rest, so the ring shifts nothing. Enter / Space click it (gpui).
    fn focus_stop(self, theme: &Theme) -> Self;
    /// [`DialogControl::focus_stop`] for a control that already draws its own 1 px border (a
    /// secondary button, a chip): only the ring color changes.
    fn focusable_bordered(self, theme: &Theme) -> Self;
    /// [`DialogControl::focus_stop`] for a button filled with the accent: the border is
    /// `focus_ring` (the text color), which reads on the fill.
    fn focus_stop_filled(self, theme: &Theme) -> Self;
    /// ← / → on a focused chip move the keyboard to its neighbour in a row of `len`; the
    /// ends keep it.
    fn chip_arrows(self, index: usize, len: usize) -> Self;
    /// The panel of a modal dialog: it has the keyboard through `focus` (a Tab stop when the
    /// dialog has `has_text` fields, so Shift+Tab can come back to them), `guard` runs first
    /// in the capture phase ([`Shell::dialog_guard`]) and `on_key` gets every key.
    fn dialog_root(
        self,
        focus: &FocusHandle,
        has_text: bool,
        guard: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
        on_key: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self;
}

impl DialogControl for gpui::Stateful<gpui::Div> {
    fn focus_stop(self, theme: &Theme) -> Self {
        self.border(px(theme::BORDER_WIDTH))
            .border_color(gpui::transparent_black())
            .focusable_bordered(theme)
    }

    fn focusable_bordered(self, theme: &Theme) -> Self {
        let accent = rgb(theme.accent);
        self.tab_index(0)
            .focus_visible(move |style| style.border_color(accent))
    }

    fn focus_stop_filled(self, theme: &Theme) -> Self {
        let ring = rgb(theme.focus_ring);
        self.border(px(theme::BORDER_WIDTH))
            .border_color(gpui::transparent_black())
            .tab_index(0)
            .focus_visible(move |style| style.border_color(ring))
    }

    fn chip_arrows(self, index: usize, len: usize) -> Self {
        self.on_key_down(move |event, window, cx| {
            let Some(step) = dialog_focus::group_step(&event.keystroke, index, len) else {
                return;
            };
            cx.stop_propagation();
            match step {
                dialog_focus::Step::Prev => window.focus_prev(cx),
                dialog_focus::Step::Next => window.focus_next(cx),
                dialog_focus::Step::Stay => {}
            }
        })
    }

    fn dialog_root(
        self,
        focus: &FocusHandle,
        has_text: bool,
        guard: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
        on_key: impl Fn(&KeyDownEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.track_focus(&focus.clone().tab_stop(has_text))
            .capture_key_down(guard)
            .on_key_down(on_key)
    }
}

/// A keyboard shortcut hint (`Keymap::label` text): a small mono key cap, `KBD_HEIGHT` high. On
/// an accent button it is drawn in `on_accent` at reduced opacity.
pub(crate) fn kbd(text: String, theme: &Theme, on_accent: bool) -> gpui::Div {
    let base = div()
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .h(theme::rems_px(theme::KBD_HEIGHT))
        .min_w(theme::rems_px(theme::KBD_MIN_WIDTH))
        .px(px(space::XS))
        .text_size(font_size::META)
        .font_weight(FontWeight(weight::MEDIUM));
    if on_accent {
        base.text_color(rgb(theme.on_accent))
            .opacity(opacity::SECONDARY)
            .child(text)
    } else {
        base.rounded(px(radius::TAG))
            .border(px(theme::BORDER_WIDTH))
            .border_color(gpui::rgba(theme.layer[1]))
            .bg(gpui::rgba(theme.layer[0]))
            .font_family(theme.terminal_font_family.clone())
            .text_size(font_size::OVERLINE)
            .text_color(rgb(theme.text_muted))
            .child(text)
    }
}

/// Covers a group of title bar controls while a dialog is open: it swallows the mouse, so the
/// controls neither click nor hover.
pub(crate) fn inert_layer() -> gpui::Div {
    div().absolute().inset_0().occlude()
}

/// [`inert_layer`], but over a window whose dialog is open in another one a press brings that
/// window forward.
pub(crate) fn cover_layer(cover: Cover, cx: &Context<'_, Shell>) -> gpui::Div {
    inert_layer().when(cover == Cover::Raise, |el| {
        el.on_mouse_down(
            MouseButton::Left,
            cx.listener(|shell, _, window, cx| {
                cx.stop_propagation();
                shell.raise_modal(window, cx);
            }),
        )
    })
}

/// One minimize / maximize / close button of the Windows title bar. `area` makes Windows treat
/// it as the system caption button (hover shows here; the click and the Snap Layouts flyout are
/// the system's). The close icon turns `on_accent` on the red hover through the `id` group: an
/// svg does not inherit its parent's hover color.
pub(crate) fn window_control(
    id: &'static str,
    glyph: Icon,
    area: WindowControlArea,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let close = matches!(area, WindowControlArea::Close);
    let (hover, on_hover) = (theme.hover, theme.on_accent);
    let red = theme.status_exited;
    div()
        .id(id)
        .group(id)
        .window_control_area(area)
        .flex_none()
        .w(theme::rems_px(theme::WINDOW_CONTROL_WIDTH))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .hover(move |style| style.bg(rgb(if close { red } else { hover })))
        .child(
            icon_svg(glyph, theme::ICON_SIZE_SMALL, theme.text_subtle).when(close, |icon| {
                icon.group_hover(id, move |style| style.text_color(rgb(on_hover)))
            }),
        )
}

/// A square ghost button holding one icon (theme toggle, sidebar +).
pub(crate) fn icon_button(
    id: impl Into<gpui::ElementId>,
    glyph: Icon,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    icon_button_in(id, glyph, theme.text_muted, theme)
}

/// The frame of [`icon_button_in`], [`small_icon_button`] and [`disabled_icon_button`]: a square
/// of `box_size`, an icon of `icon_size`. `rest` is its fill at rest ([`toggle_icon_button`]): the
/// hover is laid over it, so the fill stays under the pointer.
fn icon_frame(
    id: impl Into<gpui::ElementId>,
    glyph: Icon,
    (box_size, icon_size): (f32, f32),
    color: u32,
    enabled: bool,
    rest: Option<u32>,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let frame = div()
        .id(id)
        .flex_none()
        .size(theme::rems_px(box_size))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius::MEDIUM))
        .text_color(rgb(theme.text_muted))
        .when_some(rest, |el, fill| el.bg(rgb(fill)));
    apply_press(frame, press_style_on(Look::Icon, enabled, theme, rest))
        .child(icon_svg(glyph, icon_size, color))
}

/// An [`icon_button`] whose icon is drawn in `color`: a state (the phone icon is accent while
/// phone access is on).
pub(crate) fn icon_button_in(
    id: impl Into<gpui::ElementId>,
    glyph: Icon,
    color: u32,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    icon_frame(
        id,
        glyph,
        (theme::CONTROL_HEIGHT, theme::ICON_SIZE),
        color,
        true,
        None,
        theme,
    )
}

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
    icon_frame(
        id,
        glyph,
        (theme::CONTROL_HEIGHT, theme::ICON_SIZE),
        color,
        true,
        on.then_some(theme.accent_bg),
        theme,
    )
}

/// A check box: a `layer[3]` ring; the accent fill with its check fades with `checked`. Only the
/// box: the row around it takes the press. `id` must be unique in the row's parent.
pub(crate) fn check_box(id: impl Into<gpui::ElementId>, checked: bool, theme: &Theme) -> gpui::Div {
    let mark = div()
        .absolute()
        .inset(px(-theme::BORDER_WIDTH))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius::SMALL))
        .bg(rgb(theme.accent))
        .child(icon_svg(
            Icon::Check,
            theme::CHECK_MARK_SIZE,
            theme.on_accent,
        ));
    div()
        .relative()
        .flex_none()
        .size(theme::rems_px(theme::ICON_SIZE_SMALL))
        .rounded(px(radius::SMALL))
        .border(px(theme::BORDER_WIDTH))
        .border_color(gpui::rgba(theme.layer[3]))
        .child(follow(id, checked, mark, |el, on| el.opacity(on)))
}

/// A 26 px icon button with a 14 px icon in `text_subtle` (a dialog's close).
pub(crate) fn small_icon_button(
    id: impl Into<gpui::ElementId>,
    glyph: Icon,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    icon_frame(
        id,
        glyph,
        (theme::ICON_BUTTON_SIZE, theme::ICON_SIZE_SMALL),
        theme.text_subtle,
        true,
        None,
        theme,
    )
}

/// An icon button that cannot be used right now (the update button while it downloads, Fetch
/// while Push runs): faded, no hover, no pointer. Attach no click to it.
pub(crate) fn disabled_icon_button(
    id: impl Into<gpui::ElementId>,
    glyph: Icon,
    color: u32,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    icon_frame(
        id,
        glyph,
        (theme::CONTROL_HEIGHT, theme::ICON_SIZE),
        color,
        false,
        None,
        theme,
    )
}

/// A small action inside a list row ("Stage" on a file row, "Stage hunk" on a hunk header, a
/// tab's X, or an [`icon_svg`]): no vertical padding, so the row keeps its height. It sits on a
/// row that is hovered or selected itself, so it hovers one step above them (`Look::Raised`).
pub(crate) fn row_action(
    id: SharedString,
    label: impl IntoElement,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .px(px(space::XS))
        .rounded(px(radius::SMALL))
        .font_family(theme.ui_font_family.clone())
        .text_size(font_size::META)
        .text_color(rgb(theme.text_muted))
        .pressable(Look::Raised, true, theme)
        .child(label)
}

/// An element of the full sidebar whose hover is the fill `hover`: its colors are the design's
/// own (ADR 0152), not the theme's layers.
pub(crate) fn fill_press(
    el: gpui::Stateful<gpui::Div>,
    hover: u32,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    apply_press(
        el,
        PressStyle {
            hover_bg: Some(rgb(hover)),
            pressed_bg: None,
            hover_fg: None,
            active_opacity: opacity::ACTIVE,
            ..press_style(Look::Row, true, theme)
        },
    )
}

/// The hover tint of a resize grip (sidebar, pane divider, Markdown split). The caller sets the
/// cursor and the drag handlers; a grip is not a button, so it has no `Look`.
pub(crate) fn grip_hover(
    grip: gpui::Stateful<gpui::Div>,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let tint = theme.frame_line();
    grip.hover(move |style| style.bg(gpui::rgba(tint)))
}

/// A surface you pick lines from with a mouse down (a diff line): a pointer and, unless it is
/// already `picked`, a border preview of the pick bar. Not a button, so no `Look`.
pub(crate) fn pick_surface(el: gpui::Div, picked: bool, border: u32) -> gpui::Div {
    el.cursor_pointer().when(!picked, |el| {
        el.hover(move |style| style.border_color(rgb(border)))
    })
}

/// The "+" over the sign of a diff line, shown while the pointer is on its row (the group
/// `pr-line`): opens a comment there.
pub(crate) fn line_add_button(
    id: impl Into<gpui::ElementId>,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .absolute()
        .top_0()
        .w(px(theme::DIFF_SIGN_WIDTH))
        .h(px(theme::DIFF_LINE_HEIGHT))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius::TAG))
        .bg(rgb(theme.accent))
        .invisible()
        .group_hover("pr-line", |style| style.visible())
        .pressable_on(Look::Raised, theme.accent, theme)
        .child(icon_svg(
            Icon::Plus,
            theme::ICON_SIZE_SMALL,
            theme.on_accent,
        ))
}

/// A board card (task card, issue card): a pointer, the border lights on hover unless the card
/// is `selected`, and it dims while pressed. The fill does not change on hover, so a chip
/// inside the card (Edit, Undo) keeps a hover of its own that is visible.
pub(crate) fn card_press(
    card: gpui::Stateful<gpui::Div>,
    selected: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let border = theme.border;
    card.cursor_pointer()
        .when(!selected, |el| {
            el.hover(move |style| style.border_color(rgb(border)))
        })
        .active(|style| style.opacity(opacity::ACTIVE))
}

/// A segmented control's container (title bar views, sidebar filter, Board, Git): a `layer[0]`
/// track. Children are [`segment`]s.
pub(crate) fn segmented(theme: &Theme) -> gpui::Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .p(px(theme::SEGMENT_PADDING))
        .rounded(px(radius::SEGMENTED))
        .bg(gpui::rgba(theme.layer[0]))
}

/// One segment of a [`segmented`] control: selected = a lifted `surface_raised` chip with a ring
/// and full text, else transparent and muted with a hover.
pub(crate) fn segment(
    id: impl Into<gpui::ElementId>,
    active: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    segment_in(id, active, true, theme)
}

/// [`segment`] that can be disabled (a read-only Settings page): faded, no pointer, no hover.
pub(crate) fn segment_in(
    id: impl Into<gpui::ElementId>,
    active: bool,
    enabled: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(space::XS))
        .h(theme::rems_px(theme::SEGMENT_HEIGHT))
        .px(px(space::M))
        .rounded(px(radius::CHIP))
        .border(px(theme::BORDER_WIDTH))
        .border_color(gpui::transparent_black())
        .whitespace_nowrap()
        .text_size(font_size::BODY)
        .font_weight(FontWeight(weight::MEDIUM))
        // The lifted chip is a layer under the label: it fades from one segment to the other.
        .child(follow(
            "segment-lift",
            active,
            div()
                .absolute()
                .inset(px(-theme::BORDER_WIDTH))
                .rounded(px(radius::CHIP))
                .border(px(theme::BORDER_WIDTH))
                .border_color(gpui::rgba(theme.layer[1]))
                .bg(rgb(theme.surface_raised))
                .child(top_highlight(theme, radius::CHIP)),
            |el, on| el.opacity(on),
        ))
        .when(active, |el| {
            el.text_color(rgb(theme.text))
                .when(enabled, |el| el.cursor_pointer())
                .when(!enabled, |el| el.opacity(opacity::DISABLED))
        })
        .when(!active, |el| {
            el.text_color(rgb(theme.text_muted))
                .pressable(Look::Chip, enabled, theme)
        })
}

/// An icon tab of the right panel's tab row (Files, Session, Git), Tern style (ADR 0110): the
/// shown one has the `accent_bg` fill and an `accent_text` icon (ADR 0117), the others a muted
/// icon and the `pressable` hover. The caller adds a count chip, the tooltip and the press.
pub(crate) fn panel_tab(
    id: impl Into<gpui::ElementId>,
    glyph: Icon,
    active: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .gap(px(space::XS))
        .h(theme::rems_px(theme::PANEL_TAB_HEIGHT))
        .px(px(space::S))
        .rounded(px(radius::MEDIUM))
        .when(active, |el| el.bg(rgb(theme.accent_bg)))
        .pressable_unless(active, Look::Icon, theme)
        .child(icon_svg(
            glyph,
            theme::ICON_SIZE,
            if active {
                theme.accent_text
            } else {
                theme.text_muted
            },
        ))
}

/// A text tab underlined in the accent while shown (the Git panel's repository and section
/// tabs): full text when shown, muted with the text hover otherwise. It fills its row's
/// height; the caller sets the text size and adds the label and the press.
pub(crate) fn underline_tab(
    id: impl Into<gpui::ElementId>,
    active: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .min_w_0()
        .h_full()
        .flex()
        .items_center()
        .gap(px(space::XS))
        .px(px(space::M))
        .border_b(px(theme::PANE_ACCENT_WIDTH))
        .border_color(if active {
            rgb(theme.accent).into()
        } else {
            gpui::transparent_black()
        })
        .whitespace_nowrap()
        .when(active, |el| el.text_color(rgb(theme.text)))
        .when(!active, |el| {
            el.text_color(rgb(theme.text_muted))
                .pressable(Look::Text, true, theme)
        })
}

/// What a tab shrinks to before the tab area scrolls.
pub(crate) fn tab_min_width(shown: bool) -> f32 {
    if shown {
        theme::TAB_ACTIVE_MIN_WIDTH
    } else {
        theme::TAB_MIN_WIDTH
    }
}

/// A tab of the title bar (ADR 0141): a pill of its own, with a faint outline. The shown one has
/// the `tab_active` fill and a stronger outline. `id` is also the hover group of the × inside
/// ([`tab_close_slot`]).
pub(crate) fn tab_frame(id: SharedString, shown: bool, theme: &Theme) -> gpui::Stateful<gpui::Div> {
    let (max_width, right) = if shown {
        (theme::TAB_ACTIVE_MAX_WIDTH, theme::TAB_PADDING_CLOSE)
    } else {
        (theme::TAB_MAX_WIDTH, theme::TAB_PADDING)
    };
    let frame = div()
        .id(id.clone())
        .group(id)
        .relative()
        .h(theme::rems_px(theme::TAB_CHIP_HEIGHT))
        .flex()
        .items_center()
        .gap(px(space::S))
        .pl(px(theme::TAB_PADDING))
        .pr(px(right))
        .max_w(theme::rems_px(max_width));
    tab_look(frame, shown, &theme.tab, theme.tab_active, theme)
}

/// The pill of a tab, without its size: outline, fill, text and hover, in `colors` with the fill
/// `active` when `shown`. A tab of the title bar and an agent row of the sidebar share it.
pub(crate) fn tab_look(
    el: gpui::Stateful<gpui::Div>,
    shown: bool,
    colors: &theme::TabColors,
    active: u32,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let frame = el
        .rounded(px(radius::MEDIUM))
        .border(px(theme::BORDER_WIDTH))
        .border_color(rgb(if shown {
            colors.outline_active
        } else {
            colors.outline
        }))
        .whitespace_nowrap()
        .text_size(font_size::BODY);
    if shown {
        frame
            .bg(rgb(active))
            .text_color(rgb(colors.title_active))
            .font_weight(FontWeight(weight::MEDIUM))
            // Picked, not disabled: the pointer for the double-click rename.
            .pressable_unless(true, Look::Chip, theme)
    } else {
        let frame = frame
            .text_color(rgb(colors.title))
            .font_weight(FontWeight(weight::REGULAR));
        apply_press(
            frame,
            PressStyle {
                hover_bg: Some(rgb(colors.hover)),
                pressed_bg: Some(rgb(active)),
                hover_fg: None,
                ..press_style(Look::Chip, true, theme)
            },
        )
    }
}

/// Where the × of a tab that is not shown sits: over the end of the title while the pointer is on
/// the tab (`group`), so at rest the title has the whole width.
pub(crate) fn tab_close_slot(
    group: SharedString,
    close: impl IntoElement,
    colors: &theme::TabColors,
) -> gpui::Div {
    div()
        .absolute()
        .top_0()
        .right_0()
        .h_full()
        .flex()
        .items_center()
        .px(px(space::XS))
        .rounded(px(radius::MEDIUM))
        .bg(rgb(colors.hover))
        .invisible()
        .group_hover(group, |style| style.visible())
        .child(close)
}

/// The keyword of a tab's title (`history::title_badge`): small mono text in its own color. Gives
/// way after the title.
pub(crate) fn tab_keyword(keyword: &str, colors: &theme::TabColors, theme: &Theme) -> gpui::Div {
    div()
        .flex_shrink_1()
        .min_w_0()
        .truncate()
        .font_family(theme.terminal_font_family.clone())
        .text_size(theme::TAB_KEYWORD_TEXT)
        .font_weight(FontWeight(weight::SEMIBOLD))
        .text_color(rgb(colors.keyword(keyword)))
        .child(keyword.to_owned())
}

/// An agent's badge on a tab. Never a brand color: color is for status.
pub(crate) fn tab_agent_icon(badge: sidebar::Badge, color: u32) -> gpui::AnyElement {
    match badge {
        sidebar::Badge::Logo(logo) => {
            icons::logo_svg(logo, theme::TAB_ICON_SIZE, color).into_any_element()
        }
        sidebar::Badge::Text(text) => div()
            .flex_none()
            .pb(px(theme::TEXT_LIFT * 2.0))
            .text_size(font_size::META)
            .text_color(rgb(color))
            .child(text)
            .into_any_element(),
    }
}

/// A button of the tab strip (a tab's ×, the `+`): a `size` px square with an `icon_size` icon
/// that lights with its fill under the pointer.
pub(crate) fn tab_control(
    id: SharedString,
    glyph: Icon,
    (size, icon_size): (f32, f32),
    colors: &theme::TabColors,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let over = rgb(colors.control_over);
    let button = div()
        .id(id.clone())
        .group(id.clone())
        .flex_none()
        .size(theme::rems_px(size))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius::TAG));
    apply_press(
        button,
        PressStyle {
            hover_bg: Some(rgb(colors.control_bg)),
            pressed_bg: None,
            hover_fg: None,
            active_opacity: opacity::ACTIVE,
            ..press_style(Look::Icon, true, theme)
        },
    )
    // An svg does not inherit its parent's hover color.
    .child(
        icon_svg(glyph, icon_size, colors.control)
            .group_hover(id, move |style| style.text_color(over)),
    )
}

/// The status icon that leads a tab (ADR 0141), named for screen readers. The running arc turns
/// one step per [`theme::STATUS_TICK`], like [`orbit_mark`] (`Shell::tab_runs` keeps the bar
/// redrawing).
pub(crate) fn tab_status_mark(
    id: SharedString,
    state: TabStatus,
    now: i64,
    tab: &theme::TabColors,
) -> gpui::Stateful<gpui::Div> {
    let icon = |glyph, color| icon_svg(glyph, theme::TAB_STATUS_SIZE, color);
    let dot = || {
        div()
            .size(theme::rems_px(theme::TAB_STATUS_DOT))
            .rounded_full()
    };
    let mark = match state {
        TabStatus::Working => {
            let turn = gpui::percentage(status::orbit_step(now) as f32 / theme::ORBIT_STEPS as f32);
            icon(Icon::LoaderCircle, tab.running)
                .with_transformation(gpui::Transformation::rotate(turn))
                .into_any_element()
        }
        TabStatus::NeedsInput => dot().bg(rgb(tab.needs_you)).into_any_element(),
        TabStatus::Finished(_) | TabStatus::Done => icon(Icon::Check, tab.done).into_any_element(),
        TabStatus::Failed => icon(Icon::X, tab.failed).into_any_element(),
        TabStatus::Idle => dot()
            .border(theme::rems_px(theme::TAB_STATUS_RING))
            .border_color(rgb(tab.idle))
            .into_any_element(),
    };
    div()
        .id(id)
        .role(gpui::Role::Image)
        .aria_label(state.label())
        .flex_none()
        .size(theme::rems_px(theme::TAB_STATUS_SIZE))
        .flex()
        .items_center()
        .justify_center()
        .child(mark)
}

/// The 1 px rule between two groups of the tab area.
pub(crate) fn title_rule(theme: &Theme) -> gpui::Div {
    div()
        .flex_none()
        .w(px(theme::BORDER_WIDTH))
        .h(theme::rems_px(theme::TITLE_RULE_HEIGHT))
        .mx(px(space::XS))
        .bg(gpui::rgba(theme.frame_line()))
}

/// A status pill: a 6 px dot in `color` (hollow = a ring) and `label` in `fg` on `bg`.
pub(crate) fn status_pill(
    label: impl IntoElement,
    color: u32,
    hollow: bool,
    fg: u32,
    bg: impl Into<gpui::Fill>,
) -> gpui::Div {
    let dot = div()
        .flex_none()
        .size(theme::rems_px(theme::STATUS_DOT_LARGE))
        .rounded_full();
    let dot = if hollow {
        dot.border(px(theme::BORDER_WIDTH)).border_color(rgb(color))
    } else {
        dot.bg(rgb(color))
    };
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(space::XS))
        .h(theme::rems_px(theme::PILL_HEIGHT))
        .px(px(space::S))
        .rounded(px(radius::PILL))
        .bg(bg)
        .border(px(theme::BORDER_WIDTH))
        .border_color(gpui::rgba(theme::with_alpha(color, theme::CHIP_RING_ALPHA)))
        .whitespace_nowrap()
        .text_size(font_size::META)
        .text_color(rgb(fg))
        .child(dot)
        .child(label)
}

/// A small tinted chip (`[BE]` area, Git count): `text` in `fg` on `fg`'s tint.
pub(crate) fn tinted_chip(text: impl Into<SharedString>, fg: u32, theme: &Theme) -> gpui::Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .h(theme::rems_px(theme::CHIP_HEIGHT))
        .px(px(space::XS))
        .rounded(px(radius::TAG))
        .bg(theme.tint(fg))
        .border(px(theme::BORDER_WIDTH))
        .border_color(gpui::rgba(theme::with_alpha(fg, theme::CHIP_RING_ALPHA)))
        .text_size(font_size::OVERLINE)
        .font_weight(FontWeight(weight::MEDIUM))
        .text_color(rgb(fg))
        .child(text.into())
}

/// A section overline: 11/600 upper case in `text_subtle` (STAGED, CHANGES).
pub(crate) fn overline(text: &str, theme: &Theme) -> gpui::Div {
    div()
        .text_size(font_size::OVERLINE)
        .font_weight(FontWeight(weight::SEMIBOLD))
        .text_color(rgb(theme.text_subtle))
        .child(text.to_uppercase())
}

/// A section title in sentence case: META MEDIUM in `text_subtle` (Settings groups and cards).
pub(crate) fn section_title(text: &'static str, theme: &Theme) -> gpui::Div {
    div()
        .text_size(font_size::META)
        .font_weight(FontWeight(weight::MEDIUM))
        .text_color(rgb(theme.text_subtle))
        .child(text)
}

/// A search box: a 32 px framed row with a search icon, `field` (its own frame removed) and an
/// optional trailing hint (a [`kbd`]). The frame turns accent while `focused`.
pub(crate) fn search_box(
    field: gpui::Stateful<gpui::Div>,
    trailing: Option<gpui::AnyElement>,
    focused: bool,
    theme: &Theme,
) -> gpui::Div {
    div()
        .relative()
        .flex()
        .items_center()
        .gap(px(space::S))
        .h(theme::rems_px(theme::INPUT_HEIGHT))
        .px(px(space::M))
        .rounded(px(radius::MEDIUM))
        .border(px(theme::BORDER_WIDTH))
        .border_color(if focused {
            rgb(theme.accent)
        } else {
            gpui::rgba(theme.layer[1])
        })
        .bg(gpui::rgba(theme.layer[0]))
        .when(focused, |el| {
            el.child(focus_ring(theme.accent, radius::MEDIUM))
        })
        .child(icon_svg(
            Icon::Search,
            theme::ICON_SIZE_SMALL,
            theme.text_subtle,
        ))
        .child(field.flex_1().min_w_0().h_full().flex().items_center())
        .children(trailing)
}

/// What a key does to a one-line field of the Files find bar.
pub(crate) enum FieldEdit {
    /// An editing or caret key ([`Input::edit`]).
    Key(DialogKey),
    Insert(String),
}

impl FieldEdit {
    /// Applies it to `input`; Ctrl+C / Ctrl+X first put the selection on the clipboard.
    pub(crate) fn apply(self, input: &mut Input, cx: &mut App) {
        match self {
            FieldEdit::Key(key) => {
                copy_selection(&key, input, cx);
                input.edit(&key);
            }
            FieldEdit::Insert(text) => {
                input.insert(&text);
            }
        }
    }
}

/// The edit `keystroke` makes to a find / replace field: Ctrl+V (a clipboard without text
/// pastes nothing; line breaks become spaces), typed text, or an editing / caret key.
pub(crate) fn field_edit(keystroke: &gpui::Keystroke, cx: &App) -> Option<FieldEdit> {
    match find_key(keystroke)? {
        FindKey::Paste => {
            let text = cx.read_from_clipboard().and_then(|item| item.text());
            Some(FieldEdit::Insert(
                text.unwrap_or_default().replace(['\r', '\n'], " "),
            ))
        }
        FindKey::Insert(text) => Some(FieldEdit::Insert(text)),
        FindKey::Edit(key) => Some(FieldEdit::Key(key)),
        FindKey::Close | FindKey::Older | FindKey::Newer => None,
    }
}

/// Platform text input (IME, Unikey) for the field focused by `focus`, fed to `on_key` (see
/// [`ime::Typing`]). An invisible layer over the field: only the focused field registers.
pub(crate) fn typing_input(
    focus: &FocusHandle,
    on_key: ime::OnKey<Shell>,
    marked: &Rc<ime::Composing<FocusHandle>>,
    typing_target: &ime::FocusedField<Shell>,
    cx: &Context<'_, Shell>,
) -> impl IntoElement + use<> {
    typing_input_for(cx.entity(), focus, on_key, marked, typing_target)
}

/// [`typing_input`] from outside a `Context` (a closure holding the view).
pub(crate) fn typing_input_for(
    view: Entity<Shell>,
    focus: &FocusHandle,
    on_key: ime::OnKey<Shell>,
    marked: &Rc<ime::Composing<FocusHandle>>,
    typing_target: &ime::FocusedField<Shell>,
) -> impl IntoElement + use<> {
    let (focus, marked, typing_target) = (focus.clone(), marked.clone(), typing_target.clone());
    canvas(
        |_, _, _| (),
        move |bounds, (), window, cx| {
            let bounds = mkrew_ui::field::input_anchor(bounds, window.content_mask().bounds);
            // Voice input types into the field that has the keyboard (§20G), ringed while it
            // listens.
            if focus.is_focused(window) {
                typing_target.field.replace(Some((focus.clone(), on_key)));
                typing_target.owner.set(Some(window.current_view()));
                if let Some(color) = typing_target.ring.get() {
                    // Over the field's own border (this layer fills the box inside it).
                    let ring = bounds.dilate(px(theme::BORDER_WIDTH));
                    window.paint_quad(
                        gpui::outline(ring, color, gpui::BorderStyle::Solid)
                            .border_widths(px(theme::VOICE_RING_WIDTH))
                            .corner_radii(px(radius::MEDIUM)),
                    );
                }
            }
            let typing = ime::Typing {
                view,
                on_key,
                marked,
                focus: focus.clone(),
                caret: bounds,
            };
            window.handle_input(&focus, typing, cx);
        },
    )
    // Pinned: with no inset it would sit below the field's text and add its height to a
    // scrolling field's content, which scrolls the typed text out of view.
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// A text that looks like a field but is not edited here (a setting's value before it is
/// clicked): the text, or a muted placeholder when empty.
pub(crate) fn text_field(
    id: &'static str,
    text: &str,
    placeholder: &'static str,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let (text, _) = caret_text(text, text.len(), None, placeholder, false, theme);
    field_frame(id, false, theme).child(text)
}

/// A field that edits `input` like a normal text box: the caret and selection drawn where
/// they are, a click puts the caret under the pointer, a drag or Shift+click selects, a
/// double / triple click selects the word / line. `on_caret` applies the [`Caret`]
/// (`Input::click`); callers make clicks focus the field.
pub(crate) fn caret_field(
    id: &'static str,
    input: &Input,
    placeholder: &'static str,
    focused: bool,
    theme: &Theme,
    cx: &Context<'_, Shell>,
    on_caret: impl Fn(&mut Shell, Caret) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let (text, layout) = caret_text(
        input.as_str(),
        input.cursor(),
        input.selection(),
        placeholder,
        focused,
        theme,
    );
    caret_mouse(
        field_frame(id, focused, theme).child(text),
        &cx.entity(),
        layout,
        on_caret,
    )
}

/// A [`caret_field`] of many lines: past the height the caller gives it (`h` / `max_h`) the text
/// scrolls inside the frame. Never make the frame itself scroll: its focus halo is wider than it,
/// so even an empty field would scroll and cut its first line.
#[allow(clippy::too_many_arguments)]
pub(crate) fn caret_area(
    view: &Entity<Shell>,
    id: &'static str,
    input: &Input,
    placeholder: &'static str,
    focused: bool,
    scroll: Option<&ScrollHandle>,
    theme: &Theme,
    on_caret: impl Fn(&mut Shell, Caret) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let (text, layout) = caret_text(
        input.as_str(),
        input.cursor(),
        input.selection(),
        placeholder,
        focused,
        theme,
    );
    let text = div()
        .id("text")
        .min_h_0()
        .overflow_y_scroll()
        .when_some(scroll, |el, scroll| el.track_scroll(scroll))
        .child(text);
    caret_mouse(
        field_frame(id, focused, theme)
            .flex()
            .flex_col()
            .child(text),
        view,
        layout,
        on_caret,
    )
}

/// A [`caret_field`] without frame, fill or halo, for a box that draws them itself
/// ([`search_box`]); `focused` only shows the caret.
pub(crate) fn caret_field_bare(
    id: &'static str,
    input: &Input,
    placeholder: &'static str,
    focused: bool,
    theme: &Theme,
    cx: &Context<'_, Shell>,
    on_caret: impl Fn(&mut Shell, Caret) + 'static,
) -> gpui::Stateful<gpui::Div> {
    let (text, layout) = caret_text(
        input.as_str(),
        input.cursor(),
        input.selection(),
        placeholder,
        focused,
        theme,
    );
    let frame = div()
        .id(id)
        .relative()
        .text_size(font_size::BODY)
        .text_color(rgb(theme.text))
        .cursor(CursorStyle::IBeam)
        .child(text);
    caret_mouse(frame, &cx.entity(), layout, on_caret)
}

/// A field's frame: `layer[0]` fill, 1 px `layer[1]` ring, `INPUT_HEIGHT` at least; while `focused`
/// the accent border and the focus halo. An I-beam pointer. A multi-line field adds its own
/// vertical padding and height.
pub(crate) fn field_frame(
    id: &'static str,
    focused: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .relative()
        .px(px(space::S))
        .py(px(space::XS))
        .min_h(theme::rems_px(theme::INPUT_HEIGHT))
        .rounded(px(radius::MEDIUM))
        .border(px(theme::BORDER_WIDTH))
        .border_color(if focused {
            rgb(theme.accent)
        } else {
            gpui::rgba(theme.layer[1])
        })
        .bg(gpui::rgba(theme.layer[0]))
        .when(focused, |el| {
            el.child(focus_ring(theme.accent, radius::MEDIUM))
        })
        .text_size(font_size::BODY)
        .text_color(rgb(theme.text))
        .cursor(CursorStyle::IBeam)
}

/// One row of a unified diff (undo preview, Docs "View changes").
pub(crate) fn diff_row(line: &undo_dialog::DiffLine, theme: &Theme) -> gpui::Div {
    let (bg, fg) = match line.kind {
        LineKind::Added => (Some(theme.diff_add_bg), theme.diff_add_text),
        LineKind::Removed => (Some(theme.diff_del_bg), theme.diff_del_text),
        LineKind::Hunk => (Some(theme.diff_hunk_header), theme.text_muted),
        LineKind::Header => (None, theme.text_muted),
        LineKind::Context => (None, theme.text),
    };
    // An empty line still takes a line's height.
    let text = if line.text.is_empty() {
        " ".to_owned()
    } else {
        line.text.clone()
    };
    div()
        .px(px(space::S))
        .whitespace_nowrap()
        .text_color(rgb(fg))
        .when_some(bg, |el, bg| el.bg(rgb(bg)))
        .child(text)
}

/// The text of an `ai.generated`, or why there is none.
pub(crate) fn ai_result(done: &AiGeneratedEvent) -> Result<String, String> {
    match (&done.text, &done.error) {
        (Some(text), _) => Ok(text.clone()),
        (None, error) => Err(error.clone().unwrap_or_else(|| "no answer".to_owned())),
    }
}

/// A muted one-line note (e.g. "Loading comments…").
pub(crate) fn meta_line(theme: &Theme, text: SharedString) -> gpui::Div {
    div()
        .text_size(font_size::META)
        .text_color(rgb(theme.text_muted))
        .child(text)
}

/// A picked row (the menu row under the keyboard, a Settings page, a list pick): the `accent_bg`
/// fill and a short accent bar centred on the left edge inside the row. The label color is the
/// caller's (`text`); the keyboard focus ring is separate. A picked row should not also hover:
/// pair it with `pressable_unless(picked, ..)`.
pub(crate) fn with_pick<E: ParentElement + Styled>(el: E, picked: bool, theme: &Theme) -> E {
    if !picked {
        return el;
    }
    el.relative().bg(rgb(theme.accent_bg)).child(
        div()
            .absolute()
            .left_0()
            .top_0()
            .bottom_0()
            .flex()
            .items_center()
            .child(
                div()
                    .w(px(theme::PICK_BAR_WIDTH))
                    .h(px(theme::PICK_BAR_HEIGHT))
                    .rounded_full()
                    .bg(rgb(theme.accent)),
            ),
    )
}

/// The surface every popover shares (menu, tooltip, toast, peek, find bar): the glass fill, a 1 px
/// `layer[1]` ring, `shadow_pop` and the `glass_hi` line along the top edge. The caller sets
/// size, layout and content; the highlight is the first child, so content paints over it.
pub(crate) fn pop_surface(theme: &Theme, radius: f32) -> gpui::Div {
    div()
        .relative()
        .rounded(px(radius))
        .border(px(theme::BORDER_WIDTH))
        .border_color(gpui::rgba(theme.layer[1]))
        .bg(gpui::rgba(theme.glass))
        .shadow(theme::shadow_pop(theme))
        .font_family(theme.ui_font_family.clone())
        .child(top_highlight(theme, radius))
}

/// The box of a menu row: at least `MENU_ROW_HEIGHT` high, `radius::CHIP`, the `space::S` gap.
/// No hover, so a row that cannot act (faded) shares it with [`menu_item`].
pub(crate) fn menu_row_frame(id: SharedString, theme: &Theme) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(space::S))
        .min_h(theme::rems_px(theme::MENU_ROW_HEIGHT))
        .px(px(space::S))
        .rounded(px(radius::CHIP))
        .text_size(font_size::BODY)
        .text_color(rgb(theme.text_muted))
}

/// A full-width row of a popover menu; callers add the label (and a shortcut on the right).
/// `picked` is the keyboard cursor: [`with_pick`] draws it, with no hover fill.
pub(crate) fn menu_item(
    id: SharedString,
    picked: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    with_pick(
        menu_row_frame(id, theme)
            .when(picked, |el| el.text_color(rgb(theme.text)))
            .pressable_unless(picked, Look::Row, theme),
        picked,
        theme,
    )
}

/// The floating panel of a menu drawn in a `deferred(anchored(..))` (workspace, switcher, Run ▾,
/// Run with, Several agents, tab, pane and Files menus): [`pop_surface`] at `radius::LARGE`. It
/// occludes the mouse: gpui hit-tests every hitbox
/// until one blocks, so without `.occlude()` a click on the menu also reaches the row or card
/// painted under it (a color pick would navigate to the row behind the swatch).
pub(crate) fn menu_panel(
    id: impl Into<gpui::ElementId>,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    pop_surface(theme, radius::LARGE)
        .id(id)
        .flex()
        .flex_col()
        .p(px(space::S))
        .occlude()
}

/// The on / off switch: `SWITCH_WIDTH` x `SWITCH_HEIGHT`, knob inset `SWITCH_INSET`, accent
/// track while `on` (a `layer[2]` track with a `layer[0]` ring while off), a white knob that slides. A
/// disabled switch is faded and takes no press.
pub(crate) fn toggle(
    id: impl Into<gpui::ElementId>,
    on: bool,
    enabled: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    // 22 px = 1 px ring + 1 px gap + 18 px knob + 1 px + 1 px.
    let knob = theme::SWITCH_HEIGHT - 2.0 * theme::SWITCH_INSET;
    let travel = theme::SWITCH_WIDTH - 2.0 * theme::SWITCH_INSET - knob;
    filled_press(
        div()
            .id(id)
            .flex_none()
            .w(px(theme::SWITCH_WIDTH))
            .h(px(theme::SWITCH_HEIGHT))
            .p(px(theme::SWITCH_INSET - theme::BORDER_WIDTH))
            .rounded_full()
            .flex()
            .border(px(theme::BORDER_WIDTH))
            .border_color(if on {
                gpui::transparent_black()
            } else {
                gpui::Hsla::from(gpui::rgba(theme.layer[0]))
            })
            .bg(if on {
                rgb(theme.accent)
            } else {
                gpui::rgba(theme.layer[2])
            })
            .child(follow(
                "switch-knob",
                on,
                div()
                    .flex_none()
                    .size(px(knob))
                    .rounded_full()
                    .bg(rgb(theme::SWITCH_KNOB))
                    .shadow(theme::shadow_knob()),
                move |el, on| el.ml(px(travel * on)),
            )),
        enabled,
        theme,
    )
}

/// A field frame with `label` and a chevron; the frame is accent while `open`.
pub(crate) fn dropdown_trigger(
    id: impl Into<gpui::ElementId>,
    label: impl IntoElement,
    open: bool,
    enabled: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .relative()
        .w_full()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(space::S))
        .px(px(space::S))
        .py(px(space::XS))
        .rounded(px(radius::MEDIUM))
        .border(px(theme::BORDER_WIDTH))
        .border_color(if open {
            rgb(theme.accent)
        } else {
            gpui::rgba(theme.layer[1])
        })
        .bg(gpui::rgba(theme.layer[0]))
        .when(open, |el| {
            el.child(focus_ring(theme.accent, radius::MEDIUM))
        })
        .text_size(font_size::BODY)
        .text_color(rgb(theme.text))
        .map(|el| {
            let style = PressStyle {
                hover_bg: None,
                hover_border: (!open).then(|| gpui::rgba(theme.layer[2])),
                ..press_style(Look::Row, enabled, theme)
            };
            apply_press(el, style)
        })
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .child(label),
        )
        .child(icon_svg(
            Icon::ChevronDown,
            theme::ICON_SIZE_SMALL,
            theme.text_muted,
        ))
}

/// A `Look::Row` list row; `selected` adds the `layer[0]` fill and the 2 px
/// `PALETTE_SELECTED_BAR` accent bar on the left. Callers add the content and the handler.
pub(crate) fn list_row(
    id: impl Into<gpui::ElementId>,
    selected: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .relative()
        .flex()
        .items_center()
        .gap(px(space::S))
        .px(px(space::M))
        .py(px(space::XS))
        .rounded(px(radius::MEDIUM))
        .text_size(font_size::BODY)
        .text_color(rgb(theme.text))
        .when(selected, |el| {
            el.bg(gpui::rgba(theme.layer[0])).child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(space::S))
                    .bottom(px(space::S))
                    .w(px(theme::PALETTE_SELECTED_BAR))
                    .rounded_full()
                    .bg(rgb(theme.accent)),
            )
        })
        // A selected row keeps its fill and the pointer, with no hover fill.
        .pressable_unless(selected, Look::Row, theme)
}

/// A 1 px line of `glass_hi` just inside the top edge of a raised or floating panel (ADR
/// 0117), inset by the panel's corner `radius` so it does not touch the curve. The parent
/// must be `.relative()`; add it as the first child so the panel's content paints over it.
pub(crate) fn top_highlight(theme: &Theme, radius: f32) -> gpui::Div {
    top_line(gpui::rgba(theme.glass_hi).into(), radius)
}

/// [`top_highlight`] for a button filled with `accent`: `glass_hi` is white at 100 % in the
/// light themes, which would draw a white line on the accent, so this is a step from the accent
/// toward its text color.
pub(crate) fn accent_highlight(theme: &Theme, radius: f32) -> gpui::Div {
    let line = theme::mix(theme.accent, theme.on_accent, theme::ACCENT_HIGHLIGHT_MIX);
    top_line(rgb(line).into(), radius)
}

fn top_line(color: gpui::Hsla, radius: f32) -> gpui::Div {
    div()
        .absolute()
        .top_0()
        .left(px(radius))
        .right(px(radius))
        .h(px(theme::BORDER_WIDTH))
        .bg(color)
}

/// The one frame of every floating panel (palette, Settings, dialogs; ADR 0097, ADR 0117): the
/// glass fill, a 1 px glass border, the `glass_hi` top line, the modal shadow, `radius::PANEL`,
/// and it swallows the mouse. Popovers (`tsp_view`) override the shadow with `shadow_pop`.
/// Callers set size, layout and content; the highlight is the first child, so their children
/// paint over it.
pub(crate) fn floating_panel(
    id: impl Into<gpui::ElementId>,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .relative()
        .rounded(px(radius::PANEL))
        .border(px(theme::BORDER_WIDTH))
        .border_color(gpui::rgba(theme.glass_border))
        .bg(gpui::rgba(theme.glass))
        .shadow(theme::shadow_modal(theme))
        .occlude()
        .child(top_highlight(theme, radius::PANEL))
}

/// Whether a dialog is about something destructive: its icon tile takes the danger tint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DialogTone {
    Normal,
    Danger,
}

/// The head of a dialog: a 32 px icon tile, the title, an optional one-line sub. A `wrap` title
/// breaks over lines (a question naming a file); otherwise it is cut to one line.
pub(crate) struct DialogHead {
    pub(crate) icon: Icon,
    pub(crate) tone: DialogTone,
    pub(crate) title: SharedString,
    pub(crate) sub: Option<SharedString>,
    pub(crate) wrap: bool,
}

/// The close button of a dialog head: 26 px, a 14 px X in `text_subtle`. Not a Tab stop (Esc
/// closes); the caller adds `.on_click(..)`.
pub(crate) fn dialog_close(id: &'static str, theme: &Theme) -> gpui::Stateful<gpui::Div> {
    small_icon_button(id, Icon::X, theme).tooltip(tooltip(theme, "Close", "Esc"))
}

/// The body column of a dialog: gap `space::L`, `px(XL) pb(L)`, it takes the height the head and
/// foot leave (a fixed-height dialog scrolls inside it).
pub(crate) fn dialog_body() -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .flex_1()
        .min_h_0()
        .gap(px(space::L))
        .px(px(space::XL))
        .pb(px(space::L))
}

/// The foot band: a `divider` line on top, `py(M) px(L)`, buttons right-aligned with gap `S`.
/// A hint goes first as [`dialog_hint`] (it grows and pushes the buttons right).
pub(crate) fn dialog_foot(theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_end()
        .gap(px(space::S))
        .px(px(space::L))
        .py(px(space::M))
        .border_t(px(theme::BORDER_WIDTH))
        .border_color(rgb(theme.divider))
}

/// A sentence of a dialog body (`text_muted`).
pub(crate) fn dialog_text(text: impl IntoElement, theme: &Theme) -> gpui::Div {
    div()
        .text_size(font_size::BODY)
        .text_color(rgb(theme.text_muted))
        .child(text)
}

/// The hint on the left of a dialog foot (why a button is off, the keys): META `text_subtle`.
pub(crate) fn dialog_hint(text: impl IntoElement, theme: &Theme) -> gpui::Div {
    div()
        .flex_1()
        .min_w_0()
        .text_size(font_size::META)
        .text_color(rgb(theme.text_subtle))
        .child(text)
}

/// The primary button of a dialog: at least `DIALOG_BUTTON_MIN_WIDTH` wide, with the key that
/// presses it drawn as a [`kbd`] on the accent (`Some("↵")` when Enter does it).
pub(crate) fn primary_button(
    id: &'static str,
    label: impl IntoElement,
    key: Option<String>,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    button(
        id,
        div()
            .flex()
            .items_center()
            .gap(px(space::S))
            .child(label)
            .children(key.map(|key| kbd(key, theme, true))),
        theme,
        true,
    )
    .min_w(px(theme::DIALOG_BUTTON_MIN_WIDTH))
    .justify_center()
}

/// One error line of a dialog or page: `danger_bg` fill, a 1 px ring of the danger tone, a
/// CircleAlert and META text.
pub(crate) fn error_note(text: impl Into<SharedString>, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .items_start()
        .gap(px(space::S))
        .px(px(space::M))
        .py(px(space::S))
        .rounded(px(radius::MEDIUM))
        .bg(rgb(theme.danger_bg))
        .border(px(theme::BORDER_WIDTH))
        .border_color(rgb(danger_ring(theme, theme::DANGER_RING_MIX)))
        .text_size(font_size::META)
        .text_color(rgb(theme.text))
        .child(icon_svg(
            Icon::CircleAlert,
            theme::ICON_SIZE_SMALL,
            theme.danger_text,
        ))
        .child(div().flex_1().min_w_0().child(text.into()))
}

/// The frame of every dialog: `panel` (a `floating_panel` the caller sized and wired with
/// `dialog_root`), then the head (icon tile, title, sub, close), the `body` and the `foot` band.
pub(crate) fn dialog_frame(
    panel: gpui::Stateful<gpui::Div>,
    head: DialogHead,
    close: Option<gpui::Stateful<gpui::Div>>,
    body: Option<gpui::Div>,
    foot: Option<gpui::Div>,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    let danger = head.tone == DialogTone::Danger;
    let (fill, ring, glyph) = if danger {
        (
            rgb(theme.danger_bg),
            rgb(danger_ring(theme, theme::DANGER_RING_MIX)),
            theme.danger_text,
        )
    } else {
        (
            rgb(theme.accent_bg),
            gpui::rgba(theme.layer[1]),
            theme.accent_text,
        )
    };
    let head_row = div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(space::M))
        .px(px(space::XL))
        .pt(px(space::L))
        .pb(px(space::M))
        .child(
            div()
                .flex_none()
                .size(theme::rems_px(theme::DIALOG_ICON_TILE))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(radius::MEDIUM))
                .bg(fill)
                .border(px(theme::BORDER_WIDTH))
                .border_color(ring)
                .child(icon_svg(head.icon, theme::ICON_SIZE, glyph)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .when(head.wrap, |el| el.whitespace_normal())
                        .when(!head.wrap, |el| el.truncate())
                        .text_size(font_size::CARD_TITLE)
                        .font_weight(FontWeight(weight::SEMIBOLD))
                        .text_color(rgb(theme.text))
                        .child(head.title),
                )
                .children(head.sub.map(|sub| {
                    div()
                        .truncate()
                        .text_size(font_size::META)
                        .text_color(rgb(theme.text_subtle))
                        .child(sub)
                })),
        )
        .children(close);
    panel
        .flex()
        .flex_col()
        .font_family(theme.ui_font_family.clone())
        .child(head_row)
        .children(body)
        .children(foot)
}

/// A floating panel's entrance: it fades in and rises `PANEL_RISE` over `motion::FAST`,
/// ease-out. Under reduced motion gpui draws the end state, so then it appears at once. The
/// wrapper fills its parent and centers the panel horizontally, so a panel sized as a
/// fraction of the window still resolves; vertically it centers it, or keeps it at the top
/// when `top` (a top-anchored shade such as the palette's, whose height changes).
pub(crate) fn appear(
    id: &'static str,
    content: impl IntoElement,
    top: bool,
) -> gpui::AnimationElement<gpui::Div> {
    let framed = div()
        .size_full()
        .flex()
        .when(top, |el| el.items_start())
        .when(!top, |el| el.items_center())
        .justify_center()
        .child(content);
    enter(id, framed)
}

/// One color choice of a color menu: a filled dot (`None` = an empty ring = no color); the
/// current one is ringed in the text color and `focused` rings it in the accent (the keyboard
/// cursor). A click calls `pick`; the element id is `<id_prefix>-<color>`.
pub(crate) fn color_swatch(
    id_prefix: &'static str,
    color: Option<&'static str>,
    current: Option<&str>,
    theme: &Theme,
    focused: bool,
    cx: &mut Context<'_, Shell>,
    pick: impl Fn(&mut Shell, Option<&'static str>, &mut Window, &mut Context<'_, Shell>) + 'static,
) -> gpui::AnyElement {
    let fill = color.and_then(|name| theme.workspace_color(name));
    let ring = if focused {
        theme.accent
    } else if color == current {
        theme.text
    } else {
        fill.unwrap_or(theme.text_muted)
    };
    div()
        .id(SharedString::from(format!(
            "{id_prefix}-{}",
            color.unwrap_or("none")
        )))
        .flex_none()
        .size(px(theme::WORKSPACE_SWATCH_SIZE))
        .rounded_full()
        .cursor_pointer()
        .border(px(theme::WORKSPACE_SWATCH_BORDER))
        .border_color(rgb(ring))
        .when_some(fill, |el, fill| el.bg(rgb(fill)))
        .hover(|style| style.opacity(opacity::HOVER))
        .tooltip(tooltip(theme, color.unwrap_or("No color"), ""))
        .on_click(cx.listener(move |shell, _, window, cx| {
            pick(shell, color, window, cx);
        }))
        .into_any_element()
}

/// The pin before the name of a pinned workspace or tab.
pub(crate) fn pin_mark(theme: &Theme) -> gpui::Div {
    div()
        .flex_none()
        .child(icon_svg(Icon::Pin, theme::PIN_ICON_SIZE, theme.text_muted))
}

/// A thin progress bar: `fraction` (0–1) of the track in the accent color.
pub(crate) fn progress_bar(fraction: f32, height: f32, theme: &Theme) -> gpui::Div {
    div()
        .w_full()
        .h(px(height))
        .rounded(px(radius::SMALL))
        .overflow_hidden()
        .bg(rgb(theme.border))
        .child(div().h_full().w(relative(fraction)).bg(rgb(theme.accent)))
}

/// A conflict warning (SPEC §11, M5): ⚠ and the first file edited by several sessions, every
/// file on hover; "Dismiss" (shown on hover) clears it on every card and pane showing it.
pub(crate) fn conflict_badge(
    id: String,
    paths: &[&str],
    theme: &Theme,
    dismiss: impl Fn(&mut Shell) + 'static,
    cx: &mut Context<'_, Shell>,
) -> gpui::Stateful<gpui::Div> {
    let group = SharedString::from(format!("conflict-{id}"));
    div()
        .id(group.clone())
        .group(group.clone())
        .flex()
        .items_center()
        .gap(px(space::XS))
        .min_w_0()
        .text_size(font_size::META)
        .tooltip(tooltip(theme, &conflicts::hover(paths), ""))
        .child(
            div()
                .flex_none()
                .text_color(rgb(theme.status_needs_input))
                .child(conflicts::ICON),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .text_ellipsis()
                .whitespace_nowrap()
                .text_color(rgb(theme.text))
                .child(format!("Conflict: {}", conflicts::label(paths))),
        )
        .child(
            div()
                .id(SharedString::from(format!("conflict-dismiss-{id}")))
                .flex_none()
                .px(px(space::S))
                .py(px(space::XS))
                .rounded(px(radius::SMALL))
                .text_color(rgb(theme.text_muted))
                .opacity(opacity::HIDDEN)
                .group_hover(group, |style| style.opacity(opacity::FULL))
                .pressable(Look::Raised, true, theme)
                .tooltip(tooltip(
                    theme,
                    "Hide this warning on every card and pane",
                    "",
                ))
                .on_press(
                    true,
                    cx.listener(move |shell, _, _, cx| {
                        // Not a click on the card (which would open its terminal).
                        cx.stop_propagation();
                        dismiss(shell);
                        cx.notify();
                    }),
                )
                .child("Dismiss"),
        )
}

/// A floating badge over a pane (`pane_badges`): a pill on `surface_raised` with a `layer[1]`
/// ring and muted META text, so it reads over any terminal output. Not a button.
pub(crate) fn badge_frame(theme: &Theme) -> gpui::Div {
    badge_look(div(), theme)
        .flex()
        .items_center()
        .gap(px(space::S))
        .font_family(theme.ui_font_family.clone())
        .text_size(font_size::META)
        .text_color(rgb(theme.text_muted))
        .whitespace_nowrap()
}

/// The pill every floating pane badge shares (also the conflict badge, which is a button row
/// and so cannot start from [`badge_frame`]).
pub(crate) fn badge_look<E: Styled>(el: E, theme: &Theme) -> E {
    el.flex_none()
        .px(px(space::S))
        .py(px(space::XS))
        .rounded(px(radius::PILL))
        .border(px(theme::BORDER_WIDTH))
        .border_color(gpui::rgba(theme.layer[1]))
        .bg(rgb(theme.surface_raised))
}

/// A session's status mark (SPEC §11): one still dot in the state's color while working, else
/// the state's glyph in its color. Fixed width, so rows with different states line up.
pub(crate) fn status_mark(state: SessionState, theme: &Theme) -> gpui::AnyElement {
    let color = sidebar::status_color(theme, state);
    let mark = div()
        .flex_none()
        .w(theme::rems_px(theme::STATUS_MARK_WIDTH))
        .flex()
        .items_center()
        .justify_center();
    if state == SessionState::Working {
        return mark.child(status_dot(color, false)).into_any_element();
    }
    mark.text_color(rgb(color))
        .child(status::icon(state))
        .into_any_element()
}

/// The loading mark: three dots taking turns, one lit per [`theme::STATUS_TICK`] (a pane being
/// started, a voice transcription, a Jira fetch: all last seconds, ADR 0086). The status loop
/// keeps the root redrawing while one is on screen (`connection.rs` `due`).
pub(crate) fn loading_dots(now: i64, color: gpui::Rgba) -> gpui::Div {
    let lit = status::loading_dot(now);
    div()
        .flex()
        .items_center()
        .gap(theme::rems_px(theme::STATUS_DOT_GAP))
        .children((0..status::LOADING_DOTS).map(move |i| {
            div()
                .size(theme::rems_px(theme::STATUS_DOT))
                .rounded_full()
                .bg(color)
                .opacity(if i == lit {
                    opacity::FULL
                } else {
                    opacity::STATUS_DOT_DIM
                })
        }))
}

/// The orbit mark of something running (a tool, a `spinner` node; ADR 0116, Tern's look): a
/// faint ring in `color` with a dot on it that moves one step per [`theme::STATUS_TICK`]. The
/// status loop redraws while one is on screen, like [`loading_dots`].
pub(crate) fn orbit_mark(now: i64, color: u32) -> gpui::Div {
    let size = theme::ORBIT_SIZE;
    let dot = theme::ORBIT_DOT;
    // The dot's center runs on the middle of the ring's line.
    let radius = (size - theme::ORBIT_RING) / 2.0;
    let angle = status::orbit_step(now) as f32 * std::f32::consts::TAU / theme::ORBIT_STEPS as f32;
    let x = size / 2.0 + radius * angle.sin() - dot / 2.0;
    let y = size / 2.0 - radius * angle.cos() - dot / 2.0;
    div()
        .flex_none()
        .relative()
        .size(theme::rems_px(size))
        .rounded_full()
        .border(theme::rems_px(theme::ORBIT_RING))
        .border_color(gpui::rgba(theme::with_alpha(
            color,
            theme::ORBIT_RING_ALPHA,
        )))
        .child(
            div()
                .absolute()
                // An absolute child is placed from inside the ring's border.
                .left(theme::rems_px(x - theme::ORBIT_RING))
                .top(theme::rems_px(y - theme::ORBIT_RING))
                .size(theme::rems_px(dot))
                .rounded_full()
                .bg(rgb(color)),
        )
}

/// Digits of one width (Geist's `tnum`): a running time does not move as it counts.
pub(crate) fn tabular_digits() -> gpui::FontFeatures {
    gpui::FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)]))
}

/// A round status dot: filled in `color`, or `hollow` (a ring: idle, stopped). Always still: a
/// looping animation renders the whole window for as long as it is on screen (ADR 0086).
pub(crate) fn status_dot(color: u32, hollow: bool) -> gpui::Div {
    div()
        .flex_none()
        .size(theme::rems_px(theme::STATUS_DOT_LARGE))
        .rounded_full()
        .when(hollow, |el| {
            el.border(px(theme::BORDER_WIDTH)).border_color(rgb(color))
        })
        .when(!hollow, |el| el.bg(rgb(color)))
}

/// The voice waveform (§20G): one bar per height in `bars` (0..=1, [`crate::voice::bars`]).
pub(crate) fn voice_meter(bars: &[f32], color: gpui::Rgba) -> gpui::Div {
    let tall = theme::VOICE_BAR_MAX - theme::VOICE_BAR_MIN;
    div()
        .flex()
        .items_center()
        .h(theme::rems_px(theme::VOICE_BAR_MAX))
        .gap(theme::rems_px(theme::VOICE_BAR_GAP))
        .children(bars.iter().map(|bar| {
            div()
                .w(theme::rems_px(theme::VOICE_BAR_WIDTH))
                .h(theme::rems_px(theme::VOICE_BAR_MIN + tall * bar))
                .rounded_full()
                .bg(color)
        }))
}

/// An agent badge (ADR 0025) as a small square chip, so logos, glyphs and letters line up and
/// never read as part of the name. Logos (ADR 0058) have no border at rest; the border keeps its
/// width, so a caller's status `border_color` still rings them. `fg` paints text and logo.
pub(crate) fn agent_chip(badge: sidebar::Badge, fg: u32, theme: &Theme) -> gpui::Div {
    let chip = div()
        .flex_none()
        .size(theme::rems_px(theme::AGENT_CHIP_SIZE))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius::SMALL))
        .border(px(theme::BORDER_WIDTH))
        .text_color(rgb(fg));
    match badge {
        sidebar::Badge::Logo(logo) => chip
            .border_color(gpui::transparent_black())
            .child(icons::logo_svg(logo, theme::AGENT_LOGO_SIZE, fg)),
        sidebar::Badge::Text(text) => chip
            .border_color(rgb(theme.border))
            .text_size(font_size::META)
            .font_weight(FontWeight(weight::SEMIBOLD))
            .child(text),
    }
}

/// Tooltip of a status: its source and how long ago it changed, aged when it opens (a
/// done or needs-input status is not redrawn while it sits there). The `theme` parameter is
/// unused: the tooltip reads the live theme when it opens.
pub(crate) fn status_tooltip(
    _theme: &Theme,
    state: SessionState,
    source: StateSource,
    changed_at: i64,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |_, cx| {
        let text = status::hover(state, source, changed_at, status::now_ms()).into();
        cx.new(|_| Tooltip {
            text,
            keys: SharedString::default(),
        })
        .into()
    }
}

/// Builds a tooltip showing `text` and, if any, its keyboard shortcut. The `theme` parameter
/// stays in the signature (about 400 call sites) but is unused: the tooltip reads the live theme
/// when it opens, so a theme switch while a tooltip is open cannot leave it stale.
pub(crate) fn tooltip(
    _theme: &Theme,
    text: &str,
    keys: impl Into<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let text = SharedString::from(text.to_owned());
    let keys = keys.into();
    move |_, cx| {
        let (text, keys) = (text.clone(), keys.clone());
        cx.new(|_| Tooltip { text, keys }).into()
    }
}

/// The theme tokens a drag preview (a card's title, a reorder chip) draws with: these closures are
/// built for every draggable element on every frame, so they carry this instead of a whole
/// [`Theme`]. `ring` and `fill` are the 1 px `layer[1]` ring and the glass fill of a
/// [`pop_surface`] (as RGBA).
#[derive(Clone)]
pub(crate) struct PopupStyle {
    pub(crate) ring: u32,
    pub(crate) fill: u32,
    pub(crate) text: u32,
    pub(crate) ui_font_family: SharedString,
}

impl PopupStyle {
    pub(crate) fn of(theme: &Theme) -> Self {
        Self {
            ring: theme.layer[1],
            fill: theme.glass,
            text: theme.text,
            ui_font_family: theme.ui_font_family.clone(),
        }
    }
}

pub(crate) struct Tooltip {
    pub(crate) text: SharedString,
    pub(crate) keys: SharedString,
}

impl Render for Tooltip {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = cx.theme();
        pop_surface(theme, radius::MEDIUM)
            .flex()
            .items_center()
            .gap(px(space::S))
            .max_w(px(theme::TOOLTIP_MAX_WIDTH))
            .min_h(theme::rems_px(theme::TOOLTIP_MIN_HEIGHT))
            .px(px(space::S))
            .py(px(space::XS))
            .text_size(font_size::META)
            .text_color(rgb(theme.text))
            // `min_w_0`: a long text wraps inside the box instead of running past it.
            .child(div().min_w_0().child(self.text.clone()))
            .when(!self.keys.is_empty(), |el| {
                el.child(kbd(self.keys.to_string(), theme, false))
            })
    }
}
