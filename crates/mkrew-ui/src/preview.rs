//! GPUI elements of the Docs view (SPEC §12, §14): the [`markdown`](crate::markdown) blocks as
//! the rendered preview (a virtual list of blocks with a scroll bar, [`page`]), and the source
//! view with line numbers; and the Files viewer's
//! highlighted code (SPEC §12A). Only [`inline`] and [`token_color`] are pure (and tested);
//! the rest maps the model onto theme tokens.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};

use ulid::Ulid;

use gpui::prelude::*;
use gpui::{
    AnyElement, App, Bounds, CursorStyle, Div, FontStyle, FontWeight, HighlightStyle, Hsla,
    InteractiveText, ListAlignment, ListOffset, ListState, MouseButton, MouseDownEvent, Pixels,
    SharedString, Stateful, StrikethroughStyle, StyledText, TextLayout, UnderlineStyle,
    UniformList, UniformListScrollHandle, Window, canvas, div, img, list, point, px, relative, rgb,
    uniform_list,
};

use crate::comments::Selection;
use crate::diagram::Diagram;
use crate::docs::{Shown, gutter};
use crate::highlight::{Code, Token};
use crate::icons::{self, Icon};
use crate::markdown::{
    Alert, Align, Block, BlockKind, COLUMN_CHARS, Delimited, Item, Row, Run, Style, path_pill,
};
use crate::pressable::{Look, Pressable};
use crate::preview_select;
use crate::scrollbar::{self, Source};
use crate::theme::{self, ActiveTheme, Theme, font_size, radius, space, weight};

/// The text of `runs` joined, and the byte range, style and "is a link" of every run that is
/// not plain text.
pub fn inline(runs: &[Run]) -> (String, Vec<(Range<usize>, Style, bool)>) {
    let mut text = String::new();
    let mut styled = Vec::new();
    for run in runs {
        let start = text.len();
        text.push_str(&run.text);
        if run.style != Style::default() || run.link.is_some() {
            styled.push((start..text.len(), run.style, run.link.is_some()));
        }
    }
    (text, styled)
}

/// Where a preview is drawn (ADR 0105). `Doc` is the Docs and Files views, the Thread section
/// and Ask AI; `Chat` is a message of the Chat page of `session` (its own headings, spacing,
/// and file paths that open the file).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Flavor {
    Doc,
    Chat { session: Ulid },
}

/// How one block is drawn: on a file's page (its links resolve against that file), and the
/// flavor.
#[derive(Debug, Clone, Copy)]
struct Ctx {
    page: bool,
    flavor: Flavor,
    /// Inside a list item (Chat: a nested item gets a ring bullet).
    nested: bool,
    /// Chat: paragraphs in `text_muted` (nested list items, quotes).
    muted: bool,
    /// Inside a block quote: running text is `text_muted` (SPEC §14).
    quoted: bool,
}

impl Ctx {
    fn new(page: bool, flavor: Flavor) -> Self {
        Self {
            page,
            flavor,
            nested: false,
            muted: false,
            quoted: false,
        }
    }
}

/// The code block whose Copy button says "Copied" (its [`code_key`]; 0 = none). Set by the
/// shell for [`theme::COPIED_FEEDBACK`] after a click; read while the blocks are built (they
/// have no `cx`). One process-wide mark: two blocks with the same text both show it.
static COPIED: AtomicU64 = AtomicU64::new(0);

/// A stable, never zero key of a code block's text.
pub fn code_key(text: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish() | 1
}

pub fn set_copied(key: Option<u64>) {
    COPIED.store(key.unwrap_or(0), Ordering::Relaxed);
}

pub fn copied() -> Option<u64> {
    match COPIED.load(Ordering::Relaxed) {
        0 => None,
        key => Some(key),
    }
}

/// The rendered preview of `blocks`, top to bottom, outside a page (a thread message, an
/// answer): their links open only from the folder root.
pub fn blocks(blocks: &[Block], shown: &Shown, flavor: Flavor, theme: &Theme) -> Vec<AnyElement> {
    blocks_in(blocks, shown, None, Ctx::new(false, flavor), theme)
}

/// The blocks of a Chat message with `selection` drawn; the painted texts are recorded in
/// `hits` (cleared first) so a press can find the text under the pointer. Links open from the
/// folder root, as in [`blocks`].
pub fn message(
    shown: &Shown,
    selection: Option<preview_select::Selection>,
    hits: &Hits,
    flavor: Flavor,
    theme: &Theme,
) -> Vec<AnyElement> {
    hits.0.borrow_mut().clear();
    let bg = Hsla::from(rgb(theme.terminal_selection_bg));
    shown
        .blocks
        .iter()
        .enumerate()
        .filter_map(|(index, block)| {
            let pick = Pick {
                block: index,
                next: Cell::new(0),
                selection,
                hits: hits.clone(),
                bg,
            };
            let element = block_in(block, shown, Some(&pick), Ctx::new(false, flavor), theme);
            debug_assert_eq!(
                pick.next.get(),
                preview_select::piece_count(block, shown),
                "preview_select::flat and preview::block disagree on block {index}'s pieces"
            );
            element
        })
        .collect()
}

fn blocks_in(
    blocks: &[Block],
    shown: &Shown,
    pick: Option<&Pick>,
    ctx: Ctx,
    theme: &Theme,
) -> Vec<AnyElement> {
    blocks
        .iter()
        .filter_map(|block| block_in(block, shown, pick, ctx, theme))
        .collect()
}

/// The preview's virtual list and the page it shows; one per view (Docs, Files), kept across
/// frames.
#[derive(Debug)]
pub struct Page {
    state: ListState,
    drag: scrollbar::Drag,
    /// The opening (`docs::new_opening`) and the page last shown.
    shown: RefCell<Option<(u64, Rc<Shown>)>>,
    /// The fonts the blocks were measured with: their heights follow the rem size and the
    /// terminal font (code blocks).
    fonts: RefCell<Option<theme::Fonts>>,
    /// Where the selectable pieces were painted last frame.
    hits: Hits,
}

impl Default for Page {
    fn default() -> Self {
        Page {
            // Every block measured once per page: the scroll bar is exact, and only the blocks
            // on screen are laid out per frame.
            state: ListState::new(0, ListAlignment::Top, Pixels::ZERO).measure_all(),
            drag: scrollbar::Drag::default(),
            shown: RefCell::default(),
            fonts: RefCell::default(),
            hits: Hits::default(),
        }
    }
}

impl Page {
    /// Points the list at `shown`, the page of `opening` (one opening of a file in a view).
    /// The same page again changes nothing. A new page of the same opening (re-read, edited)
    /// keeps the scroll position, clamped to its blocks. Another opening starts at the top.
    /// Returns whether the list was reset.
    pub fn show(&self, opening: u64, shown: &Rc<Shown>) -> bool {
        let mut current = self.shown.borrow_mut();
        let same_opening = match current.as_ref() {
            Some((at, page)) if *at == opening && Rc::ptr_eq(page, shown) => return false,
            Some((at, _)) => *at == opening,
            None => false,
        };
        let at = self.state.logical_scroll_top();
        self.state.reset(shown.blocks.len());
        if same_opening {
            self.state.scroll_to(at);
        }
        *current = Some((opening, Rc::clone(shown)));
        true
    }

    /// The index of the block at the top of the view.
    pub fn top(&self) -> usize {
        self.state.logical_scroll_top().item_ix
    }

    /// Scrolls block `ix` into view (nothing moves when it is shown already).
    pub fn reveal(&self, ix: usize) {
        self.state.scroll_to_reveal_item(ix);
    }

    /// Puts block `ix` at the top, `fraction` (0–1) of its height scrolled past: a heading a
    /// link names, the block the Split view's source shows at its top.
    pub fn scroll_to_block(&self, ix: usize, fraction: f32) {
        let top = |offset_in_item| ListOffset {
            item_ix: ix,
            offset_in_item,
        };
        self.state.scroll_to(top(Pixels::ZERO));
        // Every block is measured (`measure_all`): its height is known once at the top.
        if let Some(bounds) = self.state.bounds_for_item(ix) {
            self.state
                .scroll_to(top(bounds.size.height * fraction.clamp(0.0, 1.0)));
        }
    }

    /// Measures every block again (keeping the place) when `fonts` differ from the ones the
    /// page was measured with: a live `[ui] font_size` or terminal font change (ADR 0024).
    /// Returns whether it did.
    pub fn fit(&self, fonts: &theme::Fonts) -> bool {
        let mut last = self.fonts.borrow_mut();
        let changed = last.as_ref().is_some_and(|last| last != fonts);
        if last.as_ref() != Some(fonts) {
            *last = Some(fonts.clone());
        }
        if changed {
            self.state.remeasure();
        }
        changed
    }

    /// The text point under window position `at`, or the nearest painted one; `None` when no
    /// text is painted.
    pub fn hit(&self, at: gpui::Point<Pixels>) -> Option<preview_select::Point> {
        self.hits.hit(at)
    }

    /// Measures every block again: one block changed height (the block edit field).
    pub fn remeasure(&self) {
        self.state.remeasure();
    }
}

/// Wraps the element of top-level block `index` (the Docs view makes blocks pickable).
pub type Wrap = Rc<dyn Fn(usize, &Block, AnyElement) -> AnyElement>;

/// Makes `page`'s text selectable, with this selection drawn, and its task check boxes
/// clickable ([`ToggleTask`]): the Files preview, whose text can be edited.
#[derive(Debug, Clone, Copy)]
pub struct Selecting(pub Option<preview_select::Selection>);

/// Asks the window to open link `dest` (a click on link text): `on_page` when it is on a
/// file's page (Files, Docs), so it resolves against that file; else against the folder root.
#[derive(Debug, Clone, PartialEq, gpui::Action)]
#[action(namespace = mkrew, no_json)]
pub struct OpenLink {
    pub dest: String,
    pub on_page: bool,
    /// The Chat pane the link is in (ADR 0111: a web link splits beside it).
    pub session: Option<Ulid>,
}

/// Asks the window to tick or untick the task item whose first source line (1-based) is `0`
/// (a click on its check box in the Files preview).
#[derive(Debug, Clone, PartialEq, gpui::Action)]
#[action(namespace = mkrew, no_json)]
pub struct ToggleTask(pub u32);

/// Asks the window to copy code block text `0` (its Copy button).
#[derive(Debug, Clone, PartialEq, gpui::Action)]
#[action(namespace = mkrew, no_json)]
pub struct CopyCode(pub String);

/// Asks the window to open the file a Chat pill names: `text` is the pill's code span
/// (`src/a.rs:12`), `session` the Chat pane it is in (ADR 0105).
#[derive(Debug, Clone, PartialEq, gpui::Action)]
#[action(namespace = mkrew, no_json)]
pub struct OpenPath {
    pub session: Ulid,
    pub text: String,
}

/// The links of a piece of text: their byte ranges and destinations, whether it is on a page,
/// and an id for its clickable element (the address of its runs, stable while they live). In a
/// Chat message a code span that looks like a path is one too (`is_path`): it asks for
/// [`OpenPath`] of `path_of`'s session instead of [`OpenLink`].
struct Links {
    id: usize,
    ranges: Rc<[Range<usize>]>,
    dests: Rc<[String]>,
    is_path: Rc<[bool]>,
    on_page: bool,
    path_of: Option<Ulid>,
}

fn links(runs: &[Run], ctx: Ctx) -> Option<Links> {
    let path_of = match ctx.flavor {
        Flavor::Chat { session } => Some(session),
        Flavor::Doc => None,
    };
    let mut at = 0;
    let (mut ranges, mut dests, mut is_path) = (Vec::new(), Vec::new(), Vec::new());
    for run in runs {
        let range = at..at + run.text.len();
        at = range.end;
        match &run.link {
            Some(dest) => {
                ranges.push(range);
                dests.push(dest.clone());
                is_path.push(false);
            }
            None if path_of.is_some() && run.style.code && path_pill(&run.text).is_some() => {
                ranges.push(range);
                dests.push(run.text.clone());
                is_path.push(true);
            }
            None => {}
        }
    }
    (!ranges.is_empty()).then(|| Links {
        id: runs.as_ptr() as usize,
        ranges: ranges.into(),
        dests: dests.into(),
        is_path: is_path.into(),
        on_page: ctx.page,
        path_of,
    })
}

/// `styled` with its links clickable: a pointing hand over them, a click asks for [`OpenLink`]
/// (or [`OpenPath`] for a path pill). A press on a link is the link's alone: it starts no text
/// selection, block pick or caret move (gpui's `InteractiveText` lets it through).
fn linked(styled: StyledText, links: Option<Links>) -> AnyElement {
    let Some(Links {
        id,
        ranges,
        dests,
        is_path,
        on_page,
        path_of,
    }) = links
    else {
        return styled.into_any_element();
    };
    let (layout, pressed) = (styled.layout().clone(), Rc::clone(&ranges));
    // Registered by the parent, so it runs after the text noted where the press started.
    div()
        .on_mouse_down(MouseButton::Left, move |event, _, cx| {
            let on_link = (layout.index_for_position(event.position))
                .is_ok_and(|at| pressed.iter().any(|range| range.contains(&at)));
            if on_link {
                cx.stop_propagation();
            }
        })
        .child(InteractiveText::new(("md-link", id), styled).on_click(
            ranges.to_vec(),
            move |index, window, cx| {
                let Some(dest) = dests.get(index) else {
                    return;
                };
                let dest = dest.clone();
                match (path_of, is_path.get(index)) {
                    (Some(session), Some(true)) => {
                        window.dispatch_action(
                            Box::new(OpenPath {
                                session,
                                text: dest,
                            }),
                            cx,
                        );
                    }
                    _ => window.dispatch_action(
                        Box::new(OpenLink {
                            dest,
                            on_page,
                            session: path_of,
                        }),
                        cx,
                    ),
                }
            },
        ))
        .into_any_element()
}

/// The layouts of the pieces painted last frame, by (top-level block, piece); filled from
/// `canvas` paint callbacks, so every layout in it is prepainted (its methods panic before).
#[derive(Clone, Default)]
pub struct Hits(Rc<RefCell<HashMap<(usize, usize), TextLayout>>>);

impl std::fmt::Debug for Hits {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Hits({})", self.0.borrow().len())
    }
}

impl Hits {
    /// The text point under window position `at`, or the nearest painted one; `None` when no
    /// text is painted.
    pub fn hit(&self, at: gpui::Point<Pixels>) -> Option<preview_select::Point> {
        let hits = self.0.borrow();
        let key = nearest(hits.iter().map(|(key, layout)| (*key, layout.bounds())), at)?;
        let byte = closest_byte(hits.get(&key)?, at);
        Some(preview_select::Point {
            block: key.0,
            piece: key.1,
            byte,
        })
    }
}

/// Drawing one top-level block of a selectable page: the next piece's number, the selection,
/// where painted pieces are recorded, the selection color.
struct Pick {
    block: usize,
    next: Cell<usize>,
    selection: Option<preview_select::Selection>,
    hits: Hits,
    bg: Hsla,
}

/// A piece of text: `build` gets its selected bytes (end may be `usize::MAX`) and the selection
/// color; `links` become clickable. On a selectable page it is numbered, shows an I-beam, and
/// its layout is recorded once painted (a size-0 canvas after it, so it takes no room).
fn selectable(
    pick: Option<&Pick>,
    links: Option<Links>,
    build: impl FnOnce(Option<Range<usize>>, Hsla) -> StyledText,
) -> AnyElement {
    let Some(pick) = pick else {
        return linked(build(None, Hsla::default()), links);
    };
    let piece = pick.next.get();
    pick.next.set(piece + 1);
    let selected = pick.selection.and_then(|s| s.range_in(pick.block, piece));
    let styled = build(selected, pick.bg);
    let layout = styled.layout().clone();
    let (hits, key) = (pick.hits.clone(), (pick.block, piece));
    div()
        .cursor(CursorStyle::IBeam)
        .child(linked(styled, links))
        .child(
            canvas(
                |_, _, _| (),
                move |_, (), _, _| {
                    hits.0.borrow_mut().insert(key, layout.clone());
                },
            )
            .absolute()
            .size_0(),
        )
        .into_any_element()
}

/// `highlights` (sorted, not overlapping) with the selection `sel` drawn on `bg`, in `text`:
/// highlights are cut at the selection's ends, their selected parts get `bg` (over a code
/// span's own background), selected plain text gets `bg` alone. `sel` may end past the text
/// or inside a character (a stale page): both ends snap down to a character boundary.
/// Hand-made because `gpui::combine_highlights` folds overlaps in `HashSet` order.
pub fn with_selection(
    highlights: Vec<(Range<usize>, HighlightStyle)>,
    sel: Option<Range<usize>>,
    text: &str,
    bg: Hsla,
) -> Vec<(Range<usize>, HighlightStyle)> {
    let snap = |mut at: usize| {
        at = at.min(text.len());
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        at
    };
    let Some(sel) = sel
        .map(|sel| snap(sel.start)..snap(sel.end))
        .filter(|sel| !sel.is_empty())
    else {
        return highlights;
    };
    let lit = |style: HighlightStyle| HighlightStyle {
        background_color: Some(bg),
        ..style
    };
    let mut out = Vec::with_capacity(highlights.len() + 3);
    let mut at = 0;
    for (range, style) in highlights {
        let gap = at.max(sel.start)..range.start.min(sel.end);
        if gap.start < gap.end {
            out.push((gap, lit(HighlightStyle::default())));
        }
        let cuts = [
            range.start,
            sel.start.clamp(range.start, range.end),
            sel.end.clamp(range.start, range.end),
            range.end,
        ];
        for pair in cuts.windows(2).filter(|pair| pair[0] < pair[1]) {
            let inside = pair[0] >= sel.start && pair[1] <= sel.end;
            out.push((pair[0]..pair[1], if inside { lit(style) } else { style }));
        }
        at = range.end;
    }
    let tail = at.max(sel.start)..sel.end;
    if tail.start < tail.end {
        out.push((tail, lit(HighlightStyle::default())));
    }
    out
}

/// The key of the rectangle nearest to `at`: by vertical distance (0 inside its rows), then
/// horizontal, then key order.
pub fn nearest<K: Copy + Ord>(
    rects: impl IntoIterator<Item = (K, Bounds<Pixels>)>,
    at: gpui::Point<Pixels>,
) -> Option<K> {
    let gap = |from: Pixels, to: Pixels, x: Pixels| {
        let (from, to, x) = (f32::from(from), f32::from(to), f32::from(x));
        (from - x).max(x - to).max(0.0)
    };
    rects
        .into_iter()
        .map(|(key, b)| {
            (
                (
                    gap(b.top(), b.bottom(), at.y),
                    gap(b.left(), b.right(), at.x),
                ),
                key,
            )
        })
        .min_by(|(a, ka), (b, kb)| {
            a.0.total_cmp(&b.0)
                .then(a.1.total_cmp(&b.1))
                .then(ka.cmp(kb))
        })
        .map(|(_, key)| key)
}

/// The byte of `layout`'s text nearest to window point `position`: the line under it (the
/// first / last above / below the text), the char boundary closest along it.
pub fn closest_byte(layout: &TextLayout, position: gpui::Point<Pixels>) -> usize {
    let (bounds, line_height) = (layout.bounds(), layout.line_height());
    let lines = layout.line_layouts();
    let (mut top, mut start) = (bounds.top(), 0);
    for (i, line) in lines.iter().enumerate() {
        let height = line.size(line_height).height;
        if position.y < top + height || i + 1 == lines.len() {
            // Inside the line's rows: a y past its last row would find no row at all.
            let last_row = (height - px(theme::BORDER_WIDTH)).max(Pixels::ZERO);
            let y = (position.y - top).clamp(Pixels::ZERO, last_row);
            let within = point(position.x - bounds.left(), y);
            return start
                + line
                    .closest_index_for_position(within, line_height)
                    .unwrap_or_else(|i| i);
        }
        top += height;
        start += line.len() + 1;
    }
    0
}

/// The preview's page (ADR 0021): `shown`'s blocks in a centered column of at most
/// `DOC_PREVIEW_MAX_WIDTH` (a Docs table may be wider, as wide as its columns), in a virtual
/// list (only the blocks on screen are laid out), with a scroll bar on the right. `opening`
/// names this opening of the file, so another one starts at the top; `fonts` are the current
/// ones (block heights follow them). Blocks are 16 px apart, with 32 px below the last.
#[allow(clippy::too_many_arguments)]
pub fn page(
    page: &Page,
    opening: u64,
    shown: &Rc<Shown>,
    wrap: Option<Wrap>,
    select: Option<Selecting>,
    flavor: Flavor,
    fonts: &theme::Fonts,
    theme: &Theme,
) -> Div {
    page.show(opening, shown);
    page.fit(fonts);
    if select.is_some() {
        page.hits.0.borrow_mut().clear();
    }
    let (hits, bg) = (
        page.hits.clone(),
        Hsla::from(rgb(theme.terminal_selection_bg)),
    );
    let shown = Rc::clone(shown);
    let last = shown.blocks.len().saturating_sub(1);
    let blocks = list(page.state.clone(), move |index, _, cx| {
        let item_theme = cx.theme();
        let Some(block) = shown.blocks.get(index) else {
            return div().into_any_element();
        };
        let pick = select.map(|Selecting(selection)| Pick {
            block: index,
            next: Cell::new(0),
            selection,
            hits: hits.clone(),
            bg,
        });
        let element = block_in(
            block,
            &shown,
            pick.as_ref(),
            Ctx::new(true, flavor),
            item_theme,
        );
        if let Some(pick) = &pick {
            debug_assert_eq!(
                pick.next.get(),
                preview_select::piece_count(block, &shown),
                "preview_select::flat and preview::block disagree on block {index}'s pieces"
            );
        }
        let Some(element) = element else {
            return div().into_any_element();
        };
        let element = match &wrap {
            Some(wrap) => wrap(index, block, element),
            None => element,
        };
        // A top-level Docs table may be wider than the text, as wide as its columns (ADR 0021
        // addendum); its own box scrolls sideways when the pane is narrower.
        let max_width = match &block.kind {
            BlockKind::Table { widths, .. } if flavor == Flavor::Doc => {
                framed_width(widths).max(theme::DOC_PREVIEW_MAX_WIDTH)
            }
            _ => theme::DOC_PREVIEW_MAX_WIDTH,
        };
        div()
            .w_full()
            .px(px(space::XL))
            .when(index == 0, |el| el.pt(px(space::L)))
            .pb(px(if index == last { space::XXL } else { space::L }))
            .child(
                div()
                    .w_full()
                    .max_w(px(max_width))
                    .mx_auto()
                    .text_size(px(theme::doc::BODY))
                    .line_height(relative(theme::doc::LINE_HEIGHT))
                    .child(element),
            )
            .into_any_element()
    })
    .size_full();
    div()
        .relative()
        .flex_1()
        .min_h_0()
        .child(blocks)
        .child(scrollbar::bar(
            Source::List(page.state.clone()),
            Rc::clone(&page.drag),
            theme,
        ))
}

/// `None` for blocks without anything to show (a text-less task item's paragraph).
pub fn block(block: &Block, shown: &Shown, theme: &Theme) -> Option<AnyElement> {
    block_in(block, shown, None, Ctx::new(false, Flavor::Doc), theme)
}

/// The size and line height of a chat heading of `level` (clamped to 1..=6). A chat message has
/// its own scale ([`theme::doc::CHAT_HEADINGS`]) so the Docs one ([`doc_heading`]) can change on
/// its own.
fn heading_metrics(level: u8) -> (f32, f32) {
    let ix = usize::from(level).saturating_sub(1);
    let last = theme::doc::CHAT_HEADINGS.len() - 1;
    (
        theme::doc::CHAT_HEADINGS[ix.min(last)],
        theme::doc::CHAT_HEADING_LINE_HEIGHT,
    )
}

fn block_in(
    block: &Block,
    shown: &Shown,
    pick: Option<&Pick>,
    ctx: Ctx,
    theme: &Theme,
) -> Option<AnyElement> {
    let element = match &block.kind {
        BlockKind::Heading { level, runs } if !chat_flavor(ctx) => {
            let (size, above) = doc_heading(usize::from(*level));
            div()
                .pt(px(above))
                .text_size(px(size))
                .line_height(relative(theme::doc::HEADING_LINE_HEIGHT))
                .font_weight(FontWeight(weight::SEMIBOLD))
                .text_color(rgb(theme.accent))
                .child(selectable(pick, links(runs, ctx), |sel, bg| {
                    text(runs, theme, sel, bg, false)
                }))
                .into_any_element()
        }
        BlockKind::Heading { level, runs } => {
            // Chat headings: `accent`, no rule, `XS` above (plus the block gap), the block gap below.
            let (size, line_height) = heading_metrics(*level);
            div()
                .pt(px(space::XS))
                .text_size(px(size))
                .line_height(relative(line_height))
                .font_weight(FontWeight(weight::SEMIBOLD))
                .text_color(rgb(theme.accent))
                .child(selectable(pick, links(runs, ctx), |sel, bg| {
                    text(runs, theme, sel, bg, true)
                }))
                .into_any_element()
        }
        BlockKind::Paragraph(runs) if runs.is_empty() => return None,
        BlockKind::Paragraph(runs) => div()
            .text_color(rgb(body_color(ctx, theme)))
            .child(selectable(pick, links(runs, ctx), |sel, bg| {
                text(runs, theme, sel, bg, chat_flavor(ctx))
            }))
            .into_any_element(),
        BlockKind::List { start, items } => div()
            .flex()
            .flex_col()
            .gap(px(if chat_flavor(ctx) {
                space::S
            } else {
                space::XS
            }))
            .children(items.iter().enumerate().map(|(index, item)| {
                let number = start.map(|first| first + index as u64);
                list_item(item, number, shown, pick, ctx, theme)
            }))
            .into_any_element(),
        BlockKind::Quote { alert, blocks } => {
            let look = alert.map(|alert| alert_look(alert, theme));
            let inner = Ctx {
                quoted: true,
                muted: ctx.muted || chat_flavor(ctx),
                ..ctx
            };
            div()
                .flex()
                .gap(px(if chat_flavor(ctx) { space::M } else { space::L }))
                .child(
                    div()
                        .flex_none()
                        .w(px(theme::DOC_QUOTE_BAR_WIDTH))
                        .rounded(px(radius::SMALL))
                        .bg(rgb(look.map_or(theme.border, |(_, _, color)| color))),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(space::S))
                        .text_color(rgb(theme.text_muted))
                        .children(look.map(|(icon, title, color)| {
                            div()
                                .flex()
                                .items_center()
                                .gap(px(space::S))
                                .font_weight(FontWeight(weight::SEMIBOLD))
                                .text_color(rgb(color))
                                .child(icons::icon_svg(icon, theme::ICON_SIZE_SMALL, color))
                                .child(title)
                        }))
                        .children(blocks_in(blocks, shown, pick, inner, theme)),
                )
                .into_any_element()
        }
        BlockKind::Code { lang, text } => {
            let start = block.lines.start;
            // The Files preview (selectable) has ✎ at each block's top-right corner; a Chat
            // message is selectable too but has none.
            let beside_edit = pick.is_some() && ctx.flavor == Flavor::Doc;
            let source = || {
                let body = match shown.code.get(&start) {
                    Some(highlighted) => code_lines(highlighted, pick, theme),
                    None => plain_lines(text, theme),
                };
                code_card(
                    lang.as_deref(),
                    body,
                    text,
                    beside_edit,
                    chat_flavor(ctx),
                    theme,
                )
            };
            // A drawing or table that failed: why, over the source.
            let failed = |why: String| {
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::XS))
                    .child(
                        div()
                            .text_size(font_size::META)
                            .text_color(rgb(theme.text_muted))
                            .child(why),
                    )
                    .child(source())
                    .into_any_element()
            };
            match (shown.diagrams.get(&start), shown.tables.get(&start)) {
                (Some(Ok(diagram)), _) => diagram_view(diagram, start, theme).into_any_element(),
                (Some(Err(error)), _) => failed(format!("Cannot draw this diagram: {error}")),
                (None, Some(Ok(table))) => {
                    let label = format!(
                        "{} · {}",
                        lang.as_deref().unwrap_or("csv"),
                        row_count(table.rows.len() + table.more)
                    );
                    let body = delimited_table(table, pick, ctx, theme);
                    code_card(
                        Some(&label),
                        body,
                        text,
                        beside_edit,
                        chat_flavor(ctx),
                        theme,
                    )
                    .into_any_element()
                }
                (None, Some(Err(error))) => failed(format!("Cannot read this table: {error}")),
                (None, None) => source().into_any_element(),
            }
        }
        BlockKind::Html(html) => code(html, theme.text_muted, theme).into_any_element(),
        BlockKind::FrontMatter(text) => front_matter(text, theme).into_any_element(),
        BlockKind::Table {
            aligns,
            widths,
            head,
            rows,
        } => {
            let chat = chat_flavor(ctx);
            let cols = Cols {
                aligns,
                widths,
                fill: !chat,
            };
            if chat {
                let table = lined_table(cols, head, rows, pick, ctx, theme);
                return Some(sideways(head, least_width(widths, true), table).into_any_element());
            }
            let table = div()
                .flex()
                .flex_col()
                .rounded(px(radius::LARGE))
                .border_1()
                .border_color(gpui::rgba(theme.layer[1]))
                .overflow_hidden()
                .child(
                    table_row(head, cols, pick, ctx, false, theme.text_muted, theme)
                        .bg(rgb(theme.surface))
                        .text_size(font_size::META),
                )
                .children(rows.iter().map(|row| {
                    table_row(row, cols, pick, ctx, false, theme.text, theme)
                        .border_t_1()
                        .border_color(rgb(theme.divider))
                }));
            let least = least_width(widths, false) + 2.0 * theme::BORDER_WIDTH;
            sideways(head, least, table).into_any_element()
        }
        BlockKind::Rule => div()
            .my(px(if chat_flavor(ctx) {
                space::S
            } else {
                space::XL
            }))
            .h(px(theme::BORDER_WIDTH))
            .bg(rgb(theme.border))
            .into_any_element(),
    };
    Some(element)
}

/// A bullet, number or check box, then the item's blocks.
fn list_item(
    item: &Item,
    number: Option<u64>,
    shown: &Shown,
    pick: Option<&Pick>,
    ctx: Ctx,
    theme: &Theme,
) -> gpui::Div {
    let chat = chat_flavor(ctx);
    let marker = match (item.checked, number) {
        (Some(checked), _) => {
            let check = div()
                .size(px(theme::DOC_TASK_BOX_SIZE))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(radius::SMALL))
                .border_1()
                .border_color(rgb(if checked {
                    theme.accent
                } else {
                    theme.text_muted
                }))
                .when(checked, |el| el.bg(rgb(theme.accent)))
                .text_size(font_size::META)
                .text_color(rgb(theme.on_accent))
                .when(checked, |el| el.child("✓"));
            // The Files preview edits the file: a click ticks the box in the source.
            match pick {
                Some(_) => {
                    let line = item.lines.start;
                    // The hit target is the box plus XS around it: the hover fill never covers
                    // the accent fill of a ticked box.
                    div()
                        .id(("task-box", line as usize))
                        .p(px(space::XS))
                        .rounded(px(radius::SMALL))
                        .pressable(Look::Icon, true, theme)
                        // Not a press on the page (text selection).
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .on_press(true, move |_, window, cx| {
                            cx.stop_propagation();
                            window.dispatch_action(Box::new(ToggleTask(line)), cx);
                        })
                        .child(check)
                        .into_any_element()
                }
                None => check.mt(px(space::XS)).into_any_element(),
            }
        }
        (None, Some(number)) if chat => div()
            .text_color(rgb(theme.text_muted))
            .child(format!("{number}."))
            .into_any_element(),
        // Docs: terminal-font META digits on the body's line, so they sit on its first baseline.
        (None, Some(number)) => div()
            .font_family(theme.terminal_font_family.clone())
            .text_size(font_size::META)
            .line_height(px(theme::doc::BODY * theme::doc::LINE_HEIGHT))
            .text_color(rgb(theme.text_subtle))
            .child(format!("{number}."))
            .into_any_element(),
        (None, None) => {
            // Centred on the first line: the Docs line height is `BODY * LINE_HEIGHT`.
            let dot = div()
                .mt(px(if chat {
                    space::S
                } else {
                    (theme::doc::BODY * theme::doc::LINE_HEIGHT - theme::doc::BULLET_SIZE) / 2.0
                }))
                .size(px(theme::doc::BULLET_SIZE))
                .rounded(px(radius::PILL));
            if chat && ctx.nested {
                dot.border_1().border_color(rgb(theme.accent))
            } else {
                dot.bg(rgb(theme.accent))
            }
            .into_any_element()
        }
    };
    div()
        .flex()
        .gap(px(space::S))
        .child(
            div()
                .flex_none()
                .w(px(theme::doc::MARKER_WIDTH))
                .flex()
                .justify_end()
                .child(marker),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(if chat { space::S } else { space::XS }))
                .when(item.checked == Some(true), |el| {
                    el.text_color(rgb(theme.text_muted))
                })
                .children(blocks_in(
                    &item.blocks,
                    shown,
                    pick,
                    Ctx {
                        nested: true,
                        muted: ctx.muted || (chat && ctx.nested),
                        ..ctx
                    },
                    theme,
                )),
        )
}

fn chat_flavor(ctx: Ctx) -> bool {
    matches!(ctx.flavor, Flavor::Chat { .. })
}

/// The color of running text (paragraphs, list items): `text_muted` in a quote, where Part C's
/// `muted` says so, and on the Docs flavor in a dark theme (Tern: body t2, bold and headings
/// t1); `text` otherwise (light themes, Chat).
fn body_color(ctx: Ctx, theme: &Theme) -> u32 {
    if ctx.muted || ctx.quoted || (theme.dark && !chat_flavor(ctx)) {
        theme.text_muted
    } else {
        theme.text
    }
}

/// A Docs-flavor heading: its size and the space above it. No rule under h1 or h2; the
/// bigger the heading, the more air before it (the block gap below is the page's 16).
fn doc_heading(level: usize) -> (f32, f32) {
    let level = level.clamp(1, theme::doc::PAGE_HEADINGS.len());
    let above = match level {
        1 => 0.0,
        2 => space::XXL,
        3 => space::XL,
        4 => space::L,
        _ => space::M,
    };
    (theme::doc::PAGE_HEADINGS[level - 1], above)
}

/// A table's columns: their alignments, their widths in characters, and whether they share
/// spare width (a framed Docs table fills its box; a lined one stays as wide as its text).
#[derive(Clone, Copy)]
struct Cols<'a> {
    aligns: &'a [Align],
    widths: &'a [u16],
    fill: bool,
}

/// A table without a frame (Tern look): a muted head over a divider, dividers between rows.
fn lined_table(
    cols: Cols<'_>,
    head: &Row,
    rows: &[Row],
    pick: Option<&Pick>,
    ctx: Ctx,
    theme: &Theme,
) -> gpui::Div {
    let chat = chat_flavor(ctx);
    div()
        .flex()
        .flex_col()
        .child(
            table_row(head, cols, pick, ctx, true, theme.text_muted, theme)
                .font_weight(FontWeight(weight::MEDIUM))
                .when(chat, |el| el.text_size(font_size::META))
                .border_b_1()
                .border_color(rgb(if chat { theme.border } else { theme.divider })),
        )
        .children(rows.iter().enumerate().map(|(i, row)| {
            table_row(row, cols, pick, ctx, true, theme.text, theme)
                .when(i > 0, |el| el.border_t_1().border_color(rgb(theme.divider)))
        }))
}

/// "1 row", "3 rows".
fn row_count(count: usize) -> String {
    match count {
        1 => "1 row".to_owned(),
        n => format!("{n} rows"),
    }
}

/// A ```csv / ```tsv block's table (the body of its code card), and how many rows were cut.
fn delimited_table(
    table: &Delimited,
    pick: Option<&Pick>,
    ctx: Ctx,
    theme: &Theme,
) -> Stateful<Div> {
    let cols = Cols {
        aligns: &table.aligns,
        widths: &table.widths,
        fill: false,
    };
    let lined =
        lined_table(cols, &table.head, &table.rows, pick, ctx, theme).when(table.more > 0, |el| {
            el.child(
                div()
                    .pt(px(space::S))
                    .text_size(font_size::META)
                    .text_color(rgb(theme.text_muted))
                    .child(format!("{} more", row_count(table.more))),
            )
        });
    sideways(&table.head, least_width(&table.widths, true), lined)
}

/// A table row. Tight cells (Chat, and tables on a card) have no side padding on the first
/// column so it lines up with the text around it, and `space::M` after each cell; other Doc
/// cells pad both sides ([`column_width`]).
fn table_row(
    row: &Row,
    cols: Cols<'_>,
    pick: Option<&Pick>,
    ctx: Ctx,
    tight: bool,
    color: u32,
    theme: &Theme,
) -> gpui::Div {
    let chat = chat_flavor(ctx);
    div()
        .flex()
        .children(row.cells.iter().enumerate().map(|(column, cell)| {
            let align = cols.aligns.get(column).copied().unwrap_or(Align::Default);
            let chars = (cols.widths.get(column).copied()).unwrap_or(COLUMN_CHARS.0);
            div()
                // A column starts at its text's width and shrinks with the others, down to its
                // text or `TABLE_COLUMN_MIN_CHARS` (then the table scrolls, [`sideways`]).
                .flex_basis(px(column_width(chars, column, tight)))
                .flex_shrink(1.0)
                .when(cols.fill, |el| el.flex_grow(1.0))
                .min_w(px(column_width(
                    chars.min(theme::doc::TABLE_COLUMN_MIN_CHARS),
                    column,
                    tight,
                )))
                .when(tight, |el| {
                    el.pr(px(space::M))
                        .when(column > 0, |el| el.pl(px(space::M)))
                })
                .when(!tight, |el| el.px(px(space::M)))
                .py(px(if chat { space::XS } else { space::S }))
                .text_color(rgb(color))
                .map(|el| match align {
                    Align::Center => el.text_center(),
                    Align::Right => el.text_right(),
                    Align::Default | Align::Left => el,
                })
                .child(selectable(pick, links(cell, ctx), |sel, bg| {
                    text(cell, theme, sel, bg, chat)
                }))
        }))
}

/// The width of a table column `chars` characters wide, with its cell padding (a tight first
/// column pads only after its text). One character more than the text: `COLUMN_CHAR` is an
/// average, and a short word with capitals ("Daemon") is wider than its count.
fn column_width(chars: u16, column: usize, tight: bool) -> f32 {
    let pad = if tight && column == 0 {
        space::M
    } else {
        2.0 * space::M
    };
    (f32::from(chars) + 1.0) * theme::doc::COLUMN_CHAR + pad
}

/// The narrowest columns of `widths` characters fit in: each at its text or
/// `TABLE_COLUMN_MIN_CHARS`, whichever is less.
fn least_width(widths: &[u16], tight: bool) -> f32 {
    (widths.iter().enumerate())
        .map(|(column, &chars)| {
            column_width(chars.min(theme::doc::TABLE_COLUMN_MIN_CHARS), column, tight)
        })
        .sum()
}

/// The width a framed Docs table of `widths` characters wants: every column at its text, and
/// the frame.
fn framed_width(widths: &[u16]) -> f32 {
    let columns: f32 = (widths.iter().enumerate())
        .map(|(column, &chars)| column_width(chars, column, false))
        .sum();
    columns + 2.0 * theme::BORDER_WIDTH
}

/// `table` filling a box that scrolls sideways once the box is narrower than `least`: its
/// columns never shrink past their narrowest. Only a horizontal swipe or Shift + wheel scrolls
/// it; the wheel keeps scrolling the page. Keyed by the address of the table's head row,
/// stable while its blocks live.
fn sideways(head: &Row, least: f32, table: Div) -> Stateful<Div> {
    div()
        .id(("table", std::ptr::from_ref(head) as usize))
        .w_full()
        .overflow_x_scroll()
        .restrict_scroll_to_axis()
        .child(table.w_full().min_w(px(least)))
}

/// A verbatim block in the monospaced font on a raised surface.
fn code(text: &str, color: u32, theme: &Theme) -> gpui::Div {
    div()
        .p(px(space::M))
        .rounded(px(radius::MEDIUM))
        .bg(rgb(theme.surface_raised))
        .font_family(theme.terminal_font_family.clone())
        .text_size(font_size::META)
        .text_color(rgb(color))
        .child(SharedString::from(text.to_owned()))
}

/// The icon, title and color of a GitHub alert (SPEC §14 tokens: info, success, the syntax
/// purple, the changed-line amber, danger).
fn alert_look(alert: Alert, theme: &Theme) -> (Icon, &'static str, u32) {
    match alert {
        Alert::Note => (Icon::Info, "Note", theme.info_text),
        Alert::Tip => (Icon::Lightbulb, "Tip", theme.success_text),
        Alert::Important => (
            Icon::MessageSquareWarning,
            "Important",
            theme.syntax_keyword,
        ),
        Alert::Warning => (Icon::TriangleAlert, "Warning", theme.diff_mod_text),
        Alert::Caution => (Icon::OctagonAlert, "Caution", theme.danger_text),
    }
}

/// The front matter on a bordered card: `key  value` rows, other lines in the monospaced font.
fn front_matter(text: &str, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(space::XS))
        .px(px(space::M))
        .py(px(space::S))
        .rounded(px(radius::MEDIUM))
        .border_1()
        .border_color(rgb(theme.border))
        .text_size(font_size::META)
        .children(
            (crate::markdown::front_matter_rows(text).into_iter()).map(|(key, value)| match key {
                Some(key) => div()
                    .flex()
                    .gap(px(space::S))
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight(weight::MEDIUM))
                            .text_color(rgb(theme.text_muted))
                            .child(key.to_owned()),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(rgb(theme.text))
                            .child(value.to_owned()),
                    ),
                None => div()
                    .font_family(theme.terminal_font_family.clone())
                    .text_color(rgb(theme.text_muted))
                    .child(value.to_owned()),
            }),
        )
}

/// A fenced code block as a card (ADR 0105): the language (or "text") on the left of a header
/// row, a Copy button always visible on the right ("Copied" for [`theme::COPIED_FEEDBACK`]
/// after a click), the code below with `space::M` padding. Chat is a sunken `code_bg` card with
/// a `layer[1]` ring, a 32 px head with a `divider` line under it and a text-only Copy.
/// `beside_edit` leaves room for the Files preview's ✎.
fn code_card(
    lang: Option<&str>,
    body: impl IntoElement + Styled,
    text: &str,
    beside_edit: bool,
    chat: bool,
    theme: &Theme,
) -> gpui::Div {
    let right = if beside_edit {
        space::XS + theme::ICON_BUTTON_SIZE + space::XS
    } else {
        space::XS
    };
    // Hashed only while a "Copied" mark exists, not for every block on every render.
    let done = copied().is_some_and(|key| key == code_key(text));
    let copy_text = text.to_owned();
    let label = if chat {
        theme.text_subtle
    } else {
        theme.text_muted
    };
    let copy = div()
        .id(("code-copy", text.as_ptr() as usize))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(space::XS))
        .px(px(space::S))
        .py(px(space::XS))
        .rounded(px(radius::SMALL))
        .text_size(font_size::META)
        .text_color(rgb(label))
        .pressable(if chat { Look::Text } else { Look::Raised }, true, theme)
        .when(!chat, |el| {
            el.child(icons::icon_svg(
                if done { Icon::Check } else { Icon::Copy },
                theme::ICON_SIZE_SMALL,
                theme.text_muted,
            ))
        })
        .child(if done { "Copied" } else { "Copy" })
        // Not a press on the page (text selection) or a pick of the block.
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_press(true, move |_, window, cx| {
            cx.stop_propagation();
            window.dispatch_action(Box::new(CopyCode(copy_text.clone())), cx);
        });
    div()
        .flex()
        .flex_col()
        .border(px(theme::BORDER_WIDTH))
        .when(chat, |el| {
            el.rounded(px(radius::LARGE))
                .bg(rgb(theme.code_bg))
                .border_color(gpui::rgba(theme.layer[1]))
        })
        .when(!chat, |el| {
            el.rounded(px(radius::MEDIUM))
                .bg(rgb(theme.surface_raised))
                .border_color(rgb(theme.divider))
        })
        .overflow_hidden()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::S))
                .pl(px(space::M))
                .pr(px(right))
                .when(chat, |el| {
                    el.h(theme::rems_px(theme::CODE_HEAD_HEIGHT))
                        .border_b_1()
                        .border_color(rgb(theme.divider))
                })
                .when(!chat, |el| el.py(px(space::XS)))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(font_size::META)
                        .text_color(rgb(label))
                        .child(lang.filter(|l| !l.is_empty()).unwrap_or("text").to_owned()),
                )
                .child(copy),
        )
        .child(body.p(px(space::M)))
}

/// Highlighted `code` in the monospaced font, not selectable (a Files hover card).
pub fn code_view(code: &Code, theme: &Theme) -> gpui::Div {
    code_lines(code, None, theme)
}

/// The highlighted lines of a code block, one selectable piece per line (long lines wrap).
fn code_lines(code: &Code, pick: Option<&Pick>, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .font_family(theme.terminal_font_family.clone())
        .text_size(px(theme::doc::CODE))
        .line_height(relative(theme::doc::CODE_LINE_HEIGHT))
        .text_color(rgb(theme.text))
        .children(code.lines.iter().zip(&code.spans).map(|(line, spans)| {
            // An empty line still takes a line's height.
            let line = if line.is_empty() {
                " ".to_owned()
            } else {
                line.clone()
            };
            div().child(selectable(pick, None, |sel, bg| {
                let highlights = with_selection(code_highlights(spans, &[], theme), sel, &line, bg);
                StyledText::new(line).with_highlights(highlights)
            }))
        }))
}

/// A code block that has no highlighting: its text verbatim in the monospaced font.
fn plain_lines(text: &str, theme: &Theme) -> gpui::Div {
    div()
        .font_family(theme.terminal_font_family.clone())
        .text_size(px(theme::doc::CODE))
        .line_height(relative(theme::doc::CODE_LINE_HEIGHT))
        .text_color(rgb(theme.text))
        .child(SharedString::from(text.to_owned()))
}

/// Asks the window to show `0` large, in a dialog (the ⤢ on a diagram card).
#[derive(Debug, Clone, PartialEq, gpui::Action)]
#[action(namespace = mkrew, no_json)]
pub struct ExpandDiagram(pub Diagram);

/// A drawn Mermaid or SVG diagram on a bordered card, at its natural size, at most as wide as the
/// preview; "Expand" on hover shows it large ([`ExpandDiagram`]). `start` is its first source
/// line (the button's id).
fn diagram_view(diagram: &Diagram, start: u32, theme: &Theme) -> gpui::Div {
    let group = SharedString::from(format!("diagram-{start}"));
    let expanded = diagram.clone();
    div()
        .group(group.clone())
        .relative()
        .flex()
        .justify_center()
        .p(px(space::M))
        .rounded(px(radius::MEDIUM))
        .border_1()
        .border_color(rgb(theme.border))
        .bg(rgb(theme.surface))
        // The image decodes after its first layout: the known ratio gives it its height at
        // once, so measured page heights (and the scroll bar) do not jump when it appears.
        .child(
            img(diagram.image(theme))
                .w(px(diagram.width))
                .max_w_full()
                .when(diagram.height > 0.0, |img| {
                    img.aspect_ratio(diagram.width / diagram.height)
                }),
        )
        .child(
            div()
                .id(("diagram-expand", start as usize))
                .absolute()
                // Bottom: the Files preview's ✎ sits at the block's top-right.
                .bottom(px(space::XS))
                .right(px(space::XS))
                .flex()
                .items_center()
                .gap(px(space::XS))
                .px(px(space::S))
                .py(px(space::XS))
                .rounded(px(radius::SMALL))
                .bg(rgb(theme.surface_raised))
                .text_size(font_size::META)
                .text_color(rgb(theme.text_muted))
                .opacity(theme::opacity::HIDDEN)
                .group_hover(group, |style| style.opacity(theme::opacity::FULL))
                .pressable_on(Look::Raised, theme.surface_raised, theme)
                .child(icons::icon_svg(
                    Icon::Maximize2,
                    theme::ICON_SIZE_SMALL,
                    theme.text_muted,
                ))
                .child("Expand")
                // Not a press on the page (text selection) or a pick of the block (Docs).
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_press(true, move |_, window, cx| {
                    cx.stop_propagation();
                    window.dispatch_action(Box::new(ExpandDiagram(expanded.clone())), cx);
                }),
        )
}

/// Inline runs as one text element: bold, italic, struck through, code spans on a `layer[0]`
/// fill in Chat (a raised background in Docs), links `text` with a 1 px accent underline at 40 %
/// in Chat, accent colored and underlined in Docs.
fn text(
    runs: &[Run],
    theme: &Theme,
    selected: Option<Range<usize>>,
    bg: Hsla,
    chat: bool,
) -> StyledText {
    let (text, styled) = inline(runs);
    let code: Vec<Range<usize>> = styled
        .iter()
        .filter(|(_, style, _)| style.code)
        .map(|(range, _, _)| range.clone())
        .collect();
    let glyphs = icon_glyphs(&text);
    let fonts = font_overrides(&code, &glyphs, theme);
    let accent = Hsla::from(rgb(theme.accent));
    let muted = Hsla::from(rgb(theme.text_muted));
    let strong = Hsla::from(rgb(theme.text));
    // Chat: `text` links under a quiet accent line. Inline code is on `layer[0]` in both flavors.
    let link_color = if chat {
        Hsla::from(rgb(theme.text))
    } else {
        accent
    };
    let link_line = if chat {
        Hsla::from(gpui::rgba(theme::with_alpha(
            theme.accent,
            theme::LINK_UNDERLINE_ALPHA,
        )))
    } else {
        accent
    };
    let code_bg = Hsla::from(gpui::rgba(theme.layer[0]));
    let mut highlights: Vec<(Range<usize>, HighlightStyle)> = Vec::new();
    for (range, style, link) in styled {
        let base = HighlightStyle {
            // Bold reads at full `text` on the Docs flavor (body t2, bold t1); chat keeps the
            // text color it has.
            color: link
                .then_some(link_color)
                .or((style.bold && !chat).then_some(strong)),
            font_weight: style.bold.then_some(FontWeight(weight::SEMIBOLD)),
            font_style: style.italic.then_some(FontStyle::Italic),
            background_color: style.code.then_some(code_bg),
            underline: link.then_some(UnderlineStyle {
                thickness: px(theme::BORDER_WIDTH),
                color: Some(link_line),
                wavy: false,
            }),
            strikethrough: style.strike.then_some(StrikethroughStyle {
                thickness: px(theme::BORDER_WIDTH),
                color: None,
            }),
            fade_out: None,
        };
        // A code span that looks like a path: the folder muted, the file name semibold.
        let pill = (style.code && !link)
            .then(|| path_pill(&text[range.clone()]))
            .flatten();
        let Some(pill) = pill else {
            highlights.push((range, base));
            continue;
        };
        let dir_end = range.start + pill.dir.len();
        let name_end = dir_end + pill.name.len();
        let parts = [
            (
                range.start..dir_end,
                HighlightStyle {
                    color: Some(muted),
                    ..base
                },
            ),
            (
                dir_end..name_end,
                HighlightStyle {
                    font_weight: Some(FontWeight(weight::SEMIBOLD)),
                    ..base
                },
            ),
            (name_end..range.end, base),
        ];
        highlights.extend(parts.into_iter().filter(|(part, _)| !part.is_empty()));
    }
    // A glyph gets a run of its own, so its font override applies to it alone.
    let highlights = if glyphs.is_empty() {
        highlights
    } else {
        let alone = glyphs
            .iter()
            .map(|g| (g.clone(), HighlightStyle::default()));
        gpui::combine_highlights(highlights, alone).collect()
    };
    let highlights = with_selection(highlights, selected, &text, bg);
    StyledText::new(text)
        .with_highlights(highlights)
        .with_font_family_overrides(fonts)
}

/// The byte range of each private-use glyph (a Nerd Font icon: omp writes one before an image's
/// `#n` in a prompt) in `text`.
fn icon_glyphs(text: &str) -> Vec<Range<usize>> {
    text.char_indices()
        .filter(|(_, c)| crate::tsp::is_icon_glyph(*c))
        .map(|(at, c)| at..at + c.len_utf8())
        .collect()
}

/// The font overrides of a text: `code` spans in the terminal font, each of `glyphs` (one
/// character each) in the bundled icon font, sorted and apart as gpui wants them. On Windows
/// gpui applies only the first run's font fallbacks to a line, so a glyph after other text
/// must name the font that has it.
fn font_overrides(
    code: &[Range<usize>],
    glyphs: &[Range<usize>],
    theme: &Theme,
) -> Vec<(Range<usize>, SharedString)> {
    let icon = SharedString::from(theme::ICON_FONT);
    let mut out: Vec<(Range<usize>, SharedString)> =
        glyphs.iter().map(|g| (g.clone(), icon.clone())).collect();
    for range in code {
        let mut at = range.start;
        for g in glyphs.iter().filter(|g| range.contains(&g.start)) {
            if at < g.start {
                out.push((at..g.start, theme.terminal_font_family.clone()));
            }
            at = g.end;
        }
        if at < range.end {
            out.push((at..range.end, theme.terminal_font_family.clone()));
        }
    }
    out.sort_by_key(|(range, _)| range.start);
    out
}

/// Called with a clicked source line (1-based) and whether Shift was held.
pub type OnLine = Rc<dyn Fn(u32, bool, &mut Window, &mut App)>;

/// The file's lines with right-aligned line numbers in the monospaced font; only the rows on
/// screen are laid out. The `selected` lines are highlighted; a click picks a line; `scroll`
/// follows the list so the shell can read and set its position.
pub fn source(
    id: &'static str,
    shown: Rc<Shown>,
    selected: Option<Selection>,
    on_line: OnLine,
    scroll: &UniformListScrollHandle,
    theme: &Theme,
) -> UniformList {
    let total = shown.lines.len();
    let (text, subtle, selection_bg) = (theme.text, theme.text_subtle, theme.terminal_selection_bg);
    let line_height = theme.terminal_font_size * theme.code_line_height;
    let row_theme = theme.clone();
    uniform_list(id, total, move |range, _, _| {
        range
            .map(|index| {
                let line = shown.lines.get(index).map(String::as_str).unwrap_or("");
                let number = u32::try_from(index + 1).unwrap_or(u32::MAX);
                let on_line = Rc::clone(&on_line);
                let picked = selected.is_some_and(|s| s.contains(number, number));
                div()
                    .id(("src-line", index))
                    .w_full()
                    .h(px(line_height))
                    .flex()
                    .gap(px(space::L))
                    .whitespace_nowrap()
                    .when(picked, |el| el.bg(rgb(selection_bg)))
                    .pressable_unless(picked, Look::Row, &row_theme)
                    .on_mouse_down(
                        MouseButton::Left,
                        move |event: &MouseDownEvent, window, cx| {
                            on_line(number, event.modifiers.shift, window, cx);
                        },
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_color(rgb(subtle))
                            .child(gutter(index + 1, total)),
                    )
                    .child(
                        div()
                            .text_color(rgb(text))
                            .child(SharedString::from(line.to_owned())),
                    )
            })
            .collect()
    })
    .track_scroll(scroll)
    .font_family(theme.terminal_font_family.clone())
    .text_size(px(theme.terminal_font_size))
}

/// The theme color of a highlighted token (SPEC §14).
pub fn token_color(token: Token, theme: &Theme) -> u32 {
    match token {
        Token::Comment => theme.text_muted,
        Token::String => theme.syntax_string,
        Token::Number => theme.syntax_number,
        Token::Keyword => theme.syntax_keyword,
        Token::Type => theme.syntax_type,
        Token::Function => theme.syntax_function,
        Token::Key => theme.info_soft,
    }
}

/// How a piece of a code line is drawn: in a token color, or as a find match.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Paint {
    Token(Token),
    Match { current: bool },
}

/// The non-overlapping pieces of a line to draw: find matches (`found`, with "is current")
/// cover the syntax `spans`; text in neither keeps the parent's color. Both inputs are sorted
/// and non-overlapping, so one pass over the cuts is enough (minified lines hold thousands).
pub fn paint(
    spans: &[(Range<usize>, Token)],
    found: &[(Range<usize>, bool)],
) -> Vec<(Range<usize>, Paint)> {
    if found.is_empty() {
        return spans
            .iter()
            .map(|(range, token)| (range.clone(), Paint::Token(*token)))
            .collect();
    }
    let mut cuts: Vec<usize> = spans
        .iter()
        .map(|(range, _)| range)
        .chain(found.iter().map(|(range, _)| range))
        .flat_map(|range| [range.start, range.end])
        .collect();
    cuts.sort_unstable();
    cuts.dedup();
    // The first range of `ranges`, from `*at` on, that covers `piece`; `*at` only moves
    // forward because the pieces come left to right.
    fn covering<'a, T>(
        ranges: &'a [(Range<usize>, T)],
        at: &mut usize,
        piece: &Range<usize>,
    ) -> Option<&'a T> {
        while ranges
            .get(*at)
            .is_some_and(|(range, _)| range.end <= piece.start)
        {
            *at += 1;
        }
        ranges
            .get(*at)
            .filter(|(range, _)| range.start <= piece.start && piece.end <= range.end)
            .map(|(_, value)| value)
    }
    let (mut next_found, mut next_span) = (0, 0);
    cuts.windows(2)
        .filter_map(|pair| {
            let piece = pair[0]..pair[1];
            let matched = covering(found, &mut next_found, &piece)
                .map(|current| Paint::Match { current: *current });
            let token = covering(spans, &mut next_span, &piece).map(|token| Paint::Token(*token));
            matched.or(token).map(|paint| (piece, paint))
        })
        .collect()
}

/// The highlights of one code line: syntax colors, with find matches (`found`, with "is
/// current") on the match backgrounds in the text color.
fn code_highlights(
    spans: &[(Range<usize>, Token)],
    found: &[(Range<usize>, bool)],
    theme: &Theme,
) -> Vec<(Range<usize>, HighlightStyle)> {
    paint(spans, found)
        .into_iter()
        .map(|(range, paint)| {
            let style = match paint {
                Paint::Token(token) => HighlightStyle {
                    color: Some(Hsla::from(rgb(token_color(token, theme)))),
                    ..HighlightStyle::default()
                },
                Paint::Match { current } => HighlightStyle {
                    color: Some(Hsla::from(rgb(theme.text))),
                    background_color: Some(Hsla::from(rgb(if current {
                        theme.terminal_match_current_bg
                    } else {
                        theme.terminal_match_bg
                    }))),
                    ..HighlightStyle::default()
                },
            };
            (range, style)
        })
        .collect()
}

/// One line of code with its syntax `spans` colored and its find matches (`found`, with "is
/// current") on the match backgrounds in the text color; other text keeps the parent's color.
pub fn code_line(
    text: String,
    spans: &[(Range<usize>, Token)],
    found: &[(Range<usize>, bool)],
    theme: &Theme,
) -> StyledText {
    StyledText::new(text).with_highlights(code_highlights(spans, found, theme))
}

/// What one row of the Files editor shows besides its text. Caret and selection are in screen
/// cells (tabs count as `TAB`); `found` is in bytes of the drawn text.
#[derive(Debug, Default)]
pub struct RowMarks {
    pub caret: Option<usize>,
    pub selected: Option<Range<usize>>,
    pub found: Vec<(Range<usize>, bool)>,
    /// The line's change against the git index (SPEC §12A gutter).
    pub change: Option<crate::gutter::Change>,
    /// A lower row of a wrapped line: no line number.
    pub continued: bool,
    /// The text is a part of a long line (`editor::part_on_screen`): the cell it starts at, and
    /// the cells of the whole line.
    pub part: Option<(usize, usize)>,
}

/// One row of the Files editor (SPEC §12A): its number, then `text` (tabs already spaces) in
/// the syntax colors of `spans`, with the find matches, over the selected cells, with the
/// caret. The caret's row has a faint `row_hover` band and its number at full `text`; the caret
/// is `accent` and does not blink. `text_left` learns where the text starts on screen, so a
/// click can be turned into a column.
#[allow(clippy::too_many_arguments)]
pub fn code_row(
    index: usize,
    total: usize,
    text: String,
    spans: &[(Range<usize>, Token)],
    marks: &RowMarks,
    cell_width: Pixels,
    text_left: &Rc<Cell<Pixels>>,
    theme: &Theme,
) -> Div {
    let line_height = theme.terminal_font_size * theme.code_line_height;
    let cells = move |n: usize| cell_width * n as f32;
    let current = marks.caret.is_some();
    let text_left = Rc::clone(text_left);
    div()
        .w_full()
        .h(px(line_height))
        .flex()
        .gap(px(space::L))
        .whitespace_nowrap()
        .cursor(CursorStyle::IBeam)
        // A faint band (`problems()` keeps syntax colors and comments ≥ 4.5:1 on it).
        .when(current, |el| el.bg(rgb(theme.row_hover)))
        .child(
            div()
                .flex_none()
                .flex()
                .gap(px(space::XS))
                .text_color(rgb(if current {
                    theme.text
                } else {
                    theme.text_subtle
                }))
                .child(if marks.continued {
                    " ".repeat(gutter(index + 1, total).len())
                } else {
                    gutter(index + 1, total)
                })
                .child(change_bar(marks.change, theme)),
        )
        .child(
            div()
                .relative()
                .flex_1()
                .when_some(marks.part, |el, (_, all)| el.min_w(cells(all)))
                .text_color(rgb(theme.text))
                .child(
                    canvas(
                        move |bounds, _, _| text_left.set(bounds.left()),
                        |_, (), _, _| {},
                    )
                    .absolute()
                    .size_full(),
                )
                .children(marks.selected.clone().map(|selected| {
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(cells(selected.start))
                        .w(cells(selected.end - selected.start))
                        .bg(rgb(theme.terminal_selection_bg))
                }))
                .child(
                    div()
                        .when_some(marks.part, |el, (from, _)| el.ml(cells(from)))
                        .child(code_line(text, spans, &marks.found, theme)),
                )
                .children(marks.caret.map(|at| {
                    div()
                        .absolute()
                        .top_0()
                        .bottom_0()
                        .left(cells(at))
                        .w(px(theme::CARET_WIDTH))
                        .bg(rgb(theme.accent))
                })),
        )
}

/// The change bar right of a line number (SPEC §12A): the whole row for an added or changed
/// line, a short mark at the top for lines removed above it. Always as wide, so the text
/// never moves.
fn change_bar(change: Option<crate::gutter::Change>, theme: &Theme) -> Div {
    use crate::gutter::Change;
    let bar = div().flex_none().w(px(theme::GIT_GUTTER_BAR_WIDTH));
    match change {
        None => bar,
        Some(Change::Added) => bar.h_full().bg(rgb(theme.diff_add_text)),
        Some(Change::Modified) => bar.h_full().bg(rgb(theme.diff_mod_text)),
        Some(Change::Deleted) => bar
            .h(px(theme::GIT_GUTTER_DELETED_HEIGHT))
            .bg(rgb(theme.diff_del_text)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::ListOffset;

    #[test]
    fn chat_headings_shrink_with_the_level_and_out_of_range_levels_clamp() {
        let sizes: Vec<f32> = (1..=6).map(|level| heading_metrics(level).0).collect();
        assert!(sizes.windows(2).all(|w| w[0] >= w[1]), "{sizes:?}");
        assert_eq!(heading_metrics(0), heading_metrics(1));
        assert_eq!(heading_metrics(9), heading_metrics(6));
        // Chat keeps its own scale and line height: the Docs ones may grow without it.
        let (size, line) = heading_metrics(1);
        assert_eq!(size, theme::doc::CHAT_HEADINGS[0]);
        assert_eq!(line, theme::doc::CHAT_HEADING_LINE_HEIGHT);
    }

    fn ctx(flavor: Flavor) -> Ctx {
        Ctx::new(true, flavor)
    }

    #[test]
    fn running_text_is_muted_on_dark_docs_and_in_quotes_only() {
        let chat = Flavor::Chat {
            session: Ulid::nil(),
        };
        for theme in [
            Theme::dark(),
            Theme::light(),
            Theme::tern_dark(),
            Theme::tern_light(),
        ] {
            let doc = body_color(ctx(Flavor::Doc), &theme);
            let want = if theme.dark {
                theme.text_muted
            } else {
                theme.text
            };
            assert_eq!(doc, want, "{}", theme.name);
            assert_eq!(body_color(ctx(chat), &theme), theme.text, "{}", theme.name);
            for flavor in [Flavor::Doc, chat] {
                let quoted = Ctx {
                    quoted: true,
                    ..ctx(flavor)
                };
                assert_eq!(
                    body_color(quoted, &theme),
                    theme.text_muted,
                    "{}",
                    theme.name
                );
            }
        }
    }

    #[test]
    fn doc_headings_shrink_stay_above_body_and_get_less_air() {
        let sizes: Vec<f32> = (1..=6).map(|level| doc_heading(level).0).collect();
        assert!(sizes.windows(2).all(|pair| pair[0] >= pair[1]), "{sizes:?}");
        assert!(
            sizes.iter().all(|size| *size >= theme::doc::BODY),
            "{sizes:?}"
        );
        let tops: Vec<f32> = (2..=6).map(|level| doc_heading(level).1).collect();
        assert!(tops.windows(2).all(|pair| pair[0] >= pair[1]), "{tops:?}");
        assert_eq!(
            doc_heading(1).1,
            0.0,
            "the title sits on the page's own top padding"
        );
        assert_eq!(doc_heading(0), doc_heading(1));
        assert_eq!(doc_heading(9), doc_heading(6));
    }

    fn page_of(text: &str) -> Rc<Shown> {
        Rc::new(Shown::from_text(text))
    }

    fn run(text: &str, style: Style, link: Option<&str>) -> Run {
        Run {
            text: text.into(),
            style,
            link: link.map(Into::into),
        }
    }

    #[test]
    fn icon_glyphs_get_the_icon_font_and_cut_a_code_span_around_them() {
        let theme = Theme::dark();
        // "`ab` <icon> `x<icon>y`": a glyph in plain text and one inside a code span.
        let text = "ab \u{f03d8} x\u{e711}y";
        let glyphs = icon_glyphs(text);
        assert_eq!(glyphs, [3..7, 9..12]);
        let code = [0..2, 8..13];
        let fonts: Vec<(Range<usize>, String)> = font_overrides(&code, &glyphs, &theme)
            .into_iter()
            .map(|(range, family)| (range, family.to_string()))
            .collect();
        let (icon, mono) = (
            theme::ICON_FONT.to_owned(),
            theme.terminal_font_family.to_string(),
        );
        assert_eq!(
            fonts,
            [
                (0..2, mono.clone()),
                (3..7, icon.clone()),
                (8..9, mono.clone()),
                (9..12, icon),
                (12..13, mono)
            ]
        );
    }

    #[test]
    fn inline_joins_runs_and_ranges_only_the_styled_ones() {
        let bold = Style {
            bold: true,
            ..Style::default()
        };
        let runs = [
            run("Use ", Style::default(), None),
            run("Rédis", bold, None),
            run(" — see ", Style::default(), None),
            run("docs", Style::default(), Some("https://x")),
        ];
        let (text, styled) = inline(&runs);
        assert_eq!(text, "Use Rédis — see docs");
        assert_eq!(
            styled,
            [
                (4..10, bold, false),
                (text.len() - 4..text.len(), Style::default(), true)
            ]
        );
        assert!(
            styled
                .iter()
                .all(|(range, _, _)| text.get(range.clone()).is_some())
        );
        assert_eq!(inline(&[]), (String::new(), vec![]));
    }

    #[test]
    fn tokens_take_theme_colors_and_comments_are_muted() {
        let theme = Theme::dark();
        assert_eq!(token_color(Token::Comment, &theme), theme.text_muted);
        assert_eq!(token_color(Token::Keyword, &theme), theme.syntax_keyword);
        assert_eq!(token_color(Token::Function, &theme), theme.syntax_function);
    }

    #[test]
    fn matches_paint_over_syntax_colors() {
        let spans = [(0..2, Token::Keyword), (3..8, Token::String)];
        let found = [(1..4, false), (6..7, true)];
        assert_eq!(
            paint(&spans, &found),
            [
                (0..1, Paint::Token(Token::Keyword)),
                (1..2, Paint::Match { current: false }),
                (2..3, Paint::Match { current: false }),
                (3..4, Paint::Match { current: false }),
                (4..6, Paint::Token(Token::String)),
                (6..7, Paint::Match { current: true }),
                (7..8, Paint::Token(Token::String)),
            ]
        );
        assert_eq!(
            paint(&spans, &[]),
            [
                (0..2, Paint::Token(Token::Keyword)),
                (3..8, Paint::Token(Token::String))
            ]
        );
    }

    /// Drawing the same page again (every frame) changes nothing. A new page of the same
    /// opening (re-read after an agent wrote it, or edited) keeps the reader's place, clamped
    /// when it got shorter. Another opening (another file, the same file opened again, the same
    /// path in another workspace) starts at the top.
    #[test]
    fn a_new_page_of_the_same_opening_keeps_its_place_and_another_opening_starts_at_the_top() {
        let page = Page::default();
        let long: String = (0..50).map(|i| format!("Paragraph {i}\n\n")).collect();
        let first = page_of(&long);
        assert!(page.show(1, &first));
        assert_eq!(page.state.item_count(), 50);
        page.state.scroll_to(ListOffset {
            item_ix: 30,
            offset_in_item: px(5.),
        });
        assert!(!page.show(1, &first), "the same page is not laid out again");
        assert!(page.show(1, &page_of(&long)));
        let top = page.state.logical_scroll_top();
        assert_eq!((top.item_ix, top.offset_in_item), (30, px(5.)));
        assert!(page.show(1, &page_of("# One\n\nTwo\n")));
        assert_eq!(page.state.item_count(), 2);
        assert_eq!(
            page.state.logical_scroll_top().item_ix,
            2,
            "clamped to the end"
        );
        page.state.scroll_to(ListOffset {
            item_ix: 1,
            offset_in_item: px(0.),
        });
        // The same file opened again: a new opening, a new page.
        assert!(page.show(2, &page_of(&long)));
        assert_eq!(page.state.logical_scroll_top().item_ix, 0);
    }

    /// A live font change (`[ui] font_size`, the terminal font of code blocks) measures every
    /// block again and keeps the place; the same fonts again change nothing.
    #[test]
    fn other_fonts_measure_the_page_again_and_keep_its_place() {
        let page = Page::default();
        let long: String = (0..50).map(|i| format!("Paragraph {i}\n\n")).collect();
        page.show(1, &page_of(&long));
        let fonts = theme::Fonts {
            ui_family: "Inter".into(),
            ui_size: 13.0,
            terminal_family: "JetBrains Mono".into(),
            terminal_size: 13.0,
        };
        assert!(
            !page.fit(&fonts),
            "the first fonts are the ones it is measured with"
        );
        assert!(!page.fit(&fonts));
        page.state.scroll_to(ListOffset {
            item_ix: 20,
            offset_in_item: px(0.),
        });
        let larger = theme::Fonts {
            ui_size: 16.0,
            ..fonts.clone()
        };
        assert!(page.fit(&larger));
        assert_eq!(page.state.item_count(), 50);
        assert_eq!(page.state.logical_scroll_top().item_ix, 20);
        assert!(!page.fit(&larger));
        let code = theme::Fonts {
            terminal_size: 15.0,
            ..larger
        };
        assert!(page.fit(&code));
    }

    fn bold() -> HighlightStyle {
        HighlightStyle {
            font_weight: Some(FontWeight(weight::SEMIBOLD)),
            ..HighlightStyle::default()
        }
    }

    fn lit() -> Hsla {
        Hsla::from(rgb(0x334455))
    }

    #[test]
    fn selection_cuts_highlights_and_fills_plain_text() {
        let merged = with_selection(vec![(0..5, bold())], Some(3..8), "0123456789", lit());
        let on = |style: HighlightStyle| HighlightStyle {
            background_color: Some(lit()),
            ..style
        };
        assert_eq!(
            merged,
            vec![
                (0..3, bold()),
                (3..5, on(bold())),
                (5..8, on(HighlightStyle::default()))
            ]
        );
    }

    #[test]
    fn selection_covers_a_code_span_background_and_clamps_to_the_text() {
        let code = HighlightStyle {
            background_color: Some(Hsla::from(rgb(0x111111))),
            ..HighlightStyle::default()
        };
        let merged = with_selection(vec![(2..4, code)], Some(0..usize::MAX), "abcdef", lit());
        let backgrounds: Vec<_> = merged
            .iter()
            .map(|(r, s)| (r.clone(), s.background_color))
            .collect();
        assert_eq!(
            backgrounds,
            vec![
                (0..2, Some(lit())),
                (2..4, Some(lit())),
                (4..6, Some(lit()))
            ]
        );
    }

    #[test]
    fn no_selection_keeps_the_highlights() {
        assert_eq!(
            with_selection(vec![(0..5, bold())], None, "hello", lit()),
            vec![(0..5, bold())]
        );
        assert_eq!(
            with_selection(vec![(0..5, bold())], Some(9..12), "hello", lit()),
            vec![(0..5, bold())]
        );
    }

    #[test]
    fn selection_ends_inside_a_character_snap_down_to_a_boundary() {
        // "Việt": ệ is bytes 2..5.
        let ranges = |sel| {
            with_selection(vec![], Some(sel), "Việt", lit())
                .into_iter()
                .map(|(range, _)| range)
                .collect::<Vec<_>>()
        };
        assert_eq!(ranges(0..4), vec![0..2], "end inside ệ");
        assert_eq!(ranges(3..6), vec![2..6], "start inside ệ");
        assert_eq!(
            ranges(3..4),
            Vec::<Range<usize>>::new(),
            "empty once snapped"
        );
    }

    #[test]
    fn nearest_prefers_the_text_under_then_beside_the_pointer() {
        let rect =
            |y: f32| gpui::bounds(gpui::point(px(10.), px(y)), gpui::size(px(100.), px(20.)));
        let rects = [((0, 0), rect(0.)), ((1, 0), rect(40.)), ((2, 0), rect(80.))];
        assert_eq!(
            nearest(rects, gpui::point(px(50.), px(45.))),
            Some((1, 0)),
            "inside"
        );
        assert_eq!(
            nearest(rects, gpui::point(px(500.), px(85.))),
            Some((2, 0)),
            "right of it"
        );
        assert_eq!(
            nearest(rects, gpui::point(px(50.), px(28.))),
            Some((0, 0)),
            "gap: closer above"
        );
        assert_eq!(
            nearest(rects, gpui::point(px(50.), px(-30.))),
            Some((0, 0)),
            "above the page"
        );
        assert_eq!(
            nearest(
                Vec::<((usize, usize), _)>::new(),
                gpui::point(px(0.), px(0.))
            ),
            None
        );
    }

    #[test]
    fn code_keys_are_stable_never_zero_and_tell_blocks_apart() {
        let key = code_key("fn a() {}");
        assert_eq!(key, code_key("fn a() {}"));
        assert_ne!(key, code_key("fn b() {}"));
        assert_ne!(key, 0);
        assert_ne!(code_key(""), 0);
    }

    #[test]
    fn the_copied_mark_is_set_and_cleared() {
        assert_eq!(copied(), None);
        let key = code_key("x");
        set_copied(Some(key));
        assert_eq!(copied(), Some(key));
        set_copied(None);
        assert_eq!(copied(), None);
    }
}
