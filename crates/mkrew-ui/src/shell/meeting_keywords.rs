//! The Keywords dialog of a workspace (ADR 0132): its drawing, its keys and the glossary calls,
//! and the header buttons that open it. [`mkrew_ui::meeting_keywords`] is its state.

use std::cell::Cell;
use std::rc::Rc;

use gpui::PromptLevel;
use mkrew_protocol::{
    GLOSSARY_CHARS_MAX, Glossary, GlossaryRef, GlossarySaveParams, MeetingSetParams,
};
use mkrew_ui::db_view;
use mkrew_ui::field::{caret_mouse, caret_text};
use mkrew_ui::meeting_keywords::{Focus, KeywordsDialog};

use super::meeting::MeetingUi;
use super::meeting_notes::reveal_caret;
use crate::*;
use mkrew_ui::meeting_view::whole_words;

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
    /// The long description scrolls by itself, and follows the caret after a key.
    about_scroll: ScrollHandle,
    about_reveal: Rc<Cell<bool>>,
    /// `Save and apply now` was the save pressed: it says `Saving…`.
    applying: bool,
    /// A quit or an update that waits for the save that is out.
    then: Option<AfterSave>,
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
            about_scroll: ScrollHandle::new(),
            about_reveal: Rc::default(),
            applying: false,
            then: None,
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

    /// Before Mkrew closes: a save that is out is waited for, unsaved changes are asked
    /// about. `then` comes back when the dialog holds nothing that would be lost.
    pub(crate) fn hold_for_keywords(
        &mut self,
        then: AfterSave,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<AfterSave> {
        let Some(open) = &mut self.keywords else {
            return Some(then);
        };
        if open.dialog.busy && open.dialog.is_loaded() {
            open.then = Some(then);
            self.ask_if_keywords_save_hangs(window, cx);
        } else if open.dialog.is_dirty() {
            self.ask_discard_keywords(Some(then), window, cx);
        } else {
            return Some(then);
        }
        None
    }

    /// Requests have no time limit: a daemon that never answers must not keep Mkrew open.
    fn ask_if_keywords_save_hangs(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(serial) = self.keywords.as_ref().map(|open| open.serial) else {
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(theme::MEETING_CLOSE_WAIT)
                .await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                let then = (shell.keywords.as_mut())
                    .filter(|open| open.serial == serial && !window.has_active_prompt())
                    .and_then(|open| open.then.take());
                if let Some(then) = then {
                    shell.ask_discard_keywords(Some(then), window, cx);
                }
            });
        })
        .detach();
    }

    /// Asks before the changes go; `then` runs after they did (a quit, an update).
    fn ask_discard_keywords(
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
                    shell.way_out_cancelled();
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
            open.dialog.tried();
            if let Some(row) = open.dialog.flagged() {
                open.reveal(row);
            }
            cx.notify();
            return;
        }
        open.dialog.busy = true;
        open.dialog.error = None;
        open.applying = apply;
        let (serial, pane, project_id) = (open.serial, open.pane, open.dialog.project);
        let call = connection.request(Request::GlossarySave(GlossarySaveParams {
            project_id,
            glossary: open.dialog.glossary(),
        }));
        cx.spawn_in(window, async move |this, cx| {
            let saved = db_view::reply_of::<Glossary>(call.await).map_err(|f| f.message);
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                let shown = shell.keywords.as_ref().is_some_and(|k| k.serial == serial);
                let then = (shell.keywords.as_mut())
                    .filter(|_| shown)
                    .and_then(|open| open.then.take());
                match saved {
                    Ok(glossary) => {
                        shell.set_keyword_count(project_id, &glossary, cx);
                        if shown {
                            // The picked words are a keyword now.
                            if let Some(open) = pane
                                .and_then(|pane| shell.meetings.get_mut(&pane))
                                .and_then(|ui| ui.open.as_mut())
                            {
                                open.reader.selecting = None;
                            }
                            shell.drop_keywords(window, cx);
                        }
                        if apply && live_here(shell, project_id) {
                            shell.apply_keywords(then, window, cx);
                        } else if let Some(then) = then {
                            then(shell, window, cx);
                        }
                    }
                    Err(error) => {
                        // A quit or an update that waited is off.
                        if then.is_some() {
                            shell.way_out_cancelled();
                        }
                        match shell.keywords.as_mut().filter(|_| shown) {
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
                        }
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Says that the meeting took them: the transcript shows nothing of it.
    fn apply_keywords(
        &mut self,
        then: Option<AfterSave>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connected_or_toast(cx) else {
            // A quit or an update that waited is off.
            if then.is_some() {
                self.way_out_cancelled();
            }
            return;
        };
        let call = connection.call::<()>(Request::MeetingSet(MeetingSetParams {
            apply_keywords: true,
            ..Default::default()
        }));
        cx.spawn_in(window, async move |this, cx| {
            let applied = call.await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                match applied {
                    Ok(()) => shell.toast_info("The meeting uses the new keywords now.", cx),
                    Err(error) => shell.toast_error(
                        format!("Saved, but the meeting did not take the keywords: {error:#}"),
                        cx,
                    ),
                }
                if let Some(then) = then {
                    then(shell, window, cx);
                }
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
                match open.dialog.focus.row() {
                    Some(row) => open.reveal(row),
                    // The description: its caret is at the end, its scroll may not be.
                    None => open.about_reveal.set(true),
                }
            }
        }) {
            return;
        }
        cx.stop_propagation();
        // Alt+Delete removes the row with the caret.
        let m = event.keystroke.modifiers;
        if event.keystroke.key == "delete" && m.alt && !m.control && !m.shift && !m.platform {
            // A held key would remove row after row, and there is no undo.
            let in_field = !event.is_held && !self.dialog_control_focused(window);
            if let Some(open) = self.keywords.as_mut().filter(|_| in_field)
                && !open.dialog.busy
                && let Some(row) = open.dialog.focus.row()
            {
                open.dialog.remove(row);
                open.dialog.error = None;
                open.reveal(row);
                self.forget_moved_keyword();
                cx.notify();
            }
            return;
        }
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
                dialog.key(&key, event.is_held);
            }
        }
        if edits {
            dialog.error = None;
        }
        if dialog.focus == Focus::Description {
            open.about_reveal.set(true);
        } else if let Some(row) = dialog.focus.row() {
            open.reveal(row);
        }
        self.forget_moved_keyword();
        cx.notify();
    }

    /// The Telex rule of the dialog, after a key and before a frame.
    fn forget_moved_keyword(&self) {
        if (self.keywords.as_ref()).is_some_and(|open| open.dialog.field_changed()) {
            self.ime_marked.forget();
        }
    }

    /// `Keywords (N)` of a header of pane `pane`; `Add keyword` in its place while words are
    /// picked in the English column of the transcript. `compact`, in a narrow pane, an icon
    /// that says it on hover.
    pub(crate) fn keywords_button(
        &self,
        pane: Ulid,
        ui: &MeetingUi,
        compact: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let project = ui.project;
        let picked = (ui.open.as_ref())
            .and_then(|open| open.reader.selecting.as_ref())
            .filter(|(_, vietnamese, _)| !vietnamese)
            // A quick drag stops inside words: half a word is no keyword.
            .and_then(|(.., input)| Some(whole_words(input.as_str(), input.selection()?)))
            .filter(|picked| !picked.is_empty())
            .map(str::to_owned);
        let count = self.keyword_counts.get(&project).copied().unwrap_or(0);
        let (id, glyph, label): (_, _, SharedString) = if picked.is_some() {
            ("meeting-add-keyword", Icon::Plus, "Add keyword".into())
        } else if count == 0 {
            ("meeting-keywords", Icon::WholeWord, "Keywords".into())
        } else {
            let label = format!("Keywords ({count})").into();
            ("meeting-keywords", Icon::WholeWord, label)
        };
        let button = if compact {
            icon_button(id, glyph, theme)
                .focus_stop(theme)
                .tooltip(tooltip(theme, &label, ""))
        } else {
            let content = if picked.is_some() {
                icon_text(glyph, label, theme.text).into_any_element()
            } else {
                label.into_any_element()
            };
            let button = secondary_button(id, content, theme)
                .flex_none()
                .whitespace_nowrap()
                .focusable_bordered(theme);
            if picked.is_some() {
                button
            } else {
                button.tooltip(tooltip(theme, "Words this project uses", ""))
            }
        };
        button.on_press(
            true,
            cx.listener(move |shell, _, window, cx| {
                shell.open_meeting_keywords(project, Some(pane), picked.clone(), window, cx);
            }),
        )
    }

    pub(crate) fn render_keywords_dialog(
        &self,
        open: &Keywords,
        window: &Window,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let dialog = &open.dialog;
        self.forget_moved_keyword();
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
                .child(self.keywords_description(open, typing, theme, cx))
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
                icon: Icon::WholeWord,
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
            Some(self.keywords_foot(open, theme, cx)),
            theme,
        );
        Self::modal_shade("keywords-shade", panel, cx)
    }

    /// A few lines high at most, so that the keywords keep their room.
    fn keywords_description(
        &self,
        open: &Keywords,
        typing: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let input = open.dialog.description.input();
        let focused = typing && open.dialog.focus == Focus::Description;
        let (text, layout) = caret_text(
            input.as_str(),
            input.cursor(),
            input.selection(),
            "What is this project about?",
            focused,
            theme,
        );
        let reveal = reveal_caret(
            Rc::clone(&open.about_reveal),
            open.about_scroll.clone(),
            layout.clone(),
            input.cursor(),
            0.0,
        );
        let field = div()
            .id("keywords-description")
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
            // The text scrolls inside the frame, which keeps its ring.
            .child(
                div()
                    .id("keywords-description-scroll")
                    .max_h(px(theme::PROMPT_FIELD_HEIGHT))
                    .overflow_y_scroll()
                    .track_scroll(&open.about_scroll)
                    .child(text)
                    .child(reveal),
            );
        let field = caret_mouse(field, &cx.entity(), layout, |shell, caret| {
            if let Some(open) = &mut shell.keywords {
                let dialog = &mut open.dialog;
                dialog.click(Focus::Description, caret.at, caret.extend, caret.clicks);
            }
        });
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
            .child(field)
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
        let marked = dialog.marked();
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
            let wrong = (marked.as_ref())
                .filter(|(at, _)| *at == row)
                .map(|(_, why)| why.clone());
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
                    .pb(px(space::XS))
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
            let english = matches!(focus, Focus::Source(_));
            let input = dialog.input(focus);
            let focused = typing && dialog.focus == focus;
            let (text, layout) = caret_text(
                input.as_str(),
                input.cursor(),
                input.selection(),
                // What an empty field means is read, not guessed.
                div().text_color(rgb(theme.text_muted)).child(placeholder),
                focused,
                theme,
            );
            let id = match focus {
                Focus::Target(_) => ("keyword-target", row),
                _ => ("keyword-source", row),
            };
            // Every problem of a row is one of its English term.
            let bad = wrong.is_some() && english;
            let border = if bad {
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
                // Stored words are text on the page; the fields in use are filled.
                .when(focused || next, |el| el.bg(gpui::rgba(theme.layer[0])))
                .when(focused, |el| {
                    let ring = if bad { theme.danger_text } else { theme.accent };
                    el.child(focus_ring(ring, radius::MEDIUM))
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
            .tooltip(tooltip(
                theme,
                "Remove this keyword",
                mkrew_ui::keymap::keys_label("alt-delete"),
            ))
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
            ("Add a keyword", "Vietnamese (optional)")
        } else {
            ("English term", "Stays in English")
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
            // Room for the focus halo: the list clips what leaves a row.
            .p(px(space::XS))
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
        open: &Keywords,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let dialog = &open.dialog;
        let live = live_here(self, dialog.project);
        let loaded = dialog.is_loaded();
        let saving = loaded && dialog.busy;
        let ready = loaded && !dialog.busy && dialog.problem().is_none();
        // Why Save is off, or why the daemon said no; else the keys.
        let hint = match dialog.reason().filter(|_| loaded) {
            Some(why) => dialog_hint(why, theme).text_color(rgb(theme.danger_text)),
            None if loaded => dialog_hint("Tab Vietnamese · ↵ next keyword", theme),
            None => dialog_hint("", theme),
        };
        let key = mkrew_ui::os_text!("Ctrl ↵", "⌘ ↵");
        let save = |id: &'static str, label: &'static str, apply: bool, primary: bool| {
            let label = if saving && apply == open.applying {
                "Saving…"
            } else {
                label
            };
            if !ready {
                // The same label, key and weight as the button it stands for: nothing moves
                // when it turns off.
                let content = div()
                    .flex()
                    .items_center()
                    .gap(px(space::S))
                    .child(label)
                    .children(primary.then(|| {
                        kbd(key.to_owned(), theme, true).text_color(rgb(theme.text_disabled))
                    }));
                return disabled_button(id, content, theme, primary)
                    .font_weight(FontWeight(weight::MEDIUM))
                    .border(px(theme::BORDER_WIDTH))
                    .border_color(gpui::rgba(theme.layer[if primary { 2 } else { 1 }]))
                    .when(primary, |el| el.min_w(px(theme::DIALOG_BUTTON_MIN_WIDTH)))
                    .justify_center();
            }
            let button = if primary {
                primary_button(id, label, Some(key.to_owned()), theme).focus_stop_filled(theme)
            } else {
                secondary_button(id, label, theme).focusable_bordered(theme)
            };
            let button = match (live, apply) {
                (true, true) => button.tooltip(tooltip(
                    theme,
                    "Used from now on. Speaker numbers may start again.",
                    "",
                )),
                (true, false) => button.tooltip(tooltip(
                    theme,
                    "This meeting keeps its current keywords",
                    "",
                )),
                (false, _) => button,
            };
            button.on_press(
                true,
                cx.listener(move |shell, _, window, cx| {
                    shell.save_meeting_keywords(apply, window, cx);
                }),
            )
        };
        let save_only = save("keywords-save", "Save", false, !live);
        let save_apply = live.then(|| save("keywords-apply", "Save and apply now", true, true));
        dialog_foot(theme)
            .child(hint)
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
                .id("keywords-size")
                .tooltip(tooltip(theme, "English terms count more than once", ""))
                .flex_none()
                .font_features(tabular_digits())
                .text_color(rgb(color))
                .when(dialog.near_full(), |el| {
                    el.font_weight(FontWeight(weight::SEMIBOLD))
                })
                .child(format!("{size} / {GLOSSARY_CHARS_MAX} characters")),
        )
}
