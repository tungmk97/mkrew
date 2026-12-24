//! The Keywords dialog of a workspace (ADR 0132): its drawing, its keys and the glossary calls,
//! and the header buttons that open it. [`mkrew_ui::meeting_keywords`] is its state.

use std::cell::Cell;
use std::rc::Rc;

use gpui::PromptLevel;
use mkrew_protocol::{
    GLOSSARY_CHARS_MAX, Glossary, GlossaryRef, GlossarySaveParams, MeetingSetParams,
};
use mkrew_ui::db_view;
use mkrew_ui::meeting_keywords::{Focus, KeywordsDialog};

use super::meeting::MeetingUi;
use crate::*;

/// The open dialog, in `Shell.keywords`.
pub(crate) struct Keywords {
    pub(crate) dialog: KeywordsDialog,
    /// The window it was asked from: the keyboard goes back there.
    from: HostId,
    /// The Meeting pane it was asked from, and the text picked there.
    pane: Option<Ulid>,
    picked: Option<String>,
    /// Tells this dialog's answers from an earlier one's.
    serial: u64,
    /// The rows and the one to type in: only those on screen are built.
    list: gpui::ListState,
    drag: scrollbar::Drag,
    /// The field the dialog was last drawn with: all fields share one focus handle.
    typed_in: Cell<Focus>,
}

impl Keywords {
    /// Tells the list how many rows there are now; rows come and go at the end as far as
    /// their heights go, and those on screen are measured every frame.
    fn count_rows(&self) {
        let (have, count) = (self.list.item_count(), self.dialog.rows.len() + 1);
        if count > have {
            self.list.splice(have..have, count - have);
        } else if count < have {
            self.list.splice(count..have, 0);
        }
    }

    /// Scrolls the row of `row` into sight.
    fn reveal(&self, row: usize) {
        self.count_rows();
        self.list.scroll_to_reveal_item(row);
    }
}

/// `Save and apply now` is on offer while this workspace's meeting is live.
fn live_here(shell: &Shell, project: Ulid) -> bool {
    (shell.live.live()).is_some_and(|live| live.meeting.project_id == project)
}

impl Shell {
    /// Opens the dialog for workspace `project`; `picked` (from the transcript of `pane`)
    /// becomes a row once the keywords are read.
    pub(crate) fn open_meeting_keywords(
        &mut self,
        project: Ulid,
        pane: Option<Ulid>,
        picked: Option<String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let from = self.host_of(window);
        // Dialogs are drawn by the primary Space window only.
        if from != self.primary_host() {
            return self.in_window(self.primary_host(), cx, move |shell, window, cx| {
                window.activate_window();
                shell.show_keywords(project, from, pane, picked, window, cx);
            });
        }
        self.show_keywords(project, from, pane, picked, window, cx);
    }

    fn show_keywords(
        &mut self,
        project: Ulid,
        from: HostId,
        pane: Option<Ulid>,
        picked: Option<String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.modal_open() || self.connected_or_toast(cx).is_none() {
            return;
        }
        self.close_menus();
        self.dialog_serial += 1;
        self.keywords = Some(Box::new(Keywords {
            dialog: KeywordsDialog::new(project),
            from,
            pane,
            picked,
            serial: self.dialog_serial,
            list: gpui::ListState::new(
                1,
                gpui::ListAlignment::Top,
                px(theme::MEETING_LIST_OVERDRAW),
            ),
            drag: scrollbar::Drag::default(),
            typed_in: Cell::default(),
        }));
        self.ime_marked.forget();
        window.focus(&self.dialog_focus, cx);
        self.load_keywords(window, cx);
        cx.notify();
    }

    fn load_keywords(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let Some(open) = &mut self.keywords else {
            return;
        };
        open.dialog.busy = true;
        open.dialog.error = None;
        let (serial, project_id) = (open.serial, open.dialog.project);
        let call = connection.request(Request::GlossaryGet(GlossaryRef { project_id }));
        cx.spawn_in(window, async move |this, cx| {
            let read = db_view::reply_of::<Glossary>(call.await).map_err(|failure| failure.message);
            let _ = Shell::answer(&this, cx, |shell, _, cx| {
                if let Ok(glossary) = &read {
                    shell.set_keyword_count(project_id, glossary, cx);
                }
                let open = shell.keywords.as_mut().filter(|k| k.serial == serial);
                if let Some(open) = open {
                    open.dialog.loaded(read);
                    if open.dialog.is_loaded()
                        && let Some(picked) = open.picked.take()
                    {
                        open.dialog.offer(&picked);
                    }
                    open.count_rows();
                    if let Some(row) = open.dialog.focus.row() {
                        // The end of the list, which fills the view upwards: rows not yet
                        // drawn have no height to reveal by.
                        open.list.scroll_to(gpui::ListOffset {
                            item_ix: row,
                            offset_in_item: px(0.),
                        });
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The number beside `Keywords` in the headers of this workspace's panes.
    pub(crate) fn read_keyword_count(&mut self, project_id: Ulid, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let call = connection.request(Request::GlossaryGet(GlossaryRef { project_id }));
        cx.spawn(async move |this, cx| {
            if let Ok(glossary) = db_view::reply_of::<Glossary>(call.await) {
                let _ = this.update(cx, |shell, cx| {
                    shell.set_keyword_count(project_id, &glossary, cx);
                });
            }
        })
        .detach();
    }

    fn set_keyword_count(
        &mut self,
        project: Ulid,
        glossary: &Glossary,
        cx: &mut Context<'_, Self>,
    ) {
        let count = glossary.terms.len();
        if self.keyword_counts.insert(project, count) != Some(count) {
            self.notify_meeting_panes(cx);
        }
    }

    /// Esc, ✕ and Cancel: unsaved keywords are asked about first.
    fn close_keywords(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(open) = &self.keywords else {
            return;
        };
        // The save is out: its answer closes the dialog, or says why not.
        if open.dialog.busy && open.dialog.is_loaded() {
            return;
        }
        if open.dialog.is_dirty() {
            self.ask_discard_keywords(None, window, cx);
        } else {
            self.drop_keywords(window, cx);
        }
    }

    /// Asks before the changes go; `then` runs after they did (a quit, an update).
    pub(crate) fn ask_discard_keywords(
        &mut self,
        then: Option<AfterSave>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // A question is open (Alt+F4 reaches here): answer it first.
        if window.has_active_prompt() {
            return;
        }
        let answer = window.prompt(
            PromptLevel::Critical,
            "Discard the changes to the keywords?",
            None,
            &["Discard", "Cancel"],
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let discard = answer.await.ok() == Some(0);
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                if !discard {
                    window.focus(&shell.dialog_focus, cx);
                    // A quit or an update that waited is off.
                    shell.meeting_outbox.stayed();
                    return;
                }
                shell.drop_keywords(window, cx);
                if let Some(then) = then {
                    then(shell, window, cx);
                }
            });
        })
        .detach();
    }

    /// Takes the dialog away; the keyboard returns to where it was asked from.
    fn drop_keywords(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(open) = self.keywords.take() else {
            return;
        };
        self.ime_marked.forget();
        if open.from == self.host_of(window) {
            self.focus_pane(window, cx);
        } else {
            self.in_window(open.from, cx, |shell, window, cx| {
                window.activate_window();
                shell.focus_pane(window, cx);
            });
        }
        cx.notify();
    }

    /// The daemon connection was replaced: unsaved keywords stay, everything else goes.
    pub(crate) fn reset_keywords(&mut self) {
        self.keyword_counts.clear();
        match &mut self.keywords {
            Some(open) if open.dialog.is_dirty() => {
                open.dialog.busy = false;
                open.dialog.error =
                    Some("The connection was lost. Your changes are still here.".into());
            }
            _ => self.keywords = None,
        }
    }

    /// `glossary.save`; with `apply` the live meeting takes the new keywords at once.
    pub(crate) fn save_meeting_keywords(
        &mut self,
        apply: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        let Some(open) = &mut self.keywords else {
            return;
        };
        if open.dialog.busy {
            return;
        }
        if open.dialog.problem().is_some() {
            if let Some(row) = open.dialog.flagged() {
                open.reveal(row);
            }
            cx.notify();
            return;
        }
        open.dialog.busy = true;
        open.dialog.error = None;
        let (serial, pane, project_id) = (open.serial, open.pane, open.dialog.project);
        let call = connection.request(Request::GlossarySave(GlossarySaveParams {
            project_id,
            glossary: open.dialog.glossary(),
        }));
        cx.spawn_in(window, async move |this, cx| {
            let saved = db_view::reply_of::<Glossary>(call.await).map_err(|f| f.message);
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                let shown = shell.keywords.as_ref().is_some_and(|k| k.serial == serial);
                match saved {
                    Ok(glossary) => {
                        shell.set_keyword_count(project_id, &glossary, cx);
                        if shown {
                            // The picked words are a keyword now.
                            if let Some(open) = pane
                                .and_then(|pane| shell.meetings.get_mut(&pane))
                                .and_then(|ui| ui.open.as_mut())
                            {
                                open.selecting = None;
                            }
                            shell.drop_keywords(window, cx);
                        }
                        if apply && live_here(shell, project_id) {
                            shell.apply_keywords(cx);
                        }
                    }
                    Err(error) => match shell.keywords.as_mut().filter(|_| shown) {
                        Some(open) => {
                            open.dialog.busy = false;
                            open.dialog.error = Some(error);
                            if let Some(row) = open.dialog.flagged() {
                                open.reveal(row);
                            }
                            cx.notify();
                        }
                        None => {
                            shell.toast_error(format!("Cannot save the keywords: {error}"), cx);
                        }
                    },
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Says that the meeting took them: the transcript shows nothing of it.
    fn apply_keywords(&mut self, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        let call = connection.call::<()>(Request::MeetingSet(MeetingSetParams {
            apply_keywords: true,
            ..Default::default()
        }));
        cx.spawn(async move |this, cx| {
            let applied = call.await;
            let _ = this.update(cx, |shell, cx| match applied {
                Ok(()) => shell.toast_info("The meeting uses the new keywords now.", cx),
                Err(error) => shell.toast_error(
                    format!("Saved, but the meeting did not take the keywords: {error:#}"),
                    cx,
                ),
            });
        })
        .detach();
    }

    /// Keys of the dialog: Tab walks the fields and then the buttons, Enter starts the next
    /// keyword, Ctrl+Enter saves, Esc closes; the rest edits the field with the caret.
    pub(crate) fn keywords_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let forward = !event.keystroke.modifiers.shift;
        let edge = (self.keywords.as_ref())
            .is_none_or(|k| !k.dialog.is_loaded() || k.dialog.at_edge(forward));
        if self.dialog_nav(event, edge, window, cx, |shell, forward| {
            if let Some(open) = &mut shell.keywords {
                open.dialog.enter(forward);
            }
        }) {
            return;
        }
        cx.stop_propagation();
        let Some(key) = task_dialog::dialog_key(&event.keystroke) else {
            return;
        };
        match key {
            DialogKey::Cancel => return self.close_keywords(window, cx),
            DialogKey::Save => {
                let apply =
                    (self.keywords.as_ref()).is_some_and(|k| live_here(self, k.dialog.project));
                return self.save_meeting_keywords(apply, window, cx);
            }
            _ => {}
        }
        // A control has the keyboard: the fields take nothing.
        if self.dialog_control_focused(window) {
            return;
        }
        let Some(open) = &mut self.keywords else {
            return;
        };
        let dialog = &mut open.dialog;
        // What is typed while the save is out would be lost with the dialog.
        if dialog.busy || !dialog.is_loaded() {
            return;
        }
        let edits = !matches!(
            key,
            DialogKey::SwitchField
                | DialogKey::Enter
                | DialogKey::Move { .. }
                | DialogKey::SelectAll
                | DialogKey::Copy
        );
        match key {
            DialogKey::SwitchField => dialog.step(forward),
            DialogKey::Paste => {
                let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
                    return;
                };
                let text = text.replace('\r', "");
                if dialog.focus == Focus::Description {
                    dialog.key(&DialogKey::Insert(text), false);
                } else if !dialog.paste(&text) {
                    dialog.key(&DialogKey::Insert(text.trim().replace('\n', " ")), false);
                }
                // The field may hold other text now than the one composed in.
                self.ime_marked.forget();
            }
            key => {
                copy_selection(&key, dialog.input(dialog.focus), cx);
                let rows = dialog.rows.len();
                dialog.key(&key, event.is_held);
                if dialog.rows.len() < rows {
                    self.ime_marked.forget();
                }
            }
        }
        if edits {
            dialog.error = None;
        }
        if let Some(row) = open.dialog.focus.row() {
            open.reveal(row);
        }
        cx.notify();
    }

    /// `Keywords (N)` of a header of a pane of workspace `project`; `compact`, in a narrow
    /// pane, an icon that says it on hover.
    pub(crate) fn keywords_button(
        &self,
        pane: Ulid,
        project: Ulid,
        compact: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let count = self.keyword_counts.get(&project).copied().unwrap_or(0);
        let label: SharedString = if count == 0 {
            "Keywords".into()
        } else {
            format!("Keywords ({count})").into()
        };
        let button = if compact {
            icon_button("meeting-keywords", Icon::Captions, theme)
                .focus_stop(theme)
                .tooltip(tooltip(theme, &label, ""))
        } else {
            secondary_button("meeting-keywords", label, theme)
                .flex_none()
                .whitespace_nowrap()
                .focusable_bordered(theme)
                .tooltip(tooltip(theme, "Words this project uses", ""))
        };
        button.on_press(
            true,
            cx.listener(move |shell, _, window, cx| {
                shell.open_meeting_keywords(project, Some(pane), None, window, cx);
            }),
        )
    }

    /// `Add keyword`, while words are picked in the English column of the transcript.
    pub(crate) fn add_keyword_button(
        &self,
        pane: Ulid,
        ui: &MeetingUi,
        compact: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Option<gpui::Stateful<gpui::Div>> {
        let (_, vietnamese, input) = ui.open.as_ref()?.selecting.as_ref()?;
        let picked = input.selected_text().map(str::trim).unwrap_or_default();
        if *vietnamese || picked.is_empty() {
            return None;
        }
        let (project, picked) = (ui.project, picked.to_owned());
        let button = if compact {
            icon_button("meeting-add-keyword", Icon::Plus, theme)
                .focus_stop(theme)
                .tooltip(tooltip(theme, "Add keyword", ""))
        } else {
            let label = icon_text(Icon::Plus, "Add keyword", theme.text);
            secondary_button("meeting-add-keyword", label, theme)
                .flex_none()
                .whitespace_nowrap()
                .focusable_bordered(theme)
        };
        Some(button.on_press(
            true,
            cx.listener(move |shell, _, window, cx| {
                let picked = Some(picked.clone());
                shell.open_meeting_keywords(project, Some(pane), picked, window, cx);
            }),
        ))
    }

    pub(crate) fn render_keywords_dialog(
        &self,
        open: &Keywords,
        window: &Window,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let dialog = &open.dialog;
        if open.typed_in.replace(dialog.focus) != dialog.focus {
            self.ime_marked.forget();
        }
        let typing = self.dialog_focus.is_focused(window) && !dialog.busy;
        let mut body = dialog_body().gap(px(space::M));
        if !dialog.is_loaded() {
            body = body.child(match &dialog.error {
                Some(error) => div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(space::S))
                    .child(error_note(
                        format!("Cannot load the keywords: {error}"),
                        theme,
                    ))
                    .child(
                        secondary_button("keywords-retry", "Try again", theme)
                            .focusable_bordered(theme)
                            .on_press(
                                true,
                                cx.listener(|shell, _, window, cx| {
                                    window.focus(&shell.dialog_focus, cx);
                                    shell.load_keywords(window, cx);
                                }),
                            ),
                    ),
                None => meta_line(theme, "Loading…".into()),
            });
        } else {
            body = body
                .child(self.keywords_description(dialog, typing, theme, cx))
                .child(self.keywords_table(open, typing, theme, cx))
                .child(keywords_count(dialog, theme));
        }
        let height = (window.viewport_size().height - px(space::XXL * 2.0)).clamp(
            px(0.0),
            theme::rems_px(theme::KEYWORDS_DIALOG_HEIGHT).to_pixels(window.rem_size()),
        );
        let project = (self.sidebar.projects().iter())
            .find(|p| p.id == dialog.project)
            .map(|p| p.name.clone());
        let panel = dialog_frame(
            floating_panel("keywords-dialog", theme)
                .w(px(theme::KEYWORDS_DIALOG_WIDTH))
                // Fixed: rows come and go without the dialog moving under the typing.
                .h(height)
                .dialog_root(
                    &self.dialog_focus,
                    true,
                    cx.listener(Self::dialog_guard),
                    cx.listener(Self::keywords_key_down),
                )
                .capture_any_mouse_down(cx.listener(|shell, _, _, _| shell.ime_marked.forget()))
                .relative()
                .child(self.typing(&self.dialog_focus, Self::keywords_key_down, cx)),
            DialogHead {
                icon: Icon::Captions,
                tone: DialogTone::Normal,
                title: "Keywords".into(),
                sub: project.map(Into::into),
                wrap: false,
            },
            Some(
                dialog_close("keywords-close", theme)
                    .on_click(cx.listener(|shell, _, window, cx| shell.close_keywords(window, cx))),
            ),
            Some(body),
            Some(self.keywords_foot(dialog, theme, cx)),
            theme,
        );
        Self::modal_shade("keywords-shade", panel, cx)
    }

    fn keywords_description(
        &self,
        dialog: &KeywordsDialog,
        typing: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(space::XS))
            .child(
                div()
                    .text_size(font_size::META)
                    .font_weight(FontWeight(weight::MEDIUM))
                    .text_color(rgb(theme.text_dim))
                    .child("About the project"),
            )
            .child(caret_field(
                "keywords-description",
                dialog.description.input(),
                "What is this project about?",
                typing && dialog.focus == Focus::Description,
                theme,
                cx,
                |shell, caret| {
                    if let Some(open) = &mut shell.keywords {
                        let dialog = &mut open.dialog;
                        dialog.click(Focus::Description, caret.at, caret.extend, caret.clicks);
                    }
                },
            ))
    }

    /// The column names over the rows, and the rows, which scroll.
    fn keywords_table(
        &self,
        open: &Keywords,
        typing: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        open.count_rows();
        let dialog = &open.dialog;
        let flagged = dialog.flagged();
        let said = flagged.and_then(|_| dialog.error.clone().or_else(|| dialog.problem()));
        let heads = keyword_cells(
            div().px(px(space::S)).child("English"),
            div().px(px(space::S)).child("Vietnamese"),
            div(),
        )
        .flex_none()
        .px(px(space::XS))
        .pb(px(space::XS))
        .border_b(px(theme::BORDER_WIDTH))
        .border_color(rgb(theme.divider))
        .text_size(font_size::OVERLINE)
        .font_weight(FontWeight(weight::SEMIBOLD))
        .text_color(rgb(theme.text_subtle));
        let shell = cx.entity().downgrade();
        let row_theme = theme.clone();
        let rows = gpui::list(open.list.clone(), move |row, _, cx| {
            let wrong = (flagged == Some(row)).then(|| said.clone()).flatten();
            shell
                .update(cx, |shell, cx| {
                    shell.keyword_row(row, wrong, typing, &row_theme, cx)
                })
                .unwrap_or_else(|_| div().into_any_element())
        })
        .size_full();
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            // Room for the focus halo of the first and last field.
            .mx(px(-space::XS))
            .child(heads)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .py(px(space::XS))
                    .border_b(px(theme::BORDER_WIDTH))
                    .border_color(rgb(theme.divider))
                    .child(rows)
                    .child(scrollbar::bar(
                        scrollbar::Source::List(open.list.clone()),
                        Rc::clone(&open.drag),
                        theme,
                    )),
            )
    }

    /// Row `row` of the open dialog; the one after the last is the place to type the next.
    fn keyword_row(
        &self,
        row: usize,
        wrong: Option<String>,
        typing: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let Some(open) = &self.keywords else {
            return div().into_any_element();
        };
        let dialog = &open.dialog;
        let next = row == dialog.rows.len();
        let cell = |focus: Focus, placeholder: &'static str, cx: &mut Context<'_, Self>| {
            let input = dialog.input(focus);
            let focused = typing && dialog.focus == focus;
            let (text, layout) = caret_text(
                input.as_str(),
                input.cursor(),
                input.selection(),
                placeholder,
                focused,
                theme,
            );
            let id = match focus {
                Focus::Target(_) => ("keyword-target", row),
                _ => ("keyword-source", row),
            };
            // Every problem of a row is one of its English term.
            let border = if wrong.is_some() && matches!(focus, Focus::Source(_)) {
                rgb(theme.danger_text)
            } else if focused {
                rgb(theme.accent)
            } else if next {
                // The place to type the next one is seen as a field.
                gpui::rgba(theme.layer[2])
            } else {
                gpui::transparent_black().into()
            };
            let field = div()
                .id(id)
                .relative()
                .min_h(theme::rems_px(theme::INPUT_HEIGHT))
                .flex()
                .flex_col()
                .justify_center()
                .px(px(space::S))
                .py(px(space::XS))
                .rounded(px(radius::MEDIUM))
                .border(px(theme::BORDER_WIDTH))
                .border_color(border)
                .bg(gpui::rgba(theme.layer[0]))
                .when(focused, |el| {
                    el.child(focus_ring(theme.accent, radius::MEDIUM))
                })
                .cursor(CursorStyle::IBeam)
                .child(text);
            caret_mouse(field, &cx.entity(), layout, move |shell, caret| {
                if let Some(open) = &mut shell.keywords {
                    open.dialog
                        .click(focus, caret.at, caret.extend, caret.clicks);
                }
            })
        };
        let group = SharedString::from(format!("keyword-row-{row}"));
        let remove = (!next).then(|| {
            row_action(
                SharedString::from(format!("keyword-remove-{row}")),
                icon_svg(Icon::X, theme::ICON_SIZE_SMALL, theme.text_muted),
                theme,
            )
            .when(!(typing && dialog.focus.row() == Some(row)), |el| {
                el.invisible()
                    .group_hover(group.clone(), |style| style.visible())
            })
            .tooltip(tooltip(theme, "Remove this keyword", ""))
            .on_press(
                true,
                cx.listener(move |shell, _, window, cx| {
                    if let Some(open) = &mut shell.keywords
                        && !open.dialog.busy
                    {
                        open.dialog.remove(row);
                        open.dialog.error = None;
                        window.focus(&shell.dialog_focus, cx);
                        cx.notify();
                    }
                }),
            )
        });
        let (source, target) = if next {
            ("Add a keyword", "Keep the English word")
        } else {
            ("English term", "Keep the English word")
        };
        let hint = dialog.rows.is_empty().then(|| {
            div()
                .px(px(space::S))
                .pt(px(space::M))
                .text_size(font_size::META)
                .text_color(rgb(theme.text_subtle))
                .child("Names, products and terms of this project, so that they are heard and translated right.")
        });
        div()
            .group(group)
            .w_full()
            .px(px(space::XS))
            .pb(px(space::XS))
            .text_size(font_size::BODY)
            .text_color(rgb(theme.text))
            .child(keyword_cells(
                cell(Focus::Source(row), source, cx),
                cell(Focus::Target(row), target, cx),
                // Beside the first line of a term that wraps.
                div()
                    .h(theme::rems_px(theme::INPUT_HEIGHT))
                    .flex()
                    .items_center()
                    .justify_center()
                    .children(remove),
            ))
            .children(wrong.map(|why| {
                div()
                    .px(px(space::S))
                    .pt(px(space::XS))
                    .text_size(font_size::META)
                    .text_color(rgb(theme.danger_text))
                    .child(why)
            }))
            .children(hint)
            .into_any_element()
    }

    fn keywords_foot(
        &self,
        dialog: &KeywordsDialog,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let live = live_here(self, dialog.project);
        let problem = dialog.problem();
        let loaded = dialog.is_loaded();
        let saving = loaded && dialog.busy;
        let ready = loaded && !dialog.busy && problem.is_none();
        // Why Save is off, or why the daemon said no; a named row says it itself.
        let why = (loaded)
            .then(|| match (dialog.flagged(), &dialog.error) {
                (Some(_), _) => Some("Fix the marked keyword to save.".to_owned()),
                (None, Some(error)) => Some(error.clone()),
                (None, None) => problem,
            })
            .flatten()
            .unwrap_or_default();
        let key = Some(mkrew_ui::os_text!("Ctrl ↵", "⌘ ↵").to_owned());
        let save = |id: &'static str, label: &'static str, apply: bool, primary: bool| {
            if !ready {
                return disabled_button(id, label, theme, primary);
            }
            let button = if primary {
                primary_button(id, label, key.clone(), theme).focus_stop_filled(theme)
            } else {
                secondary_button(id, label, theme).focusable_bordered(theme)
            };
            button.on_press(
                true,
                cx.listener(move |shell, _, window, cx| {
                    shell.save_meeting_keywords(apply, window, cx);
                }),
            )
        };
        let word = if saving { "Saving…" } else { "Save" };
        let save_only = save("keywords-save", word, false, !live);
        let save_apply = live.then(|| save("keywords-apply", "Save and apply now", true, true));
        dialog_foot(theme)
            .child(dialog_hint(why, theme).text_color(rgb(theme.danger_text)))
            .child(
                secondary_button("keywords-cancel", "Cancel", theme)
                    .focusable_bordered(theme)
                    .tooltip(tooltip(theme, "Close", "Esc"))
                    .on_press(
                        true,
                        cx.listener(|shell, _, window, cx| shell.close_keywords(window, cx)),
                    ),
            )
            .child(save_only)
            .children(save_apply)
    }
}

/// English, Vietnamese and the slot of the remove button: the heads and every row share it.
fn keyword_cells(
    source: impl IntoElement,
    target: impl IntoElement,
    action: impl IntoElement,
) -> gpui::Div {
    let column = || div().flex_1().flex_basis(px(0.)).min_w_0();
    div()
        .flex()
        .items_start()
        .gap(px(space::S))
        .child(column().child(source))
        .child(column().child(target))
        .child(
            div()
                .flex_none()
                .w(theme::rems_px(theme::ICON_BUTTON_SIZE))
                .child(action),
        )
}

/// How to add many, and how much of the limit is used: quiet until it is nearly full.
fn keywords_count(dialog: &KeywordsDialog, theme: &Theme) -> gpui::Div {
    let size = dialog.size();
    let color = if size > GLOSSARY_CHARS_MAX {
        theme.danger_text
    } else if dialog.near_full() {
        theme.text
    } else {
        theme.text_subtle
    };
    div()
        .flex_none()
        .flex()
        .items_start()
        .gap(px(space::M))
        .text_size(font_size::META)
        .text_color(rgb(theme.text_subtle))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child("Paste lines like \"rollback plan = kế hoạch khôi phục\" to add many."),
        )
        .child(
            div()
                .flex_none()
                .font_features(tabular_digits())
                .text_color(rgb(color))
                .when(dialog.near_full(), |el| {
                    el.font_weight(FontWeight(weight::SEMIBOLD))
                })
                .child(format!("{size} / {GLOSSARY_CHARS_MAX}")),
        )
}
