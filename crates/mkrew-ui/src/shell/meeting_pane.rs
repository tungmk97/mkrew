//! Drawing the Meeting pane (ADR 0132): the list of a workspace, one meeting's transcript, and
//! the pane's keys.

use std::ops::Range;

use gpui::{ClipboardItem, ElementId, KeyDownEvent, relative};
use mkrew_protocol::{Meeting, MeetingSource, MeetingState};
use mkrew_ui::dialog_focus::{self, Nav};
use mkrew_ui::field::caret_text;
use mkrew_ui::meeting_view::{self, Focus, ListEnter, Page};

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

/// The two columns of a row; without `right` the one column, at a readable width.
fn columns(left: gpui::AnyElement, right: Option<gpui::AnyElement>) -> gpui::Div {
    let one = right.is_none();
    div()
        .flex()
        .items_start()
        .gap(px(space::XL))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .when(one, |el| {
                    el.max_w(px(
                        theme::CHAT_COLUMN_WIDTH - 2.0 * theme::CHAT_COLUMN_PADDING
                    ))
                })
                .child(left),
        )
        .children(right.map(|right| div().flex_1().min_w_0().child(right)))
}

/// The pane's centered column: every header, row and message of a page has the same edges.
#[derive(Clone, Copy)]
struct Column {
    max: f32,
    pad: f32,
}

impl Column {
    /// `width` is the pane's: a narrow one spends less on its sides, as the Database pane does.
    fn new(max: f32, width: f32) -> Self {
        let pad = if meeting_view::is_narrow(width) {
            space::L
        } else {
            theme::CHAT_COLUMN_PADDING
        };
        Self { max, pad }
    }

    fn wrap(self, el: impl IntoElement) -> gpui::Div {
        div().w_full().flex().justify_center().child(
            div()
                .w_full()
                .max_w(px(self.max))
                .px(px(self.pad))
                .child(el),
        )
    }

    /// A header of at least `height` (the Database pane's where there is one line); a title
    /// being edited may wrap and make it taller.
    fn header(self, height: f32, content: gpui::Div) -> gpui::Div {
        self.wrap(
            content
                .min_h(theme::rems_px(height))
                .flex()
                .items_center()
                .gap(px(space::S)),
        )
        .flex_none()
    }
}

const LIST_HEADER: f32 = theme::CONTROL_HEIGHT + 2.0 * space::S;
/// Two lines: the title and when.
const MEETING_HEADER: f32 = theme::CONTROL_HEIGHT + 2.0 * space::M;

/// Whether the list has rows under its view that it does not follow to.
fn more_below(rows: &gpui::ListState) -> bool {
    !rows.is_following_tail()
        && rows.max_offset_for_scrollbar().y + rows.scroll_px_offset_for_scrollbar().y > px(1.)
}

/// A centered message that fills what the header leaves.
fn filling(theme: &Theme, sentence: impl Into<SharedString>) -> gpui::Div {
    message(theme, None, sentence.into(), None).flex_1()
}

/// A view that could not be read: what failed, why, and `retry`.
fn failed(
    theme: &Theme,
    title: &'static str,
    error: &str,
    retry: gpui::Stateful<gpui::Div>,
) -> gpui::Div {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(space::M))
        .p(px(space::XL))
        .child(
            div()
                .text_size(font_size::EMPTY_TITLE)
                .font_weight(FontWeight(weight::SEMIBOLD))
                .text_color(rgb(theme.text))
                .child(title),
        )
        .child(error_note(error.to_owned(), theme).max_w(px(theme::READABLE_WIDTH)))
        .child(div().mt(px(space::XS)).child(retry))
}

impl Shell {
    /// The Meeting pane, drawn inside `pane_frame`.
    pub(crate) fn render_meeting_pane(
        &self,
        id: Ulid,
        width: f32,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let Some(ui) = self.meetings.get(&id) else {
            let sentence = if self.meetings_available() {
                "Opening…"
            } else {
                "Meetings work only on Windows, in this computer's own window."
            };
            return message(theme, None, sentence.into(), None)
                .size_full()
                .into_any_element();
        };
        let body = match ui.page {
            Page::List => self.meeting_list(id, ui, width, theme, window, cx),
            Page::Setup => self.meeting_setup_page(id, width, theme, cx),
            Page::Meeting(_) => self.meeting_page(id, ui, width, theme, window, cx),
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
        width: f32,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let page = div().flex_1().min_h_0().flex().flex_col();
        let column = Column::new(theme::CHAT_COLUMN_WIDTH, width);
        let new_meeting = |key: Option<String>, cx: &mut Context<'_, Self>| {
            primary_button("meeting-new", "New meeting", key, theme)
                .focus_stop_filled(theme)
                .on_press(
                    true,
                    cx.listener(move |shell, _, window, cx| {
                        shell.show_meeting_setup(id, window, cx);
                    }),
                )
        };
        // A workspace without meetings has nothing to search: the one action stands alone.
        if (ui.list.as_ref()).is_some_and(|l| l.is_empty_workspace(ui.search.as_str())) {
            return page.child(
                empty_state(
                    theme,
                    Some(Icon::Captions),
                    Some("No meetings yet"),
                    "Transcribe a call and read it in Vietnamese.".into(),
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
        let page = page.child(column.header(
            LIST_HEADER,
            div().child(search).child(new_meeting(None, cx)),
        ));
        let Some(listed) = &ui.list else {
            return page.child(filling(theme, "Loading…"));
        };
        if let Err(error) = &listed.result {
            let retry = secondary_button("meeting-list-retry", "Try again", theme)
                .focusable_bordered(theme)
                .on_press(
                    true,
                    cx.listener(move |shell, _, window, cx| {
                        shell.load_meeting_list(id, window, cx);
                        shell.keep_meeting_keyboard(id, window, cx);
                    }),
                );
            return page.child(failed(theme, "Cannot load the meetings", error, retry));
        }
        let count = listed.meetings().len();
        if count == 0 {
            // The empty answer to no query, while a search is typed: that one is on its way.
            if listed.query.is_empty() {
                return page.child(filling(theme, "Searching…"));
            }
            let sentence = format!("No meeting matches “{}”.", listed.query);
            return page.child(
                filling(theme, sentence).child(
                    secondary_button("meeting-search-clear", "Clear search (Esc)", theme)
                        .focusable_bordered(theme)
                        .on_press(
                            true,
                            cx.listener(move |shell, _, window, cx| {
                                shell.clear_meeting_search(id, window, cx);
                            }),
                        ),
                ),
            );
        }
        page.child(
            gpui::uniform_list(
                "meeting-list",
                count,
                cx.processor(move |shell, range: Range<usize>, _, cx| {
                    let theme = cx.theme().clone();
                    shell.meeting_list_rows(id, range, column, &theme, cx)
                }),
            )
            .track_scroll(&ui.list_scroll)
            .flex_1()
            .min_h_0()
            .pb(px(space::L)),
        )
    }

    fn meeting_list_rows(
        &self,
        pane: Ulid,
        range: Range<usize>,
        column: Column,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Vec<gpui::Div> {
        let Some(ui) = self.meetings.get(&pane) else {
            return Vec::new();
        };
        let now = status::now_ms();
        let meetings = ui.list.as_ref().map_or(&[][..], |l| l.meetings());
        (range.clone().zip(meetings.get(range).unwrap_or_default()))
            .map(|(ix, meeting)| {
                let picked = ui.cursor == Some(ix);
                let row = self.meeting_list_row(pane, ix, meeting, picked, now, theme, cx);
                column.wrap(row).pb(px(space::XS))
            })
            .collect()
    }

    fn clear_meeting_search(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(ui) = self.meetings.get_mut(&id) {
            ui.search.clear();
            self.meeting_search_edited(id, window, cx);
            self.keep_meeting_keyboard(id, window, cx);
            cx.notify();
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
            .focus_stop(theme)
            // The arrow, not its box, stands on the text edge below.
            .ml(px(-space::S))
            .tooltip(tooltip(theme, "Back to meetings", "Esc"))
            .on_press(
                true,
                cx.listener(move |shell, _, window, cx| shell.show_meeting_list(pane, window, cx)),
            )
    }

    /// The New meeting form. Its fields come with the live meeting.
    fn meeting_setup_page(
        &self,
        id: Ulid,
        width: f32,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let column = Column::new(theme::CHAT_COLUMN_WIDTH, width);
        div().flex_1().flex().flex_col().child(
            column.header(
                LIST_HEADER,
                div().child(self.meeting_back_button(id, theme, cx)).child(
                    div()
                        .font_weight(FontWeight(weight::MEDIUM))
                        .text_color(rgb(theme.text))
                        .child("New meeting"),
                ),
            ),
        )
    }

    fn meeting_page(
        &self,
        id: Ulid,
        ui: &MeetingUi,
        width: f32,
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
        // One width for every meeting, so that nothing moves when its translation arrives.
        let column = Column::new(theme::MEETING_TRANSCRIPT_WIDTH, width);
        let page = page.child(self.meeting_header(id, ui, open, column, theme, window, cx));
        if open.gone {
            return page.child(
                filling(theme, "This meeting was deleted.").child(
                    secondary_button("meeting-gone-back", "Back to meetings", theme)
                        .focusable_bordered(theme)
                        .on_press(
                            true,
                            cx.listener(move |shell, _, window, cx| {
                                shell.show_meeting_list(id, window, cx);
                            }),
                        ),
                ),
            );
        }
        let retry = |cx: &mut Context<'_, Self>| {
            let meeting = open.meeting.id;
            secondary_button("meeting-retry", "Try again", theme)
                .focusable_bordered(theme)
                .on_press(
                    true,
                    cx.listener(move |shell, _, window, cx| {
                        shell.load_meeting(id, meeting, window, cx);
                        shell.keep_meeting_keyboard(id, window, cx);
                    }),
                )
        };
        if !ready {
            return page.child(match &open.error {
                Some(error) => failed(theme, "Cannot load this meeting", error, retry(cx)),
                None => filling(theme, "Loading…"),
            });
        }
        // A later read failed: the rows stay.
        let page = page.children(open.error.as_ref().map(|error| {
            column
                .wrap(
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
        let heads = column
            .wrap(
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
            .child(self.meeting_transcript(id, open, two, column, theme, cx))
    }

    #[allow(clippy::too_many_arguments)]
    fn meeting_header(
        &self,
        id: Ulid,
        ui: &MeetingUi,
        open: &OpenMeeting,
        column: Column,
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
            // A long title wraps while edited: the caret never leaves the field.
            .flex()
            .flex_col()
            .justify_center()
            .text_size(font_size::CARD_TITLE)
            .font_weight(FontWeight(weight::SEMIBOLD))
            .when(focused, |el| {
                el.child(self.typing(&ui.focus, Self::meeting_key_down, cx))
            })
            .on_mouse_down_out(cx.listener(move |shell, _, window, cx| {
                shell.end_meeting_title(id, true, window, cx);
            }))
            .into_any_element()
        } else {
            // A meeting that came from the list says when at once.
            let meta = (open.meeting.started_at != 0).then(|| {
                meeting_view::summary_line(&open.meeting, status::now_ms(), &chrono::Local)
            });
            let name = SharedString::from(open.meeting.title.clone());
            let title = div()
                .id("meeting-title")
                .max_w_full()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis()
                .rounded(px(radius::SMALL))
                .border(px(theme::BORDER_WIDTH))
                .border_color(gpui::transparent_black())
                .text_size(font_size::CARD_TITLE)
                .font_weight(FontWeight(weight::SEMIBOLD))
                .text_color(rgb(theme.text));
            // Not ready, it is a plain title: a disabled look would fade it on every open.
            let title = if ready {
                title
                    .focusable_bordered(theme)
                    .pressable(Look::Text, true, theme)
                    .tooltip(tooltip(theme, &format!("Rename \"{name}\""), ""))
                    .on_press(
                        true,
                        cx.listener(move |shell, _, window, cx| {
                            shell.edit_meeting_title(id, window, cx);
                        }),
                    )
            } else {
                title
            };
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .items_start()
                .child(title.child(name))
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
            icon_button("meeting-delete", Icon::Trash2, theme)
                .focus_stop(theme)
                .tooltip(tooltip(theme, "Delete this meeting", ""))
                .on_press(
                    true,
                    cx.listener(move |shell, _, window, cx| {
                        shell.delete_meeting(id, meeting, &name, window, cx);
                    }),
                )
        });
        column.header(
            MEETING_HEADER,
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
        column: Column,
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
                at.child(
                    column.wrap(
                        div().flex().justify_end().child(
                            // A fill of its own: it lies over the words.
                            div()
                                .rounded(px(radius::MEDIUM))
                                .border(px(theme::BORDER_WIDTH))
                                .border_color(gpui::rgba(theme.layer[1]))
                                .bg(rgb(theme.surface_raised))
                                .child(button),
                        ),
                    ),
                )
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
                            shell.meeting_row(id, ix, two, column, &row_theme, cx)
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
        column: Column,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let Some(open) = self.meetings.get(&pane).and_then(|ui| ui.open.as_ref()) else {
            return div().into_any_element();
        };
        let rows = open.transcript.rows();
        let Some(s) = rows.get(ix) else {
            return self.meeting_tail(open, two, column, theme);
        };
        let time = meeting_view::clock_label(s.start_ms);
        if let Some(mark) = meeting_view::mark_text(s.kind) {
            if meeting_view::repeats_mark(rows, ix) {
                return div().into_any_element();
            }
            return column
                .wrap(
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
        let top = if head.is_some() { space::L } else { space::S };
        column
            .wrap(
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
    fn meeting_tail(
        &self,
        open: &OpenMeeting,
        two: bool,
        column: Column,
        theme: &Theme,
    ) -> gpui::AnyElement {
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
            let top = if head.is_some() { space::L } else { space::S };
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
        column
            .wrap(div().pb(px(space::XL)).children(texts))
            .into_any_element()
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
        // A button of the pane has the keyboard: Enter and Space click it, not the page.
        let on_control = !ui.focus.is_focused(window);
        match dialog_focus::nav(keystroke, on_control, true) {
            Nav::Move(forward) => {
                self.meeting_tab(id, forward, window, cx);
                cx.stop_propagation();
                cx.notify();
                return;
            }
            Nav::Absorb => return cx.stop_propagation(),
            Nav::Pass => {}
        }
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

    /// Tab and Shift+Tab inside the pane, in the order the eye reads: the list's search field
    /// (no focus handle of its own), then the buttons. Past either end the pane has the keyboard.
    fn meeting_tab(
        &mut self,
        id: Ulid,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.end_meeting_title(id, true, window, cx);
        let Some(ui) = self.meetings.get_mut(&id) else {
            return;
        };
        let typed = ui.search.as_str();
        let searchable = ui.page == Page::List
            && !(ui.list.as_ref()).is_some_and(|l| l.is_empty_workspace(typed));
        let on_root = ui.focus.is_focused(window);
        if searchable && forward && on_root && ui.field != Focus::Search {
            ui.field = Focus::Search;
            return;
        }
        ui.field = Focus::None;
        if forward {
            window.focus_next(cx);
        } else {
            window.focus_prev(cx);
        }
        if !ui.focus.contains_focused(window, cx) {
            window.focus(&ui.focus, cx);
            if searchable && !forward && !on_root {
                ui.field = Focus::Search;
            }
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
        let count = ui.list.as_ref().map_or(0, |l| l.meetings().len());
        let box_shown =
            !(ui.list.as_ref()).is_some_and(|l| l.is_empty_workspace(ui.search.as_str()));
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
                ui.list_scroll
                    .scroll_to_item(next, gpui::ScrollStrategy::Nearest);
                true
            }
            "enter" => {
                let typed = ui.search.as_str();
                match meeting_view::list_enter(ui.list.as_ref(), typed, ui.cursor) {
                    ListEnter::Open(meeting) => self.open_meeting(id, meeting, window, cx),
                    ListEnter::Search => self.load_meeting_list(id, window, cx),
                    ListEnter::NewMeeting => self.show_meeting_setup(id, window, cx),
                    ListEnter::Nothing => {}
                }
                true
            }
            "delete" if !searching => {
                let meeting = (ui.cursor)
                    .zip(ui.list.as_ref())
                    .and_then(|(at, list)| list.meetings().get(at))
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
                    self.clear_meeting_search(id, window, cx);
                    true
                }
            }
            "/" if plain && !searching && box_shown => {
                self.focus_meeting_search(id, window, cx);
                true
            }
            _ if find && box_shown => {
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
