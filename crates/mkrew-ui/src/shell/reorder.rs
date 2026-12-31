//! Drag to reorder, one look for the sidebar's workspace headers and rows and the tab area: a
//! small chip follows the pointer, the dragged item stays dim in its place and an
//! accent line marks the gap it lands in (the half of the item under the pointer picks the
//! side).

use crate::*;

/// The list an item moves in; it never leaves its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ReorderList {
    /// A workspace's agents, terminals or run commands.
    Rows(Ulid, RowGroup),
    /// A workspace's pinned (`true`) or unpinned tabs and group labels, by their place in
    /// `Tabs::strip`.
    Tabs(Ulid, bool),
    /// The pinned or unpinned workspaces of one part of the full sidebar: the open ones or
    /// the collapsed ones (`SideList::section`).
    Workspaces { pinned: bool, open: bool },
    /// The tab area of a detached window.
    Detached(WindowKey),
}

/// Payload of a reorder drag: the `index`-th item of `list`.
#[derive(Debug, Clone)]
pub(crate) struct DraggedItem {
    pub(crate) list: ReorderList,
    pub(crate) index: usize,
    pub(crate) title: SharedString,
}

/// The reorder drag in progress: the pointer is over item `target` of `list`, on its `after`
/// half.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Reorder {
    pub(crate) list: ReorderList,
    pub(crate) from: usize,
    pub(crate) target: usize,
    pub(crate) after: bool,
}

impl Reorder {
    /// The dragged item's new index; `None` while the gap is right beside it.
    fn to(self) -> Option<usize> {
        sidebar::drop_index(self.from, self.target + usize::from(self.after))
    }
}

impl Shell {
    /// Wraps `item`'s element so it can be dragged within its list. `horizontal`: the list runs
    /// left to right (tabs); `gap`: the space between its items, where the drop line is centered.
    pub(crate) fn reorderable(
        &self,
        element: gpui::AnyElement,
        item: DraggedItem,
        horizontal: bool,
        gap: f32,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        self.reorderable_shrinking(element, item, horizontal, gap, None, theme, cx)
    }

    /// [`Self::reorderable`] for a chip that shrinks down to `shrink_to` px in a row.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn reorderable_shrinking(
        &self,
        element: gpui::AnyElement,
        item: DraggedItem,
        horizontal: bool,
        gap: f32,
        shrink_to: Option<f32>,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let (list, index) = (item.list, item.index);
        let current = self
            .reorder
            .filter(|reorder| reorder.list == list && cx.has_active_drag());
        let dragging = current.is_some_and(|reorder| reorder.from == index);
        let line = current
            .filter(|reorder| reorder.target == index && self.reorder_moves(*reorder))
            .map(|reorder| reorder.after);
        let view = cx.entity().downgrade();
        let style = PopupStyle::of(theme);
        let accent = theme.accent;
        // Centered in the gap: half of it plus half the line outside the item's edge.
        let outside = px(-(gap + theme::DROP_LINE_WIDTH) / 2.0);
        div()
            .id(SharedString::from(format!("reorder-{list:?}-{index}")))
            .relative()
            // A shrinking tab: the wrapper is a flex row too (the chip inside shrinks with it)
            // and keeps the chip's minimum, or its content width would stop the shrinking.
            .when_some(shrink_to, |el, min| el.flex().min_w(px(min)))
            .when(dragging, |el| el.opacity(opacity::DRAG_SOURCE))
            .on_drag(item, move |item, offset, _, cx| {
                let start = Reorder {
                    list: item.list,
                    from: item.index,
                    target: item.index,
                    after: false,
                };
                let _ = view.update(cx, |shell, cx| {
                    shell.reorder = Some(start);
                    shell.tab_drag = true;
                    cx.notify();
                });
                let (style, title) = (style.clone(), item.title.clone());
                cx.new(|_| DragChip {
                    style,
                    accent,
                    title,
                    offset,
                })
            })
            .on_drag_move(cx.listener(
                move |shell, event: &DragMoveEvent<DraggedItem>, window, cx| {
                    let (position, bounds) = (event.event.position, event.bounds);
                    let dragged = event.drag(cx);
                    if dragged.list != list || !bounds.contains(&position) {
                        return;
                    }
                    let from = dragged.index;
                    cx.set_active_drag_cursor_style(CursorStyle::ClosedHand, window);
                    let center = bounds.center();
                    let after = if horizontal {
                        position.x > center.x
                    } else {
                        position.y > center.y
                    };
                    let (target, after) = match list {
                        ReorderList::Tabs(project, pinned) => {
                            (shell.tabs.get(&project)).map_or((index, after), |tabs| {
                                tabs.settle(pinned, from, index, after, |tab| {
                                    !shell.is_detached_tab(project, tab.id)
                                })
                            })
                        }
                        _ => (index, after),
                    };
                    let next = Reorder {
                        list,
                        from,
                        target,
                        after,
                    };
                    if shell.reorder != Some(next) {
                        shell.reorder = Some(next);
                        cx.notify();
                    }
                },
            ))
            .child(element)
            .children(line.map(|after| {
                let bar = div().absolute().rounded_full().bg(rgb(accent));
                let width = px(theme::DROP_LINE_WIDTH);
                match (horizontal, after) {
                    (true, false) => bar.top_0().bottom_0().w(width).left(outside),
                    (true, true) => bar.top_0().bottom_0().w(width).right(outside),
                    (false, false) => bar.left_0().right_0().h(width).top(outside),
                    (false, true) => bar.left_0().right_0().h(width).bottom(outside),
                }
            }))
            .into_any_element()
    }

    /// A reorder drag was released over its list (the sidebar or the tab area): the item moves
    /// to the gap the line showed.
    pub(crate) fn drop_reordered(
        &mut self,
        item: &DraggedItem,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let reorder = self.reorder;
        self.end_tab_drag(cx);
        cx.notify();
        let Some(reorder) =
            reorder.filter(|reorder| reorder.list == item.list && reorder.from == item.index)
        else {
            return;
        };
        if let ReorderList::Tabs(..) = item.list {
            if let Some(params) = self.tab_drop(reorder) {
                self.arrange_tabs(params, "Cannot move the tab", window, cx);
                self.sync_panes(window, cx);
            }
            return;
        }
        let Some(to) = reorder.to() else {
            return;
        };
        match item.list {
            ReorderList::Rows(project_id, group) => {
                self.drop_row(project_id, group, item.index, to, window, cx);
            }
            ReorderList::Tabs(..) => {}
            ReorderList::Detached(key) => {
                self.detached.move_within(key, item.index, to);
                self.windows_dirty = true;
            }
            ReorderList::Workspaces { pinned, open } => {
                let section = self.side_list.section(pinned, open);
                self.drop_workspace(pinned, &section, item.index, to, window, cx);
            }
        }
    }

    /// What the tab strip drag `reorder` changes where it is.
    fn tab_drop(&self, reorder: Reorder) -> Option<TabArrangeParams> {
        let ReorderList::Tabs(project_id, pinned) = reorder.list else {
            return None;
        };
        (self.tabs.get(&project_id)?).drop_item(pinned, reorder.from, reorder.target, reorder.after)
    }

    /// Whether a release here moves anything (the drop line shows).
    fn reorder_moves(&self, reorder: Reorder) -> bool {
        match reorder.list {
            ReorderList::Tabs(..) => self.tab_drop(reorder).is_some(),
            _ => reorder.to().is_some(),
        }
    }

    /// `tab.arrange`, shown at once.
    pub(crate) fn arrange_tabs(
        &mut self,
        params: TabArrangeParams,
        failure: &'static str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let edits = (params.tabs.iter())
            .map(|place| Edit::TabPlace(place.tab_id, place.position, place.group.clone()))
            .collect();
        self.send_edit(edits, Request::TabArrange(params), failure, window, cx);
    }

    /// Ctrl+Shift+PgUp / PgDn (`by` -1 / 1): the active tab one place along its pin group,
    /// through the same functions a drag drop calls.
    pub(crate) fn move_active_tab(
        &mut self,
        by: isize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(project_id) = self.workspace_in(window) else {
            return;
        };
        // Past the tabs the strip does not show (those in a detached window).
        let detached = &self.detached;
        let params = (self.tabs.get(&project_id)).and_then(|tabs| {
            tabs.move_active(by, |tab_id| {
                detached.is_detached(&DockTab::Terminal {
                    project: project_id,
                    tab_id,
                })
            })
        });
        if let Some(params) = params {
            self.arrange_tabs(params, "Cannot move the tab", window, cx);
        }
    }

    /// The `from`-th workspace of `section` (some of the pinned or unpinned ones) goes to place
    /// `to` among them: the pinned or unpinned group gets positions `1..=n`, shown at once and
    /// saved with `project.update`.
    fn drop_workspace(
        &mut self,
        pinned: bool,
        section: &[Ulid],
        from: usize,
        to: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let order = self.sidebar.workspace_order(pinned);
        for (project_id, position) in sidebar::reordered_within(&order, section, from, to) {
            // Positions are 1..=n: exact as integers.
            #[allow(clippy::cast_possible_truncation)]
            let position = position as i64;
            let moved = (self.sidebar.projects().iter())
                .any(|p| p.id == project_id && p.position != position);
            if moved {
                let params = workspace_menu::set_position(project_id, position);
                self.update_project(params, "Cannot move the workspace", window, cx);
            }
        }
    }

    /// Workspace: Move up / down (`by` -1 / 1): the active workspace one place along its pinned
    /// or unpinned group, the same reorder as the drag (past the neighbour the full sidebar
    /// draws, when it shows).
    pub(crate) fn move_workspace(
        &mut self,
        project_id: Ulid,
        by: isize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(pinned) = (self.sidebar.projects().iter())
            .find(|p| p.id == project_id)
            .map(|p| p.pinned)
        else {
            return;
        };
        let drawn = (self.sidebar_layout.full() && !self.sidebar.filtering())
            .then(|| [true, false].map(|open| self.side_list.section(pinned, open)))
            .and_then(|parts| parts.into_iter().find(|part| part.contains(&project_id)));
        let section = drawn.unwrap_or_else(|| self.sidebar.workspace_order(pinned));
        let Some(from) = section.iter().position(|id| *id == project_id) else {
            return;
        };
        if let Some(to) = sidebar::step_index(section.len(), from, by) {
            self.drop_workspace(pinned, &section, from, to, window, cx);
        }
    }
}

/// What follows the pointer during a reorder drag: the item's title on a raised chip, starting
/// just left of the pointer wherever the item was grabbed.
pub(crate) struct DragChip {
    pub(crate) style: PopupStyle,
    pub(crate) accent: u32,
    pub(crate) title: SharedString,
    /// Where the pointer grabbed the item, from its top-left corner.
    pub(crate) offset: Point<Pixels>,
}

impl Render for DragChip {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = &self.style;
        div()
            .pl(px((f32::from(self.offset.x) - space::L).max(0.0)))
            .child(
                div()
                    .max_w(theme::rems_px(theme::TITLE_CHIP_MAX_WIDTH))
                    .px(px(space::S))
                    .py(px(space::XS))
                    .rounded(px(radius::MEDIUM))
                    .border(px(theme::BORDER_WIDTH))
                    .border_color(rgb(self.accent))
                    .bg(gpui::rgba(theme.fill))
                    .shadow_md()
                    .font_family(theme.ui_font_family.clone())
                    .text_size(font_size::BODY)
                    .font_weight(FontWeight(weight::MEDIUM))
                    .text_color(rgb(theme.text))
                    .truncate()
                    .child(self.title.clone()),
            )
    }
}
