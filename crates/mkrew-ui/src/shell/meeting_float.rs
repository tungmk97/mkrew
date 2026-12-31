//! The floating transcript (ADR 0150): the live meeting's words in a small window on top of the
//! call app. It is no `HostId`: it has no tabs and no workspace, so nothing here passes its own
//! window to code that asks for the host.

use mkrew_protocol::{ErrorCode, Meeting, MeetingDetail, MeetingRef};
use mkrew_ui::db_view::{self, Failure};
use mkrew_ui::meeting_float::{self, Language, Notice, SavedFloat};
use mkrew_ui::{meeting_view, window_place};

use super::meeting_pane::{Column, failed, filling, problems_of};
use super::meeting_reader::{Reader, ReaderId, RowLayout};
use crate::*;

pub(crate) struct MeetingFloat {
    pub(crate) meeting: Meeting,
    pub(crate) reader: Reader,
    /// The meeting was read once.
    ready: bool,
    language: Language,
    pinned: bool,
    /// Windows refused to hide the window from a shared screen.
    exposed: bool,
    /// The daemon connection was replaced: `sync_meetings` reads the meeting again.
    pub(crate) restart: bool,
    /// "Back to the pane" was pressed: the window closes when a pane shows the meeting.
    pub(crate) returning: bool,
    /// Which opening this is: the OS window comes later, and may come too late.
    serial: u64,
    handle: Option<gpui::AnyWindowHandle>,
    view: Option<gpui::EntityId>,
}

/// The window's root view: `Shell` draws it and handles its input.
struct FloatWindow {
    shell: gpui::WeakEntity<Shell>,
    focus: FocusHandle,
    exposed: bool,
    _subscriptions: Vec<Subscription>,
}

impl FloatWindow {
    fn new(
        shell: &Entity<Shell>,
        exposed: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let subscriptions = vec![
            // Every `Shell` change may change what this window shows.
            cx.observe(shell, |_, _, cx| cx.notify()),
            cx.observe_window_appearance(window, |_, window, cx| {
                theme::refresh(cx.theme().mode, window, cx);
                cx.notify();
            }),
            cx.observe_window_bounds(window, |this, window, cx| {
                let bounds = window.bounds();
                let _ = this.shell.update(cx, |shell, _| shell.float_moved(bounds));
            }),
        ];
        let close = shell.downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            let _ = close.update(cx, |shell, cx| {
                shell.meeting_float = None;
                cx.notify();
            });
            true
        });
        // Keys work as soon as the user comes here; this does not take the keyboard from the
        // call app.
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            shell: shell.downgrade(),
            focus,
            exposed,
            _subscriptions: subscriptions,
        }
    }
}

impl Render for FloatWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        // Every size of the theme is relative to it, as in Mkrew's other windows.
        window.set_rem_size(px(cx.global::<theme::Fonts>().ui_size));
        let focus = self.focus.clone();
        let content = (self.shell)
            .update(cx, |shell, cx| {
                shell.render_meeting_float(&focus, window, cx)
            })
            .unwrap_or_else(|_| div().into_any_element());
        div().size_full().child(content)
    }
}

/// Opening, closing and what the daemon says.
impl Shell {
    /// The pane's button and the palette: the live meeting's window opens, or closes when it is
    /// there. A window that still shows an older meeting changes to the live one.
    pub(crate) fn toggle_meeting_float(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.meetings_available() {
            return;
        }
        let Some(meeting) = self.live.live().map(|live| live.meeting.clone()) else {
            return;
        };
        if let Some(float) = &mut self.meeting_float {
            if float.meeting.id == meeting.id {
                return self.close_meeting_float(cx);
            }
            float.meeting = meeting;
            float.reader = Reader::new(true);
            float.ready = false;
            float.returning = false;
            self.load_meeting_float(cx);
            return cx.notify();
        }
        self.float_serial += 1;
        let serial = self.float_serial;
        self.meeting_float = Some(MeetingFloat {
            meeting,
            reader: Reader::new(true),
            ready: false,
            language: (self.float_saved.as_ref()).map_or_else(Language::default, |s| s.language),
            pinned: true,
            exposed: false,
            restart: false,
            returning: false,
            serial,
            handle: None,
            view: None,
        });
        self.load_meeting_float(cx);
        self.open_float_window(serial, window.bounds(), cx);
        cx.notify();
    }

    fn open_float_window(&mut self, serial: u64, near: Bounds<Pixels>, cx: &mut Context<'_, Self>) {
        let displays: Vec<Bounds<Pixels>> =
            cx.displays().iter().map(|d| d.visible_bounds()).collect();
        let primary = cx.primary_display().map(|d| d.visible_bounds());
        let saved = self.float_saved.as_ref().map(|saved| &saved.bounds);
        let bounds = meeting_float::opening_bounds(saved, near, &displays, primary);
        self.float_moved(bounds);
        let (shell, mode) = (cx.entity(), cx.theme().mode);
        cx.spawn(async move |this, cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Mkrew transcript".into()),
                    appears_transparent: true,
                    traffic_light_position: None,
                }),
                window_min_size: Some(size(
                    px(theme::MEETING_FLOAT_MIN_WIDTH),
                    px(theme::MEETING_FLOAT_MIN_HEIGHT),
                )),
                // Topmost from its creation: Windows ignores a later wish for a window that
                // never had the keyboard (ADR 0150).
                kind: gpui::WindowKind::PopUp,
                // The user goes on typing in the call app.
                focus: false,
                is_minimizable: false,
                ..Default::default()
            };
            let opened = cx.open_window(options, |window, cx| {
                // Before the first words are drawn. Read here: it may have changed since the press.
                let hide = shell.read(cx).hide_from_sharing;
                let exposed = hide && !mkrew_ui::desktop::set_hidden_from_capture(window, true);
                mkrew_ui::desktop::add_resize_border(window);
                theme::refresh(mode, window, cx);
                cx.new(|cx| FloatWindow::new(&shell, exposed, window, cx))
            });
            match opened {
                Ok(handle) => {
                    let _ = handle.update(cx, |root, window, cx| {
                        let (exposed, view) = (root.exposed, cx.entity_id());
                        let handle = window.window_handle();
                        let kept = this.update(cx, |shell, cx| {
                            let float = (shell.meeting_float.as_mut())
                                .filter(|float| float.serial == serial);
                            let Some(float) = float else {
                                return false;
                            };
                            float.exposed = exposed;
                            float.handle = Some(handle);
                            float.view = Some(view);
                            cx.notify();
                            true
                        });
                        // Closed while it was opening.
                        if !kept.unwrap_or(false) {
                            window.remove_window();
                        }
                    });
                }
                Err(error) => {
                    let _ = this.update(cx, |shell, cx| {
                        tracing::warn!("cannot open the floating transcript: {error:#}");
                        if (shell.meeting_float.as_ref()).is_some_and(|f| f.serial == serial) {
                            shell.meeting_float = None;
                        }
                        shell.toast_error(
                            format!("Cannot open the floating transcript: {error:#}"),
                            cx,
                        );
                    });
                }
            }
        })
        .detach();
    }

    pub(crate) fn close_meeting_float(&mut self, cx: &mut Context<'_, Self>) {
        let Some(float) = self.meeting_float.take() else {
            return;
        };
        if let Some(handle) = float.handle {
            // The window may be the one that asked: it is busy until this update ends.
            cx.defer(move |cx| {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            });
        }
        cx.notify();
    }

    /// The meeting's pane comes to the front, also out of the tray, and the window closes.
    fn meeting_float_to_pane(&mut self, cx: &mut Context<'_, Self>) {
        let Some(float) = &self.meeting_float else {
            return;
        };
        let (project, meeting) = (float.meeting.project_id, float.meeting.id);
        let host = (self.space_of(project)).map_or_else(|| self.primary_host(), HostId::Space);
        // In Mkrew's window, never in this one: `host_of` does not know it.
        self.in_window(host, cx, move |shell, window, cx| {
            if shell.space_visible(host) {
                window.activate_window();
            } else {
                shell.restore_window(window, cx);
            }
            // Mkrew is in front by now: a toast shows only there.
            if !shell.sidebar.projects().iter().any(|p| p.id == project) {
                let said = "Cannot show the meeting: its workspace is not listed.";
                return shell.toast_error(said, cx);
            }
            if shell.connection.is_none() && shell.pane_of_meeting(project, meeting).is_none() {
                let said = "Cannot show the meeting: Mkrew is not connected.";
                return shell.toast_error(said, cx);
            }
            if let Some(float) = &mut shell.meeting_float {
                float.returning = true;
            }
            shell.open_meeting_of(project, meeting, window, cx);
            shell.finish_float_return(cx);
        });
    }

    /// Closes the window that goes back to the pane, once there is one. A new pane comes with a
    /// later `sync_meetings`.
    pub(crate) fn finish_float_return(&mut self, cx: &mut Context<'_, Self>) {
        let shown = (self.meeting_float.as_ref())
            .filter(|float| float.returning)
            .and_then(|float| self.pane_of_meeting(float.meeting.project_id, float.meeting.id));
        if shown.is_some() {
            self.close_meeting_float(cx);
        }
    }

    /// No pane could be made in `project`: the window stays. Whether it was waiting for one.
    pub(crate) fn float_return_failed(&mut self, project: Ulid) -> bool {
        (self.meeting_float.as_mut())
            .filter(|float| float.meeting.project_id == project)
            .is_some_and(|float| std::mem::take(&mut float.returning))
    }

    fn float_moved(&mut self, bounds: Bounds<Pixels>) {
        let Some(float) = &self.meeting_float else {
            return;
        };
        self.float_saved = Some(SavedFloat {
            bounds: window_place::to_saved(bounds),
            language: float.language,
        });
        self.windows_dirty = true;
    }

    /// Redraws the window; a notify of `Shell` would paint every terminal too (ADR 0118).
    pub(crate) fn notify_meeting_float(&self, cx: &mut Context<'_, Self>) {
        if let Some(view) = self.meeting_float.as_ref().and_then(|float| float.view) {
            App::notify(cx, view);
        }
    }

    pub(crate) fn load_meeting_float(&mut self, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let Some(float) = &mut self.meeting_float else {
            return;
        };
        let (opening, meeting) = (float.serial, float.meeting.id);
        float.reader.retry.started();
        let serial = float.reader.transcript.start_load();
        let call = connection.request(Request::MeetingGet(MeetingRef { id: meeting }));
        // Not tied to a window: this one may close before the answer.
        cx.spawn(async move |this, cx| {
            let detail = db_view::reply_of::<MeetingDetail>(call.await);
            let _ = this.update(cx, |shell, cx| {
                shell.float_loaded((opening, meeting), serial, detail, cx);
            });
        })
        .detach();
    }

    fn float_loaded(
        &mut self,
        asked: (u64, Ulid),
        serial: u32,
        detail: Result<MeetingDetail, Failure>,
        cx: &mut Context<'_, Self>,
    ) {
        // Each reader counts its reads from 1: the opening tells a closed window's answer apart.
        let float =
            (self.meeting_float.as_mut()).filter(|float| (float.serial, float.meeting.id) == asked);
        let Some(float) = float else {
            return;
        };
        let reader = &mut float.reader;
        match detail {
            Ok(detail) => {
                if !reader.transcript.loaded(serial, detail.segments) {
                    return;
                }
                reader.error = None;
                reader.reset_rows();
                float.meeting = detail.meeting;
                float.ready = true;
            }
            Err(Failure { code, message }) => {
                if !reader.transcript.load_failed(serial) {
                    return;
                }
                if code == Some(ErrorCode::NotFound) {
                    return self.close_meeting_float(cx);
                }
                reader.error = Some(message);
                reader.retry.failed(Instant::now());
            }
        }
        self.notify_meeting_float(cx);
    }

    /// `[meeting] hide_from_sharing` as the file says now; an open window follows at once.
    pub(crate) fn apply_hide_from_sharing(&mut self, hide: bool, cx: &mut Context<'_, Self>) {
        if std::mem::replace(&mut self.hide_from_sharing, hide) == hide {
            return;
        }
        let Some(handle) = self.meeting_float.as_ref().and_then(|float| float.handle) else {
            return;
        };
        let this = cx.entity().downgrade();
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                let done = mkrew_ui::desktop::set_hidden_from_capture(window, hide);
                let _ = this.update(cx, |shell, cx| {
                    if let Some(float) = &mut shell.meeting_float {
                        float.exposed = hide && !done;
                    }
                    shell.notify_meeting_float(cx);
                });
            });
        });
    }
}

/// Drawing and input.
impl Shell {
    fn float_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(float) = &mut self.meeting_float else {
            return;
        };
        let used = match event.keystroke.key.as_str() {
            "tab" => {
                if event.keystroke.modifiers.shift {
                    window.focus_prev(cx);
                } else {
                    window.focus_next(cx);
                }
                true
            }
            "escape" => float.reader.clear_selection(),
            _ => float.reader.key(&event.keystroke, cx),
        };
        if used {
            cx.stop_propagation();
            self.notify_meeting_float(cx);
        }
    }

    fn next_float_language(&mut self, cx: &mut Context<'_, Self>) {
        let Some(float) = &mut self.meeting_float else {
            return;
        };
        float.language = float.language.next();
        // The cell it was in may not be shown any more.
        float.reader.selecting = None;
        let language = float.language;
        if let Some(saved) = &mut self.float_saved {
            saved.language = language;
            self.windows_dirty = true;
        }
        self.notify_meeting_float(cx);
    }

    fn render_meeting_float(
        &self,
        focus: &FocusHandle,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let theme = &cx.theme().clone();
        let root = div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .font_family(theme.ui_font_family.clone())
            .bg(rgb(theme.surface))
            .text_color(rgb(theme.text))
            .line_height(relative(theme::UI_LINE_HEIGHT));
        let Some(float) = &self.meeting_float else {
            return root.into_any_element();
        };
        let reader = &float.reader;
        let live = self.live.is_live(float.meeting.id);
        let column = Column::new(
            theme::MEETING_TRANSCRIPT_WIDTH,
            f32::from(window.viewport_size().width),
        );
        let silent = reader.transcript.rows().is_empty() && reader.transcript.pending().is_empty();
        let body = if float.ready && !silent {
            let (id, layout) = (ReaderId::Float, RowLayout::Stacked(float.language));
            self.meeting_transcript(id, reader, live, layout, column, theme, window, cx)
        } else if let Some(error) = reader.error.as_ref().filter(|_| !float.ready) {
            failed(
                theme,
                "Cannot load this meeting",
                error,
                Self::float_retry(theme, cx),
            )
        } else if !float.ready {
            filling(theme, "Loading…")
        } else if live {
            filling(theme, "Listening. Words show up here as people speak.")
        } else {
            filling(theme, "No words were transcribed.")
        };
        root.track_focus(focus)
            .on_key_down(cx.listener(Self::float_key))
            .child(self.float_header(float, live, theme, cx))
            .children(self.float_notices(float, live, theme, cx))
            .child(div().flex_1().min_h_0().flex().flex_col().child(body))
            .into_any_element()
    }

    fn float_retry(theme: &Theme, cx: &mut Context<'_, Self>) -> gpui::Stateful<gpui::Div> {
        secondary_button("meeting-float-retry", "Try again", theme)
            .flex_none()
            .focusable_bordered(theme)
            .on_press(
                true,
                cx.listener(|shell, _, _, cx| {
                    if let Some(float) = &mut shell.meeting_float {
                        float.reader.error = None;
                    }
                    shell.load_meeting_float(cx);
                    shell.notify_meeting_float(cx);
                }),
            )
    }

    fn float_header(
        &self,
        float: &MeetingFloat,
        live: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let color = if self.connection.is_some() {
            theme.text_muted
        } else {
            theme.text_disabled
        };
        let length = meeting_view::length_ms(&float.meeting, status::now_ms());
        // The whole left part moves the window; the buttons are beside it, not in it.
        let name = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .items_center()
            .gap(px(space::S))
            .window_control_area(WindowControlArea::Drag)
            .children(live.then(|| status_dot(theme.status_exited, false)))
            .child(
                div()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(font_size::BODY)
                    .font_weight(FontWeight(weight::SEMIBOLD))
                    .child(SharedString::from(float.meeting.title.clone())),
            )
            .child(
                div()
                    .flex_none()
                    .font_features(tabular_digits())
                    .text_size(font_size::META)
                    .text_color(rgb(color))
                    .child(meeting_view::clock_label(length)),
            );
        div()
            .flex_none()
            .h(theme::rems_px(theme::TITLE_BAR_HEIGHT))
            .pl(px(space::L))
            .pr(px(space::S))
            .flex()
            .items_center()
            .gap(px(space::XS))
            .border_b(px(theme::BORDER_WIDTH))
            .border_color(rgb(theme.divider))
            .child(name)
            .children(self.float_controls(float, theme, cx))
    }

    fn float_controls(
        &self,
        float: &MeetingFloat,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Vec<gpui::AnyElement> {
        let live = (self.live.live()).filter(|live| live.meeting.id == float.meeting.id);
        let translated =
            live.is_some_and(|live| live.translate) || float.reader.transcript.has_translation();
        let language = translated.then(|| {
            secondary_button("meeting-float-language", float.language.label(), theme)
                .flex_none()
                .whitespace_nowrap()
                .focusable_bordered(theme)
                .tooltip(tooltip(theme, float.language.tip(), ""))
                .on_press(
                    true,
                    cx.listener(|shell, _, _, cx| shell.next_float_language(cx)),
                )
                .into_any_element()
        });
        let pin_tip = if float.pinned {
            "Stop keeping on top"
        } else {
            "Keep on top"
        };
        let pin = toggle_icon_button("meeting-float-pin", Icon::Pin, float.pinned, theme)
            .focus_stop(theme)
            .tooltip(tooltip(theme, pin_tip, ""))
            .on_press(
                true,
                cx.listener(|shell, _, window, cx| {
                    if let Some(float) = &mut shell.meeting_float {
                        float.pinned = !float.pinned;
                        mkrew_ui::desktop::set_topmost(window, float.pinned);
                    }
                    shell.notify_meeting_float(cx);
                }),
            );
        let back = icon_button("meeting-float-back", Icon::PanelRight, theme)
            .focus_stop(theme)
            .tooltip(tooltip(theme, "Back to the pane", ""))
            .on_press(
                true,
                cx.listener(|shell, _, _, cx| shell.meeting_float_to_pane(cx)),
            );
        let close = icon_button("meeting-float-close", Icon::X, theme)
            .focus_stop(theme)
            .tooltip(tooltip(theme, "Close. The meeting goes on.", ""))
            .on_press(
                true,
                cx.listener(|shell, _, _, cx| shell.close_meeting_float(cx)),
            );
        (language.into_iter())
            .chain([
                pin.into_any_element(),
                back.into_any_element(),
                close.into_any_element(),
            ])
            .collect()
    }

    /// The lines over the words. A problem is solved in the pane: its line goes there.
    fn float_notices(
        &self,
        float: &MeetingFloat,
        live: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Vec<gpui::AnyElement> {
        let problem = (self.live.live().filter(|_| live))
            .and_then(|live| problems_of(live).into_iter().next())
            .map(|(_, problem)| problem.text);
        let line = |text: SharedString| {
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(space::S))
                .px(px(space::L))
                .py(px(space::S))
                .child(meta_line(theme, text).flex_1().min_w_0())
        };
        // As the pane draws a problem: the icon, and words that read on the tint.
        let warning = |text: SharedString| {
            div()
                .flex_none()
                .flex()
                .items_start()
                .gap(px(space::S))
                .px(px(space::L))
                .py(px(space::S))
                .bg(rgb(theme.warning_bg))
                .text_size(font_size::META)
                .text_color(rgb(theme.text))
                .child(icon_svg(
                    Icon::CircleAlert,
                    theme::ICON_SIZE_SMALL,
                    theme.status_needs_input,
                ))
                .child(div().flex_1().min_w_0().child(text))
        };
        // Before the first read the reason fills the window.
        let unread = float.reader.error.clone().filter(|_| float.ready);
        meeting_float::notices(
            self.connection.is_some(),
            live,
            float.exposed,
            unread,
            problem,
        )
        .into_iter()
        .map(|notice| match notice {
            Notice::NotConnected => line("Not connected".into()).into_any_element(),
            Notice::Exposed => {
                warning("People can see this window if you share your screen.".into())
                    .into_any_element()
            }
            Notice::Unread(error) => warning(error.into())
                .items_center()
                .child(Self::float_retry(theme, cx))
                .into_any_element(),
            Notice::Ended => line("Meeting ended".into())
                .child(
                    secondary_button("meeting-float-open", "Open meeting", theme)
                        .flex_none()
                        .focusable_bordered(theme)
                        .on_press(
                            true,
                            cx.listener(|shell, _, _, cx| shell.meeting_float_to_pane(cx)),
                        ),
                )
                .into_any_element(),
            Notice::Problem(text) => warning(text.into())
                .id("meeting-float-problem")
                .focus_stop(theme)
                .pressable_on(Look::Row, theme.warning_bg, theme)
                .tooltip(tooltip(theme, "Open the pane to fix this", ""))
                .on_press(
                    true,
                    cx.listener(|shell, _, _, cx| shell.meeting_float_to_pane(cx)),
                )
                .into_any_element(),
        })
        .collect()
    }
}
