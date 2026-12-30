//! The plain text editor inside a pane (a SQL tab, a tool's input and output): drawing, keys and
//! clicks. The pane says which text it is through an [`EditorSlot`] and keeps its own rules (what
//! to save, when to run).

use std::ops::Range;

use crate::*;
use gpui::ClipboardItem;
use mkrew_ui::db_view::Focus as DbFocus;
use mkrew_ui::editor::Editor;
use mkrew_ui::tools_view::Field as ToolField;

/// Which text; the payload is the pane id.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum EditorSlot {
    /// The shown SQL tab of a Database pane.
    Sql(Ulid),
    ToolInput(Ulid),
    /// Read only.
    ToolOutput(Ulid),
}

/// What the window keeps of one editor.
pub(crate) struct EditorView {
    pub(crate) scroll: UniformListScrollHandle,
    drag: scrollbar::Drag,
    /// Left edge of the text on screen, for clicks.
    text_left: Rc<Cell<Pixels>>,
    /// Highlighted lines. Those of an older text are used only for lines that still read the same.
    pub(crate) code: Option<Code>,
}

impl EditorView {
    pub(crate) fn new() -> EditorView {
        EditorView {
            scroll: UniformListScrollHandle::new(),
            drag: scrollbar::Drag::default(),
            text_left: Rc::new(Cell::new(px(0.0))),
            code: None,
        }
    }
}

struct Plain<'a> {
    editor: &'a Editor,
    view: &'a EditorView,
    focus: &'a FocusHandle,
    /// The pane's keys go to this editor (while `focus` has the keyboard).
    typing: bool,
}

impl EditorSlot {
    fn names(self) -> (&'static str, &'static str) {
        match self {
            EditorSlot::Sql(_) => ("db-sql", "db-sql-editor"),
            EditorSlot::ToolInput(_) => ("tool-input", "tool-input-editor"),
            EditorSlot::ToolOutput(_) => ("tool-output", "tool-output-editor"),
        }
    }
}

impl Shell {
    fn plain_editor(&self, slot: EditorSlot) -> Option<Plain<'_>> {
        Some(match slot {
            EditorSlot::Sql(id) => {
                let ui = self.dbs.get(&id)?;
                Plain {
                    editor: &ui.model.tabs.get(ui.model.current)?.editor,
                    view: &ui.sql,
                    focus: &ui.focus,
                    typing: ui.model.focus == DbFocus::Sql,
                }
            }
            EditorSlot::ToolInput(id) => {
                let ui = self.tools.get(&id)?;
                Plain {
                    editor: ui.model.input()?,
                    view: &ui.input,
                    focus: &ui.focus,
                    typing: ui.model.field == ToolField::Input,
                }
            }
            EditorSlot::ToolOutput(id) => {
                let ui = self.tools.get(&id)?;
                Plain {
                    editor: ui.model.output()?.text.as_ref()?,
                    view: &ui.output,
                    focus: &ui.focus,
                    typing: ui.model.field == ToolField::Output,
                }
            }
        })
    }

    fn plain_editor_mut(&mut self, slot: EditorSlot) -> Option<(&mut Editor, &EditorView)> {
        Some(match slot {
            EditorSlot::Sql(id) => {
                let ui = self.dbs.get_mut(&id)?;
                let current = ui.model.current;
                (&mut ui.model.tabs.get_mut(current)?.editor, &ui.sql)
            }
            EditorSlot::ToolInput(id) => {
                let ui = self.tools.get_mut(&id)?;
                (ui.model.input_mut()?, &ui.input)
            }
            EditorSlot::ToolOutput(id) => {
                let ui = self.tools.get_mut(&id)?;
                (ui.model.output_mut()?.text.as_mut()?, &ui.output)
            }
        })
    }

    /// The pane's keys go to this editor from now on.
    fn focus_plain_editor(
        &mut self,
        slot: EditorSlot,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match slot {
            EditorSlot::Sql(id) => self.db_focus_field(id, DbFocus::Sql, window, cx),
            EditorSlot::ToolInput(id) => self.focus_tool_field(id, ToolField::Input, window, cx),
            EditorSlot::ToolOutput(id) => self.focus_tool_field(id, ToolField::Output, window, cx),
        }
    }

    /// `Editor` rows through `preview::code_row` with a vertical scroll bar.
    pub(crate) fn render_plain_editor(
        &self,
        slot: EditorSlot,
        on_key: ime::OnKey<Self>,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let Some(plain) = self.plain_editor(slot) else {
            return div().into_any_element();
        };
        let (list_name, frame_name) = slot.names();
        let focused = plain.typing && plain.focus.is_focused(window);
        let cell_width = mkrew_ui::terminal::view::cell_size(window, theme).0;
        let total = plain.editor.lines().len();
        // Widest row in screen cells, kept by the editor per text change.
        let longest = Some(plain.editor.longest_line());
        let list = uniform_list(
            list_name,
            total,
            cx.processor(move |shell, range: Range<usize>, window, cx| {
                let Some(plain) = shell.plain_editor(slot) else {
                    return Vec::new();
                };
                let theme = cx.theme();
                let focused = plain.typing && plain.focus.is_focused(window);
                let code = plain.view.code.as_ref();
                let (cursor, selection) = (plain.editor.cursor(), plain.editor.selection());
                let (from, shown) = {
                    let handle = &plain.view.scroll.0.borrow().base_handle;
                    let cells = |width: Pixels| (width / cell_width).ceil().max(0.0) as usize;
                    (cells(-handle.offset().x), cells(handle.bounds().size.width))
                };
                range
                    .filter_map(|index| {
                        let line = plain.editor.lines().get(index)?;
                        let (part, text) = if line.len() > editor::LONG_LINE {
                            // Before the first frame the width is not known.
                            let (skip, text) = editor::part_on_screen(line, from, shown.max(200));
                            let all = editor::display_col(line, line.len());
                            (Some((skip, all)), text.into())
                        } else {
                            (None, editor::display_line(line))
                        };
                        // Spans of an older text could point past the line: only when it matches.
                        let fresh = code.is_some_and(|code| {
                            code.lines.get(index).is_some_and(|old| *old == *text)
                        });
                        let spans = code
                            .filter(|_| fresh)
                            .and_then(|code| code.spans.get(index))
                            .map(Vec::as_slice)
                            .unwrap_or(&[]);
                        let marks = preview::RowMarks {
                            caret: (focused && cursor.line == index)
                                .then(|| editor::display_col(line, cursor.col)),
                            selected: (selection.as_ref()).and_then(|selection| {
                                editor::selected_cells(line, index, selection)
                            }),
                            part,
                            ..preview::RowMarks::default()
                        };
                        let row = preview::code_row(
                            index,
                            total,
                            text.into_owned(),
                            spans,
                            &marks,
                            cell_width,
                            &plain.view.text_left,
                            theme,
                        );
                        Some(
                            row.on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |shell, event: &MouseDownEvent, window, cx| {
                                    shell.click_plain_editor(
                                        slot,
                                        index,
                                        event.position.x,
                                        event.modifiers.shift,
                                        window,
                                        cx,
                                    );
                                }),
                            )
                            .on_mouse_move(cx.listener(
                                move |shell, event: &MouseMoveEvent, window, cx| {
                                    let dragging = event.pressed_button == Some(MouseButton::Left)
                                        && shell.plain_editor(slot).is_some_and(|plain| {
                                            plain.typing && plain.focus.is_focused(window)
                                        });
                                    if dragging {
                                        shell.click_plain_editor(
                                            slot,
                                            index,
                                            event.position.x,
                                            true,
                                            window,
                                            cx,
                                        );
                                    }
                                },
                            ))
                            .into_any_element(),
                        )
                    })
                    .collect()
            }),
        )
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .with_width_from_item(longest)
        .track_scroll(&plain.view.scroll)
        .flex_1()
        .min_h_0()
        .px(px(space::L))
        .pb(px(space::S))
        .font_family(theme.terminal_font_family.clone())
        .text_size(px(theme.terminal_font_size));
        div()
            .id(frame_name)
            .relative()
            .flex_1()
            .min_h(px(theme::DB_EDITOR_MIN_HEIGHT))
            .flex()
            .flex_col()
            .bg(rgb(theme.code_bg))
            // Below the last line too: a click there gives the editor the keyboard.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |shell, _, window, cx| {
                    shell.focus_plain_editor(slot, window, cx);
                }),
            )
            .when(focused, |el| el.child(self.typing(plain.focus, on_key, cx)))
            .child(list)
            .child(scrollbar::bar(
                scrollbar::Source::Handle(plain.view.scroll.0.borrow().base_handle.clone()),
                Rc::clone(&plain.view.drag),
                theme,
            ))
            .into_any_element()
    }

    /// The Files editor's keys (`editor::edit_key`) on the text of `slot`. `None`: not a key of
    /// the editor, it goes on to the keymap. `Some(true)`: the text changed.
    pub(crate) fn plain_editor_key(
        &mut self,
        slot: EditorSlot,
        event: &KeyDownEvent,
        cx: &mut Context<'_, Self>,
    ) -> Option<bool> {
        let key = editor::edit_key(&event.keystroke)?;
        cx.stop_propagation();
        let reads = matches!(
            key,
            EditKey::Move { .. } | EditKey::SelectAll | EditKey::Copy
        );
        if matches!(slot, EditorSlot::ToolOutput(_)) && !reads {
            return Some(false);
        }
        let page = self.plain_page_lines(slot, cx);
        // An empty clipboard pastes nothing (no empty undo step).
        let pasted = (key == EditKey::Paste)
            .then(|| cx.read_from_clipboard().and_then(|item| item.text()))
            .flatten()
            .filter(|text| !text.is_empty());
        let (editor, view) = self.plain_editor_mut(slot)?;
        let version = editor.version();
        let copied = match key {
            EditKey::Copy => editor.selected_text(),
            EditKey::Cut => editor.cut(),
            EditKey::Paste => {
                if let Some(text) = pasted {
                    editor.insert(&text);
                }
                None
            }
            key => {
                editor.key(key, page);
                None
            }
        };
        let edited = editor.version() != version;
        (view.scroll).scroll_to_item(editor.cursor().line, ScrollStrategy::Nearest);
        if let Some(text) = copied {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
        cx.notify();
        Some(edited)
    }

    /// Lines the editor shows at once (PageUp / PageDown).
    fn plain_page_lines(&self, slot: EditorSlot, cx: &App) -> usize {
        let theme = cx.theme();
        let row = px(theme.terminal_font_size * theme.code_line_height);
        let shown =
            (self.plain_editor(slot)).and_then(|plain| plain.view.scroll.0.borrow().last_item_size);
        shown
            .map_or(1, |size| (size.item.height / row).floor() as usize)
            .max(1)
    }

    /// A click (or a drag, `extend`) at window x `x` on line `line`.
    fn click_plain_editor(
        &mut self,
        slot: EditorSlot,
        line: usize,
        x: Pixels,
        extend: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let cell_width = mkrew_ui::terminal::view::cell_size(window, cx.theme()).0;
        self.focus_plain_editor(slot, window, cx);
        let Some((editor, view)) = self.plain_editor_mut(slot) else {
            return;
        };
        let cells = ((x - view.text_left.get()) / cell_width).round().max(0.0) as usize;
        let col = (editor.lines().get(line)).map(|text| editor::byte_for_display_col(text, cells));
        if let Some(col) = col {
            editor.set_cursor(Pos { line, col }, extend);
        }
        cx.notify();
    }
}
