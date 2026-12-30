//! Drawing of a Tools pane (SPEC §20T): the list, and one tool with its input and result.

use super::plain_editor::EditorSlot;
use super::tools::ToolsUi;
use super::widgets::DialogControl;
use crate::*;
use mkrew_ui::tools_view::{Field as ToolField, Output, Tool, ToolsPane};

fn muted(text: impl Into<SharedString>, theme: &Theme) -> gpui::Div {
    div()
        .text_size(font_size::META)
        .text_color(rgb(theme.text_subtle))
        .child(text.into())
}

/// The row above the input or the output: its name, then its buttons.
fn section_head(name: &str, theme: &Theme) -> gpui::Div {
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(space::XS))
        .h(theme::rems_px(theme::CONTROL_HEIGHT + 2.0 * space::XS))
        .px(px(space::L))
        .child(overline(name, theme).flex_1())
}

impl Shell {
    pub(crate) fn render_tools_pane(
        &self,
        id: Ulid,
        width: f32,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let Some(ui) = self.tools.get(&id) else {
            return message(theme, None, "Opening the tools…".into(), None)
                .size_full()
                .into_any_element();
        };
        // The fields share the pane's focus: what the input method was composing in one must not
        // be erased from the other.
        let field = (ui.model.tool(), ui.model.field);
        if ui.typed_in.replace(field) != field {
            self.ime_marked.forget();
        }
        let page = match ui.model.tool() {
            None => self.tools_list(id, ui, theme, window, cx),
            Some(tool) => self.tool_page(id, ui, tool, width, theme, window, cx),
        };
        div()
            .id(SharedString::from(format!("tools-{id}")))
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .font_family(theme.ui_font_family.clone())
            .text_size(font_size::BODY)
            .text_color(rgb(theme.text))
            .bg(rgb(theme.surface))
            .track_focus(&ui.focus)
            .on_key_down(cx.listener(move |shell, event: &KeyDownEvent, window, cx| {
                shell.tools_key_down(id, event, window, cx);
            }))
            // A press moves the caret, leaves the field or changes its text: what was being
            // composed is done.
            .capture_any_mouse_down(cx.listener(|shell, _, _, _| shell.ime_marked.forget()))
            .child(page)
            .into_any_element()
    }

    /// The search field and the tools by group; a search lists the best match first instead.
    fn tools_list(
        &self,
        id: Ulid,
        ui: &ToolsUi,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let model = &ui.model;
        let focused = ui.focus.is_focused(window);
        let field = caret_field_bare(
            "tools-search",
            &model.search,
            "Search tools",
            focused,
            theme,
            cx,
            move |shell, caret| {
                if let Some(ui) = shell.tools.get_mut(&id) {
                    ui.model.search.click(caret.at, caret.extend, caret.clicks);
                }
            },
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |shell, _, window, cx| {
                shell.focus_tool_field(id, ToolField::Search, window, cx);
            }),
        )
        .when(focused, |el| {
            el.child(self.typing(&ui.focus, Self::tools_field_key, cx))
        });
        let rows = model.rows();
        let picked = model.picked();
        let searching = !model.search.as_str().trim().is_empty();
        let mut list = div()
            .id("tools-list")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&ui.list_scroll)
            .flex()
            .flex_col()
            .px(px(space::S))
            .pb(px(space::L));
        let mut group = None;
        for (index, tool) in rows.iter().copied().enumerate() {
            if !searching && group != Some(tool.group()) {
                group = Some(tool.group());
                list = list.child(
                    div()
                        .px(px(space::M))
                        .pt(px(space::M))
                        .pb(px(space::XS))
                        .child(overline(tool.group(), theme)),
                );
            }
            list = list.child(
                list_row(("tools-row", index), picked == Some(tool), theme)
                    .flex_none()
                    .child(icon_svg(tool.icon(), theme::ICON_SIZE, theme.text_muted))
                    .child(div().flex_none().child(tool.name()))
                    .child(
                        muted(tool.about(), theme)
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis(),
                    )
                    .on_press(
                        true,
                        cx.listener(move |shell, _, window, cx| {
                            shell.set_tool(id, Some(tool), window, cx);
                        }),
                    ),
            );
        }
        let body = if rows.is_empty() {
            message(theme, None, "No tool matches.".into(), None)
                .flex_1()
                .child(
                    button("tools-clear-search", "Clear search", theme, false)
                        .focus_stop(theme)
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            if let Some(ui) = shell.tools.get_mut(&id) {
                                ui.model.search.clear();
                                ui.model.searched();
                            }
                            shell.focus_tool_field(id, ToolField::Search, window, cx);
                        })),
                )
                .into_any_element()
        } else {
            list.into_any_element()
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(space::S))
                    .px(px(space::L))
                    .py(px(space::S))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(search_box(field, None, focused, theme)),
                    )
                    .child(self.tools_close(id, theme, cx)),
            )
            .child(body)
    }

    fn tools_close(
        &self,
        id: Ulid,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        icon_button("tools-close", Icon::X, theme)
            .focus_stop(theme)
            .tooltip(tooltip(
                theme,
                "Close pane",
                self.keymap.label(Command::ClosePane),
            ))
            .on_click(
                cx.listener(move |shell, _, window, cx| shell.close_tools_pane(id, window, cx)),
            )
    }

    #[allow(clippy::too_many_arguments)]
    fn tool_page(
        &self,
        id: Ulid,
        ui: &ToolsUi,
        tool: Tool,
        width: f32,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let narrow = width < theme::TOOLS_NARROW_WIDTH;
        let options = ui.model.options;
        let controls = options.controls(tool).into_iter().map(|control| {
            control.choices.into_iter().enumerate().fold(
                segmented(theme),
                |track, (index, (name, next))| {
                    track.child(
                        segment((control.id, index), next == options, theme)
                            .focus_stop(theme)
                            .child(name)
                            .on_click(cx.listener(move |shell, event, window, cx| {
                                shell.after_tool_click(id, event, window, cx);
                                shell.change_tool(id, |model| model.choose(next), window, cx);
                            })),
                    )
                },
            )
        });
        let header = div()
            .flex_none()
            .flex()
            .items_start()
            .gap(px(space::S))
            .px(px(space::L))
            .py(px(space::S))
            .border_b(px(theme::BORDER_WIDTH))
            .border_color(rgb(theme.divider))
            .child(
                icon_button("tools-back", Icon::ArrowLeft, theme)
                    .focus_stop(theme)
                    .tooltip(tooltip(theme, "All tools", "Esc"))
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.set_tool(id, None, window, cx)
                    })),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(space::S))
                    .child(
                        div()
                            .flex_none()
                            .h(theme::rems_px(theme::CONTROL_HEIGHT))
                            .flex()
                            .items_center()
                            .gap(px(space::S))
                            .mr(px(space::S))
                            .font_weight(FontWeight(weight::MEDIUM))
                            .child(icon_svg(tool.icon(), theme::ICON_SIZE, theme.text_muted))
                            .child(tool.name()),
                    )
                    .children(controls),
            )
            .child(self.tools_close(id, theme, cx));
        // Generate has no text to show: its numbers stay above the values.
        let columns = !narrow && tool.takes_text();
        let part = || div().flex().flex_col().min_w_0().min_h_0();
        let input = if tool.takes_text() {
            self.tool_input(id, ui, tool, part().flex_1(), theme, window, cx)
        } else {
            self.generate_form(id, ui, part().flex_none(), theme, window, cx)
        };
        let output = self
            .tool_output(id, ui, tool, part().flex_1(), theme, window, cx)
            .map(|el| {
                let el = el.border_color(rgb(theme.divider));
                if columns {
                    el.border_l(px(theme::BORDER_WIDTH))
                } else {
                    el.border_t(px(theme::BORDER_WIDTH))
                }
            });
        div().size_full().flex().flex_col().child(header).child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .when(!columns, |el| el.flex_col())
                .child(input)
                .child(output),
        )
    }

    /// Why there is no result, under what the user typed.
    fn tool_problem(
        &self,
        id: Ulid,
        ui: &ToolsUi,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Option<gpui::Div> {
        let text = if ui.refused {
            "The input can hold 5 MiB. Nothing was pasted.".to_owned()
        } else {
            let error = ui.model.error()?;
            match error.at {
                Some((line, column)) => {
                    format!("Line {line}, column {column}: {}", error.message)
                }
                None => error.message.clone(),
            }
        };
        let placed = !ui.refused && ui.model.error().is_some_and(|error| error.at.is_some());
        Some(div().flex_none().px(px(space::L)).py(px(space::S)).child(
            error_note(text, theme).items_center().when(placed, |el| {
                el.child(
                    quiet_button("tools-go-to-error", "Go to", theme)
                        .focus_stop(theme)
                        .tooltip(tooltip(theme, "Put the caret on the error", ""))
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            shell.go_to_tool_error(id, window, cx);
                        })),
                )
            }),
        ))
    }

    #[allow(clippy::too_many_arguments)]
    fn tool_input(
        &self,
        id: Ulid,
        ui: &ToolsUi,
        tool: Tool,
        part: gpui::Div,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let act = |name: &'static str, label: &'static str, change: fn(&mut ToolsPane)| {
            quiet_button(name, label, theme)
                .focus_stop(theme)
                .on_click(cx.listener(move |shell, event, window, cx| {
                    shell.after_tool_click(id, event, window, cx);
                    shell.change_tool(id, change, window, cx);
                }))
        };
        let head = section_head("Input", theme)
            .when(tool == Tool::Time, |el| {
                el.child(act("tools-now", "Now", |model| {
                    model.set_input(&status::now_ms().to_string());
                }))
            })
            .when(ui.model.can_swap(), |el| {
                el.child(act("tools-swap", "Swap", ToolsPane::swap))
            })
            .child(act("tools-clear", "Clear", ToolsPane::clear));
        let compare = (tool == Tool::Hash).then(|| {
            let result = match ui.model.compared() {
                None => None,
                Some(Some(row)) => (ui.model.output())
                    .and_then(|output| output.rows.get(row))
                    .map(|row| {
                        (
                            Icon::Check,
                            theme.success_text,
                            format!("Same as {}", row.label),
                        )
                    }),
                Some(None) => Some((Icon::X, theme.danger_text, "No hash is the same".to_owned())),
            };
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(space::XS))
                .px(px(space::L))
                .py(px(space::S))
                .child(self.tool_field(
                    (id, ui),
                    ("tools-compare", ToolField::Compare),
                    &ui.model.compare,
                    "Compare with an expected hash",
                    theme,
                    window,
                    cx,
                ))
                .children(result.map(|(glyph, color, text)| {
                    icon_text(glyph, div().text_size(font_size::META).child(text), color)
                        .text_color(rgb(color))
                }))
        });
        part.child(head)
            .child(self.render_plain_editor(
                EditorSlot::ToolInput(id),
                Self::tools_field_key,
                theme,
                window,
                cx,
            ))
            .children(self.tool_problem(id, ui, theme, cx))
            .children(compare)
    }

    /// A one-line field of the pane.
    #[allow(clippy::too_many_arguments)]
    fn tool_field(
        &self,
        (id, ui): (Ulid, &ToolsUi),
        (name, field): (&'static str, ToolField),
        input: &Input,
        placeholder: &'static str,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let focused = ui.model.field == field && ui.focus.is_focused(window);
        caret_field(
            name,
            input,
            placeholder,
            focused,
            theme,
            cx,
            move |shell, caret| {
                if let Some(ui) = shell.tools.get_mut(&id) {
                    ui.model.field = field;
                    if let Some(input) = ui.model.line_field() {
                        input.click(caret.at, caret.extend, caret.clicks);
                    }
                }
            },
        )
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |shell, _, window, cx| shell.focus_tool_field(id, field, window, cx)),
        )
        .when(focused, |el| {
            el.child(self.typing(&ui.focus, Self::tools_field_key, cx))
        })
    }

    /// Count, Length for a secret, and Generate.
    fn generate_form(
        &self,
        id: Ulid,
        ui: &ToolsUi,
        part: gpui::Div,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let fields = ui.model.fields();
        let numbers = [
            ("Count", "tools-count", ToolField::Count, &ui.model.count),
            (
                "Length",
                "tools-length",
                ToolField::Length,
                &ui.model.length,
            ),
        ];
        let numbers = numbers
            .into_iter()
            .filter(|(_, _, field, _)| fields.contains(field))
            .map(|(label, name, field, input)| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S))
                    .child(div().text_color(rgb(theme.text_muted)).child(label))
                    .child(
                        self.tool_field((id, ui), (name, field), input, "", theme, window, cx)
                            .w(px(theme::TOOLS_NUMBER_WIDTH)),
                    )
            })
            .collect::<Vec<_>>();
        part.child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(space::L))
                .px(px(space::L))
                .py(px(space::M))
                .children(numbers)
                .child(
                    secondary_button("tools-generate", "Generate", theme)
                        .focusable_bordered(theme)
                        .tooltip(tooltip(
                            theme,
                            "Make new values",
                            mkrew_ui::os_text!("Ctrl+Enter", "⌘↵"),
                        ))
                        .on_click(cx.listener(move |shell, event, window, cx| {
                            shell.after_tool_click(id, event, window, cx);
                            shell.change_tool(id, ToolsPane::changed, window, cx);
                        })),
                ),
        )
        .children(self.tool_problem(id, ui, theme, cx))
    }

    #[allow(clippy::too_many_arguments)]
    fn tool_output(
        &self,
        id: Ulid,
        ui: &ToolsUi,
        tool: Tool,
        part: gpui::Div,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let output = ui.model.output();
        // Only a failed run marks the result as an old one: while the user types the next one is
        // a moment away, and fading it at each key would flicker.
        let old = output.is_some() && ui.model.error().is_some();
        let label = if ui.copied == Some(None) {
            "Copied"
        } else {
            "Copy"
        };
        let copy = if output.is_some() && !old {
            button("tools-copy", label, theme, true)
                .focus_stop_filled(theme)
                .tooltip(tooltip(
                    theme,
                    "Copy the result",
                    self.keymap.label(Command::ToolsCopy),
                ))
                .on_click(cx.listener(move |shell, event, window, cx| {
                    shell.after_tool_click(id, event, window, cx);
                    shell.copy_tool(id, None, cx);
                }))
        } else {
            disabled_button("tools-copy", label, theme, true)
        };
        let head = section_head("Output", theme)
            .when(old, |el| el.child(muted("From the earlier input", theme)))
            .child(copy);
        let unverified = (tool == Tool::Jwt).then(|| {
            muted("Signature not verified.", theme)
                .flex_none()
                .px(px(space::L))
                .pb(px(space::S))
        });
        let body = match output {
            None => message(theme, None, tool.hint().into(), None)
                .flex_1()
                .into_any_element(),
            Some(output) => div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .when(old, |el| el.opacity(opacity::DISABLED))
                .children(output.note.clone().map(|note| {
                    muted(note, theme)
                        .flex_none()
                        .px(px(space::L))
                        .pb(px(space::S))
                }))
                .when(!output.rows.is_empty(), |el| {
                    el.child(self.tool_rows(id, ui, output, theme, cx))
                })
                .when(output.text.is_some(), |el| {
                    el.child(self.render_plain_editor(
                        EditorSlot::ToolOutput(id),
                        Self::tools_field_key,
                        theme,
                        window,
                        cx,
                    ))
                })
                .into_any_element(),
        };
        part.child(head).children(unverified).child(body)
    }

    fn tool_rows(
        &self,
        id: Ulid,
        ui: &ToolsUi,
        output: &Output,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let same = ui.model.compared().flatten();
        let rows = output.rows.iter().enumerate().map(|(index, row)| {
            let copied = ui.copied == Some(Some(index));
            let glyph = if copied { Icon::Check } else { Icon::Copy };
            div()
                .flex()
                .items_start()
                .gap(px(space::S))
                .px(px(space::S))
                .py(px(space::XS))
                .rounded(px(radius::MEDIUM))
                .when(same == Some(index), |el| el.bg(gpui::rgba(theme.layer[0])))
                .child(
                    div()
                        .flex_none()
                        .w(px(theme::TOOLS_LABEL_WIDTH))
                        .text_color(rgb(theme.text_muted))
                        .child(row.label.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .font_family(theme.terminal_font_family.clone())
                                .child(row.value.clone()),
                        )
                        .children(row.note.clone().map(|note| muted(note, theme))),
                )
                .child(
                    small_icon_button(("tools-copy-row", index), glyph, theme)
                        .focus_stop(theme)
                        .tooltip(tooltip(theme, &format!("Copy {}", row.label), ""))
                        .on_click(cx.listener(move |shell, event, window, cx| {
                            shell.after_tool_click(id, event, window, cx);
                            shell.copy_tool(id, Some(index), cx);
                        })),
                )
        });
        div()
            .id("tools-rows")
            // Next to a text the rows take their own height; alone they scroll.
            .when(output.text.is_none(), |el| el.flex_1().min_h_0())
            .when(output.text.is_some(), |el| el.flex_none())
            .overflow_y_scroll()
            .track_scroll(&ui.rows_scroll)
            .flex()
            .flex_col()
            .gap(px(space::XS))
            .px(px(space::S))
            .pb(px(space::S))
            .children(rows)
    }
}
