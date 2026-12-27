//! Drawing a text field's [`Input`](crate::text_box::Input) like a normal text box (SPEC §13):
//! the text with its selection highlighted and the caret where it is, and the mouse handling
//! that puts the caret under the pointer (a drag or Shift+click selects, a double / triple
//! click selects the word / line). Shared by the shell's fields and the terminal's find bar.

use std::ops::Range;
use std::rc::Rc;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, ClipboardItem, ElementId, Entity, Global, HighlightStyle, Hsla,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, StyledText,
    TextLayout, TextRun, canvas, div, fill, px, rgb, size,
};

use crate::preview::closest_byte;
use crate::task_dialog::DialogKey;
use crate::text_box::Input;
use crate::theme::{self, Theme, font_size};

/// Ctrl+C / Ctrl+X in a field: puts `input`'s selection on the clipboard (Cut then removes it
/// in `Input::edit`). Other keys, and nothing selected, do nothing.
pub fn copy_selection(key: &DialogKey, input: &Input, cx: &mut App) {
    if matches!(key, DialogKey::Copy | DialogKey::Cut)
        && let Some(text) = input.selected_text()
    {
        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
    }
}

/// A press or drag in a field: the byte under the pointer, whether it extends the selection
/// (Shift, a drag) and the click count (2 = word, 3 = line). Fields apply it with
/// `Input::click`.
#[derive(Debug, Clone, Copy)]
pub struct Caret {
    pub at: usize,
    pub extend: bool,
    pub clicks: usize,
}

/// The field's text: the caret at byte `cursor` while `focused` (none while something is
/// selected), the bytes of `selection` highlighted, a muted `placeholder` (text, or an element
/// that sets its own look) when empty. The text's
/// layout maps pointer positions to bytes once painted (`None` when empty).
pub fn caret_text(
    text: &str,
    cursor: usize,
    selection: Option<Range<usize>>,
    placeholder: impl IntoElement,
    focused: bool,
    theme: &Theme,
) -> (AnyElement, Option<TextLayout>) {
    field_text(text, cursor, selection, false, placeholder, focused, theme)
}

/// [`caret_text`] with the bytes of `quiet` (sorted, apart) in `text_subtle`.
#[allow(clippy::too_many_arguments)]
pub fn quiet_text(
    text: &str,
    cursor: usize,
    selection: Option<Range<usize>>,
    quiet: &[Range<usize>],
    placeholder: impl IntoElement,
    focused: bool,
    theme: &Theme,
) -> (AnyElement, Option<TextLayout>) {
    if text.is_empty() {
        return (empty_field(placeholder, focused, theme), None);
    }
    let selection = selection.filter(|s| !s.is_empty());
    let show_caret = focused && selection.is_none();
    let subtle: Hsla = rgb(theme.text_subtle).into();
    let highlights = quiet_highlights(quiet, selection, subtle, selection_bg(theme));
    let styled = StyledText::new(text.to_owned()).with_highlights(highlights);
    let (shown, layout) = caret_over(styled, cursor.min(text.len()), show_caret, theme);
    (shown, Some(layout))
}

/// `quiet` ranges in `color` and `selection` on `lit`, sorted and not overlapping.
fn quiet_highlights(
    quiet: &[Range<usize>],
    selection: Option<Range<usize>>,
    color: Hsla,
    lit: Hsla,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let selection = selection.unwrap_or(0..0);
    let mut cuts: Vec<usize> = (quiet.iter())
        .flat_map(|r| [r.start, r.end])
        .chain([selection.start, selection.end])
        .collect();
    cuts.sort_unstable();
    cuts.dedup();
    cuts.windows(2)
        .filter_map(|cut| {
            let part = cut[0]..cut[1];
            let within = |r: &Range<usize>| r.start <= part.start && part.end <= r.end;
            let dim = quiet.iter().any(within);
            let selected = within(&selection);
            (dim || selected).then(|| {
                let style = HighlightStyle {
                    color: dim.then_some(color),
                    background_color: selected.then_some(lit),
                    ..HighlightStyle::default()
                };
                (part, style)
            })
        })
        .collect()
}

/// [`caret_text`] for a commit message: its first line (the summary) is semibold.
pub fn summary_text(
    text: &str,
    cursor: usize,
    selection: Option<Range<usize>>,
    placeholder: impl IntoElement,
    focused: bool,
    theme: &Theme,
) -> (AnyElement, Option<TextLayout>) {
    field_text(text, cursor, selection, true, placeholder, focused, theme)
}

fn field_text(
    text: &str,
    cursor: usize,
    selection: Option<Range<usize>>,
    summary: bool,
    placeholder: impl IntoElement,
    focused: bool,
    theme: &Theme,
) -> (AnyElement, Option<TextLayout>) {
    if text.is_empty() {
        return (empty_field(placeholder, focused, theme), None);
    }
    let lit = selection_bg(theme);
    let selection = selection.filter(|s| !s.is_empty());
    let show_caret = focused && selection.is_none();
    let highlights = if summary {
        summary_highlights(text, selection, lit)
    } else {
        selection
            .map(|s| {
                (
                    s,
                    HighlightStyle {
                        background_color: Some(lit),
                        ..HighlightStyle::default()
                    },
                )
            })
            .into_iter()
            .collect()
    };
    let styled = StyledText::new(text.to_owned()).with_highlights(highlights);
    let (shown, layout) = caret_over(styled, cursor.min(text.len()), show_caret, theme);
    (shown, Some(layout))
}

/// The highlights of a commit message: the first line semibold, the bytes of `selection` on
/// `lit`. Sorted and not overlapping, as `StyledText::with_highlights` needs, so a selection cuts
/// the summary's range instead of overlapping it; the body has none.
pub fn summary_highlights(
    text: &str,
    selection: Option<Range<usize>>,
    lit: Hsla,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let end = text.len();
    let eol = text.find('\n').unwrap_or(end);
    let selection = selection.filter(|s| !s.is_empty()).unwrap_or(0..0);
    let mut cuts = [
        0,
        eol,
        selection.start.min(end),
        selection.end.min(end),
        end,
    ];
    cuts.sort_unstable();
    cuts.windows(2)
        .filter(|cut| cut[0] < cut[1])
        .filter_map(|cut| {
            let part = cut[0]..cut[1];
            let bold = part.end <= eol;
            let selected = selection.start <= part.start && part.end <= selection.end;
            (bold || selected).then(|| {
                (
                    part,
                    HighlightStyle {
                        font_weight: bold.then_some(gpui::FontWeight(theme::weight::SEMIBOLD)),
                        background_color: selected.then_some(lit),
                        ..HighlightStyle::default()
                    },
                )
            })
        })
        .collect()
}

/// An empty field: the caret while `focused`, then the faint `placeholder` (t4, `subtle`).
pub fn empty_field(placeholder: impl IntoElement, focused: bool, theme: &Theme) -> AnyElement {
    let caret = div()
        .flex_none()
        .w(px(theme::BORDER_WIDTH))
        .h(font_size::BODY)
        .bg(rgb(theme.text));
    // `min_w_0`: in a narrow field the placeholder ends with the field's ellipsis.
    div()
        .min_w_0()
        .flex()
        .items_center()
        .when(focused, |row| row.child(caret))
        .child(
            div()
                .min_w_0()
                .overflow_hidden()
                .text_color(rgb(theme.subtle))
                .child(placeholder),
        )
        .into_any_element()
}

/// The background of selected text in a field.
pub fn selection_bg(theme: &Theme) -> Hsla {
    rgb(theme.terminal_selection_bg).into()
}

/// `styled` with the caret drawn at byte `cursor` when `show`; the layout maps pointer positions
/// to bytes once painted.
pub fn caret_over(
    styled: StyledText,
    cursor: usize,
    show: bool,
    theme: &Theme,
) -> (AnyElement, TextLayout) {
    let layout = styled.layout().clone();
    let (caret_layout, caret_color) = (layout.clone(), rgb(theme.text));
    let shown = div().relative().child(styled).when(show, |el| {
        // Painted after the text's prepaint, so its layout knows where the caret byte sits. It
        // paints at the layout's window position, so it takes no room: a full-size layer would
        // sit below the text and add its height to a scrolling field's content, scrolling the
        // text out of view (the task dialog's prompt).
        el.child(
            canvas(
                |_, _, _| (),
                move |_, (), window, _| {
                    if let Some(at) = caret_layout.position_for_index(cursor) {
                        let size = size(px(theme::BORDER_WIDTH), caret_layout.line_height());
                        window.paint_quad(fill(Bounds::new(at, size), caret_color));
                    }
                },
            )
            .absolute()
            .size_0(),
        )
    });
    (shown.into_any_element(), layout)
}

/// Where the IME anchors for a field whose input layer, as big as the field, is drawn at
/// `layer` and clipped to `mask`: a field that scrolls its own text moves the layer up with it,
/// so the field itself (`mask`) is the anchor then. Any other field keeps `layer`.
pub fn input_anchor(layer: Bounds<Pixels>, mask: Bounds<Pixels>) -> Bounds<Pixels> {
    if layer.top() < mask.top() && mask.size.height <= layer.size.height {
        mask
    } else {
        layer
    }
}

/// `runs` with the bytes of `range` on `bg` (runs cut at its ends): a selection over text that
/// has its own runs (colors, fonts).
pub fn highlight_runs(runs: Vec<TextRun>, range: Range<usize>, bg: Hsla) -> Vec<TextRun> {
    let mut out = Vec::with_capacity(runs.len() + 2);
    let mut start = 0;
    for run in runs {
        let end = start + run.len;
        let cuts = [
            start,
            range.start.clamp(start, end),
            range.end.clamp(start, end),
            end,
        ];
        for cut in cuts.windows(2).filter(|cut| cut[0] < cut[1]) {
            let mut part = run.clone();
            part.len = cut[1] - cut[0];
            if range.start <= cut[0] && cut[1] <= range.end {
                part.background_color = Some(bg);
            }
            out.push(part);
        }
        start = end;
    }
    out
}

/// A field: its view and its element id.
type FieldId = (u64, ElementId);

/// The field the left button went down on and has not come up from. A drag counts only there:
/// one that began elsewhere passes over a field and leaves it alone.
// ponytail: fields of one view with the same id (the cell of a row two panes show) count as
// one; a key per pane if that ever matters.
#[derive(Default)]
pub struct Pressed(Option<FieldId>);

impl Global for Pressed {}

impl Pressed {
    fn down(&mut self, field: FieldId) {
        self.0 = Some(field);
    }

    fn up(&mut self, field: &FieldId) {
        if self.drags(field) {
            self.0 = None;
        }
    }

    fn drags(&self, field: &FieldId) -> bool {
        self.0.as_ref() == Some(field)
    }
}

/// Where ↑ / ↓ (`down`) take the caret from byte `cursor`: the byte above / below it on the
/// next drawn row, so a wrapped line is walked row by row; past the first / last row the text's
/// start / end. `None` when `layout` does not hold `cursor`.
pub fn row_target(layout: &TextLayout, cursor: usize, down: bool) -> Option<usize> {
    let at = layout.position_for_index(cursor)?;
    let (bounds, row) = (layout.bounds(), layout.line_height());
    // The middle of the row it goes to.
    let y = at.y + row * if down { 1.5 } else { -0.5 };
    Some(if y < bounds.top() {
        0
    } else if y >= bounds.bottom() {
        layout.len()
    } else {
        closest_byte(layout, gpui::point(at.x, y))
    })
}

/// A press beside the field `id` of `view` that counts as one on it (the empty sheet under a
/// text): a drag from there selects in the field.
pub fn press_on<V: 'static>(view: &Entity<V>, id: impl Into<ElementId>, cx: &mut App) {
    let field = (view.entity_id().as_u64(), id.into());
    cx.default_global::<Pressed>().down(field);
}

/// Makes `field` put the caret under the pointer: a press calls `on_caret` with the byte
/// under it (Shift extends, the click count picks word / line), a drag that began here extends
/// from there (a field without an element id takes every drag). `layout` is [`caret_text`]'s.
/// Focusing the field stays the caller's.
pub fn caret_mouse<V: 'static, E: InteractiveElement>(
    mut field: E,
    view: &Entity<V>,
    layout: Option<TextLayout>,
    on_caret: impl Fn(&mut V, Caret) + 'static,
) -> E {
    let at = Rc::new(move |position: Point<Pixels>| {
        layout
            .as_ref()
            .map_or(0, |layout| closest_byte(layout, position))
    });
    let on_caret = Rc::new(on_caret);
    let id = (field.interactivity().element_id.clone()).map(|id| (view.entity_id().as_u64(), id));
    let (down_id, move_id, up_id, out_id) = (id.clone(), id.clone(), id.clone(), id);
    let release = |id: Option<FieldId>| {
        move |_: &MouseUpEvent, _: &mut gpui::Window, cx: &mut App| {
            if let Some(id) = &id {
                cx.default_global::<Pressed>().up(id);
            }
        }
    };
    let (down, down_at) = (Rc::clone(&on_caret), Rc::clone(&at));
    let down_view = view.clone();
    let move_view = view.clone();
    field
        .on_mouse_down(
            MouseButton::Left,
            move |event: &MouseDownEvent, _, cx: &mut App| {
                if let Some(id) = &down_id {
                    cx.default_global::<Pressed>().down(id.clone());
                }
                down_view.update(cx, |view, cx| {
                    let caret = Caret {
                        at: down_at(event.position),
                        extend: event.modifiers.shift,
                        clicks: event.click_count,
                    };
                    down(view, caret);
                    cx.notify();
                });
            },
        )
        .on_mouse_up(MouseButton::Left, release(up_id))
        .on_mouse_up_out(MouseButton::Left, release(out_id))
        .on_mouse_move(move |event: &MouseMoveEvent, _, cx: &mut App| {
            let began_here = (move_id.as_ref()).is_none_or(|id| {
                cx.try_global::<Pressed>()
                    .is_some_and(|pressed| pressed.drags(id))
            });
            if event.dragging() && began_here {
                move_view.update(cx, |view, cx| {
                    let caret = Caret {
                        at: at(event.position),
                        extend: true,
                        clicks: 1,
                    };
                    on_caret(view, caret);
                    cx.notify();
                });
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_input_anchor_stays_in_a_scrolled_field() {
        let bounds =
            |y: f32, h: f32| Bounds::new(gpui::point(px(0.0), px(y)), size(px(100.0), px(h)));
        let field = bounds(500.0, 120.0);
        // Its own text scrolled the layer up, partly or far out.
        assert_eq!(input_anchor(bounds(460.0, 120.0), field), field);
        assert_eq!(input_anchor(bounds(-900.0, 120.0), field), field);
        // Not scrolled, or a one-line field cut off by a scrolling dialog: left alone.
        assert_eq!(input_anchor(field, field), field);
        let cut = bounds(490.0, 32.0);
        assert_eq!(input_anchor(cut, bounds(500.0, 400.0)), cut);
    }

    fn ranges(text: &str, selection: Option<Range<usize>>) -> Vec<(Range<usize>, bool, bool)> {
        let lit = Hsla::from(gpui::rgb(0x112233));
        summary_highlights(text, selection, lit)
            .into_iter()
            .map(|(range, style)| {
                (
                    range,
                    style.font_weight.is_some(),
                    style.background_color.is_some(),
                )
            })
            .collect()
    }

    #[test]
    fn a_drag_counts_only_in_the_field_where_the_press_began() {
        let field = |name: &'static str| (1, ElementId::from(name));
        let mut pressed = Pressed::default();
        assert!(!pressed.drags(&field("a")), "a press elsewhere");
        pressed.down(field("a"));
        assert!(pressed.drags(&field("a")));
        assert!(!pressed.drags(&field("b")), "dragged over the next field");
        pressed.up(&field("b"));
        assert!(pressed.drags(&field("a")));
        pressed.up(&field("a"));
        assert!(!pressed.drags(&field("a")));
    }

    #[test]
    fn the_first_line_is_semibold_and_the_body_plain() {
        assert_eq!(ranges("feat: x\n\nbody", None), vec![(0..7, true, false)]);
        assert_eq!(ranges("abc", None), vec![(0..3, true, false)]);
        assert!(ranges("", None).is_empty());
    }

    #[test]
    fn a_selection_cuts_the_summary_instead_of_overlapping_it() {
        assert_eq!(
            ranges("feat: x\n\nbody", Some(3..10)),
            vec![
                (0..3, true, false),
                (3..7, true, true),
                (7..10, false, true)
            ]
        );
        assert_eq!(
            ranges("abc", Some(1..2)),
            vec![(0..1, true, false), (1..2, true, true), (2..3, true, false)]
        );
    }
}
