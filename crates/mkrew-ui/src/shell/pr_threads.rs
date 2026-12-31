//! Review threads of a pull request: the diff list with its cards, the card itself (the Overview
//! draws the same one), the reply field, and the reply and resolve writes. The rows are laid out
//! in `mkrew_ui::pr_view::rows`, the field's state is `mkrew_ui::pr_view::reply`.

use std::cell::RefCell;

use gpui::WindowId;

use mkrew_core::settings::DiffMode;
use mkrew_protocol::{
    DiffSide, ForgeReplyParams, ForgeResolveParams, PrAnchor, PrDetail, PrRef, PrThread,
};
use mkrew_ui::git_history;
use mkrew_ui::pr_view::list;
use mkrew_ui::pr_view::pane::{self, OverviewItem};
use mkrew_ui::pr_view::reply::ReplyBox;
use mkrew_ui::pr_view::rows::{self, Inline, Row};
use mkrew_ui::preview::{self, Flavor};
use mkrew_ui::text_box::TextBox;
use serde::de::IgnoredAny;

use super::pr_files::{ACCOUNT_GONE, NOT_CONNECTED};
use super::pr_list::clock;
use super::pr_pane::{PrPaneUi, web};
use super::widgets::{DialogControl, field_frame};
use crate::*;

const PLACEHOLDER: &str = "Reply…";
const BLANK: &str = "Write something first.";
const MAY_BE_THERE: &str = "The reply may already be there.";

/// The one question before a text that may be on the host goes out again.
pub(super) fn ask_send_again(
    there: &str,
    window: &mut Window,
    cx: &mut Context<'_, Shell>,
    send: impl FnOnce(&mut Shell, &mut Window, &mut Context<'_, Shell>) + 'static,
) {
    if window.has_active_prompt() {
        return;
    }
    let answer = window.prompt(
        PromptLevel::Warning,
        there,
        Some("Send it again?"),
        &["Send again", "Cancel"],
        cx,
    );
    cx.spawn_in(window, async move |this, cx| {
        if answer.await.ok() == Some(0) {
            let _ = Shell::answer(&this, cx, send);
        }
    })
    .detach();
}

/// The field of one card in one pane.
pub(super) struct CardUi {
    pub(super) focus: FocusHandle,
    /// A key or a click moved the caret: the next frame scrolls it into view.
    pub(super) reveal: Rc<Cell<bool>>,
    /// Where on screen the last frame showed a text or the buttons of the card: set as it is
    /// drawn, cleared before each frame.
    pub(super) seen: Rc<Cell<Option<f32>>>,
    /// The same for the last frame that drew the diff list, so a loading frame keeps it.
    pub(super) kept: Rc<Cell<bool>>,
}

/// Marks `card` seen when its parent, which is `.relative()`, is drawn where the eye can see it:
/// a sliver does not count.
pub(super) fn mark_seen(card: &CardUi) -> impl IntoElement + use<> {
    let (seen, kept) = (Rc::clone(&card.seen), Rc::clone(&card.kept));
    canvas(
        move |bounds, window, _| {
            let view = window.content_mask().bounds;
            let (top, bottom) = (bounds.top().into(), bounds.bottom().into());
            if view.intersects(&bounds)
                && pane::visible_enough(top, bottom, view.top().into(), view.bottom().into())
            {
                seen.set(Some(seen.get().map_or(top, |was: f32| was.min(top))));
                kept.set(true);
            }
        },
        |_, _, _, _| {},
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full()
}

/// What the text field of a card says and does.
pub(super) struct Field<'a> {
    pub(super) name: &'static str,
    pub(super) placeholder: &'static str,
    pub(super) text: &'a TextBox,
    pub(super) card: &'a CardUi,
    pub(super) theme: &'a Theme,
    /// Read only for now: faded, without a caret.
    pub(super) off: bool,
    pub(super) on_key: ime::OnKey<Shell>,
}

impl CardUi {
    pub(super) fn new(focus: FocusHandle) -> CardUi {
        CardUi {
            focus,
            reveal: Rc::default(),
            seen: Rc::default(),
            kept: Rc::default(),
        }
    }
}

/// The Overview as a list, so a frame lays out only what is on screen of a long conversation.
pub(super) struct Overview {
    pub(super) list: ListState,
    laid: RefCell<OverviewLaid>,
    /// An item to put on top once the list has it.
    show: RefCell<Option<OverviewItem>>,
    /// Just before and just after the list: where Tab enters and leaves it.
    pub(super) ends: (FocusHandle, FocusHandle),
    /// A Tab of this window waits for the frame that draws where it goes. Of one window, so
    /// that a window closed meanwhile does not end Tab in the pane.
    walking: Rc<Cell<Option<WindowId>>>,
    /// Set when the list draws an item: a list that is not drawn keeps its old measures.
    pub(super) painted: Rc<Cell<bool>>,
}

/// What `Overview::list` has.
#[derive(Default)]
struct OverviewLaid {
    blocks: Rc<Vec<OverviewItem>>,
    /// Per block: the handle that holds everything in it, and one after its last control.
    focus: Rc<Vec<(FocusHandle, FocusHandle)>>,
    revision: (u64, u64),
}

impl Overview {
    pub(super) fn new(cx: &App) -> Overview {
        Overview {
            list: ListState::new(0, ListAlignment::Top, px(theme::GIT_DIFF_OVERDRAW)),
            laid: RefCell::default(),
            show: RefCell::default(),
            ends: (cx.focus_handle(), cx.focus_handle()),
            walking: Rc::default(),
            painted: Rc::default(),
        }
    }

    pub(super) fn show(&self, block: OverviewItem) {
        *self.show.borrow_mut() = Some(block);
    }

    /// Brings `list` up to date with `blocks`; the item on top stays on top. A new `revision`
    /// of the model and the replies measures every item again: one off screen may have another height.
    #[allow(clippy::type_complexity)]
    pub(super) fn sync(
        &self,
        blocks: Vec<OverviewItem>,
        revision: (u64, u64),
        cx: &App,
    ) -> (Rc<Vec<OverviewItem>>, Rc<Vec<(FocusHandle, FocusHandle)>>) {
        let mut laid = self.laid.borrow_mut();
        if *laid.blocks != blocks {
            let focus: Vec<_> = (blocks.iter())
                .map(
                    |block| match laid.blocks.iter().position(|was| was == block) {
                        Some(was) => laid.focus[was].clone(),
                        None => (cx.focus_handle(), cx.focus_handle()),
                    },
                )
                .collect();
            let top = self.list.logical_scroll_top();
            let change = rows::splice(&laid.blocks, &blocks, top.item_ix);
            // An item with the keyboard in it is drawn also when it is scrolled away.
            let handles = focus[change.new].iter().map(|(all, _)| Some(all.clone()));
            self.list.splice_focusable(change.old, handles);
            if let Some(item_ix) = change.top {
                self.list.scroll_to(ListOffset { item_ix, ..top });
            }
            laid.blocks = Rc::new(blocks);
            laid.focus = Rc::new(focus);
        }
        if laid.revision != revision {
            self.list.remeasure_items(0..laid.blocks.len());
            laid.revision = revision;
        }
        let mut show = self.show.borrow_mut();
        // Kept until the list has it: a pane that loads again has no blocks yet.
        if let Some(item_ix) =
            (show.as_ref()).and_then(|show| laid.blocks.iter().position(|block| block == show))
        {
            self.list.scroll_to(ListOffset {
                item_ix,
                offset_in_item: px(0.),
            });
            *show = None;
        }
        (Rc::clone(&laid.blocks), Rc::clone(&laid.focus))
    }

    /// The item that holds `handle`, as the last frame drew it.
    fn index_of(&self, handle: &FocusHandle, window: &Window) -> Option<usize> {
        (self.laid.borrow().focus.iter()).position(|(all, _)| all.contains(handle, window))
    }

    /// Tab and Shift+Tab. Only what is drawn has tab stops, so the walk goes item by item and
    /// draws the one it goes to first. `home` is the pane; `at_top` says whether the first
    /// control of an item is at its top, the others being at its bottom.
    pub(super) fn tab(
        &self,
        back: bool,
        home: FocusHandle,
        at_top: impl Fn(&OverviewItem) -> bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        if self.walking.get() == Some(window.window_handle().window_id()) {
            return;
        }
        let laid = self.laid.borrow();
        let walk = Walk {
            back,
            home,
            list: self.list.clone(),
            top: laid.blocks.iter().map(at_top).collect(),
            focus: Rc::clone(&laid.focus),
            ends: self.ends.clone(),
            walking: Rc::clone(&self.walking),
            painted: Rc::clone(&self.painted),
        };
        let from = window.focused(cx);
        if let Some(at) = from.as_ref().and_then(|from| self.index_of(from, window)) {
            return walk.start_in(at, window, cx);
        }
        // From outside the list: it enters the list when it would go where a Tab from the
        // list's own end goes.
        let end = if back { &self.ends.1 } else { &self.ends.0 };
        window.focus(end, cx);
        walk.advance(window, cx);
        let first = window.focused(cx);
        window.focus(from.as_ref().unwrap_or(&walk.home), cx);
        walk.advance(window, cx);
        if window.focused(cx) == first {
            let start = pane::walk_start(back, walk.focus.len());
            return walk.search(start, false, window, cx);
        }
        walk.stay(window, cx);
    }
}

/// One Tab through the Overview.
struct Walk {
    back: bool,
    home: FocusHandle,
    list: ListState,
    top: Vec<bool>,
    focus: Rc<Vec<(FocusHandle, FocusHandle)>>,
    ends: (FocusHandle, FocusHandle),
    walking: Rc<Cell<Option<WindowId>>>,
    painted: Rc<Cell<bool>>,
}

impl Walk {
    fn advance(&self, window: &mut Window, cx: &mut App) {
        if self.back {
            window.focus_prev(cx);
        } else {
            window.focus_next(cx);
        }
    }

    /// The keyboard does not leave the pane.
    fn stay(&self, window: &mut Window, cx: &mut App) {
        if !self.home.contains_focused(window, cx) {
            window.focus(&self.home, cx);
        }
    }

    fn step(&self, at: usize) -> Option<usize> {
        match self.back {
            true => at.checked_sub(1),
            false => Some(at + 1).filter(|at| *at < self.focus.len()),
        }
    }

    fn drawn(&self, at: usize) -> bool {
        let view = self.list.viewport_bounds();
        (self.list.bounds_for_item(at))
            .is_some_and(|item| item.bottom() > view.top() && item.top() < view.bottom())
    }

    /// Puts item `at` on top and goes on once it is drawn, unless the keyboard was taken
    /// elsewhere meanwhile.
    fn draw(
        self,
        at: usize,
        window: &mut Window,
        cx: &mut App,
        then: impl FnOnce(Walk, &mut Window, &mut App) + 'static,
    ) {
        self.list.scroll_to(ListOffset {
            item_ix: at,
            offset_in_item: px(0.),
        });
        self.walking.set(Some(window.window_handle().window_id()));
        let held = window.focused(cx);
        self.painted.set(false);
        window.refresh();
        // The first callback runs before the scrolled frame is drawn, the second after it.
        window.on_next_frame(move |window, _| {
            window.on_next_frame(move |window, cx| {
                self.walking.set(None);
                // Over a list that is no longer drawn the walk would go on with old measures,
                // and scroll what nobody sees.
                if window.focused(cx) == held && self.painted.get() {
                    then(self, window, cx);
                }
            });
        });
    }

    /// The keyboard is in item `at`: on to its next control, else into the items after it.
    fn start_in(self, at: usize, window: &mut Window, cx: &mut App) {
        if !self.drawn(at) {
            return self.draw(at, window, cx, move |walk, window, cx| {
                walk.within(at, window, cx)
            });
        }
        self.within(at, window, cx);
    }

    fn within(self, at: usize, window: &mut Window, cx: &mut App) {
        self.advance(window, cx);
        if self.focus[at].0.contains_focused(window, cx) {
            return self.settle(at, window, cx);
        }
        let next = self.step(at);
        self.search(next, false, window, cx);
    }

    /// The first control of item `at` or of one after it; past the last item, what follows the
    /// list. `drew` is set when `at` was already waited for.
    fn search(self, mut at: Option<usize>, mut drew: bool, window: &mut Window, cx: &mut App) {
        while let Some(item) = at {
            if !drew && !self.drawn(item) {
                window.focus(&self.home, cx);
                return self.draw(item, window, cx, move |walk, window, cx| {
                    walk.search(Some(item), true, window, cx)
                });
            }
            let (all, end) = &self.focus[item];
            window.focus(if self.back { end } else { all }, cx);
            self.advance(window, cx);
            if all.contains_focused(window, cx) {
                return self.settle(item, window, cx);
            }
            at = self.step(item);
            drew = false;
        }
        let end = if self.back {
            &self.ends.0
        } else {
            &self.ends.1
        };
        window.focus(end, cx);
        self.advance(window, cx);
        self.stay(window, cx);
    }

    /// Scrolls what has the keyboard, in item `at`, into view.
    fn settle(&self, at: usize, window: &mut Window, cx: &mut App) {
        let view = self.list.viewport_bounds().size.height;
        let Some(item) = self.list.bounds_for_item(at) else {
            return;
        };
        if item.size.height <= view {
            self.list.scroll_to_reveal_item(at);
        } else {
            let top = self.top[at] && {
                let held = window.focused(cx);
                window.focus(&self.focus[at].0, cx);
                window.focus_next(cx);
                let first = window.focused(cx) == held;
                if let Some(held) = held {
                    window.focus(&held, cx);
                }
                first
            };
            let offset = pane::tall_offset(item.size.height.into(), view.into(), top);
            self.list.scroll_to(ListOffset {
                item_ix: at,
                offset_in_item: px(offset),
            });
        }
        window.refresh();
    }
}

/// What the card of a reply field scrolls in: the diff list or the Overview, with the item
/// that holds the card.
pub(super) enum Around {
    List(ListState, Option<usize>),
    Column(ScrollHandle),
}

/// Keeps the caret of a reply in sight: its field grows with the text, what the card is in
/// scrolls. A layer of no size, painted once the text under it is laid out.
pub(super) fn follow_caret(
    reveal: Rc<Cell<bool>>,
    around: Around,
    layout: Option<gpui::TextLayout>,
    cursor: usize,
) -> impl IntoElement {
    canvas(
        move |_, window, _| {
            if !reveal.replace(false) {
                return;
            }
            let Some((layout, at)) = layout
                .as_ref()
                .and_then(|layout| Some((layout, layout.position_for_index(cursor)?)))
            else {
                return;
            };
            // The caret's line, the row of buttons under the field and the end of the card.
            let line = layout.line_height() + px(theme::CONTROL_HEIGHT + 2. * space::XL);
            // On the next frame: the diff list cannot be asked while it paints its own rows.
            window.on_next_frame(move |window, _| {
                // A card kept for its focus but scrolled away is drawn out of place: its item
                // comes back first, and the next frame follows the caret.
                if let Around::List(list, Some(item_ix)) = &around
                    && list.viewport_bounds().size.height > px(0.)
                    && (list.item_is_above_viewport(*item_ix) == Some(true)
                        || list.item_is_below_viewport(*item_ix) != Some(false))
                {
                    list.scroll_to(ListOffset {
                        item_ix: *item_ix,
                        offset_in_item: px(0.),
                    });
                    reveal.set(true);
                    window.refresh();
                    return;
                }
                // How far down the content has to move for the caret to be in `view`.
                let into = |view: gpui::Bounds<Pixels>| {
                    let past = at.y + line - view.bottom();
                    if past > px(0.) {
                        -past
                    } else {
                        (view.top() - at.y).max(px(0.))
                    }
                };
                match &around {
                    Around::List(list, _) => list.scroll_by(-into(list.viewport_bounds())),
                    Around::Column(column) => {
                        let offset = column.offset();
                        let by = into(column.bounds());
                        column.set_offset(point(offset.x, offset.y + by));
                    }
                }
                window.refresh();
            });
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_0()
}

/// The list of a pull request's diff: the rows of the diff with the cards between them.
pub(super) struct DiffList {
    pub(super) list: ListState,
    laid: RefCell<Option<Laid>>,
    /// A row to scroll to once the list is laid out.
    scroll_to: RefCell<Option<Row>>,
    /// A card to bring into view once the list is laid out.
    show: RefCell<Option<Inline>>,
}

/// What `list` was last laid out for.
struct Laid {
    /// Held, so another diff never has its address.
    shown: Rc<git_view::Shown>,
    mode: DiffMode,
    wrap: bool,
    revision: u64,
    rows: Rc<Vec<Row>>,
}

impl DiffList {
    pub(super) fn new() -> DiffList {
        DiffList {
            list: ListState::new(0, ListAlignment::Top, px(theme::GIT_DIFF_OVERDRAW)),
            laid: RefCell::new(None),
            scroll_to: RefCell::new(None),
            show: RefCell::new(None),
        }
    }

    pub(super) fn show_card(&self, card: Inline) {
        *self.show.borrow_mut() = Some(card);
    }

    pub(super) fn scroll_to(&self, row: Row) {
        *self.scroll_to.borrow_mut() = Some(row);
    }

    /// Scrolls only as far as needed to show `row`.
    pub(super) fn reveal(&self, row: &Row) {
        let at =
            (self.laid.borrow().as_ref()).and_then(|laid| laid.rows.iter().position(|r| r == row));
        if let Some(at) = at {
            self.list.scroll_to_reveal_item(at);
        }
    }

    /// The first row on screen.
    pub(super) fn top(&self) -> usize {
        self.list.logical_scroll_top().item_ix
    }

    /// Brings `list` up to date with what is drawn now. Another diff or layout starts at the
    /// top; new or gone cards are spliced in and the row on top stays on top.
    pub(super) fn sync(
        &self,
        ui: &PrPaneUi,
        shown: &Rc<git_view::Shown>,
        mode: DiffMode,
        wrap: bool,
    ) -> Rc<Vec<Row>> {
        let revision = ui.model.revision();
        // A card in the list keeps its field alive while it is scrolled away.
        let handles = |rows: &[Row]| -> Vec<Option<FocusHandle>> {
            (rows.iter())
                .map(|row| match card_of(row)? {
                    Inline::Thread(id) => ui.cards.get(id).map(|card| card.focus.clone()),
                    Inline::Draft(id) => (ui.draft_cards.get(id)).map(|c| c.ui.focus.clone()),
                })
                .collect()
        };
        let mut laid = self.laid.borrow_mut();
        let rows = match laid
            .as_mut()
            .filter(|l| Rc::ptr_eq(&l.shown, shown) && l.mode == mode)
        {
            Some(laid) => {
                if laid.revision != revision {
                    let new = ui.model.thread_rows(shown, mode);
                    if *laid.rows != new {
                        let top = self.list.logical_scroll_top();
                        let change = rows::splice(&laid.rows, &new, top.item_ix);
                        self.list
                            .splice_focusable(change.old, handles(&new[change.new]));
                        if let Some(item_ix) = change.top {
                            self.list.scroll_to(ListOffset { item_ix, ..top });
                        }
                        laid.rows = Rc::new(new);
                    }
                    // What a card says may have changed its height.
                    for (at, row) in laid.rows.iter().enumerate() {
                        if !matches!(row, Row::Diff(_)) {
                            self.list.remeasure_items(at..at + 1);
                        }
                    }
                    laid.revision = revision;
                }
                if laid.wrap != wrap {
                    laid.wrap = wrap;
                    self.list.remeasure();
                }
                Rc::clone(&laid.rows)
            }
            None => {
                let rows = Rc::new(ui.model.thread_rows(shown, mode));
                // A push replaced the diff of the file on screen: the reading goes on where it
                // was.
                let top = (laid.as_ref())
                    .filter(|l| !Rc::ptr_eq(&l.shown, shown) && l.mode == mode)
                    .filter(|l| l.shown.diff.path == shown.diff.path)
                    .and_then(|l| {
                        let top = self.list.logical_scroll_top().item_ix;
                        rows::keep_place((&l.shown, &l.rows), top, (shown, &rows), mode)
                    });
                self.list.reset(0);
                self.list.splice_focusable(0..0, handles(&rows));
                *laid = Some(Laid {
                    shown: Rc::clone(shown),
                    mode,
                    wrap,
                    revision,
                    rows: Rc::clone(&rows),
                });
                if let Some(item_ix) = top {
                    self.list.scroll_to(ListOffset {
                        item_ix,
                        offset_in_item: px(0.),
                    });
                }
                rows
            }
        };
        if let Some(row) = self.scroll_to.borrow_mut().take()
            && let Some(item_ix) = rows.iter().position(|r| *r == row)
        {
            self.list.scroll_to(ListOffset {
                item_ix,
                offset_in_item: px(0.),
            });
        }
        if let Some(card) = self.show.borrow_mut().take()
            && let Some(at) = rows.iter().position(|row| card_of(row) == Some(&card))
        {
            self.list.scroll_to(ListOffset {
                item_ix: rows::card_top(&rows, at),
                offset_in_item: px(0.),
            });
        }
        rows
    }

    /// The row of the card whose field is `handle`.
    fn index_of(&self, ui: &PrPaneUi, handle: &FocusHandle) -> Option<usize> {
        let laid = self.laid.borrow();
        (laid.as_ref()?.rows.iter()).position(|row| {
            let card = card_of(row).and_then(|card| match card {
                Inline::Thread(id) => ui.cards.get(id),
                Inline::Draft(id) => ui.draft_cards.get(id).map(|c| &c.ui),
            });
            card.is_some_and(|card| card.focus == *handle)
        })
    }

    /// `card` changed its height.
    pub(super) fn remeasure_card(&self, card: &Inline) {
        let at = self
            .laid
            .borrow()
            .as_ref()
            .and_then(|laid| (laid.rows.iter()).position(|row| card_of(row) == Some(card)));
        if let Some(at) = at {
            self.list.remeasure_items(at..at + 1);
        }
    }
}

fn card_of(row: &Row) -> Option<&Inline> {
    match row {
        Row::Inline(card) | Row::Outdated(card) => Some(card),
        Row::Diff(_) => None,
    }
}

/// Where a thread without its line in the diff was, and whether the line is gone from it.
pub(super) fn was_at(anchor: &PrAnchor, outdated: bool) -> String {
    match outdated {
        true => format!("Outdated · {}", place(anchor)),
        false => place(anchor),
    }
}

/// `src/a.rs:3` or `src/a.rs:2-3`.
pub(super) fn place(anchor: &PrAnchor) -> String {
    let side = anchor.end.side();
    let (path, old) = match side {
        DiffSide::New => (&anchor.new_path, ""),
        DiffSide::Old => (&anchor.old_path, " (removed lines)"),
    };
    let (from, to) = (anchor.start.number(), anchor.end.number());
    if anchor.start.side() == side && from != to {
        format!("{path}:{from}-{to}{old}")
    } else {
        format!("{path}:{to}{old}")
    }
}

impl Shell {
    /// The text field of a card, with its caret, keys, clicks and platform text input.
    pub(super) fn pr_field(
        &self,
        ui: &PrPaneUi,
        field: Field<'_>,
        click: impl Fn(&mut Shell, mkrew_ui::field::Caret) + 'static,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let theme = field.theme;
        let handle = &field.card.focus;
        let focused = handle.is_focused(window) && !field.off;
        let click_focus = handle.clone();
        let input = field.text.input();
        let (shown, layout) = caret_text(
            input.as_str(),
            input.cursor(),
            input.selection(),
            field.placeholder,
            focused,
            theme,
        );
        let around = match ui.model.section {
            pane::Section::Files => {
                let diff = &ui.files.diff;
                Around::List(diff.list.clone(), diff.index_of(ui, handle))
            }
            _ => Around::List(
                ui.overview.list.clone(),
                ui.overview.index_of(handle, window),
            ),
        };
        let follow = follow_caret(
            Rc::clone(&field.card.reveal),
            around,
            layout.clone(),
            input.cursor(),
        );
        let on_key = field.on_key;
        caret_mouse(
            field_frame(field.name, focused, theme).child(shown),
            &cx.entity(),
            layout,
            click,
        )
        .child(follow)
        .when(field.off, |el| el.opacity(opacity::DISABLED))
        // Its letters and brackets are typed, not commands of the pane.
        .key_context(keymap::PR_FIELD_CONTEXT)
        .track_focus(handle)
        .on_key_down(cx.listener(on_key))
        .child(self.typing(handle, on_key, cx))
        .on_click(cx.listener(move |_, _, window, cx| {
            window.focus(&click_focus, cx);
            cx.notify();
        }))
    }

    /// Why nothing of this pull request can be sent to the host now.
    pub(super) fn pr_write_blocked(&self, pr: &PrRef) -> Option<String> {
        if self.connection.is_none() {
            return Some(NOT_CONNECTED.to_owned());
        }
        if self.prs.account_gone(pr.account_id) {
            return Some(ACCOUNT_GONE.to_owned());
        }
        if let Some(over) = self.pr_over(pr) {
            return Some(over);
        }
        let account = self.prs.account(pr.account_id)?;
        list::note(account, clock).map(|note| note.text)
    }

    /// The pane and thread whose reply field has the keyboard.
    pub(super) fn focused_pr_reply(&self, window: &Window) -> Option<(Ulid, String)> {
        self.pr_panes.iter().find_map(|(id, ui)| {
            (ui.cards.iter())
                .find(|(_, card)| card.focus.is_focused(window))
                .map(|(thread, _)| (*id, thread.clone()))
        })
    }

    pub(crate) fn pr_reply_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some((id, thread)) = self.focused_pr_reply(window) {
            self.pr_reply_key(id, thread, event, window, cx);
        }
    }

    /// A key for the reply field of `thread`.
    pub(super) fn pr_reply_key(
        &mut self,
        id: Ulid,
        thread: String,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let key = task_dialog::dialog_key(&event.keystroke);
        // Tab goes on to the pane, which moves the focus.
        if key == Some(DialogKey::SwitchField) {
            return;
        }
        cx.stop_propagation();
        let Some(key) = key else {
            return;
        };
        let paste = (key == DialogKey::Paste)
            .then(|| cx.read_from_clipboard().and_then(|item| item.text()))
            .flatten();
        let Some(ui) = self.pr_panes.get(&id) else {
            return;
        };
        let reply = self.prs.reply_mut(&ui.model.pr, &thread);
        copy_selection(&key, reply.text.input(), cx);
        if reply.sending() {
            return;
        }
        if let Some(text) = paste {
            reply.text.insert(&text);
        }
        match reply.text.key(key) {
            text_box::Outcome::Edited => {
                if let Some(card) = ui.cards.get(&thread) {
                    card.reveal.set(true);
                }
                ui.files.diff.remeasure_card(&Inline::Thread(thread));
                self.replies_edited(cx);
                cx.notify();
            }
            text_box::Outcome::Cancel => {
                reply.open = false;
                window.focus(&ui.focus, cx);
                cx.notify();
            }
            text_box::Outcome::Submit => self.send_pr_reply(id, thread, window, cx),
        }
    }

    /// A press on Reply. After a lost answer the user is asked first.
    fn send_pr_reply(
        &mut self,
        id: Ulid,
        thread: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(pr) = self.pr_panes.get(&id).map(|ui| ui.model.pr.clone()) else {
            return;
        };
        if self.pr_write_blocked(&pr).is_some() {
            return;
        }
        if !(self.prs.reply(&pr, &thread)).is_some_and(ReplyBox::again) {
            return self.post_pr_reply(id, pr, thread, window, cx);
        }
        ask_send_again(MAY_BE_THERE, window, cx, move |shell, window, cx| {
            shell.post_pr_reply(id, pr, thread, window, cx);
        });
    }

    fn post_pr_reply(
        &mut self,
        id: Ulid,
        pr: PrRef,
        thread: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // Asked here too: the host may have gone while the user was asked.
        if self.pr_write_blocked(&pr).is_some() {
            return;
        }
        let reply = self.prs.reply_mut(&pr, &thread);
        if !reply.begin() {
            return;
        }
        let params = ForgeReplyParams {
            body: reply.text.text().to_owned(),
            pr: pr.clone(),
            thread: thread.clone(),
        };
        // Saved at once: a quit from here on finds it as one that may have arrived.
        self.save_replies_now();
        cx.notify();
        self.forge_request::<IgnoredAny>(
            Request::ForgeReply(params),
            move |shell, got, window, cx| {
                let reply = shell.prs.reply_mut(&pr, &thread);
                match got {
                    Ok(_) => {
                        reply.sent();
                        // The field goes away, maybe with the keyboard.
                        if let Some(ui) = shell.pr_panes.get(&id)
                            && (ui.cards.get(&thread))
                                .is_some_and(|card| card.focus.is_focused(window))
                        {
                            window.focus(&ui.focus, cx);
                        }
                    }
                    Err(error) => {
                        tracing::warn!("forge.reply failed: {error}");
                        reply.failed(error);
                    }
                }
                shell.save_replies_now();
                cx.notify();
            },
            window,
            cx,
        );
    }

    /// Reply, Resolve and Reopen of the palette: the thread whose reply field has the keyboard,
    /// else the one `]` or `[` went to in the shown file.
    pub(super) fn pr_thread_command(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(PaneKey::Pr(id)) = self.focused_key(window) else {
            return;
        };
        let Some(ui) = self.pr_loaded(id) else {
            return;
        };
        let in_field = (self.focused_pr_reply(window))
            .filter(|(pane, _)| *pane == id)
            .map(|(_, thread)| thread);
        let at_cursor = || {
            (ui.model.section == pane::Section::Files)
                .then(|| ui.model.at_thread().map(str::to_owned))
                .flatten()
        };
        let thread = in_field.clone().or_else(at_cursor);
        let thread = thread.and_then(|thread| {
            let detail = ui.model.detail()?;
            detail.threads.iter().find(|t| t.id == thread)
        });
        if command == Command::PrFoldThread {
            // `]` and `[` stop at open threads only, so a resolved card on screen goes first.
            let threads = ui.model.detail().map_or(&[][..], |d| &d.threads);
            let by_id = |id: Option<String>| threads.iter().find(|t| Some(&t.id) == id.as_ref());
            let field = by_id(in_field);
            let top = |id: &str| (ui.cards.get(id)).and_then(|card| card.seen.get());
            let picked = by_id(at_cursor());
            let last = ui.last_fold.as_deref();
            let thread = match pane::fold_target(field, picked, threads, top, last) {
                Ok(thread) => thread,
                Err(why) => return self.toast_info(why, cx),
            };
            let reply = self.prs.reply(&ui.model.pr, &thread.id);
            let open = ui
                .model
                .thread_open(thread, reply.is_some_and(ReplyBox::keeps));
            let thread = thread.id.clone();
            if let Some(ui) = self.pr_panes.get_mut(&id) {
                ui.last_fold = Some(thread.clone());
            }
            self.toggle_pr_thread(id, &thread, open, window, cx);
            return self.show_pr_thread(id, thread, window, cx);
        }
        if command == Command::PrReply {
            let Some(thread) = thread.map(|thread| thread.id.clone()) else {
                return self.toast_info(pane::NO_THREAD, cx);
            };
            return self.open_pr_reply(id, thread, window, cx);
        }
        let resolve = command == Command::PrResolve;
        // Nothing is sent that the user cannot see.
        let unseen = thread
            .filter(|t| !(ui.cards.get(&t.id)).is_some_and(|card| card.seen.get().is_some()))
            .map(|t| t.id.clone());
        let pr = &ui.model.pr;
        let running = thread.is_some_and(|thread| {
            (self.prs.reply(pr, &thread.id)).is_some_and(ReplyBox::resolving)
        });
        let why = pane::resolve_refused(thread, resolve, running)
            .map(str::to_owned)
            .or_else(|| self.pr_write_blocked(pr));
        if let Some(why) = why {
            return self.toast_info(why, cx);
        }
        if let Some(thread) = unseen {
            self.show_pr_thread(id, thread, window, cx);
            return self.toast_info(pane::THREAD_SHOWN_FIRST, cx);
        }
        if let Some(thread) = thread.map(|thread| thread.id.clone()) {
            self.resolve_pr_thread(id, thread, resolve, window, cx);
        }
    }

    /// Brings the card of `thread` into view, in the Files list or the Overview.
    fn show_pr_thread(
        &mut self,
        id: Ulid,
        thread: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.pr_panes.get_mut(&id) else {
            return;
        };
        ui.model.bring_thread(&thread);
        if ui.model.section == pane::Section::Files {
            ui.files.diff.show_card(Inline::Thread(thread));
        }
        self.pr_show(id, window, cx);
        cx.notify();
    }

    /// "Reply…": the field of `thread` opens, comes into view and takes the keyboard.
    fn open_pr_reply(
        &mut self,
        id: Ulid,
        thread: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.pr_panes.get_mut(&id) else {
            return;
        };
        ui.model.forget_fold(&thread);
        self.prs.reply_mut(&ui.model.pr, &thread).open = true;
        if let Some(card) = ui.cards.get(&thread) {
            card.reveal.set(true);
            window.focus(&card.focus, cx);
        }
        if ui.model.section == pane::Section::Files {
            ui.model.unfold();
            ui.files.diff.show_card(Inline::Thread(thread));
        }
        cx.notify();
    }

    fn resolve_pr_thread(
        &mut self,
        id: Ulid,
        thread: String,
        resolved: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.pr_panes.get_mut(&id) else {
            return;
        };
        let pr = ui.model.pr.clone();
        // The button goes away with the keyboard on it.
        window.focus(&ui.focus, cx);
        if resolved {
            ui.model.fold_thread(&thread);
        } else {
            ui.model.forget_fold(&thread);
        }
        if self.pr_write_blocked(&pr).is_some() || !self.prs.reply_mut(&pr, &thread).begin_resolve()
        {
            return;
        }
        cx.notify();
        let params = ForgeResolveParams {
            pr: pr.clone(),
            thread: thread.clone(),
            resolved,
        };
        self.forge_request::<IgnoredAny>(
            Request::ForgeResolve(params),
            move |shell, got, _, cx| {
                if let Err(error) = &got {
                    tracing::warn!("forge.resolve failed: {error}");
                }
                shell.prs.reply_mut(&pr, &thread).resolved(got.map(drop));
                cx.notify();
            },
            window,
            cx,
        );
    }

    /// A key wrote a reply or a draft: the file follows within [`theme::PR_REPLY_SAVE_DELAY`].
    pub(super) fn replies_edited(&mut self, cx: &mut Context<'_, Self>) {
        self.replies_dirty = true;
        if std::mem::replace(&mut self.replies_timer, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(theme::PR_REPLY_SAVE_DELAY)
                .await;
            let _ = this.update(cx, |shell, _| {
                shell.replies_timer = false;
                shell.save_replies();
            });
        })
        .detach();
    }

    /// Writes the unsent replies when a key changed them since the last write.
    pub(crate) fn save_replies(&mut self) {
        if std::mem::take(&mut self.replies_dirty) {
            let written = self.replies_file.save(&mut self.prs);
            self.replies_written(written);
        }
    }

    /// A write of the file of unsent texts: a failed one is tried again with the next.
    pub(super) fn replies_written(&mut self, written: std::io::Result<()>) {
        self.replies_dirty = written.is_err();
        if let Err(error) = written {
            tracing::warn!("cannot save the unsent replies: {error}");
        }
    }

    pub(crate) fn save_replies_now(&mut self) {
        self.replies_dirty = true;
        self.save_replies();
    }

    /// Opens or folds a resolved thread.
    fn toggle_pr_thread(
        &mut self,
        id: Ulid,
        thread: &str,
        open: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(ui) = self.pr_panes.get_mut(&id) {
            ui.model.toggle_thread(thread, open);
            // What was clicked goes away with the keyboard on it.
            window.focus(&ui.focus, cx);
            cx.notify();
        }
    }

    /// The card of a thread on a line, as a row of the diff list `width` wide.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pr_card_row(
        &self,
        id: Ulid,
        thread: &str,
        lost: bool,
        lines: bool,
        width: f32,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let found = self.pr_panes.get(&id).and_then(|ui| {
            let detail = ui.model.detail()?;
            let thread = detail.threads.iter().find(|t| t.id == thread)?;
            Some((ui, detail, thread))
        });
        // As wide as the pane also when unwrapped lines make the list wider.
        // Inside a box of its own: the list drops the margin of an item itself.
        let left = self.pr_card_left(id);
        let row = div()
            .ml(left)
            .w(px(width.min(theme::PR_TEXT_WIDTH + 2.0 * space::L)))
            .px(px(space::L))
            .py(px(space::S))
            .whitespace_normal();
        div().child(row.children(found.map(|(ui, detail, thread)| {
            let now = status::now_ms();
            // Without lines in the diff a current thread is not outdated: only where it is.
            let at = (lost.then_some(thread.anchor.as_ref()).flatten())
                .map(|anchor| was_at(anchor, thread.outdated || lines));
            self.pr_card(id, ui, detail, thread, at, now, theme, window, cx)
        })))
    }

    /// A typed reply that cannot be sent: `why`, its text, Copy, Discard.
    pub(super) fn pr_gone_reply(
        &self,
        pr: &PrRef,
        thread: &str,
        text: &str,
        why: &'static str,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let copy = text.to_owned();
        let (pr, thread) = (pr.clone(), thread.to_owned());
        let key = |name: &str| SharedString::from(format!("{name}-{thread}"));
        div()
            .flex()
            .flex_col()
            .gap(px(space::S))
            .p(px(space::M))
            .rounded(px(radius::MEDIUM))
            .border(px(theme::BORDER_WIDTH))
            .border_color(rgb(theme.border))
            .child(meta_line(theme, why.into()))
            .child(div().min_w_0().child(text.to_owned()))
            .child(
                div()
                    .flex()
                    .gap(px(space::S))
                    .child(
                        row_action(key("pr-reply-copy"), "Copy", theme)
                            .text_color(rgb(theme.accent_text))
                            .focus_stop(theme)
                            .on_click(cx.listener(move |_, _, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(copy.clone()));
                            })),
                    )
                    .child(
                        row_action(key("pr-reply-discard"), "Discard", theme)
                            .text_color(rgb(theme.danger_text))
                            .focus_stop(theme)
                            .on_click(cx.listener(move |shell, _, _, cx| {
                                shell.prs.discard_reply(&pr, &thread);
                                shell.save_replies_now();
                                cx.notify();
                            })),
                    ),
            )
    }

    /// A thread as a card; what the host wrote as one muted line, and a resolved thread folded
    /// to one line.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pr_card(
        &self,
        id: Ulid,
        ui: &PrPaneUi,
        detail: &PrDetail,
        thread: &PrThread,
        at: Option<String>,
        now: i64,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let author = |c: &mkrew_protocol::PrComment| {
            c.author.as_deref().unwrap_or("Unknown user").to_owned()
        };
        let comments = thread.comments.iter().map(|comment| {
            let author = author(comment);
            let age = git_history::age(comment.created_at, now);
            if comment.system {
                let first = comment.body.lines().next().unwrap_or_default();
                return meta_line(theme, format!("{author} {first} · {age}").into()).truncate();
            }
            // A text is parsed off the UI thread: its source shows until then.
            // Its text on screen counts the card as seen.
            let seen = ui.cards.get(&thread.id).map(mark_seen);
            let body = match ui.model.text(&comment.id) {
                Some(shown) => preview::blocks(&shown.blocks, shown, Flavor::Doc, theme),
                None => vec![div().child(comment.body.clone()).into_any_element()],
            };
            div()
                .relative()
                .children(seen)
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(space::XS))
                .child(meta_line(theme, format!("{author} · {age}").into()))
                .children(body)
        });
        if thread.comments.iter().all(|c| c.system) {
            return div()
                .flex()
                .flex_col()
                .gap(px(space::M))
                .children(comments)
                .into_any_element();
        }
        let key = |name: &str| SharedString::from(format!("{name}-{id}-{}", thread.id));
        let card = div()
            .id(key("pr-card"))
            .relative()
            .w_full()
            .rounded(px(radius::MEDIUM))
            .border(px(theme::BORDER_WIDTH))
            .border_color(rgb(theme.border))
            .bg(rgb(theme.surface))
            // The thread `]` or `[` went to: a bar down its left edge, so nothing shifts.
            .when(ui.model.at_thread() == Some(thread.id.as_str()), |el| {
                el.child(
                    div()
                        .absolute()
                        .top(px(space::S))
                        .bottom(px(space::S))
                        .left_0()
                        .w(px(theme::HUNK_BAR_WIDTH))
                        .bg(rgb(theme.accent)),
                )
            });
        let reply = self.prs.reply(&ui.model.pr, &thread.id);
        let open = ui
            .model
            .thread_open(thread, reply.is_some_and(ReplyBox::keeps));
        if !open {
            let first = thread.comments.first();
            let words = first.map_or_else(String::new, |c| {
                // Plain text once parsed; until then the source.
                let parsed = ui.model.text(&c.id);
                let line = parsed.and_then(|shown| pane::first_line(&shown.blocks));
                let line = line.unwrap_or_else(|| {
                    let source = c.body.lines().find(|l| !l.trim().is_empty());
                    source.unwrap_or_default().trim().to_owned()
                });
                format!("{} · {line}", author(c))
            });
            let kept = reply.is_some_and(|r| !r.text.is_blank());
            let line = list_row(key("pr-card-unfold"), false, theme)
                .w_full()
                .focus_stop(theme)
                .child(icon_text(Icon::CircleCheck, "Resolved", theme.success_text).flex_none())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(rgb(theme.text_muted))
                        .child(match at {
                            Some(at) => format!("{words} · {at}"),
                            None => words,
                        }),
                )
                .children(kept.then(|| {
                    icon_text(Icon::MessageSquare, "Reply kept", theme.accent_text)
                        .flex_none()
                        .text_color(rgb(theme.accent_text))
                }))
                .on_click(cx.listener({
                    let thread = thread.id.clone();
                    move |shell, _, window, cx| {
                        shell.toggle_pr_thread(id, &thread, false, window, cx);
                    }
                }));
            // Folded, the line is the whole card.
            let seen = ui.cards.get(&thread.id).map(mark_seen);
            return card.children(seen).child(line).into_any_element();
        }
        let resolved = thread.resolved.then(|| {
            div()
                .flex()
                .items_center()
                .gap(px(space::S))
                .child(icon_text(Icon::CircleCheck, "Resolved", theme.success_text))
                .child(
                    row_action(key("pr-card-fold"), "Hide", theme)
                        .text_color(rgb(theme.accent_text))
                        .focus_stop(theme)
                        .on_click(cx.listener({
                            let thread = thread.id.clone();
                            move |shell, _, window, cx| {
                                shell.toggle_pr_thread(id, &thread, true, window, cx);
                            }
                        })),
                )
        });
        card.flex()
            .flex_col()
            .gap(px(space::M))
            .p(px(space::M))
            .children(at.map(|at| meta_line(theme, at.into()).truncate()))
            .children(resolved)
            .children(comments)
            .child(self.pr_card_actions(id, ui, detail, thread, theme, window, cx))
            .into_any_element()
    }

    /// The reply field when open, why the last write failed, then Reply, Resolve or Reopen and
    /// "Open in browser".
    #[allow(clippy::too_many_arguments)]
    fn pr_card_actions(
        &self,
        id: Ulid,
        ui: &PrPaneUi,
        detail: &PrDetail,
        thread: &PrThread,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let pr = &ui.model.pr;
        let reply = self.prs.reply(pr, &thread.id);
        let blocked = self.pr_write_blocked(pr);
        let open = reply.is_some_and(|r| r.open);
        let off = |name: &'static str, label: &'static str, why: &str, primary: bool| {
            disabled_button(name, label, theme, primary).tooltip(tooltip(theme, why, ""))
        };
        let mut buttons = div().flex().flex_wrap().items_center().gap(px(space::S));
        let mut field = None;
        match ui.cards.get(&thread.id) {
            Some(card) if open => {
                let sending = reply.is_some_and(ReplyBox::sending);
                let empty = TextBox::default();
                let text = reply.map_or(&empty, |r| &r.text);
                let (to, at) = (pr.clone(), thread.id.clone());
                let reveal = Rc::clone(&card.reveal);
                let typed = Field {
                    name: "pr-reply",
                    placeholder: PLACEHOLDER,
                    text,
                    card,
                    theme,
                    off: sending,
                    on_key: Shell::pr_reply_key_down,
                };
                field = Some(self.pr_field(
                    ui,
                    typed,
                    move |shell: &mut Shell, caret| {
                        let reply = shell.prs.reply_mut(&to, &at);
                        reply.text.click(caret.at, caret.extend, caret.clicks);
                        reveal.set(true);
                    },
                    window,
                    cx,
                ));
                let again = reply.is_some_and(ReplyBox::again);
                let label = if again { "Send again" } else { "Reply" };
                let why = blocked
                    .as_deref()
                    .or_else(|| text.is_blank().then_some(BLANK));
                buttons = buttons.child(if sending {
                    disabled_button("pr-reply-send", "Sending…", theme, true)
                } else if let Some(why) = why {
                    off("pr-reply-send", label, why, true)
                } else {
                    let thread = thread.id.clone();
                    let keys = keymap::keys_label("secondary-enter");
                    primary_button("pr-reply-send", label, None, theme)
                        .tooltip(tooltip(theme, label, &keys))
                        .focus_stop_filled(theme)
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            shell.send_pr_reply(id, thread.clone(), window, cx);
                        }))
                });
                let at = thread.id.clone();
                buttons = buttons.child(
                    quiet_button("pr-reply-close", "Close", theme)
                        .tooltip(tooltip(theme, "Close, keeping the text", "Esc"))
                        .focus_stop(theme)
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            if let Some(ui) = shell.pr_panes.get(&id) {
                                shell.prs.reply_mut(&ui.model.pr, &at).open = false;
                                window.focus(&ui.focus, cx);
                                cx.notify();
                            }
                        })),
                );
            }
            _ => {
                let kept = reply.is_some_and(|r| !r.text.is_blank());
                let label = if kept { "Continue reply" } else { "Reply…" };
                let at = thread.id.clone();
                buttons = buttons.child(
                    secondary_button("pr-reply-open", label, theme)
                        .focusable_bordered(theme)
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            shell.open_pr_reply(id, at.clone(), window, cx);
                        })),
                );
            }
        }
        if thread.resolvable {
            let resolved = thread.resolved;
            let label = if resolved { "Reopen" } else { "Resolve" };
            buttons = buttons.child(if reply.is_some_and(ReplyBox::resolving) {
                let label = if resolved {
                    "Reopening…"
                } else {
                    "Resolving…"
                };
                disabled_button("pr-resolve", label, theme, false)
            } else if let Some(why) = &blocked {
                off("pr-resolve", label, why, false)
            } else {
                let thread = thread.id.clone();
                secondary_button("pr-resolve", label, theme)
                    .focusable_bordered(theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.resolve_pr_thread(id, thread.clone(), !resolved, window, cx);
                    }))
            });
        }
        let url = detail.summary.url.clone();
        // At the right end, also on a line of its own in a narrow card.
        buttons = buttons.child(
            quiet_button(
                "pr-thread-web",
                icon_text(Icon::ExternalLink, "Open in browser", theme.text_muted),
                theme,
            )
            .ml_auto()
            .focus_stop(theme)
            .on_click(cx.listener(move |_, _, _, cx| {
                if web(&url) {
                    cx.open_url(&url);
                }
            })),
        );
        div()
            .flex()
            .flex_col()
            .gap(px(space::S))
            .children(field)
            .children(
                [ReplyBox::reply_error, ReplyBox::resolve_error]
                    .into_iter()
                    .filter_map(|of| reply.and_then(of))
                    .map(|error| error_note(error.to_owned(), theme)),
            )
            .child(
                buttons
                    .relative()
                    .children(ui.cards.get(&thread.id).map(mark_seen)),
            )
    }
}
