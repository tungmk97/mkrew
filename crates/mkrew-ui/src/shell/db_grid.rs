//! The grid of the Database pane: Browse pages, and (Task 13) Execute results.

use std::ops::Range;

use crate::*;
use mkrew_protocol::{Cell as DbCell, DbSort};
use mkrew_ui::db_execute;
use mkrew_ui::db_grid::{self, CellView};
use mkrew_ui::db_view::{CellAt, Focus as DbFocus, Load, Pending};

/// Which rows a grid draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum GridKind {
    /// The open table's page (`DbPane.page`).
    Browse,
    /// The last statement with rows of the Execute result (`DbPane.result`), read-only.
    Result,
}

/// A column as the grid draws it.
#[derive(Clone)]
pub(crate) struct GridColumn {
    pub(crate) name: String,
    /// The header's tooltip: name and declared type.
    pub(crate) tip: String,
    /// Part of a foreign key: the name is italic.
    pub(crate) foreign: bool,
    /// Right-aligned in the mono font.
    pub(crate) number: bool,
}

/// What fills the grid under its header.
pub(crate) enum GridBody {
    Rows(usize),
    Note { text: String, error: bool },
}

/// Everything the grid needs besides the window and the theme.
pub(crate) struct GridSpec {
    pub(crate) id: Ulid,
    pub(crate) kind: GridKind,
    pub(crate) columns: Vec<GridColumn>,
    /// Characters per column (`DbPane::column_widths`).
    pub(crate) widths: Vec<usize>,
    pub(crate) body: GridBody,
    /// The data row number before the first row (the page offset).
    pub(crate) first_row: u64,
}

/// One cell as the row painter needs it.
struct GridCellView<'a> {
    cell: &'a DbCell,
    pending: Option<&'a Pending>,
    selected: bool,
}

impl Shell {
    /// Header, (Browse) filter row and rows in one box that scrolls sideways, with the
    /// vertical scroll bar over the rows' right edge and the sideways one in a strip below.
    pub(crate) fn render_db_grid(
        &self,
        spec: GridSpec,
        window: &Window,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let Some(ui) = self.dbs.get(&spec.id) else {
            return div().into_any_element();
        };
        let browse = spec.kind == GridKind::Browse;
        let (scroll, drag, side, side_drag) = match spec.kind {
            GridKind::Browse => (
                &ui.grid_scroll,
                &ui.grid_drag,
                &ui.grid_side,
                &ui.grid_side_drag,
            ),
            GridKind::Result => (
                &ui.result_scroll,
                &ui.result_drag,
                &ui.result_side,
                &ui.result_side_drag,
            ),
        };
        // The cells are drawn in the mono font at the body size: measure exactly that.
        let text_system = window.text_system();
        let body_size = font_size::BODY.to_pixels(window.rem_size());
        let cell_width = text_system
            .advance(
                text_system.resolve_font(&mkrew_ui::terminal::view::terminal_font(theme)),
                body_size,
                'm',
            )
            // Whole pixels: a glyph is drawn on the pixel grid, a fraction short cuts the last one.
            .map_or(f32::from(body_size) * 0.6, |advance| {
                f32::from(advance.width).ceil()
            });
        // The cell's right border takes one pixel of its width.
        let widths: Vec<f32> = (spec.widths.iter())
            .map(|chars| db_grid::column_px(*chars, cell_width) + theme::BORDER_WIDTH)
            .collect();
        let total = widths.iter().sum::<f32>() + theme::DB_GUTTER_WIDTH;
        let header = self.db_grid_header(&spec, &widths, theme, cx);
        let filters = browse.then(|| self.db_grid_filters(&spec, &widths, window, theme, cx));
        let body = match spec.body {
            GridBody::Note { text, error } => div()
                .flex_1()
                .min_h_0()
                .flex()
                .items_center()
                .justify_center()
                .px(px(space::L))
                .text_size(font_size::BODY)
                .text_color(rgb(if error {
                    theme.danger_text
                } else {
                    theme.text_muted
                }))
                .child(text)
                .into_any_element(),
            GridBody::Rows(count) => {
                let (id, kind, first_row) = (spec.id, spec.kind, spec.first_row);
                let columns = spec.columns.clone();
                let widths = widths.clone();
                let mut rows = uniform_list(
                    "db-grid-rows",
                    count,
                    cx.processor(move |shell, range: Range<usize>, _, cx| {
                        let theme = cx.theme();
                        range
                            .map(|index| {
                                shell.db_grid_row(
                                    id, kind, index, first_row, &columns, &widths, theme, cx,
                                )
                            })
                            .collect()
                    }),
                )
                .track_scroll(scroll)
                .flex_1()
                .min_h_0();
                // Else Shift+wheel, which scrolls the box around it sideways, also moves the rows.
                rows.style().restrict_scroll_to_axis = Some(true);
                rows.into_any_element()
            }
        };
        // Header and filter row are as high as a data row: the bar starts under them.
        let above = theme::DB_ROW_HEIGHT * if browse { 2.0 } else { 1.0 };
        let content = div()
            .flex()
            .flex_col()
            .h_full()
            .min_w_full()
            .w(px(total))
            .child(header)
            .children(filters)
            .child(body);
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .id("db-grid-sideways")
                    .flex_1()
                    .min_h_0()
                    .overflow_x_scroll()
                    // Else gpui turns the plain wheel into a sideways scroll.
                    .restrict_scroll_to_axis()
                    .track_scroll(side)
                    .child(content),
            )
            .child(
                div()
                    .flex_none()
                    .relative()
                    .h(px(theme::SCROLLBAR_WIDTH))
                    .child(scrollbar::bar_x(side.clone(), Rc::clone(side_drag), theme)),
            )
            .child(
                scrollbar::bar(
                    scrollbar::Source::Handle(scroll.0.borrow().base_handle.clone()),
                    Rc::clone(drag),
                    theme,
                )
                .top(theme::rems_px(above))
                .bottom(px(theme::SCROLLBAR_WIDTH)),
            )
            .into_any_element()
    }

    /// Column names (foreign keys in italic) with the sort mark; a click cycles the sort.
    fn db_grid_header(
        &self,
        spec: &GridSpec,
        widths: &[f32],
        theme: &Theme,
        cx: &Context<'_, Self>,
    ) -> gpui::Div {
        let sort = (self.dbs.get(&spec.id))
            .filter(|_| spec.kind == GridKind::Browse)
            .and_then(|ui| ui.model.sort.clone());
        let (id, sortable) = (spec.id, spec.kind == GridKind::Browse);
        div()
            .flex()
            .flex_none()
            .h(theme::rems_px(theme::DB_ROW_HEIGHT))
            .w_full()
            .bg(rgb(theme.well))
            .border_b(px(theme::BORDER_WIDTH))
            .border_color(rgb(theme.divider))
            .child(div().flex_none().w(px(theme::DB_GUTTER_WIDTH)))
            .children(
                spec.columns
                    .iter()
                    .zip(widths)
                    .enumerate()
                    .map(|(col, (column, width))| {
                        let mark = sort
                            .as_ref()
                            .filter(|(name, _)| *name == column.name)
                            .map(|(_, dir)| *dir);
                        let name = column.name.clone();
                        let tip = if sortable {
                            format!("{} (click to sort)", column.tip)
                        } else {
                            column.tip.clone()
                        };
                        div()
                            .id(("db-head", col))
                            .flex_none()
                            .w(px(*width))
                            .h_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap(px(space::XS))
                            .px(px(theme::DB_CELL_PAD))
                            .border_r(px(theme::BORDER_WIDTH))
                            .border_color(rgb(theme.divider))
                            .text_size(font_size::BODY)
                            .font_weight(FontWeight(weight::MEDIUM))
                            .text_color(rgb(if mark.is_some() {
                                theme.text
                            } else {
                                theme.text_dim
                            }))
                            .when(column.foreign, |el| el.italic())
                            // A number column's name sits over its right-aligned values.
                            .when(column.number, |el| el.flex_row_reverse())
                            .pressable(Look::Row, sortable, theme)
                            .tooltip(tooltip(theme, &tip, ""))
                            .child(div().min_w_0().truncate().child(column.name.clone()))
                            .children(mark.map(|dir| {
                                let glyph = match dir {
                                    DbSort::Asc => Icon::ArrowUp,
                                    DbSort::Desc => Icon::ArrowDown,
                                };
                                icon_svg(glyph, theme::ICON_SIZE_SMALL, theme.accent)
                            }))
                            .on_press(
                                sortable,
                                cx.listener(move |shell, _, window, cx| {
                                    shell.db_sort_column(id, name.clone(), window, cx);
                                }),
                            )
                    }),
            )
    }

    /// One filter field per column (`DbPane.filters`).
    fn db_grid_filters(
        &self,
        spec: &GridSpec,
        widths: &[f32],
        window: &Window,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let id = spec.id;
        let Some(ui) = self.dbs.get(&id) else {
            return div();
        };
        let empty = Input::default();
        let pane_focused = ui.focus.is_focused(window);
        div()
            .flex()
            .flex_none()
            .h(theme::rems_px(theme::DB_ROW_HEIGHT))
            .w_full()
            .border_b(px(theme::BORDER_WIDTH))
            .border_color(rgb(theme.divider))
            .child(div().flex_none().w(px(theme::DB_GUTTER_WIDTH)))
            .children(widths.iter().enumerate().map(|(col, width)| {
                let input = ui.model.filters.get(col).unwrap_or(&empty);
                let focused = pane_focused && ui.model.focus == DbFocus::Filter(col);
                let filtering = !input.as_str().trim().is_empty();
                let field = caret_field(
                    "db-filter",
                    input,
                    "Filter",
                    focused,
                    theme,
                    cx,
                    move |shell, caret| {
                        if let Some(input) = shell
                            .dbs
                            .get_mut(&id)
                            .and_then(|ui| ui.model.filters.get_mut(col))
                        {
                            input.click(caret.at, caret.extend, caret.clicks);
                        }
                    },
                )
                .flex_1()
                .min_w_0()
                .min_h(px(0.0))
                .h(theme::rems_px(theme::DB_ROW_HEIGHT - space::S))
                .py_0()
                .rounded(px(radius::SMALL))
                .text_size(font_size::META)
                .overflow_hidden()
                .whitespace_nowrap()
                .relative()
                // A column that narrows the rows stands out in a wide table.
                .when(filtering && !focused, |el| {
                    el.border_color(rgb(theme.selected_ring))
                })
                .when(focused, |el| {
                    el.child(self.typing(&ui.focus, Self::db_key_down, cx))
                })
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.db_focus_field(id, DbFocus::Filter(col), window, cx);
                }));
                // Each field has the same static id: the cell's own id keeps them apart.
                div()
                    .id(("db-filter-cell", col))
                    .flex_none()
                    .w(px(*width))
                    .h_full()
                    .flex()
                    .items_center()
                    .px(px(space::XS))
                    .border_r(px(theme::BORDER_WIDTH))
                    .border_color(rgb(theme.divider))
                    .child(field)
            }))
    }

    /// The cell `at` of the grid `kind`, as the painter reads it.
    fn db_grid_cell(&self, id: Ulid, kind: GridKind, at: CellAt) -> Option<GridCellView<'_>> {
        let ui = self.dbs.get(&id)?;
        match kind {
            GridKind::Browse => {
                let (cell, pending) = ui.model.shown(at)?;
                Some(GridCellView {
                    cell,
                    pending,
                    selected: ui.model.selected == Some(at),
                })
            }
            GridKind::Result => {
                let Load::Ready(reply) = &ui.model.result else {
                    return None;
                };
                let cell = db_execute::shown_rows(reply)?
                    .rows
                    .get(at.row)?
                    .get(at.col)?;
                Some(GridCellView {
                    cell,
                    pending: None,
                    selected: ui.result_selected == Some(at),
                })
            }
        }
    }

    /// One data row: the number gutter, then a cell per column.
    #[allow(clippy::too_many_arguments)] // The row's place in the grid, its columns and the theme.
    fn db_grid_row(
        &self,
        id: Ulid,
        kind: GridKind,
        index: usize,
        first_row: u64,
        columns: &[GridColumn],
        widths: &[f32],
        theme: &Theme,
        cx: &Context<'_, Self>,
    ) -> gpui::AnyElement {
        let picked = self.dbs.get(&id).is_some_and(|ui| {
            let selected = match kind {
                GridKind::Browse => ui.model.selected,
                GridKind::Result => ui.result_selected,
            };
            selected.is_some_and(|at| at.row == index)
        });
        let gutter = div()
            .flex_none()
            .w(px(theme::DB_GUTTER_WIDTH))
            .h_full()
            .flex()
            .items_center()
            .justify_end()
            .pr(px(theme::DB_CELL_PAD))
            .bg(rgb(theme.well))
            .border_b(px(theme::BORDER_WIDTH))
            .border_color(rgb(theme.divider))
            .font_family(theme.terminal_font_family.clone())
            .text_size(font_size::META)
            .text_color(rgb(if picked {
                theme.text
            } else {
                theme.text_subtle
            }))
            .child((first_row + index as u64 + 1).to_string());
        let cells = columns
            .iter()
            .zip(widths)
            .enumerate()
            .map(|(col, (column, width))| {
                let at = CellAt { row: index, col };
                match self.db_grid_cell(id, kind, at) {
                    Some(cell) => self.db_cell(id, kind, at, column, *width, cell, theme, cx),
                    None => div().flex_none().w(px(*width)).into_any_element(),
                }
            });
        div()
            .flex()
            .flex_none()
            .w_full()
            .h(theme::rems_px(theme::DB_ROW_HEIGHT))
            // The row of the selected cell, so a wide row can be followed sideways.
            .when(picked, |el| el.bg(gpui::rgba(theme.layer[0])))
            .child(gutter)
            .children(cells)
            .into_any_element()
    }

    /// One cell: numbers right-aligned in mono, NULL muted italic, blobs `<blob N KB>`, long
    /// text with a trailing `…`; the selection ring; the pending tint with `✎`; the conflict tint.
    #[allow(clippy::too_many_arguments)] // The cell's place, its column, its value and the theme.
    fn db_cell(
        &self,
        id: Ulid,
        kind: GridKind,
        at: CellAt,
        column: &GridColumn,
        width: f32,
        cell: GridCellView<'_>,
        theme: &Theme,
        cx: &Context<'_, Self>,
    ) -> gpui::AnyElement {
        if let Some(editor) = self.db_cell_editor(id, kind, at, width, theme, cx) {
            return editor;
        }
        let view = db_grid::cell_view(cell.cell);
        let right = column.number || matches!(view, CellView::Number(_));
        let conflict = cell
            .pending
            .is_some_and(|pending| pending.conflict.is_some());
        let content = match view {
            CellView::Null => div()
                .italic()
                .text_color(rgb(theme.text_muted))
                .child("NULL")
                .into_any_element(),
            CellView::Number(text) => div()
                .min_w_0()
                .truncate()
                .text_color(rgb(theme.text))
                .child(text)
                .into_any_element(),
            CellView::Text(text) | CellView::Long(text) => div()
                .min_w_0()
                .truncate()
                .text_color(rgb(theme.text))
                .child(text)
                .into_any_element(),
            CellView::Blob(label) => div()
                .text_color(rgb(theme.text_muted))
                .child(label)
                .into_any_element(),
        };
        // A conflict explains itself; any other cell that cannot be edited says why. While the
        // cell menu is open no tooltip covers its rows.
        let tip: Option<String> = (kind == GridKind::Browse && self.db_cell_menu.is_none())
            .then(
                || match cell.pending.and_then(|pending| pending.conflict.as_ref()) {
                    Some(current) => Some(db_grid::conflict_tip(current)),
                    None => self.db_cell_reason(id, at).map(str::to_owned),
                },
            )
            .flatten();
        div()
            .id(("db-cell", (at.row << 12) | at.col))
            .relative()
            .flex_none()
            .w(px(width))
            .h_full()
            .flex()
            .items_center()
            .gap(px(space::XS))
            .px(px(theme::DB_CELL_PAD))
            .overflow_hidden()
            .whitespace_nowrap()
            // Every cell is mono, like the terminal and Tern's grid (`column_px` measures it).
            .font_family(theme.terminal_font_family.clone())
            .text_size(font_size::BODY)
            .border_b(px(theme::BORDER_WIDTH))
            .border_r(px(theme::BORDER_WIDTH))
            .border_color(rgb(theme.divider))
            .when(right, |el| el.justify_end())
            .when(cell.pending.is_some(), |el| el.bg(rgb(theme.accent_bg)))
            .when(conflict, |el| el.bg(rgb(theme.danger_bg)))
            .when(cell.pending.is_some(), |el| {
                el.child(icon_svg(
                    Icon::Pencil,
                    theme::TAB_ICON_SIZE,
                    if conflict {
                        theme.danger_text
                    } else {
                        theme.accent
                    },
                ))
            })
            .child(content)
            .when(cell.selected, |el| {
                el.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                        .border(px(theme::BORDER_WIDTH))
                        .border_color(rgb(theme.accent)),
                )
            })
            .when_some(tip, |el, text| el.tooltip(tooltip(theme, &text, "")))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |shell, event: &MouseDownEvent, window, cx| {
                    shell.select_db_cell(id, kind, at, window, cx);
                    if event.click_count >= 2 {
                        match kind {
                            GridKind::Browse => shell.start_db_edit(id, at, window, cx),
                            GridKind::Result => shell.toast_info(db_execute::RESULT_READ_ONLY, cx),
                        }
                    }
                }),
            )
            .when(kind == GridKind::Browse, |el| {
                el.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |shell, event: &MouseDownEvent, window, cx| {
                        shell.open_db_cell_menu(id, at, event.position, window, cx);
                    }),
                )
            })
            .into_any_element()
    }
}

impl Shell {
    /// The cell as a field while it is being edited (Enter stages, Esc cancels). It keeps the
    /// cell's font, size and text position, so the text does not move when editing starts.
    fn db_cell_editor(
        &self,
        id: Ulid,
        kind: GridKind,
        at: CellAt,
        width: f32,
        theme: &Theme,
        cx: &Context<'_, Self>,
    ) -> Option<gpui::AnyElement> {
        if kind != GridKind::Browse {
            return None;
        }
        let ui = self.dbs.get(&id)?;
        let (editing, input) = ui.model.editing.as_ref()?;
        if *editing != at {
            return None;
        }
        let field = caret_field(
            "db-cell-edit",
            input,
            "",
            true,
            theme,
            cx,
            move |shell, caret| {
                let input = (shell.dbs.get_mut(&id)).and_then(|ui| ui.model.editing.as_mut());
                if let Some((_, input)) = input {
                    input.click(caret.at, caret.extend, caret.clicks);
                }
            },
        )
        .flex_1()
        .min_w_0()
        .h_full()
        .min_h(px(0.0))
        .py_0()
        // The field's own border takes one pixel: the text stays where the cell drew it.
        .px(px(theme::DB_CELL_PAD - theme::BORDER_WIDTH))
        .rounded(px(0.0))
        .font_family(theme.terminal_font_family.clone())
        .text_size(font_size::BODY)
        .overflow_hidden()
        .whitespace_nowrap()
        .relative()
        .flex()
        .items_center()
        .child(self.typing(&ui.focus, Self::db_key_down, cx));
        Some(
            div()
                .id(("db-cell", (at.row << 12) | at.col))
                .flex_none()
                .w(px(width))
                .h_full()
                .flex()
                .child(field)
                .into_any_element(),
        )
    }
}
