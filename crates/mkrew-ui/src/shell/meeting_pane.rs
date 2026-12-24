//! Drawing the Meeting pane (ADR 0132): the list of a workspace, one meeting's transcript, and
//! the pane's keys.

use gpui::{ClipboardItem, ElementId, KeyDownEvent, relative};
use mkrew_protocol::{Meeting, MeetingSource, MeetingState};
use mkrew_ui::field::caret_text;
use mkrew_ui::meeting_view::{self, Focus, Page};

use super::chat_view::page_column;
use super::meeting::{MeetingUi, OpenMeeting};
use crate::*;

const COLUMNS: [&str; 2] = ["English", "Vietnamese"];

/// Who spoke and when; shown where `meeting_view` says so.
fn head_line(name: String, time: Option<String>, me: bool, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(space::S))
        .text_size(font_size::META)
        .child(
            div()
                .font_weight(FontWeight(weight::MEDIUM))
                .text_color(rgb(if me { theme.accent } else { theme.text_muted }))
                .child(name),
        )
        .children(time.map(|time| div().text_color(rgb(theme.text_subtle)).child(time)))
}

/// The two columns of a row; without `two` the one column.
fn columns(left: gpui::AnyElement, right: Option<gpui::AnyElement>) -> gpui::Div {
    div()
        .flex()
        .items_start()
        .gap(px(space::XL))
        .child(div().flex_1().min_w_0().child(left))
        .children(right.map(|right| div().flex_1().min_w_0().child(right)))
}

fn column_width(two: bool) -> f32 {
    if two {
        theme::MEETING_TRANSCRIPT_WIDTH
    } else {
        theme::CHAT_COLUMN_WIDTH
    }
}

/// A row of the pane's centered column; its inner edges are the same everywhere.
fn centered(max: f32, el: impl IntoElement) -> gpui::Div {
    page_column(el, Some(max), false)
}

/// One height for every header of the pane, the Database pane's.
fn header(max: f32, content: gpui::Div) -> gpui::Div {
    centered(
        max,
        content
            .h(theme::rems_px(theme::CONTROL_HEIGHT + 2.0 * space::S))
            .flex()
            .items_center()
            .gap(px(space::S)),
    )
    .flex_none()
}

/// Whether the list has rows under its view that it does not follow to.
fn more_below(rows: &gpui::ListState) -> bool {
    !rows.is_following_tail()
        && rows.max_offset_for_scrollbar().y + rows.scroll_px_offset_for_scrollbar().y > px(1.)
}

/// A centered message that fills what the header leaves.
fn filling(theme: &Theme, sentence: impl Into<SharedString>) -> gpui::Div {
    message(theme, None, sentence.into(), None).flex_1()
}

impl Shell {
    /// The Meeting pane, drawn inside `pane_frame`.
    pub(crate) fn render_meeting_pane(
        &self,
        id: Ulid,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let Some(ui) = self.meetings.get(&id) else {
            let sentence = if self.meetings_available() {
                "Opening…"
            } else {
                "Meetings work on this computer's own window, on Windows."
            };
            return message(theme, None, sentence.into(), None)
                .size_full()
                .into_any_element();
        };
        let body = match ui.page {
            Page::List => self.meeting_list(id, ui, theme, window, cx),
            Page::Setup => self.meeting_setup_page(id, theme, cx),
            Page::Meeting(_) => self.meeting_page(id, ui, theme, window, cx),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .font_family(theme.ui_font_family.clone())
            .bg(rgb(theme.surface))
            .track_focus(&ui.focus)
            .on_key_down(cx.listener(Self::meeting_key_down))
            .child(body)
            .into_any_element()
    }

    fn meeting_list(
        &self,
        id: Ulid,
        ui: &MeetingUi,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let page = div().flex_1().min_h_0().flex().flex_col();
        let searching = !ui.search.as_str().trim().is_empty();
        let new_meeting = |key: Option<String>, cx: &mut Context<'_, Self>| {
            primary_button("meeting-new", "New meeting", key, theme).on_press(
                true,
                cx.listener(move |shell, _, window, cx| shell.show_meeting_setup(id, window, cx)),
            )
        };
        // A workspace without meetings has nothing to search: the one action stands alone.
        if !searching && matches!(&ui.list, Some(Ok(list)) if list.is_empty()) {
            return page.child(
                empty_state(
                    theme,
                    Some(Icon::Captions),
                    Some("No meetings yet"),
                    "Transcribe a call and read it in Vietnamese while it runs.".into(),
                    None,
                )
                .flex_1()
                .child(
                    div()
                        .mt(px(space::XS))
                        .child(new_meeting(Some("↵".into()), cx)),
                ),
            );
        }
        let focused = ui.focus.is_focused(window) && ui.field == Focus::Search;
        let field = caret_field_bare(
            "meeting-search",
            &ui.search,
            "Search titles, words and notes",
            focused,
            theme,
            cx,
            move |shell, caret| {
                if let Some(ui) = shell.meetings.get_mut(&id) {
                    ui.search.click(caret.at, caret.extend, caret.clicks);
                }
            },
        )
        .relative()
        .whitespace_nowrap()
        .overflow_hidden()
        .text_ellipsis()
        .when(focused, |el| {
            el.child(self.typing(&ui.focus, Self::meeting_key_down, cx))
        })
        .on_click(cx.listener(move |shell, _, window, cx| {
            shell.focus_meeting_search(id, window, cx);
        }))
        .on_mouse_down_out(cx.listener(move |shell, _, _, cx| {
            if let Some(ui) = shell.meetings.get_mut(&id)
                && ui.field == Focus::Search
            {
                ui.field = Focus::None;
                cx.notify();
            }
        }));
        let search = search_box(field, None, focused, theme).flex_1().min_w_0();
        let head = header(
            theme::CHAT_COLUMN_WIDTH,
            div().child(search).child(new_meeting(None, cx)),
        );
        let page = page.child(head);
        match &ui.list {
            None => page.child(filling(theme, "Loading…")),
            Some(Err(error)) => page.child(filling(theme, error.clone()).child(
                secondary_button("meeting-list-retry", "Try again", theme).on_press(
                    true,
                    cx.listener(move |shell, _, window, cx| {
                        shell.load_meeting_list(id, window, cx);
                    }),
                ),
            )),
            Some(Ok(list)) if list.is_empty() => page.child(filling(theme, "No meeting matches.")),
            Some(Ok(list)) => {
                let now = status::now_ms();
                let rows: Vec<_> = (list.iter().enumerate())
                    .map(|(ix, meeting)| {
                        let picked = ui.cursor == Some(ix);
                        centered(
                            theme::CHAT_COLUMN_WIDTH,
                            self.meeting_list_row(id, ix, meeting, picked, now, theme, cx),
                        )
                        .flex_none()
                    })
                    .collect();
                page.child(
                    div()
                        .id("meeting-list")
                        .flex_1()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .gap(px(space::XS))
                        .pb(px(space::L))
                        .overflow_y_scroll()
                        .track_scroll(&ui.list_scroll)
                        .children(rows),
                )
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn meeting_list_row(
        &self,
        pane: Ulid,
        ix: usize,
        meeting: &Meeting,
        picked: bool,
        now: i64,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let group = SharedString::from(format!("meeting-row-{ix}"));
        let live = meeting.state == MeetingState::Live;
        let meta = meeting_view::summary_line(meeting, now, &chrono::Local);
        let id = meeting.id;
        let title = SharedString::from(meeting.title.clone());
        let delete = (!live).then(|| {
            let title = title.clone();
            row_action(
                SharedString::from(format!("meeting-row-delete-{ix}")),
                "Delete",
                theme,
            )
            .when(!picked, |el| {
                el.invisible()
                    .group_hover(group.clone(), |style| style.visible())
            })
            .tooltip(tooltip(theme, "Delete this meeting", "Del"))
            .on_press(
                true,
                cx.listener(move |shell, _, window, cx| {
                    cx.stop_propagation();
                    shell.delete_meeting(pane, id, &title, window, cx);
                }),
            )
        });
        list_row(ElementId::from(("meeting", ix)), picked, theme)
            .group(group)
            .py(px(space::S))
            .gap(px(space::M))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .font_weight(FontWeight(weight::MEDIUM))
                            .child(title),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(space::S))
                            .children(live.then(|| status_dot(theme.status_exited, false)))
                            .child(meta_line(theme, meta.into())),
                    ),
            )
            .children(delete)
            .on_press(
                true,
                cx.listener(move |shell, _, window, cx| {
                    if let Some(ui) = shell.meetings.get_mut(&pane) {
                        ui.cursor = Some(ix);
                    }
                    shell.open_meeting(pane, id, window, cx);
                }),
            )
    }

    fn meeting_back_button(
        &self,
        pane: Ulid,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        icon_button("meeting-back", Icon::ArrowLeft, theme)
            .tooltip(tooltip(theme, "Back to meetings", "Esc"))
            .on_press(
                true,
                cx.listener(move |shell, _, window, cx| shell.show_meeting_list(pane, window, cx)),
            )
    }

    /// The New meeting form. Its fields come with the live meeting.
    fn meeting_setup_page(&self, id: Ulid, theme: &Theme, cx: &mut Context<'_, Self>) -> gpui::Div {
        div().flex_1().flex().flex_col().child(header(
            theme::CHAT_COLUMN_WIDTH,
            div().child(self.meeting_back_button(id, theme, cx)).child(
                div()
                    .font_weight(FontWeight(weight::MEDIUM))
                    .text_color(rgb(theme.text))
                    .child("New meeting"),
            ),
        ))
    }

    fn meeting_page(
        &self,
        id: Ulid,
        ui: &MeetingUi,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let page = div().flex_1().min_h_0().flex().flex_col();
        let Some(open) = &ui.open else {
            return page;
        };
        let ready = open.notes.is_ready();
        // ponytail: a live meeting shows the columns once a translation came; its `translate`
        // switch decides from the start when the live page reads it.
        let two = open.transcript.has_translation();
        let max = column_width(two);
        let page = page.child(self.meeting_header(id, ui, open, max, theme, window, cx));
        if open.gone {
            return page.child(filling(theme, "This meeting was deleted.").child(
                secondary_button("meeting-gone-back", "Back to meetings", theme).on_press(
                    true,
                    cx.listener(move |shell, _, window, cx| {
                        shell.show_meeting_list(id, window, cx);
                    }),
                ),
            ));
        }
        let retry = |cx: &mut Context<'_, Self>| {
            let meeting = open.meeting.id;
            secondary_button("meeting-retry", "Try again", theme).on_press(
                true,
                cx.listener(move |shell, _, window, cx| {
                    shell.load_meeting(id, meeting, window, cx);
                }),
            )
        };
        if !ready {
            return page.child(match &open.error {
                Some(error) => filling(theme, error.clone()).child(retry(cx)),
                None => filling(theme, "Loading…"),
            });
        }
        // A later read failed: the rows stay.
        let page = page.children(open.error.as_ref().map(|error| {
            centered(
                max,
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S))
                    .pb(px(space::S))
                    .child(error_note(error.clone(), theme).flex_1().min_w_0())
                    .child(retry(cx)),
            )
            .flex_none()
        }));
        if open.transcript.rows().is_empty() && open.transcript.pending().is_empty() {
            let sentence = if open.meeting.state == MeetingState::Live {
                "Listening. Words show up here as people speak."
            } else {
                "No words were transcribed."
            };
            return page.child(filling(theme, sentence));
        }
        let heads = centered(
            max,
            columns(
                div().child(COLUMNS[0]).into_any_element(),
                two.then(|| div().child(COLUMNS[1]).into_any_element()),
            )
            .pb(px(space::S))
            .border_b(px(theme::BORDER_WIDTH))
            .border_color(rgb(theme.divider))
            .text_size(font_size::OVERLINE)
            .font_weight(FontWeight(weight::SEMIBOLD))
            .text_color(rgb(theme.text_subtle)),
        )
        .flex_none()
        .pt(px(space::S));
        page.when(two, |el| el.child(heads))
            .child(self.meeting_transcript(id, open, two, theme, cx))
    }

    #[allow(clippy::too_many_arguments)]
    fn meeting_header(
        &self,
        id: Ulid,
        ui: &MeetingUi,
        open: &OpenMeeting,
        max: f32,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let ready = open.notes.is_ready() && !open.gone;
        let live = open.meeting.state == MeetingState::Live;
        let title = if let Some(input) = &open.title {
            let focused = ui.focus.is_focused(window) && ui.field == Focus::Title;
            caret_field(
                "meeting-title-field",
                input,
                "Title",
                focused,
                theme,
                cx,
                move |shell, caret| {
                    let open = (shell.meetings.get_mut(&id)).and_then(|ui| ui.open.as_mut());
                    if let Some(input) = open.and_then(|open| open.title.as_mut()) {
                        input.click(caret.at, caret.extend, caret.clicks);
                    }
                },
            )
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .whitespace_nowrap()
            .when(focused, |el| {
                el.child(self.typing(&ui.focus, Self::meeting_key_down, cx))
            })
            .on_mouse_down_out(cx.listener(move |shell, _, window, cx| {
                shell.end_meeting_title(id, true, window, cx);
            }))
            .into_any_element()
        } else {
            let meta = ready.then(|| {
                meeting_view::summary_line(&open.meeting, status::now_ms(), &chrono::Local)
            });
            let name = SharedString::from(open.meeting.title.clone());
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .items_start()
                .child(
                    div()
                        .id("meeting-title")
                        .max_w_full()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .rounded(px(radius::SMALL))
                        .text_size(font_size::CARD_TITLE)
                        .font_weight(FontWeight(weight::SEMIBOLD))
                        .text_color(rgb(theme.text))
                        .pressable(Look::Text, ready, theme)
                        .when(ready, |el| {
                            el.tooltip(tooltip(theme, &format!("Rename \"{name}\""), ""))
                        })
                        .child(name)
                        .on_press(
                            ready,
                            cx.listener(move |shell, _, window, cx| {
                                shell.edit_meeting_title(id, window, cx);
                            }),
                        ),
                )
                .children(meta.map(|meta| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::S))
                        .children(live.then(|| status_dot(theme.status_exited, false)))
                        .child(meta_line(theme, meta.into()))
                }))
                .into_any_element()
        };
        let delete = (ready && !live).then(|| {
            let (meeting, name) = (open.meeting.id, open.meeting.title.clone());
            danger_button("meeting-delete", "Delete", theme).on_press(
                true,
                cx.listener(move |shell, _, window, cx| {
                    shell.delete_meeting(id, meeting, &name, window, cx);
                }),
            )
        });
        header(
            max,
            div()
                .child(self.meeting_back_button(id, theme, cx))
                .child(title)
                .children(delete),
        )
    }

    fn meeting_transcript(
        &self,
        id: Ulid,
        open: &OpenMeeting,
        two: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let shell = cx.entity().downgrade();
        let row_theme = theme.clone();
        let rows = open.rows.clone();
        let below = more_below(&rows);
        let measured = rows.clone();
        let jump = below.then(|| {
            let follow = cx.listener(move |shell: &mut Self, _: &gpui::ClickEvent, _, cx| {
                let open = (shell.meetings.get(&id)).and_then(|ui| ui.open.as_ref());
                if let Some(open) = open {
                    open.rows.set_follow_mode(gpui::FollowMode::Tail);
                }
                cx.notify();
            });
            let at = div().absolute().left_0().right_0().bottom(px(space::S));
            if open.meeting.state == MeetingState::Live {
                at.flex().justify_center().child(
                    secondary_button("meeting-back-to-live", "Back to live", theme)
                        .on_press(true, follow),
                )
            } else {
                // Where the transcript panes have it: at the column's end.
                let button = scroll_end_button("meeting-scroll-end", theme)
                    .tooltip(tooltip(theme, "Scroll to the end", "End"))
                    .on_press(true, follow);
                at.child(centered(
                    column_width(two),
                    div().flex().justify_end().child(
                        // A fill of its own: it lies over the words.
                        div()
                            .rounded(px(radius::MEDIUM))
                            .border(px(theme::BORDER_WIDTH))
                            .border_color(gpui::rgba(theme.layer[1]))
                            .bg(rgb(theme.surface_raised))
                            .child(button),
                    ),
                ))
            }
        });
        div()
            .flex_1()
            .min_h_0()
            .relative()
            .child(
                gpui::list(rows.clone(), move |ix, _, cx| {
                    shell
                        .update(cx, |shell, cx| {
                            shell.meeting_row(id, ix, two, &row_theme, cx)
                        })
                        .unwrap_or_else(|_| div().into_any_element())
                })
                .size_full(),
            )
            // The list knows its height only once laid out: the button was built before that.
            .child(
                canvas(
                    move |_, window, _| {
                        if more_below(&measured) != below {
                            window.request_animation_frame();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_0(),
            )
            .child(scrollbar::bar(
                scrollbar::Source::List(rows),
                Rc::clone(&open.rows_drag),
                theme,
            ))
            .children(jump)
    }

    fn meeting_row(
        &self,
        pane: Ulid,
        ix: usize,
        two: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let Some(open) = self.meetings.get(&pane).and_then(|ui| ui.open.as_ref()) else {
            return div().into_any_element();
        };
        let max = column_width(two);
        let rows = open.transcript.rows();
        let Some(s) = rows.get(ix) else {
            return self.meeting_tail(open, two, theme);
        };
        let time = meeting_view::clock_label(s.start_ms);
        if let Some(mark) = meeting_view::mark_text(s.kind) {
            return centered(
                max,
                meta_line(theme, format!("{mark} · {time}").into())
                    .flex()
                    .justify_center()
                    .py(px(space::M))
                    .text_color(rgb(theme.text_subtle)),
            )
            .into_any_element();
        }
        let me = s.source == MeetingSource::Me;
        let head = meeting_view::shows_head(rows, ix)
            .then(|| head_line(meeting_view::speaker_label(s), Some(time), me, theme));
        let color = if me { theme.text_muted } else { theme.text };
        let left = self.meeting_text(open, pane, s.seq, false, &s.text, theme, cx);
        // An empty cell keeps the columns of a "Me" row.
        let right = two.then(|| match &s.translation {
            Some(text) => self.meeting_text(open, pane, s.seq, true, text, theme, cx),
            None => div().into_any_element(),
        });
        let top = if head.is_some() { space::L } else { space::XS };
        centered(
            max,
            div()
                .pt(px(top))
                .flex()
                .flex_col()
                .gap(px(space::XS))
                .children(head)
                .child(
                    columns(left, right)
                        .text_size(font_size::BODY)
                        .line_height(relative(theme::doc::CHAT_LINE_HEIGHT))
                        .text_color(rgb(color)),
                ),
        )
        .into_any_element()
    }

    /// The words that are not final, where their rows will be, and the space under the last row.
    fn meeting_tail(&self, open: &OpenMeeting, two: bool, theme: &Theme) -> gpui::AnyElement {
        let (rows, pending) = (open.transcript.rows(), open.transcript.pending());
        let texts = pending.iter().enumerate().map(|(ix, text)| {
            let head = meeting_view::pending_shows_head(rows, pending, ix).then(|| {
                head_line(
                    meeting_view::label(text.source, text.speaker.as_deref()),
                    None,
                    text.source == MeetingSource::Me,
                    theme,
                )
            });
            let top = if head.is_some() { space::L } else { space::XS };
            div()
                .pt(px(top))
                .flex()
                .flex_col()
                .gap(px(space::XS))
                .children(head)
                .child(
                    columns(
                        div().child(text.text.clone()).into_any_element(),
                        two.then(|| div().into_any_element()),
                    )
                    .text_size(font_size::BODY)
                    .line_height(relative(theme::doc::CHAT_LINE_HEIGHT))
                    .text_color(rgb(theme.text_subtle)),
                )
        });
        centered(column_width(two), div().pb(px(space::XL)).children(texts)).into_any_element()
    }

    /// One cell of a row, with its text selection; no caret.
    #[allow(clippy::too_many_arguments)]
    fn meeting_text(
        &self,
        open: &OpenMeeting,
        pane: Ulid,
        seq: u32,
        vietnamese: bool,
        text: &str,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let selected = (open.selecting.as_ref())
            .filter(|(s, v, _)| (*s, *v) == (seq, vietnamese))
            .map(|(.., input)| input);
        let (shown, layout) = caret_text(
            text,
            selected.map_or(0, Input::cursor),
            selected.and_then(Input::selection),
            "",
            false,
            theme,
        );
        let id = ElementId::from(("meeting-text", u64::from(seq) << 1 | u64::from(vietnamese)));
        let cell = div().id(id).cursor(CursorStyle::IBeam).child(shown);
        let text = text.to_owned();
        caret_mouse(cell, &cx.entity(), layout, move |shell, caret| {
            let open = (shell.meetings.get_mut(&pane)).and_then(|ui| ui.open.as_mut());
            let Some(open) = open else {
                return;
            };
            let here = matches!(&open.selecting, Some((s, v, _)) if (*s, *v) == (seq, vietnamese));
            if !here {
                // A drag that only passes over this cell does not move the selection here.
                if caret.extend {
                    return;
                }
                open.selecting = Some((seq, vietnamese, Input::from(text.as_str())));
            }
            if let Some((.., input)) = &mut open.selecting {
                input.click(caret.at, caret.extend, caret.clicks);
            }
        })
        .into_any_element()
    }

    fn focus_meeting_search(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(ui) = self.meetings.get_mut(&id) {
            ui.field = Focus::Search;
            window.focus(&ui.focus, cx);
            cx.notify();
        }
    }

    /// Every key of a focused Meeting pane. Esc goes one step back: the selection, then the
    /// field, then the list.
    pub(crate) fn meeting_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(id) = self.focused_meeting(window) else {
            return;
        };
        let Some(ui) = self.meetings.get_mut(&id) else {
            return;
        };
        let keystroke = &event.keystroke;
        let used = match ui.page {
            Page::List => self.meeting_list_key(id, keystroke, window, cx),
            Page::Setup => {
                let back = keystroke.key == "escape";
                if back {
                    self.show_meeting_list(id, window, cx);
                }
                back
            }
            Page::Meeting(_) => self.meeting_page_key(id, keystroke, window, cx),
        };
        if used {
            cx.stop_propagation();
            cx.notify();
        }
    }

    fn meeting_list_key(
        &mut self,
        id: Ulid,
        keystroke: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some(ui) = self.meetings.get_mut(&id) else {
            return false;
        };
        let count = match &ui.list {
            Some(Ok(list)) => list.len(),
            _ => 0,
        };
        let plain = !keystroke.modifiers.modified();
        let find = keystroke.key == "f" && keystroke.modifiers.secondary();
        let searching = ui.field == Focus::Search;
        match keystroke.key.as_str() {
            "up" | "down" if count > 0 => {
                let next = match (ui.cursor, keystroke.key.as_str()) {
                    (None, _) => 0,
                    (Some(at), "up") => at.saturating_sub(1),
                    (Some(at), _) => (at + 1).min(count - 1),
                };
                ui.cursor = Some(next);
                ui.list_scroll.scroll_to_item(next);
                true
            }
            "enter" => {
                let meeting = (ui.list.as_ref())
                    .and_then(|list| list.as_ref().ok())
                    .and_then(|list| list.get(ui.cursor.unwrap_or(0)))
                    .map(|meeting| meeting.id);
                let none_yet = count == 0 && ui.search.as_str().is_empty() && ui.list.is_some();
                if let Some(meeting) = meeting {
                    self.open_meeting(id, meeting, window, cx);
                } else if none_yet {
                    self.show_meeting_setup(id, window, cx);
                }
                true
            }
            "delete" if !searching => {
                let meeting = (ui.cursor)
                    .zip(ui.list.as_ref().and_then(|list| list.as_ref().ok()))
                    .and_then(|(at, list)| list.get(at))
                    .filter(|meeting| meeting.state != MeetingState::Live)
                    .map(|meeting| (meeting.id, meeting.title.clone()));
                if let Some((meeting, title)) = meeting {
                    self.delete_meeting(id, meeting, &title, window, cx);
                }
                true
            }
            "escape" => {
                if ui.search.as_str().is_empty() {
                    std::mem::replace(&mut ui.field, Focus::None) != Focus::None
                } else {
                    ui.search.clear();
                    self.meeting_search_edited(id, window, cx);
                    true
                }
            }
            "/" if plain && !searching => {
                self.focus_meeting_search(id, window, cx);
                true
            }
            _ if find => {
                ui.search.select_all();
                self.focus_meeting_search(id, window, cx);
                true
            }
            _ if searching => {
                let Some(edit) = field_edit(keystroke, cx) else {
                    return false;
                };
                let before = ui.search.as_str().to_owned();
                edit.apply(&mut ui.search, cx);
                if ui.search.as_str() != before {
                    self.meeting_search_edited(id, window, cx);
                }
                true
            }
            _ => false,
        }
    }

    fn meeting_page_key(
        &mut self,
        id: Ulid,
        keystroke: &gpui::Keystroke,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some(ui) = self.meetings.get_mut(&id) else {
            return false;
        };
        let editing = ui.field == Focus::Title;
        let Some(open) = &mut ui.open else {
            return false;
        };
        if editing {
            match keystroke.key.as_str() {
                "enter" => self.end_meeting_title(id, true, window, cx),
                "escape" => self.end_meeting_title(id, false, window, cx),
                _ => {
                    let (Some(edit), Some(input)) = (field_edit(keystroke, cx), &mut open.title)
                    else {
                        return false;
                    };
                    edit.apply(input, cx);
                }
            }
            return true;
        }
        let line = px(theme::CHAT_SCROLL_STEP);
        let page = open.rows.viewport_bounds().size.height;
        match keystroke.key.as_str() {
            "escape" => {
                // A plain click leaves an empty selection behind: that is no step to go back.
                let selected = (open.selecting.take())
                    .is_some_and(|(.., input)| input.selected_text().is_some());
                if !selected {
                    self.show_meeting_list(id, window, cx);
                }
            }
            "c" if keystroke.modifiers.secondary() => {
                let selected = (open.selecting.as_ref()).and_then(|(.., i)| i.selected_text());
                let Some(selected) = selected else {
                    return false;
                };
                cx.write_to_clipboard(ClipboardItem::new_string(selected.to_owned()));
            }
            "up" => open.rows.scroll_by(-line),
            "down" => open.rows.scroll_by(line),
            "pageup" => open.rows.scroll_by(-page),
            "pagedown" => open.rows.scroll_by(page),
            "home" => open.rows.scroll_to(gpui::ListOffset::default()),
            "end" => open.rows.set_follow_mode(gpui::FollowMode::Tail),
            _ => return false,
        }
        true
    }
}
