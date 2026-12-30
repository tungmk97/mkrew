//! The notes of a meeting (ADR 0132): the sheet beside the transcript, its keys, and every way
//! the text reaches the daemon. What waits for the daemon is in `Shell.meeting_outbox`, not in a
//! pane: closing a pane, or showing another meeting in it, loses nothing.

use std::rc::Rc;
use std::time::Instant;

use gpui::{ClipboardItem, KeyDownEvent, MouseButton, PromptLevel, TextLayout, relative};
use mkrew_protocol::{ErrorCode, MeetingInfoParams};
use mkrew_ui::db_view::{self, Failure};
use mkrew_ui::field::{copy_selection, press_on, quiet_text};
use mkrew_ui::meeting_view::{self, Closing, Focus, NotesWord, Page, Tab};
use mkrew_ui::task_dialog::DialogKey;

use super::meeting::{MeetingUi, OpenMeeting};
use crate::*;

const CLOSE_ANSWERS: [&str; 3] = ["Copy and close", "Close anyway", "Cancel"];

fn update_notes(meeting: Ulid, notes: &str) -> Request {
    Request::MeetingUpdateInfo(MeetingInfoParams {
        id: meeting,
        title: None,
        notes: Some(notes.to_owned()),
    })
}

/// Saving.
impl Shell {
    /// Whether the notes of `pane` can be typed in: a meeting that was read and is still there.
    pub(crate) fn meeting_notes_typable(&self, pane: Ulid) -> bool {
        (self.meetings.get(&pane))
            .filter(|ui| matches!(ui.page, Page::Meeting(_)))
            .and_then(|ui| ui.open.as_ref())
            .is_some_and(|open| open.notes.is_ready() && !open.gone)
    }

    /// Whether the keyboard of `window` is in the notes of its focused pane: not in another
    /// field, and not gone to the window.
    pub(crate) fn typing_meeting_notes(&self, window: &Window) -> bool {
        self.focused_meeting(window).is_some_and(|id| {
            self.meeting_notes_typable(id)
                && (self.meetings.get(&id))
                    .is_some_and(|ui| ui.field == Focus::Notes && ui.focus.is_focused(window))
        })
    }

    /// The pane of `window` whose notes are being typed in, also while a question has the
    /// keyboard for a moment.
    fn notes_typed_in(&self, window: &Window) -> Option<Ulid> {
        let pane = self.focused_meeting(window)?;
        let ui = self.meetings.get(&pane)?;
        let here = ui.focus.is_focused(window) || window.has_active_prompt();
        (ui.field == Focus::Notes && here && self.meeting_notes_typable(pane)).then_some(pane)
    }

    /// Before the tabs of a new connection replace these: remembers, for every window, the
    /// notes being typed there, so that their pane gets the keyboard back before anything else.
    /// What an earlier call held stays until its window has a pane again.
    pub(crate) fn hold_meeting_notes(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        let mut typed = Vec::new();
        if let Some(pane) = self.notes_typed_in(window) {
            typed.push((self.host_of(window), pane));
        }
        for &host in self.hosts.keys() {
            let Some(handle) = self.handle_of(host) else {
                continue;
            };
            if handle != window.window_handle()
                && let Ok(Some(pane)) =
                    handle.update(cx, |_, window, _| self.notes_typed_in(window))
            {
                typed.push((host, pane));
            }
        }
        let held = self.held_notes.get_mut();
        for (host, pane) in typed {
            held.hold(host, pane);
        }
    }

    /// The tabs of `project` are here again: each held pane is the focused one of its tab
    /// before anything can take the keyboard.
    pub(crate) fn restore_held_notes(&mut self, project: Ulid, cx: &mut Context<'_, Self>) {
        let (tabs, detached) = (&mut self.tabs, &self.detached);
        let Some(tabs) = tabs.get_mut(&project) else {
            return;
        };
        let restored = self.held_notes.borrow().restore(|pane| {
            tabs.restore_focus(&PaneKey::Meeting(pane), |tab_id| {
                detached.is_detached(&DockTab::Terminal { project, tab_id })
            })
        });
        for host in restored {
            self.in_window(host, cx, |shell, window, cx| shell.focus_pane(window, cx));
        }
    }

    /// After every edit of the notes: they are saved when typing stops.
    fn meeting_notes_edited(&mut self, pane: Ulid, cx: &mut Context<'_, Self>) {
        let Some(open) = (self.meetings.get_mut(&pane)).and_then(|ui| ui.open.as_mut()) else {
            return;
        };
        open.notes_serial += 1;
        let serial = open.notes_serial;
        cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(theme::MEETING_NOTES_DELAY)
                .await;
            let _ = this.update(cx, |shell, cx| {
                let newest = (shell.meetings.get(&pane))
                    .and_then(|ui| ui.open.as_ref())
                    .is_some_and(|open| open.notes_serial == serial);
                if newest {
                    shell.save_meeting_notes(pane, cx);
                }
            });
        })
        .detach();
    }

    /// Hands the changed notes of `pane` to the outbox and sends them. Without a connection
    /// they wait there for it. Another pane of the meeting shows them.
    pub(crate) fn save_meeting_notes(&mut self, pane: Ulid, cx: &mut Context<'_, Self>) {
        let Some(meeting) = self.meeting_in(pane) else {
            return;
        };
        let (mut writer, mut others) = (None, Vec::new());
        for (id, ui) in &mut self.meetings {
            let open = ui.open.as_mut().filter(|open| open.meeting.id == meeting);
            if let Some(open) = open {
                if *id == pane {
                    writer = Some(&mut open.notes);
                } else {
                    others.push(&mut open.notes);
                }
            }
        }
        let Some(writer) = writer else {
            return;
        };
        if self.meeting_outbox.hand_over(meeting, writer, others) {
            self.send_meeting_notes(meeting, cx);
            self.notify_meeting_panes(cx);
        }
    }

    fn meeting_in(&self, pane: Ulid) -> Option<Ulid> {
        let open = self.meetings.get(&pane)?.open.as_ref()?;
        Some(open.meeting.id)
    }

    /// Before `pane` writes: the other panes of its meeting hand over what waits in them, so
    /// that it has nothing of theirs left to overwrite.
    fn hand_over_other_panes(&mut self, pane: Ulid, cx: &mut Context<'_, Self>) {
        let shown = self.meeting_in(pane);
        let others: Vec<Ulid> = (self.meetings.keys().copied())
            .filter(|other| *other != pane && self.meeting_in(*other) == shown)
            .collect();
        for other in others {
            self.save_meeting_notes(other, cx);
        }
    }

    fn send_meeting_notes(&mut self, meeting: Ulid, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let Some((serial, notes)) = self.meeting_outbox.send(meeting) else {
            return;
        };
        let call = connection.request(update_notes(meeting, notes));
        cx.spawn(async move |this, cx| {
            let answer = db_view::reply_of::<()>(call.await);
            let _ = this.update(cx, |shell, cx| {
                match answer {
                    // Deleted: there is nothing to keep them for.
                    Err(Failure {
                        code: Some(ErrorCode::NotFound),
                        ..
                    }) => shell.meeting_outbox.forget(meeting),
                    answer => {
                        let result = answer.map_err(|failure| failure.message);
                        let error = result.as_ref().err().cloned();
                        if shell.meeting_outbox.answered(meeting, serial, result)
                            && let Some(error) = error
                        {
                            shell.toast_error(format!("Cannot save the notes: {error}"), cx);
                        }
                    }
                }
                shell.notify_meeting_panes(cx);
            });
        })
        .detach();
    }

    fn save_all_meeting_notes(&mut self, cx: &mut Context<'_, Self>) {
        let panes: Vec<Ulid> = self.meetings.keys().copied().collect();
        for pane in panes {
            self.save_meeting_notes(pane, cx);
        }
    }

    /// A new connection: what the daemon has not confirmed is sent again.
    pub(crate) fn resend_meeting_notes(&mut self, cx: &mut Context<'_, Self>) {
        self.save_all_meeting_notes(cx);
        for meeting in self.meeting_outbox.meetings() {
            self.send_meeting_notes(meeting, cx);
        }
    }

    /// The last net as the app ends: what the daemon has not confirmed goes out once more, and
    /// `on_app_quit` waits for it (`db_flushes`), since no other task of this thread runs by
    /// then. A close has waited for the answers before ([`Self::ask_unsaved_notes`]).
    pub(crate) fn flush_meeting_notes(&mut self, cx: &mut Context<'_, Self>) {
        self.save_all_meeting_notes(cx);
        let Some(connection) = self.connection.clone() else {
            return;
        };
        // A title still being edited goes too.
        for open in self.meetings.values().filter_map(|ui| ui.open.as_ref()) {
            let title = open.title.as_ref().map(|input| input.as_str().trim());
            let changed = title.filter(|t| !t.is_empty() && *t != open.meeting.title);
            if let Some(title) = changed {
                let call = connection.request(Request::MeetingUpdateInfo(MeetingInfoParams {
                    id: open.meeting.id,
                    title: Some(title.to_owned()),
                    notes: None,
                }));
                self.db_flushes
                    .push(cx.background_executor().spawn(async move {
                        if let Err(error) = call.await {
                            tracing::warn!("cannot rename a meeting: {error:#}");
                        }
                    }));
            }
        }
        for meeting in self.meeting_outbox.meetings() {
            if let Some(notes) = self.meeting_outbox.text(meeting) {
                let call = connection.request(update_notes(meeting, notes));
                self.db_flushes
                    .push(cx.background_executor().spawn(async move {
                        if let Err(error) = call.await {
                            tracing::warn!(%meeting, "cannot save the notes: {error:#}");
                        }
                    }));
            }
        }
    }

    /// Before Mkrew closes: what the daemon has not confirmed is sent and waited for, quietly
    /// and not long; what it does not take is asked about. `true` when `then` runs later (or
    /// not at all).
    pub(crate) fn ask_unsaved_notes(
        &mut self,
        then: AfterSave,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        self.save_all_meeting_notes(cx);
        match self.meeting_outbox.closing(self.connection.is_some()) {
            Closing::Go => return false,
            Closing::Ask(reason) => self.ask_close_without_notes(&reason, then, window, cx),
            // A second ✕ while the first one waits.
            Closing::Wait if self.notes_closing => {}
            Closing::Wait => {
                self.notes_closing = true;
                for meeting in self.meeting_outbox.meetings() {
                    self.send_meeting_notes(meeting, cx);
                }
                cx.spawn_in(window, async move |this, cx| {
                    // By the clock: a timer may sleep much longer than its tick.
                    let since = Instant::now();
                    while since.elapsed() < theme::MEETING_CLOSE_WAIT
                        && this
                            .update(cx, |shell, _| shell.meeting_outbox.settled())
                            .ok()
                            == Some(false)
                    {
                        cx.background_executor()
                            .timer(theme::MEETING_CLOSE_TICK)
                            .await;
                    }
                    let _ = Shell::answer(&this, cx, |shell, window, cx| {
                        shell.notes_closing = false;
                        let connected = shell.connection.is_some();
                        match shell.meeting_outbox.waited(connected) {
                            Closing::Ask(reason) => {
                                shell.ask_close_without_notes(&reason, then, window, cx);
                            }
                            _ => then(shell, window, cx),
                        }
                    });
                })
                .detach();
            }
        }
        true
    }

    /// After a cancelled close: the click on ✕ took the keyboard from the pane whose notes
    /// were typed in, connected or not.
    pub(crate) fn back_to_notes(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let notes = (self.focused_meeting(window))
            .and_then(|id| self.meetings.get(&id))
            .filter(|ui| ui.field == Focus::Notes);
        match notes {
            Some(ui) => window.focus(&ui.focus, cx),
            None => self.focus_pane(window, cx),
        }
    }

    fn ask_close_without_notes(
        &mut self,
        reason: &str,
        then: AfterSave,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // Another question is open (Alt+F4 reaches here): answer it first.
        if window.has_active_prompt() {
            return;
        }
        let reason = reason.trim_end_matches('.');
        let answer = window.prompt(
            PromptLevel::Warning,
            "Meeting notes are not saved",
            Some(&format!("{reason}. If Mkrew closes now, they are lost.")),
            &CLOSE_ANSWERS,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let copy = match answer.await {
                Ok(0) => Some(true),
                Ok(1) => Some(false),
                _ => None,
            };
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                let Some(copy) = copy else {
                    shell.way_out_cancelled();
                    shell.back_to_notes(window, cx);
                    return;
                };
                if copy {
                    let notes = shell.meeting_outbox.unsaved_text();
                    cx.write_to_clipboard(ClipboardItem::new_string(notes));
                }
                shell.meeting_outbox.let_go();
                then(shell, window, cx);
            });
        })
        .detach();
    }
}

/// Keys.
impl Shell {
    /// A key while the notes have the keyboard; `false` leaves it to the pane.
    pub(crate) fn meeting_notes_key(
        &mut self,
        id: Ulid,
        event: &KeyDownEvent,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some(key) = task_dialog::dialog_key(&event.keystroke) else {
            return false;
        };
        match key {
            DialogKey::Cancel => {
                if let Some(ui) = self.meetings.get_mut(&id) {
                    ui.field = Focus::None;
                }
                self.notify_meeting_panes(cx);
                return true;
            }
            DialogKey::Save | DialogKey::SwitchField => return false,
            _ => {}
        }
        self.hand_over_other_panes(id, cx);
        let paste = (key == DialogKey::Paste)
            .then(|| cx.read_from_clipboard().and_then(|item| item.text()))
            .flatten();
        let Some(open) = (self.meetings.get_mut(&id)).and_then(|ui| ui.open.as_mut()) else {
            return false;
        };
        copy_selection(&key, open.notes.field.input(), cx);
        if let Some(text) = paste {
            open.notes.field.insert(&text);
        }
        let edits = !matches!(
            key,
            DialogKey::Copy | DialogKey::Move { .. } | DialogKey::SelectAll
        );
        open.notes.field.key(key);
        open.notes_reveal.set(true);
        if edits {
            self.meeting_notes_edited(id, cx);
        }
        // The pane only: a window's terminals are not painted again for a letter (ADR 0118).
        self.notify_meeting_panes(cx);
        true
    }

    /// A key while a lost connection has taken the pane off the screen: it still goes into
    /// the notes that had the keyboard.
    pub(crate) fn held_notes_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let (host, focused) = (self.host_of(window), self.focused_meeting(window));
        let pane = self.held_notes.borrow().takes_key(host, focused);
        let used = pane.is_some_and(|pane| self.meeting_notes_key(pane, event, cx));
        if used {
            cx.stop_propagation();
        }
        used
    }

    /// [`Self::held_notes_key`] for the input method.
    pub(crate) fn held_notes_typed(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.held_notes_key(event, window, cx);
    }

    /// Gives the notes of `pane` the keyboard.
    fn focus_meeting_notes(&mut self, pane: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.meeting_notes_typable(pane) {
            return;
        }
        self.end_meeting_title(pane, true, window, cx);
        if let Some(ui) = self.meetings.get_mut(&pane) {
            ui.field = Focus::Notes;
            // In a narrow pane the notes are a tab, and it stays.
            if let Some(open) = &mut ui.open {
                open.notes_tab = true;
            }
            window.focus(&ui.focus, cx);
            self.notify_meeting_panes(cx);
        }
    }

    /// `Ctrl+;`: the meeting's time at the caret.
    pub(crate) fn stamp_meeting_notes(
        &mut self,
        pane: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // A finished meeting has no time to mark: only its length, always the same.
        let live = (self.meeting_in(pane)).is_some_and(|meeting| self.live.is_live(meeting));
        if !live || !self.meeting_notes_typable(pane) {
            return;
        }
        self.focus_meeting_notes(pane, window, cx);
        self.hand_over_other_panes(pane, cx);
        self.ime_marked.forget();
        let Some(open) = (self.meetings.get_mut(&pane)).and_then(|ui| ui.open.as_mut()) else {
            return;
        };
        let at = meeting_view::length_ms(&open.meeting, status::now_ms());
        open.notes.field.insert(&meeting_view::stamp(at));
        open.notes_reveal.set(true);
        self.meeting_notes_edited(pane, cx);
    }

    fn show_meeting_tab(
        &mut self,
        pane: Ulid,
        tab: Tab,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.meetings.get_mut(&pane) else {
            return;
        };
        let Some(open) = &mut ui.open else {
            return;
        };
        open.notes_tab = tab == Tab::Notes;
        if tab == Tab::Notes {
            self.focus_meeting_notes(pane, window, cx);
        } else {
            open.summary_tab = tab == Tab::Summary;
            ui.field = Focus::None;
        }
        self.notify_meeting_panes(cx);
    }
}

/// Drawing.
impl Shell {
    /// The quiet word on the state of the notes; a failed save says why in its tooltip, with
    /// the way to try again beside it. Beside the transcript's tab only a failure is said,
    /// with what it is about.
    fn meeting_notes_word(
        &self,
        open: &OpenMeeting,
        on_transcript: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Option<gpui::Div> {
        let connected = self.connection.is_some();
        let meeting = open.meeting.id;
        let word = meeting_view::notes_word(&open.notes, &self.meeting_outbox, meeting, connected)?;
        if on_transcript && !matches!(word, NotesWord::NotSaved(_)) {
            return None;
        }
        let line = div()
            .id("meeting-notes-word")
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::XS))
            .text_size(font_size::META)
            .text_color(rgb(theme.text_subtle));
        let row = div().flex().items_center().gap(px(space::S));
        Some(match word {
            NotesWord::Saving => row.child(line.child("Saving…")),
            NotesWord::Saved => row.child(line.child("Saved")),
            NotesWord::NotSaved(reason) => {
                let said = if on_transcript {
                    "Notes not saved"
                } else {
                    "Not saved"
                };
                let line = line
                    .text_color(rgb(theme.danger_text))
                    .tooltip(tooltip(theme, &reason, ""))
                    .child(icon_svg(
                        Icon::CircleAlert,
                        theme::ICON_SIZE_SMALL,
                        theme.danger_text,
                    ))
                    .child(said);
                // Offline, the banner has "Try now".
                row.child(line).children(connected.then(|| {
                    quiet_button("meeting-notes-save", "Try again", theme)
                        .text_size(font_size::META)
                        .focus_stop(theme)
                        .on_press(
                            true,
                            cx.listener(move |shell, _, _, cx| {
                                shell.send_meeting_notes(meeting, cx);
                                shell.notify_meeting_panes(cx);
                            }),
                        )
                }))
            }
        })
    }

    /// The column beside the transcript: its name and the word, then the sheet. No box: the
    /// divider is all that sets it apart.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn meeting_notes_column(
        &self,
        id: Ulid,
        ui: &MeetingUi,
        open: &OpenMeeting,
        width: f32,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let head = div()
            .flex_none()
            .min_h(theme::rems_px(super::meeting_pane::MEETING_HEADER))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(space::S))
            .px(px(space::L))
            .child(
                div()
                    // As the names of the transcript's columns.
                    .text_size(font_size::OVERLINE)
                    .font_weight(FontWeight(weight::SEMIBOLD))
                    .text_color(rgb(theme.text_subtle))
                    .child("Notes"),
            )
            .children(self.meeting_notes_word(open, false, theme, cx));
        div()
            .flex_none()
            .w(px(width))
            .min_h_0()
            .flex()
            .flex_col()
            .border_l(px(theme::BORDER_WIDTH))
            .border_color(rgb(theme.divider))
            .child(head)
            // One report of a failed load is enough: the transcript's side has it.
            .child(self.meeting_notes_sheet(id, ui, open, space::L, false, theme, window, cx))
    }

    /// The tabs of a meeting: `Summary` once it is `finished`, `Notes` in a `narrow` pane, with
    /// the word on the notes at the row's end there.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn meeting_tabs(
        &self,
        id: Ulid,
        open: &OpenMeeting,
        shown: Tab,
        finished: bool,
        narrow: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let tab =
            |name: &'static str, label: &'static str, tab: Tab, cx: &mut Context<'_, Self>| {
                segment(name, tab == shown, theme)
                    .focusable_bordered(theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.show_meeting_tab(id, tab, window, cx);
                    }))
                    .child(label)
            };
        let word = narrow
            .then(|| self.meeting_notes_word(open, shown != Tab::Notes, theme, cx))
            .flatten();
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(space::S))
            .pb(px(space::S))
            .child(
                segmented(theme)
                    .child(tab(
                        "meeting-tab-transcript",
                        "Transcript",
                        Tab::Transcript,
                        cx,
                    ))
                    .children(
                        finished.then(|| tab("meeting-tab-summary", "Summary", Tab::Summary, cx)),
                    )
                    .children(narrow.then(|| tab("meeting-tab-notes", "Notes", Tab::Notes, cx))),
            )
            .children(word)
    }

    /// The text, `pad` from the sides: it wraps, scrolls, and takes a click anywhere below it.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn meeting_notes_sheet(
        &self,
        id: Ulid,
        ui: &MeetingUi,
        open: &OpenMeeting,
        pad: f32,
        say_error: bool,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let sheet = div().relative().flex_1().min_h_0().flex().flex_col();
        if !open.notes.is_ready() {
            // Nothing to type into before the stored notes are here.
            let Some(error) = open.reader.error.as_ref().filter(|_| say_error) else {
                return sheet;
            };
            let meeting = open.meeting.id;
            return sheet.child(
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(space::S))
                    .px(px(pad))
                    .py(px(space::S))
                    .child(error_note(format!("Cannot load the notes: {error}"), theme))
                    .child(
                        secondary_button("meeting-notes-retry", "Try again", theme)
                            .focusable_bordered(theme)
                            .on_press(
                                true,
                                cx.listener(move |shell, _, window, cx| {
                                    shell.retry_meeting(id, meeting, window, cx);
                                }),
                            ),
                    ),
            );
        }
        let focused = ui.focus.is_focused(window) && ui.field == Focus::Notes;
        let input = open.notes.field.input();
        // The times stand back, as the transcript's do.
        let (text, layout) = quiet_text(
            input.as_str(),
            input.cursor(),
            input.selection().filter(|_| focused),
            &meeting_view::stamp_ranges(input.as_str()),
            // As readable as the hint under it, and no louder.
            div()
                .text_color(rgb(theme.text_subtle))
                .child("Your notes…"),
            focused,
            theme,
        );
        // The way to mark a moment, while there is a moment to mark and nothing written yet.
        let hint = (input.as_str().is_empty() && self.live.is_live(open.meeting.id)).then(|| {
            let keys = self.keymap.label(Command::MeetingStamp);
            div()
                .pt(px(space::XS))
                .text_size(font_size::META)
                .text_color(rgb(theme.text_subtle))
                .child(format!("{keys} adds the meeting time"))
        });
        let field = div()
            .id("meeting-notes")
            .relative()
            .flex_none()
            .px(px(pad))
            .pt(px(space::S))
            .cursor(CursorStyle::IBeam)
            // Lines as long as the transcript's one column; a click beside them still counts.
            .child(
                div()
                    .max_w(px(
                        theme::CHAT_COLUMN_WIDTH - 2.0 * theme::CHAT_COLUMN_PADDING
                    ))
                    .child(text)
                    .children(hint),
            )
            .child(reveal_caret(
                Rc::clone(&open.notes_reveal),
                open.notes_scroll.clone(),
                layout.clone(),
                input.cursor(),
                space::XL,
            ))
            .when(focused, |el| {
                el.child(self.typing(&ui.focus, Self::meeting_key_down, cx))
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |shell, _, window, cx| {
                    shell.focus_meeting_notes(id, window, cx);
                }),
            );
        let field = caret_mouse(field, &cx.entity(), layout, move |shell, caret| {
            let open = (shell.meetings.get_mut(&id)).and_then(|ui| ui.open.as_mut());
            if let Some(open) = open {
                open.notes.field.click(caret.at, caret.extend, caret.clicks);
            }
        });
        // The rest of the sheet: a click there goes to the end of the text.
        let below = div()
            .id("meeting-notes-below")
            .flex_grow(1.)
            .flex_shrink_0()
            .min_h(px(space::XL))
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |shell, _, window, cx| {
                    // A drag from here up into the text selects from its end.
                    press_on(&cx.entity(), "meeting-notes", cx);
                    let open = (shell.meetings.get_mut(&id)).and_then(|ui| ui.open.as_mut());
                    if let Some(open) = open {
                        let end = open.notes.field.text().len();
                        open.notes.field.click(end, false, 1);
                        open.notes_reveal.set(true);
                    }
                    shell.focus_meeting_notes(id, window, cx);
                }),
            );
        sheet
            .child(
                div()
                    .id("meeting-notes-scroll")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .track_scroll(&open.notes_scroll)
                    // An edge only while text has scrolled under it.
                    .border_t(px(theme::BORDER_WIDTH))
                    .border_color(if open.notes_scroll.offset().y < px(0.) {
                        rgb(theme.divider).into()
                    } else {
                        gpui::transparent_black()
                    })
                    .font_features(tabular_digits())
                    .text_size(font_size::BODY)
                    .line_height(relative(theme::doc::CHAT_LINE_HEIGHT))
                    .text_color(rgb(theme.text))
                    .child(field)
                    .child(below),
            )
            .child(scrollbar::bar(
                scrollbar::Source::Handle(open.notes_scroll.clone()),
                Rc::clone(&open.notes_drag),
                theme,
            ))
    }
}

/// After a key that moved or wrote: scrolls the sheet so that the caret is in sight. A layer of
/// no size, painted once the text under it is laid out.
pub(super) fn reveal_caret(
    reveal: Rc<Cell<bool>>,
    scroll: ScrollHandle,
    layout: Option<TextLayout>,
    cursor: usize,
    room: f32,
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
            let view = scroll.bounds();
            let room = px(room);
            let past = at.y + layout.line_height() + room - view.bottom();
            let short = view.top() + room - at.y;
            let by = if past > px(0.) {
                -past
            } else if short > px(0.) {
                short.min(-scroll.offset().y)
            } else {
                return;
            };
            let offset = scroll.offset();
            scroll.set_offset(point(offset.x, offset.y + by));
            window.request_animation_frame();
        },
        |_, _, _, _| {},
    )
    .absolute()
    .size_0()
}
