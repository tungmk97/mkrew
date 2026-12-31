//! Drawing the Meeting pane (ADR 0132): the list of a workspace, one meeting's transcript, and
//! the pane's keys.

use std::ops::Range;

use gpui::{ElementId, HighlightStyle, KeyDownEvent, StyledText, relative};
use mkrew_protocol::{
    LiveMeeting, Meeting, MeetingSetParams, MeetingSource, MeetingState, PendingText,
};
use mkrew_ui::db_connect::{mask, unmask_at};
use mkrew_ui::dialog_focus::{self, Nav};
use mkrew_ui::field::selection_bg;
use mkrew_ui::meeting_float::{self, Cell as TextCell};
use mkrew_ui::meeting_view::{self, Fix, Focus, ListEnter, LiveHeader, Page, Setup, Tab, Work};
use mkrew_ui::task_dialog::DialogKey;
use mkrew_ui::voice;

use super::meeting::{MeetingUi, OpenMeeting};
use super::meeting_reader::{Reader, ReaderId, RowLayout};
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

/// Unfinished words that will be a row of their own, drawn where that row will be.
fn meeting_unfinished(
    text: &PendingText,
    head: bool,
    two: bool,
    column: Column,
    theme: &Theme,
) -> gpui::Div {
    let head = head.then(|| {
        head_line(
            meeting_view::label(text.source, text.speaker.as_deref()),
            Some(meeting_view::clock_label(text.start_ms)),
            text.source == MeetingSource::Me,
            theme,
        )
    });
    let top = if head.is_some() { space::L } else { space::S };
    column.wrap(
        div()
            .pt(px(top))
            .flex()
            .flex_col()
            .gap(px(space::XS))
            .children(head)
            .child(
                columns(
                    div()
                        .child(text.text.trim_start().to_owned())
                        .into_any_element(),
                    two.then(|| div().into_any_element()),
                )
                .text_size(font_size::BODY)
                .line_height(relative(theme::doc::CHAT_LINE_HEIGHT))
                .text_color(rgb(theme.text_subtle)),
            ),
    )
}

/// The label of a field of the form.
fn caption(text: &'static str, theme: &Theme) -> gpui::Div {
    div()
        .text_size(font_size::META)
        .font_weight(FontWeight(weight::MEDIUM))
        .text_color(rgb(theme.text_dim))
        .child(text)
}

/// A quiet sentence under a field.
fn hint(text: &'static str, theme: &Theme) -> gpui::Div {
    div()
        .text_size(font_size::META)
        .text_color(rgb(theme.text_subtle))
        .child(text)
}

/// One field of the form: caption (with `word` at its right end), control, hint.
fn labelled(
    name: &'static str,
    word: Option<&'static str>,
    control: impl IntoElement,
    note: Option<gpui::Div>,
    theme: &Theme,
) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(space::XS))
        .child(
            div()
                .flex()
                .justify_between()
                .child(caption(name, theme))
                .children(word.map(|word| {
                    div()
                        .text_size(font_size::META)
                        .text_color(rgb(theme.text_muted))
                        .child(word)
                })),
        )
        .child(control)
        .children(note)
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
pub(super) struct Column {
    max: f32,
    pad: f32,
}

impl Column {
    /// `width` is the pane's: a narrow one spends less on its sides, as the Database pane does.
    pub(super) fn new(max: f32, width: f32) -> Self {
        let pad = if meeting_view::is_narrow(width) {
            space::L
        } else {
            theme::CHAT_COLUMN_PADDING
        };
        Self { max, pad }
    }

    pub(super) fn wrap(self, el: impl IntoElement) -> gpui::Div {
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
pub(crate) const MEETING_HEADER: f32 = theme::CONTROL_HEIGHT + 2.0 * space::M;

/// The second row of a narrow meeting header, as high whatever it holds.
fn second_row() -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap(px(space::L))
        .h(theme::rems_px(theme::CONTROL_HEIGHT))
        .mb(px(space::S))
}

/// Whether the list has rows under its view that it does not follow to.
fn more_below(rows: &gpui::ListState) -> bool {
    !rows.is_following_tail()
        && rows.max_offset_for_scrollbar().y + rows.scroll_px_offset_for_scrollbar().y > px(1.)
}

/// The lines over the list are `height` high: its first row keeps that much room above itself,
/// so that they never cover words for good. `true` when that changed.
fn make_room(rows: &gpui::ListState, room: &Cell<gpui::Pixels>, height: gpui::Pixels) -> bool {
    let before = room.replace(height);
    if before == height {
        return false;
    }
    let top = rows.logical_scroll_top();
    rows.remeasure_items(0..1);
    // Scrolled into the first row: the words stay where they are.
    if !rows.is_following_tail() && top.item_ix == 0 && top.offset_in_item > px(0.) {
        rows.scroll_to(gpui::ListOffset {
            item_ix: 0,
            offset_in_item: (top.offset_in_item + height - before).max(px(0.)),
        });
    }
    true
}

/// A centered message that fills what the header leaves.
pub(super) fn filling(theme: &Theme, sentence: impl Into<SharedString>) -> gpui::Div {
    message(theme, None, sentence.into(), None).flex_1()
}

/// What is wrong with the sources of `live`.
pub(super) fn problems_of(live: &LiveMeeting) -> Vec<(MeetingSource, meeting_view::Problem)> {
    meeting_view::problems(&live.sources, |source| match source {
        MeetingSource::Client => !live.output.is_empty(),
        MeetingSource::Me => !live.input.is_empty(),
    })
}

/// A view that could not be read: what failed, why, and `retry`.
pub(super) fn failed(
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
            Page::Setup => self.meeting_setup_page(id, ui, width, theme, window, cx),
            Page::Meeting(_) => self.meeting_page(id, ui, width, theme, window, cx),
        };
        // The title and the notes share the pane's focus: what the input method was composing
        // in one must not be erased from the other.
        if ui.typed_in.replace(ui.field) != ui.field {
            self.ime_marked.forget();
        }
        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .font_family(theme.ui_font_family.clone())
            .bg(rgb(theme.surface))
            .track_focus(&ui.focus)
            .on_key_down(cx.listener(Self::meeting_key_down))
            // A press moves the caret or leaves the field (Shift+click too): what was being
            // composed is done. A drag is no press.
            .capture_any_mouse_down(cx.listener(|shell, _, _, _| shell.ime_marked.forget()))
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
        // A workspace without meetings has nothing to search. Keywords matter before the
        // first one already.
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
                        .flex()
                        .items_center()
                        .gap(px(space::S))
                        .child(new_meeting(Some("↵".into()), cx))
                        .child(self.keywords_button(id, ui, false, theme, cx)),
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
        let compact = width < theme::MEETING_COMPACT_WIDTH;
        // While Enter does it, the button says so.
        let enter = (ui.list.as_ref())
            .is_some_and(|list| meeting_view::opens_form(list, ui.search.as_str(), ui.cursor))
            .then(|| "↵".to_owned());
        let page = page.child(
            column.header(
                LIST_HEADER,
                div()
                    .child(search)
                    .child(self.keywords_button(id, ui, compact, theme, cx))
                    .child(if compact {
                        icon_button("meeting-new", Icon::Plus, theme)
                            .focus_stop(theme)
                            .tooltip(tooltip(
                                theme,
                                "New meeting",
                                if enter.is_some() { "↵" } else { "" },
                            ))
                            .on_press(
                                true,
                                cx.listener(move |shell, _, window, cx| {
                                    shell.show_meeting_setup(id, window, cx);
                                }),
                            )
                            .into_any_element()
                    } else {
                        new_meeting(enter, cx).into_any_element()
                    }),
            ),
        );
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
        let actions = (!live).then(|| {
            let title = title.clone();
            let action = |name: &str, label: &'static str| {
                row_action(
                    SharedString::from(format!("meeting-row-{name}-{ix}")),
                    label,
                    theme,
                )
            };
            let text = action("text", "Text file")
                .tooltip(tooltip(theme, "Show as a text file in its folder", ""))
                .on_press(
                    true,
                    cx.listener(move |shell, _, _, cx| {
                        cx.stop_propagation();
                        shell.show_meeting_text(id, cx);
                    }),
                );
            let audio = action("audio", "Audio file")
                .tooltip(tooltip(theme, "Show the audio file in its folder", ""))
                .on_press(
                    true,
                    cx.listener(move |shell, _, _, cx| {
                        cx.stop_propagation();
                        shell.show_meeting_audio(id, cx);
                    }),
                );
            let delete = action("delete", "Delete")
                .tooltip(tooltip(theme, "Delete this meeting", "Del"))
                .on_press(
                    true,
                    cx.listener(move |shell, _, window, cx| {
                        cx.stop_propagation();
                        shell.delete_meeting(pane, id, &title, window, cx);
                    }),
                );
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(space::XS))
                .when(!picked, |el| {
                    el.invisible()
                        .group_hover(group.clone(), |style| style.visible())
                })
                .child(text)
                .child(audio)
                .child(delete)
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
            .children(actions)
            .on_press(
                true,
                cx.listener(move |shell, _, window, cx| {
                    if let Some(ui) = shell.meetings.get_mut(&pane) {
                        ui.cursor = Some(ix);
                    }
                    shell.open_listed_meeting(pane, id, window, cx);
                }),
            )
    }

    /// Whether leaving the form is taken care of: a key being saved keeps it (its failure is
    /// said there), and one opened from a live meeting goes back to that meeting.
    fn leave_form(&mut self, id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) -> bool {
        let live = self.live.live().map(|live| live.meeting.id);
        let Some(setup) = (self.meetings.get(&id))
            .filter(|ui| ui.page == Page::Setup)
            .and_then(|ui| ui.setup.as_ref())
        else {
            return false;
        };
        if setup.busy == Some(Work::SaveKey) {
            return true;
        }
        let back = setup.returns_to(live);
        if let Some(meeting) = back {
            self.open_meeting(id, meeting, window, cx);
        }
        back.is_some()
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
                cx.listener(move |shell, _, window, cx| {
                    if !shell.leave_form(pane, window, cx) {
                        shell.show_meeting_list(pane, window, cx);
                    }
                }),
            )
    }

    /// The New meeting form: one calm column, in the order Tab walks it.
    fn meeting_setup_page(
        &self,
        id: Ulid,
        ui: &MeetingUi,
        width: f32,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let column = Column::new(theme::DIALOG_WIDTH, width);
        let live_meeting = self.live.live().map(|live| live.meeting.id);
        // Opened from a live meeting whose key was refused: that key is all there is to do.
        let back = (ui.setup.as_ref()).and_then(|setup| setup.returns_to(live_meeting));
        let page = div().flex_1().min_h_0().flex().flex_col().child(
            column.header(
                // As a meeting's: the arrow and the title stay when it starts.
                MEETING_HEADER,
                div().child(self.meeting_back_button(id, theme, cx)).child(
                    div()
                        .text_size(font_size::CARD_TITLE)
                        .font_weight(FontWeight(weight::SEMIBOLD))
                        .text_color(rgb(theme.text))
                        .child(if back.is_some() {
                            "Change API key"
                        } else {
                            "New meeting"
                        }),
                ),
            ),
        );
        let Some(setup) = &ui.setup else {
            return page;
        };
        if let Some(meeting) = back {
            let reason = setup.refusal(self.live.live().map(|live| live.meeting.title.as_str()));
            let to_meeting = secondary_button("meeting-open-live", "Back to the meeting", theme)
                .focusable_bordered(theme)
                .on_press(
                    true,
                    cx.listener(move |shell, _, window, cx| {
                        shell.open_meeting(id, meeting, window, cx);
                    }),
                );
            return page.child(
                column.wrap(
                    div()
                        .flex()
                        .flex_col()
                        .items_start()
                        .gap(px(space::L))
                        .py(px(space::L))
                        .child(
                            self.meeting_key_block(id, ui, setup, theme, window, cx)
                                .w_full(),
                        )
                        .children(reason.map(|reason| {
                            div()
                                .text_size(font_size::META)
                                .text_color(rgb(theme.text_muted))
                                .child(reason)
                        }))
                        .child(to_meeting),
                ),
            );
        }
        // The pane itself having the keyboard stands for the title: a new pane gets it there.
        let on_root = ui.focus.is_focused(window);
        let title_focused = on_root || ui.title_focus.is_focused(window);
        // A field without the keyboard shows no selection.
        let title = if title_focused {
            setup.title.clone()
        } else {
            Input::from(setup.title.as_str())
        };
        let title = caret_field(
            "meeting-setup-title",
            &title,
            "What is the meeting about?",
            title_focused,
            theme,
            cx,
            move |shell, caret| {
                if let Some(setup) = shell.meeting_setup_mut(id) {
                    setup.title.click(caret.at, caret.extend, caret.clicks);
                }
            },
        )
        .track_focus(&ui.title_focus)
        // A long title wraps: the caret and the ring stay whole.
        .flex()
        .flex_col()
        .justify_center()
        .when(title_focused, |el| {
            let focus = if on_root { &ui.focus } else { &ui.title_focus };
            el.child(self.typing(focus, Self::meeting_key_down, cx))
        });
        let ring = rgb(theme.focus_ring);
        let switch_row = |name: &'static str,
                          label: &'static str,
                          on: bool,
                          flip: fn(&mut Setup),
                          cx: &mut Context<'_, Self>| {
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::M))
                .child(
                    div()
                        .text_size(font_size::BODY)
                        .text_color(rgb(theme.text))
                        .child(label),
                )
                .child(
                    toggle(name, on, true, theme)
                        .tab_index(0)
                        .focus_visible(move |style| style.border_color(ring))
                        .on_press(
                            true,
                            cx.listener(move |shell, _, _, cx| {
                                if let Some(setup) = shell.meeting_setup_mut(id) {
                                    flip(setup);
                                    cx.notify();
                                }
                            }),
                        ),
                )
        };
        let translate_row = switch_row(
            "meeting-translate",
            "Translate to Vietnamese",
            setup.choices.translate,
            |setup| setup.choices.translate = !setup.choices.translate,
            cx,
        );
        let record_row = div()
            .flex()
            .flex_col()
            .gap(px(space::XS))
            .child(switch_row(
                "meeting-record",
                "Save the audio",
                setup.choices.record,
                |setup| setup.choices.record = !setup.choices.record,
                cx,
            ))
            .child(hint(
                "One WAV file with both sides, about 115 MB per hour. Ask the others first.",
                theme,
            ));
        let devices_failed = matches!(&setup.devices, Some(Err(_)));
        let device_error = match &setup.devices {
            Some(Err(error)) => Some(error.clone()),
            // A start that just failed for the same reason says it once, beside Start.
            _ if setup.probe_error == setup.error => None,
            _ => setup.probe_error.as_ref().map(|error| {
                let error = error.trim_end_matches('.');
                format!("Cannot listen to these devices: {error}. Mkrew tries again by itself.")
            }),
        };
        let device_error = device_error.map(|error| {
            let retry = secondary_button("meeting-devices-retry", "Try again", theme)
                .focusable_bordered(theme)
                .on_press(
                    true,
                    cx.listener(move |shell, _, window, cx| {
                        shell.load_meeting_devices(id, window, cx);
                        // The button may go with the error.
                        shell.focus_meeting_title_field(id, window, cx);
                    }),
                );
            div()
                .flex()
                .items_center()
                .gap(px(space::S))
                .child(error_note(error, theme).flex_1().min_w_0())
                .when(devices_failed, |el| el.child(retry))
        });
        let inner = width.min(column.max) - 2.0 * column.pad;
        let live = self.live.live().is_some();
        let device = |source: MeetingSource,
                      name: &'static str,
                      note: &'static str,
                      cx: &mut Context<'_, Self>| {
            let row = self.meeting_device_row(id, setup, source, inner, theme, cx);
            let sounding = self.live.sounding(source, std::time::Instant::now());
            let word = setup.meter_word(source, live, sounding);
            // A missing device is said where it is.
            let note = if setup.names(source).is_some() && !setup.connected(source) {
                hint("Not connected. Choose another device.", theme)
                    .text_color(rgb(theme.danger_text))
            } else {
                hint(note, theme)
            };
            labelled(name, word, row, Some(note), theme)
        };
        let form = div()
            .flex()
            .flex_col()
            .gap(px(space::L))
            .py(px(space::L))
            .child(labelled("Title", None, title, None, theme))
            .child(device(
                MeetingSource::Client,
                "Client sound",
                "Everything this device plays goes to Soniox, music too.",
                cx,
            ))
            .child(device(
                MeetingSource::Me,
                "Microphone",
                "Use headphones: with loudspeakers the microphone hears the client too.",
                cx,
            ))
            .children(device_error)
            .child(translate_row)
            .child(record_row)
            .children(
                setup
                    .key_open
                    .then(|| self.meeting_key_block(id, ui, setup, theme, window, cx)),
            );
        // Under the form, and always in sight: a short pane scrolls the form alone.
        let foot = div()
            .flex()
            .flex_col()
            .gap(px(space::M))
            .py(px(space::L))
            .border_t(px(theme::BORDER_WIDTH))
            .border_color(rgb(theme.divider))
            .children(setup.error.clone().map(|error| error_note(error, theme)))
            .child(self.meeting_start_row(id, ui, setup, theme, cx));
        page.child(
            div()
                .relative()
                .flex()
                .flex_col()
                .min_h_0()
                .child(
                    div()
                        .id("meeting-setup-body")
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&ui.setup_scroll)
                        .child(column.wrap(form)),
                )
                .child(scrollbar::bar(
                    scrollbar::Source::Handle(ui.setup_scroll.clone()),
                    Rc::clone(&ui.setup_drag),
                    theme,
                )),
        )
        .child(column.wrap(foot).flex_none())
    }

    fn meeting_setup_mut(&mut self, id: Ulid) -> Option<&mut Setup> {
        self.meetings.get_mut(&id)?.setup.as_mut()
    }

    fn focus_meeting_title_field(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(ui) = self.meetings.get(&id) {
            window.focus(&ui.title_focus, cx);
            cx.notify();
        }
    }

    /// A device's dropdown and, at the row's end, its meter.
    fn meeting_device_row(
        &self,
        id: Ulid,
        setup: &Setup,
        source: MeetingSource,
        column_inner: f32,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let (trigger_id, panel_id) = match source {
            MeetingSource::Client => ("meeting-device-client", "meeting-device-client-menu"),
            MeetingSource::Me => ("meeting-device-me", "meeting-device-me-menu"),
        };
        let open = self.meeting_menu == Some((id, source));
        let ready = setup.names(source).is_some();
        let label = if setup.devices.is_none() {
            "Checking…".into()
        } else {
            setup.device_label(source)
        };
        let trigger = dropdown_trigger(trigger_id, label, open, ready, theme)
            .h(theme::rems_px(theme::INPUT_HEIGHT))
            .when(ready, |el| el.tab_index(0))
            .focus_visible({
                let accent = rgb(theme.accent);
                move |style| style.border_color(accent)
            })
            .on_press(
                ready,
                cx.listener(move |shell, _, window, cx| {
                    shell.open_meeting_menu(id, source, window, cx);
                }),
            );
        // Only a probe of this form moves it: a live meeting's levels are not these devices'.
        let heard = ready
            && setup.connected(source)
            && setup.probe_error.is_none()
            && self.live.live().is_none();
        let levels = self.live.levels();
        let rms = match source {
            MeetingSource::Client => levels.client,
            MeetingSource::Me => levels.me,
        };
        let level = if heard { voice::meter(rms) } else { 0.0 };
        let color = if level > 0.0 {
            theme.accent
        } else {
            theme.text_disabled
        };
        div()
            .flex()
            .items_center()
            .gap(px(space::M))
            .child(div().flex_1().min_w_0().child(trigger).when(open, |el| {
                // As wide as the field: it stays in its pane.
                let meter = 7.0 * theme::VOICE_BAR_WIDTH + 6.0 * theme::VOICE_BAR_GAP + space::M;
                let state = MenuState {
                    width: (column_inner - meter).min(theme::MEETING_MENU_WIDTH),
                    ..self.menu_state()
                };
                el.child(render_menu(
                    state,
                    panel_id,
                    self.meeting_menu_rows(id, source),
                    None,
                    Place::Dropdown,
                    theme,
                    cx,
                ))
            }))
            .child(voice_meter(&voice::bars(level, None), rgb(color)).flex_none())
    }

    fn open_meeting_menu(
        &mut self,
        id: Ulid,
        source: MeetingSource,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.begin_menu(window, cx);
        self.meeting_menu = Some((id, source));
        self.finish_menu(window.last_input_was_keyboard(), window, cx);
        // A device plugged in since the form opened.
        self.load_meeting_devices(id, window, cx);
    }

    /// `Windows default`, then the devices; a chosen one that is gone stays, checked and off.
    pub(crate) fn meeting_menu_rows(&self, id: Ulid, source: MeetingSource) -> Rows {
        let ui = self.meetings.get(&id);
        if ui.is_some_and(|ui| ui.setup.is_none()) {
            return self.live_device_rows(ui.and_then(|ui| ui.open.as_ref()), source);
        }
        let setup = ui.and_then(|ui| ui.setup.as_ref());
        let Some((setup, names)) = setup.and_then(|s| Some((s, s.names(source)?))) else {
            return vec![MenuRow::Note("Checking the audio devices…".into())];
        };
        let chosen = setup.chosen(source);
        let item = |label: &str, name: &str| {
            let picked = name.to_owned();
            MenuItem::new(
                label.to_owned(),
                act(move |shell, window, cx| {
                    shell.pick_meeting_device(id, source, picked.clone(), window, cx);
                }),
            )
            .checked(chosen == name)
        };
        let mut rows = vec![item("Windows default", "").row(), MenuRow::Separator];
        rows.extend(names.iter().map(|name| item(name, name).row()));
        if !setup.connected(source) {
            let mut gone = item(&setup.device_label(source), chosen);
            gone.enabled = false;
            rows.push(gone.row());
        }
        rows
    }

    /// `Windows default`, then the devices: what takes over from the live meeting's lost one.
    fn live_device_rows(&self, open: Option<&OpenMeeting>, source: MeetingSource) -> Rows {
        let Some(devices) = open.and_then(|open| open.devices.as_ref()) else {
            return vec![MenuRow::Note("Checking the audio devices…".into())];
        };
        let (names, chosen) = match source {
            MeetingSource::Client => (&devices.outputs, self.live.live().map(|l| &l.output)),
            MeetingSource::Me => (&devices.inputs, self.live.live().map(|l| &l.input)),
        };
        let item = |label: &str, name: &str| {
            let picked = name.to_owned();
            MenuItem::new(
                label.to_owned(),
                act(move |shell, _, cx| {
                    let name = Some(picked.clone());
                    let params = match source {
                        MeetingSource::Client => MeetingSetParams {
                            output: name,
                            ..Default::default()
                        },
                        MeetingSource::Me => MeetingSetParams {
                            input: name,
                            ..Default::default()
                        },
                    };
                    shell.set_live_meeting(params, cx);
                }),
            )
            .checked(chosen.is_some_and(|chosen| chosen == name))
        };
        let mut rows = vec![item("Windows default", "").row(), MenuRow::Separator];
        rows.extend(names.iter().map(|name| item(name, name).row()));
        rows
    }

    /// There is no key, or the user wants another one.
    fn meeting_key_block(
        &self,
        id: Ulid,
        ui: &MeetingUi,
        setup: &Setup,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let focused = ui.key_focus.is_focused(window);
        let masked = mask(&setup.key);
        let masked = if focused {
            masked
        } else {
            Input::from(masked.as_str())
        };
        let field = caret_field(
            "meeting-key",
            &masked,
            "Paste the key",
            focused,
            theme,
            cx,
            move |shell, caret| {
                if let Some(setup) = shell.meeting_setup_mut(id) {
                    let at = unmask_at(setup.key.as_str(), caret.at);
                    setup.key.click(at, caret.extend, caret.clicks);
                }
            },
        )
        .track_focus(&ui.key_focus)
        // A long key wraps: the caret and the ring stay whole.
        .flex()
        .flex_col()
        .justify_center()
        .when(focused, |el| {
            el.child(self.typing(&ui.key_focus, Self::meeting_key_down, cx))
        });
        let typed = !setup.key.as_str().trim().is_empty();
        let idle = setup.busy.is_none();
        let has_key = matches!(&setup.devices, Some(Ok(d)) if d.has_key);
        let save_label = if setup.busy == Some(Work::SaveKey) {
            "Saving…"
        } else {
            "Save"
        };
        // Off, a button keeps its frame and size: the row does not move.
        let off = |id: &'static str, label: &'static str| {
            disabled_button(id, label, theme, false)
                .border(px(theme::BORDER_WIDTH))
                .border_color(gpui::rgba(theme.layer[1]))
                .font_weight(FontWeight(weight::MEDIUM))
                .min_w(px(theme::DIALOG_BUTTON_MIN_WIDTH))
                .justify_center()
        };
        let save = if idle && typed {
            secondary_button("meeting-key-save", save_label, theme)
                .min_w(px(theme::DIALOG_BUTTON_MIN_WIDTH))
                .justify_center()
                .focusable_bordered(theme)
                .on_press(
                    true,
                    cx.listener(move |shell, _, window, cx| {
                        shell.save_meeting_key(id, false, window, cx);
                        // The button is off while the key is saved.
                        shell.focus_meeting_key_field(id, window, cx);
                    }),
                )
        } else {
            off("meeting-key-save", save_label)
        };
        let test_label = if setup.busy == Some(Work::TestKey) {
            "Testing…"
        } else {
            "Test"
        };
        let test = if idle && (typed || has_key) {
            secondary_button("meeting-key-test", test_label, theme)
                .min_w(px(theme::DIALOG_BUTTON_MIN_WIDTH))
                .justify_center()
                .focusable_bordered(theme)
                .on_press(
                    true,
                    cx.listener(move |shell, _, window, cx| {
                        shell.test_meeting_key(id, window, cx);
                        shell.focus_meeting_key_field(id, window, cx);
                    }),
                )
        } else {
            off("meeting-key-test", test_label)
        };
        let get_key = quiet_button("meeting-key-get", "Get a key", theme)
            .text_size(font_size::META)
            .focus_stop(theme)
            .tooltip(tooltip(theme, "Open console.soniox.com", ""))
            .on_press(
                true,
                cx.listener(|_, _, _, cx| cx.open_url("https://console.soniox.com")),
            );
        let good = |words: &'static str| {
            div()
                .flex()
                .items_center()
                .gap(px(space::S))
                .text_size(font_size::META)
                .text_color(rgb(theme.success_text))
                .child(icon_svg(
                    Icon::Check,
                    theme::ICON_SIZE_SMALL,
                    theme.success_text,
                ))
                .child(words)
                .into_any_element()
        };
        let result = match &setup.tested {
            Some(Ok(())) => Some(good("The key works.")),
            Some(Err(error)) => Some(error_note(error.clone(), theme).into_any_element()),
            None => setup.key_saved.then(|| good("Key saved.")),
        };
        div()
            .flex()
            .flex_col()
            .gap(px(space::S))
            .p(px(space::M))
            .rounded(px(radius::CARD))
            .bg(rgb(theme.surface_raised))
            .border(px(theme::BORDER_WIDTH))
            .border_color(rgb(theme.divider))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(space::S))
                    .child(caption("Soniox API key", theme))
                    .child(get_key),
            )
            .child(hint(
                "Soniox turns the sound into text. The key stays in this computer's Windows Credential Manager.",
                theme,
            ))
            // On its own line: beside three buttons a half-width pane leaves it no room.
            .child(field)
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(space::S))
                    .child(save)
                    .child(test)
                    .children((has_key && setup.from_live.is_none()).then(|| {
                        // The block stays for the answer of a save or a test.
                        if !idle {
                            return off("meeting-key-cancel", "Cancel");
                        }
                        quiet_button("meeting-key-cancel", "Cancel", theme)
                            .focus_stop(theme)
                            .tooltip(tooltip(theme, "Keep the stored key", "Esc"))
                            .on_press(
                                true,
                                cx.listener(move |shell, _, window, cx| {
                                    shell.close_meeting_key_block(id, window, cx);
                                }),
                            )
                    })),
            )
            .children(result)
    }

    fn focus_meeting_key_field(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(ui) = self.meetings.get(&id) {
            window.focus(&ui.key_focus, cx);
            cx.notify();
        }
    }

    /// Start, and beside it why it does not work.
    fn meeting_start_row(
        &self,
        id: Ulid,
        ui: &MeetingUi,
        setup: &Setup,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let live = self.live.live();
        let reason = setup.refusal(live.map(|live| live.meeting.title.as_str()));
        let open_live = live.map(|live| {
            let meeting = live.meeting.id;
            secondary_button("meeting-open-live", "Open it", theme)
                .focusable_bordered(theme)
                .on_press(
                    true,
                    cx.listener(move |shell, _, window, cx| {
                        shell.open_meeting(id, meeting, window, cx);
                    }),
                )
        });
        let label = if setup.busy == Some(Work::Start) {
            "Starting…"
        } else {
            "Start"
        };
        let start = if reason.is_none() && setup.busy.is_none() {
            primary_button("meeting-start", label, Some("↵".into()), theme)
                .focus_stop_filled(theme)
                .on_press(
                    true,
                    cx.listener(move |shell, _, window, cx| {
                        shell.start_meeting(id, window, cx);
                        // The button is off while the meeting starts.
                        shell.focus_meeting_title_field(id, window, cx);
                    }),
                )
        } else {
            disabled_button("meeting-start", label, theme, true)
                .min_w(px(theme::DIALOG_BUTTON_MIN_WIDTH))
                .justify_center()
        };
        // Where no reason has to stand: a thing done perhaps once a year.
        let title = live.map(|live| live.meeting.title.as_str());
        let replace = setup.replace_offered(title).then(|| {
            div().flex().child(
                quiet_button("meeting-key-replace", "Replace API key", theme)
                    // The words, not the box, stand on the text edge.
                    .ml(px(-(space::M + theme::BORDER_WIDTH)))
                    .text_size(font_size::META)
                    .focus_stop(theme)
                    .track_focus(&ui.replace_focus)
                    .on_press(
                        true,
                        cx.listener(move |shell, _, window, cx| {
                            if let Some(ui) = shell.meetings.get_mut(&id)
                                && let Some(setup) = &mut ui.setup
                            {
                                setup.key_open = true;
                                window.focus(&ui.key_focus, cx);
                                cx.notify();
                            }
                        }),
                    ),
            )
        });
        div()
            .flex()
            .items_center()
            .justify_end()
            .gap(px(space::M))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_size(font_size::META)
                    .text_color(rgb(theme.text_muted))
                    .children(reason)
                    .children(replace),
            )
            .children(open_live)
            .child(start)
    }

    /// Cancel and Esc of the key block, offered while a key is stored.
    fn close_meeting_key_block(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let live = self.live.live().map(|live| live.meeting.title.as_str());
        if let Some(ui) = self.meetings.get_mut(&id)
            && let Some(setup) = &mut ui.setup
            && setup.close_key_block()
        {
            // "Replace API key" is not there while a reason is: the title takes the keyboard.
            let back = if setup.replace_offered(live) {
                &ui.replace_focus
            } else {
                &ui.title_focus
            };
            window.focus(back, cx);
            cx.notify();
        }
    }

    /// Keys of the form: Esc leaves, Enter starts (saves in the key field), the rest types.
    fn meeting_setup_key(
        &mut self,
        id: Ulid,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if event.keystroke.key == "escape" && self.leave_form(id, window, cx) {
            return true;
        }
        let Some(ui) = self.meetings.get_mut(&id) else {
            return false;
        };
        let keystroke = &event.keystroke;
        let in_key = ui.key_focus.is_focused(window);
        let closable = (ui.setup.as_ref()).is_some_and(|setup| {
            setup.key_open && matches!(&setup.devices, Some(Ok(d)) if d.has_key)
        });
        match keystroke.key.as_str() {
            // One step back: the key block first, then the form.
            "escape" if closable => self.close_meeting_key_block(id, window, cx),
            "escape" => self.show_meeting_list(id, window, cx),
            "enter" if !keystroke.modifiers.modified() => {
                // The Enter that opened the form, held, must not start.
                if !event.is_held {
                    let typed = (ui.setup.as_ref())
                        .is_some_and(|setup| !setup.key.as_str().trim().is_empty());
                    if in_key && typed {
                        self.save_meeting_key(id, false, window, cx);
                    } else {
                        self.start_meeting(id, window, cx);
                    }
                }
            }
            _ => {
                let (Some(edit), Some(setup)) = (field_edit(keystroke, cx), &mut ui.setup) else {
                    return false;
                };
                if in_key {
                    // The key never goes to the clipboard. While it is saved or tested, what
                    // is typed would be lost, or would belie the answer.
                    if setup.busy.is_none()
                        && !matches!(edit, FieldEdit::Key(DialogKey::Copy | DialogKey::Cut))
                    {
                        let before = setup.key.as_str().to_owned();
                        edit.apply(&mut setup.key, cx);
                        if setup.key.as_str() != before {
                            setup.tested = None;
                            setup.key_saved = false;
                        }
                    }
                } else {
                    edit.apply(&mut setup.title, cx);
                    setup.error = None;
                }
            }
        }
        true
    }

    /// One meeting: the transcript, with the notes beside it or, in a narrow pane, as a tab.
    fn meeting_page(
        &self,
        id: Ulid,
        ui: &MeetingUi,
        width: f32,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let Some(open) = &ui.open else {
            return div();
        };
        let side = meeting_view::notes_width(width).filter(|_| !open.gone);
        // A layout change must not leave the caret below the fold.
        if open.drawn_width.replace(width) != width && ui.field == Focus::Notes {
            open.notes_reveal.set(true);
        }
        let rest = width - side.unwrap_or(0.0);
        let main = self.meeting_main(id, ui, side.is_none(), rest, theme, window, cx);
        match side {
            Some(side) => div()
                .flex_1()
                .min_h_0()
                .flex()
                .child(main.min_w_0())
                .child(self.meeting_notes_column(id, ui, open, side, theme, window, cx)),
            None => main,
        }
    }

    /// The header and the transcript, `width` wide; `tabbed` puts the notes behind a tab.
    #[allow(clippy::too_many_arguments)]
    fn meeting_main(
        &self,
        id: Ulid,
        ui: &MeetingUi,
        tabbed: bool,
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
        let live = self.live.live().filter(|l| l.meeting.id == open.meeting.id);
        // A live meeting has its columns from the start, so that nothing moves with the first
        // translation; turned off later, the Vietnamese there is stays.
        let two = live.is_some_and(|l| l.translate) || open.reader.transcript.has_translation();
        // One width for every meeting, so that nothing moves when its translation arrives.
        let column = Column::new(theme::MEETING_TRANSCRIPT_WIDTH, width);
        let page = match live {
            Some(live) => {
                page.child(self.live_header(id, ui, open, live, column, width, theme, window, cx))
            }
            None => page.child(self.meeting_header(id, ui, open, column, width, theme, window, cx)),
        };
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
                        shell.retry_meeting(id, meeting, window, cx);
                    }),
                )
        };
        let finished = ready && live.is_none() && open.meeting.state != MeetingState::Live;
        // The keyboard in the notes keeps them in sight when the pane turns narrow.
        let tab = if tabbed && (open.notes_tab || ui.field == Focus::Notes) {
            Tab::Notes
        } else if finished && open.summary_tab {
            Tab::Summary
        } else {
            Tab::Transcript
        };
        let page = page.when(tabbed || finished, |el| {
            let tabs = self.meeting_tabs(id, open, tab, finished, tabbed, theme, cx);
            el.child(column.wrap(tabs).flex_none())
        });
        if tab == Tab::Summary {
            return page.child(self.meeting_summary_page(id, open, column, theme, cx));
        }
        if tab == Tab::Notes {
            // What is wrong with the transcript shows here too.
            let lines = live.map_or_else(Vec::new, |live| {
                self.live_problems(id, live, column, width, theme, cx)
            });
            let sheet = self.meeting_notes_sheet(id, ui, open, column.pad, true, theme, window, cx);
            return page.children(lines).child(sheet);
        }
        if !ready {
            return page.child(match &open.reader.error {
                Some(error) => failed(theme, "Cannot load this meeting", error, retry(cx)),
                None => filling(theme, "Loading…"),
            });
        }
        let silent =
            open.reader.transcript.rows().is_empty() && open.reader.transcript.pending().is_empty();
        let wordless = silent && live.is_none();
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
        // The column names stand before the first word: nothing moves when it comes.
        let page = page.when(two && !wordless, |el| el.child(heads));
        let body = if silent {
            let said = if wordless {
                "No words were transcribed."
            } else {
                "Listening. Words show up here as people speak."
            };
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(filling(theme, said))
        } else {
            let (reader, layout) = (&open.reader, RowLayout::Columns { two });
            let id = ReaderId::Pane(id);
            self.meeting_transcript(
                id,
                reader,
                live.is_some(),
                layout,
                column,
                theme,
                window,
                cx,
            )
        };
        // Over the words, under the column names: nothing moves when a line comes or goes.
        let mut lines = live.map_or_else(Vec::new, |live| {
            self.live_problems(id, live, column, width, theme, cx)
        });
        // A later read failed: the rows stay.
        if let Some(error) = &open.reader.error {
            let row = div()
                .flex()
                .items_center()
                .gap(px(space::S))
                .pb(px(space::S))
                .child(error_note(error.clone(), theme).flex_1().min_w_0())
                .child(retry(cx));
            lines.insert(0, column.wrap(row).flex_none());
        }
        if lines.is_empty() {
            make_room(&open.reader.rows, &open.reader.room, px(0.));
        }
        let over = (!lines.is_empty()).then(|| {
            let (rows, room) = (open.reader.rows.clone(), Rc::clone(&open.reader.room));
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .pt(px(space::S))
                .bg(rgb(theme.surface))
                .occlude()
                .children(lines)
                // Their height is known once laid out.
                .child(
                    canvas(
                        move |bounds, window, _| {
                            if make_room(&rows, &room, bounds.size.height) {
                                window.request_animation_frame();
                            }
                        },
                        |_, _, _, _| {},
                    )
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
                )
        });
        page.child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(body)
                .children(over),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn meeting_header(
        &self,
        id: Ulid,
        ui: &MeetingUi,
        open: &OpenMeeting,
        column: Column,
        width: f32,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let ready = open.notes.is_ready() && !open.gone;
        let live = open.meeting.state == MeetingState::Live;
        // A meeting that came from the list says when at once.
        let meta = (open.meeting.started_at != 0)
            .then(|| meeting_view::summary_line(&open.meeting, status::now_ms(), &chrono::Local));
        let when = meta.map(|meta| {
            div()
                .flex()
                .items_center()
                .gap(px(space::S))
                .children(live.then(|| status_dot(theme.status_exited, false)))
                .child(meta_line(theme, meta.into()))
        });
        let title = if let Some(input) = &open.title {
            self.meeting_title_field(id, ui, input, theme, window, cx)
                .into_any_element()
        } else {
            let name = SharedString::from(open.meeting.title.clone());
            let title = self.meeting_title_line(id, name, ready, theme, cx);
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .items_start()
                .child(title)
                .children(when)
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
        let compact = width < theme::MEETING_COMPACT_WIDTH;
        let top = column.header(
            MEETING_HEADER,
            // Room for a wrapped title field and its ring; one line keeps the height.
            div()
                .py(px(space::XS))
                .child(self.meeting_back_button(id, theme, cx))
                .child(title)
                .children(ready.then(|| self.meeting_copy_button(id, open, theme, cx)))
                .children(
                    (ready && !live).then(|| self.meeting_text_button(open.meeting.id, theme, cx)),
                )
                .children(
                    (open.recording.clone().filter(|_| ready && !live))
                        .map(|path| self.meeting_recording_button(path, theme, cx)),
                )
                .child(self.keywords_button(id, ui, compact, theme, cx))
                .children(delete),
        );
        div().flex().flex_col().flex_none().child(top)
    }

    /// The title while it is edited.
    fn meeting_title_field(
        &self,
        id: Ulid,
        ui: &MeetingUi,
        input: &Input,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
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
    }

    /// The title, cut to one line; a click renames once the meeting was read.
    fn meeting_title_line(
        &self,
        id: Ulid,
        name: SharedString,
        ready: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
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
        if ready {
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
                .child(name)
        } else {
            title.child(name)
        }
    }

    /// The live meeting's one row: title and time, the two meters, the translate switch, End.
    /// A narrow pane puts the meters and the switch on a second row.
    #[allow(clippy::too_many_arguments)]
    fn live_header(
        &self,
        id: Ulid,
        ui: &MeetingUi,
        open: &OpenMeeting,
        live: &LiveMeeting,
        column: Column,
        width: f32,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let layout = LiveHeader::for_width(width);
        let compact = width < theme::MEETING_COMPACT_WIDTH;
        let ready = open.notes.is_ready() && !open.gone;
        // The daemon's title until the meeting was read.
        let name = if open.meeting.title.is_empty() {
            &live.meeting.title
        } else {
            &open.meeting.title
        };
        let title = match &open.title {
            Some(input) => self
                .meeting_title_field(id, ui, input, theme, window, cx)
                .into_any_element(),
            None => div()
                .min_w_0()
                .child(self.meeting_title_line(id, name.clone().into(), ready, theme, cx))
                .into_any_element(),
        };
        let time =
            meeting_view::clock_label(meeting_view::length_ms(&live.meeting, status::now_ms()));
        // Without the daemon nothing here can be done, and the time is a guess.
        let online = self.connection.is_some();
        // Quiet: the transcript is what is read.
        let meter = |source: MeetingSource| {
            let (level, word) = self.live.meter(source);
            let color = if level > 0.0 {
                theme.text_muted
            } else {
                theme.text_disabled
            };
            let (id, tip) = match source {
                MeetingSource::Client => ("meeting-meter-client", "Client"),
                MeetingSource::Me => ("meeting-meter-me", "Me"),
            };
            div()
                .id(id)
                // Without room for the word, the tooltip says it.
                .when_some(word.filter(|_| layout.two_rows), |el, word| {
                    el.tooltip(tooltip(theme, &format!("{tip}: {word}"), ""))
                })
                .flex_none()
                .flex()
                .items_center()
                .gap(px(space::S))
                .child(
                    div()
                        .text_size(font_size::META)
                        .text_color(rgb(theme.text_muted))
                        .child(meeting_view::label(source, None)),
                )
                .child(voice_meter(&voice::bars(level, None), rgb(color)))
                // Until the first sound only: an empty room for it would be a hole.
                .children(word.filter(|_| !layout.two_rows).map(|word| {
                    div()
                        .whitespace_nowrap()
                        .text_size(font_size::META)
                        .text_color(rgb(theme.text_subtle))
                        .child(word)
                }))
        };
        let translate = live.translate;
        let ring = rgb(theme.focus_ring);
        let switch = div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::S))
            // Without room for the word, the tooltip says it.
            .children((width >= theme::MEETING_SWITCH_WORD_MIN).then(|| {
                div()
                    .text_size(font_size::META)
                    .text_color(rgb(theme.text_muted))
                    .child("Translate")
            }))
            .child(
                toggle("meeting-live-translate", translate, online, theme)
                    .when(online, |el| el.tab_index(0))
                    .focus_visible(move |style| style.border_color(ring))
                    .tooltip(tooltip(theme, "Translate to Vietnamese", ""))
                    .on_press(
                        online,
                        cx.listener(move |shell, _, _, cx| {
                            let params = MeetingSetParams {
                                translate: Some(!translate),
                                ..Default::default()
                            };
                            shell.set_live_meeting(params, cx);
                        }),
                    ),
            );
        // One width for both words: nothing slides when it ends.
        let ending = self.meeting_end_out();
        let end = if ending || !online {
            let word = if ending { "Ending…" } else { "End" };
            disabled_button("meeting-end", word, theme, false)
                .border(px(theme::BORDER_WIDTH))
                .border_color(gpui::rgba(theme.layer[1]))
                .min_w(px(theme::DIALOG_BUTTON_MIN_WIDTH))
                .justify_center()
                .into_any_element()
        } else {
            danger_button("meeting-end", "End", theme)
                .min_w(px(theme::DIALOG_BUTTON_MIN_WIDTH))
                .justify_center()
                .focusable_bordered(theme)
                .tooltip(tooltip(
                    theme,
                    "End the meeting",
                    self.keymap.label(Command::MeetingToggle),
                ))
                .on_press(
                    true,
                    cx.listener(|shell, _, window, cx| shell.ask_end_meeting(window, cx)),
                )
                .into_any_element()
        };
        // As high as the finished header: the columns do not move when the meeting ends.
        let top = div()
            .flex()
            .items_center()
            .gap(px(space::S))
            .min_h(theme::rems_px(MEETING_HEADER))
            .child(self.meeting_back_button(id, theme, cx))
            .child(status_dot(theme.status_exited, false))
            .child(title)
            .child(
                div()
                    .flex_none()
                    .font_features(tabular_digits())
                    .text_size(font_size::BODY)
                    .text_color(rgb(if online {
                        theme.text_muted
                    } else {
                        theme.text_disabled
                    }))
                    .child(time),
            )
            .children(live.recording.then(|| {
                div()
                    .id("meeting-recording")
                    .flex_none()
                    .text_size(font_size::META)
                    .text_color(rgb(theme.text_muted))
                    .tooltip(tooltip(theme, "The audio is being saved", ""))
                    .child("Recording")
            }))
            .child(div().flex_1());
        let meters = [meter(MeetingSource::Client), meter(MeetingSource::Me)];
        let header = div().flex().flex_col();
        let keywords = self.keywords_button(id, ui, compact, theme, cx);
        let copy = self.meeting_copy_button(id, open, theme, cx);
        let floating =
            (self.meeting_float.as_ref()).is_some_and(|float| float.meeting.id == live.meeting.id);
        let float_tip = if floating {
            "Close the floating transcript"
        } else {
            "Float the transcript"
        };
        let float = toggle_icon_button("meeting-float", Icon::AppWindow, floating, theme)
            .focus_stop(theme)
            .tooltip(tooltip(
                theme,
                float_tip,
                self.keymap.label(Command::MeetingFloat),
            ))
            .on_press(
                true,
                cx.listener(|shell, _, window, cx| shell.toggle_meeting_float(window, cx)),
            );
        // In a narrow pane the title keeps its room: Keywords goes down with the meters.
        let header = if layout.two_rows {
            header.child(top.child(end)).child(
                second_row()
                    .gap(px(space::M))
                    .children(meters)
                    .child(div().flex_1())
                    .child(switch)
                    .child(float)
                    .child(copy)
                    .child(keywords),
            )
        } else {
            header.child(
                top.child(
                    div()
                        .flex_none()
                        .flex()
                        .items_center()
                        .gap(px(space::M))
                        .children(meters)
                        .child(switch)
                        .child(float)
                        .child(copy)
                        .child(keywords)
                        .child(end),
                ),
            )
        };
        column.wrap(header).flex_none()
    }

    /// One line per source that has a problem, with what can be done beside it.
    fn live_problems(
        &self,
        id: Ulid,
        live: &LiveMeeting,
        column: Column,
        width: f32,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Vec<gpui::Div> {
        // A narrow pane puts the buttons under the words.
        let stacked = LiveHeader::for_width(width).two_rows;
        let recording = live.recording_error.as_ref().map(|error| {
            let error = error.trim_end_matches('.');
            let said = format!("The audio is not saved any more: {error}. The transcript goes on.");
            let row = div().pb(px(space::S)).child(error_note(said, theme));
            column.wrap(row).flex_none()
        });
        let sources = problems_of(live).into_iter().map(|(source, problem)| {
            let ids = match source {
                MeetingSource::Client => [
                    "meeting-retry-client",
                    "meeting-key-client",
                    "meeting-pick-client",
                ],
                MeetingSource::Me => ["meeting-retry-me", "meeting-key-me", "meeting-pick-me"],
            };
            let failed = matches!(problem.fix, Fix::Retry { .. });
            let line = if failed {
                error_note(problem.text, theme)
            } else {
                div()
                    .flex()
                    .items_start()
                    .gap(px(space::S))
                    .px(px(space::M))
                    .py(px(space::S))
                    .rounded(px(radius::MEDIUM))
                    .bg(rgb(theme.warning_bg))
                    .text_size(font_size::META)
                    .text_color(rgb(theme.text))
                    .child(icon_svg(
                        Icon::CircleAlert,
                        theme::ICON_SIZE_SMALL,
                        theme.status_needs_input,
                    ))
                    .child(div().flex_1().min_w_0().child(problem.text))
            };
            let mut actions = Vec::new();
            match problem.fix {
                Fix::Wait => {}
                Fix::Retry { change_key } => {
                    actions.push(
                        secondary_button(ids[0], "Try again", theme)
                            .focusable_bordered(theme)
                            .on_press(
                                true,
                                cx.listener(|shell, _, _, cx| {
                                    shell.set_live_meeting(MeetingSetParams::default(), cx);
                                }),
                            )
                            .into_any_element(),
                    );
                    if change_key {
                        actions.push(
                            secondary_button(ids[1], "Change key", theme)
                                .focusable_bordered(theme)
                                .on_press(
                                    true,
                                    cx.listener(move |shell, _, window, cx| {
                                        shell.change_meeting_key(id, window, cx);
                                    }),
                                )
                                .into_any_element(),
                        );
                    }
                }
                Fix::PickDevice => {
                    let open = self.meeting_menu == Some((id, source));
                    let accent = rgb(theme.accent);
                    let trigger = dropdown_trigger(ids[2], "Choose another", open, true, theme)
                        .h(theme::rems_px(theme::CONTROL_HEIGHT))
                        .tab_index(0)
                        .focus_visible(move |style| style.border_color(accent))
                        .on_press(
                            true,
                            cx.listener(move |shell, _, window, cx| {
                                shell.begin_menu(window, cx);
                                shell.meeting_menu = Some((id, source));
                                shell.finish_menu(window.last_input_was_keyboard(), window, cx);
                                shell.load_live_devices(id, window, cx);
                            }),
                        );
                    let menu = open.then(|| {
                        render_menu(
                            self.menu_state(),
                            "meeting-live-device-menu",
                            self.meeting_menu_rows(id, source),
                            None,
                            Place::Dropdown,
                            theme,
                            cx,
                        )
                    });
                    actions.push(
                        div()
                            .flex_none()
                            .child(trigger)
                            .children(menu)
                            .into_any_element(),
                    );
                }
            }
            let row = div().flex().gap(px(space::S)).pb(px(space::S));
            let row = if stacked && !actions.is_empty() {
                row.flex_col().child(line).child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(space::S))
                        .children(actions),
                )
            } else {
                row.items_center()
                    .child(line.flex_1().min_w_0())
                    .children(actions)
            };
            column.wrap(row).flex_none()
        });
        recording.into_iter().chain(sources).collect()
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn meeting_transcript(
        &self,
        id: ReaderId,
        reader: &Reader,
        live: bool,
        layout: RowLayout,
        column: Column,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        // A second column or another font changes the height of every row.
        let drawn = (layout, theme.ui_font_family.clone(), window.rem_size());
        if (reader.drawn.replace(Some(drawn.clone()))).is_some_and(|before| before != drawn) {
            reader.rows.remeasure();
        }
        let shell = cx.entity().downgrade();
        let row_theme = theme.clone();
        let room = Rc::clone(&reader.room);
        let rows = reader.rows.clone();
        let below = more_below(&rows);
        let measured = rows.clone();
        let jump = below.then(|| {
            let follow = cx.listener(move |shell: &mut Self, _: &gpui::ClickEvent, _, cx| {
                if let Some(reader) = shell.reader(id) {
                    reader.rows.set_follow_mode(gpui::FollowMode::Tail);
                }
                cx.notify();
            });
            let at = div().absolute().left_0().right_0().bottom(px(space::S));
            if live {
                at.flex().justify_center().child(
                    secondary_button("meeting-back-to-live", "Back to live", theme)
                        .focusable_bordered(theme)
                        .tooltip(tooltip(theme, "Go to the newest words", "End"))
                        .on_press(true, follow),
                )
            } else {
                // Where the transcript panes have it: at the column's end.
                let button = scroll_end_button("meeting-scroll-end", theme)
                    .focus_stop(theme)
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
        let words = div()
            .size_full()
            // A click into the words takes the keyboard from the notes, so that Ctrl+C
            // copies what is selected here.
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(move |shell, _, _, cx| {
                    let ReaderId::Pane(pane) = id else {
                        return;
                    };
                    let Some(ui) = shell.meetings.get_mut(&pane) else {
                        return;
                    };
                    // The side used last is the tab a narrow pane shows.
                    if let Some(open) = &mut ui.open {
                        open.notes_tab = false;
                    }
                    if ui.field == Focus::Notes {
                        ui.field = Focus::None;
                        cx.notify();
                    }
                }),
            );
        div()
            .flex_1()
            .min_h_0()
            .relative()
            .child(
                words.child(
                    gpui::list(rows.clone(), move |ix, _, cx| {
                        let row = shell
                            .update(cx, |shell, cx| {
                                shell.meeting_row(id, ix, layout, column, &row_theme, cx)
                            })
                            .unwrap_or_else(|_| div().into_any_element());
                        if ix == 0 && room.get() > px(0.) {
                            div().pt(room.get()).child(row).into_any_element()
                        } else {
                            row
                        }
                    })
                    .size_full(),
                ),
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
                Rc::clone(&reader.rows_drag),
                theme,
            ))
            .children(jump)
    }

    fn meeting_row(
        &self,
        id: ReaderId,
        ix: usize,
        layout: RowLayout,
        column: Column,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let Some(reader) = self.reader(id) else {
            return div().into_any_element();
        };
        let transcript = &reader.transcript;
        let rows = transcript.rows();
        let two = matches!(layout, RowLayout::Columns { two: true });
        // Unfinished words of their own stand where their row will be: above this one.
        let unfinished = (transcript.before(ix).enumerate())
            .map(|(n, text)| {
                meeting_unfinished(text, transcript.pending_head(ix, n), two, column, theme)
            })
            .collect::<Vec<_>>();
        let Some(s) = rows.get(ix) else {
            return div()
                .pb(px(space::XL))
                .children(unfinished)
                .into_any_element();
        };
        let time = meeting_view::clock_label(s.start_ms);
        if let Some(mark) = meeting_view::mark_text(s.kind) {
            let mark = (!meeting_view::repeats_mark(rows, ix)).then(|| {
                column.wrap(
                    meta_line(theme, format!("{mark} · {time}").into())
                        .flex()
                        .justify_center()
                        .py(px(space::M))
                        .text_color(rgb(theme.text_subtle)),
                )
            });
            return div().children(unfinished).children(mark).into_any_element();
        }
        let me = s.source == MeetingSource::Me;
        let head = (transcript.row_head(ix))
            .then(|| head_line(meeting_view::speaker_label(s), Some(time), me, theme));
        let color = if me { theme.text_muted } else { theme.text };
        let open_words = transcript.continuing(s.seq).map_or("", |p| p.text.as_str());
        let cell = |which: TextCell, open_words: &str, cx: &mut Context<'_, Self>| {
            let (vietnamese, text) = match which {
                TextCell::Original => (false, s.text.as_str()),
                TextCell::Translation => (true, s.translation.as_deref().unwrap_or_default()),
            };
            self.meeting_text(reader, id, s.seq, vietnamese, text, open_words, theme, cx)
        };
        let texts = match layout {
            RowLayout::Columns { two } => {
                let left = cell(TextCell::Original, open_words, cx);
                // An empty cell keeps the columns of a "Me" row.
                let right = two.then(|| match s.translation {
                    Some(_) => cell(TextCell::Translation, "", cx),
                    None => div().into_any_element(),
                });
                columns(left, right)
            }
            RowLayout::Stacked(language) => {
                let (first, under) = meeting_float::cells(language, s.translation.is_some());
                let first = cell(first, open_words, cx);
                let under = under.map(|under| {
                    div()
                        .text_color(rgb(theme.text_muted))
                        .child(cell(under, "", cx))
                });
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::XS))
                    .child(first)
                    .children(under)
            }
        };
        let top = if head.is_some() { space::L } else { space::S };
        let row = column.wrap(
            div()
                .pt(px(top))
                .flex()
                .flex_col()
                .gap(px(space::XS))
                .children(head)
                .child(
                    texts
                        .text_size(font_size::BODY)
                        .line_height(relative(theme::doc::CHAT_LINE_HEIGHT))
                        .text_color(rgb(color)),
                ),
        );
        div().children(unfinished).child(row).into_any_element()
    }

    /// One cell of a row, with its text selection; no caret. `open_words` follow the text,
    /// muted and not selectable: they may still change.
    #[allow(clippy::too_many_arguments)]
    fn meeting_text(
        &self,
        reader: &Reader,
        id: ReaderId,
        seq: u32,
        vietnamese: bool,
        text: &str,
        open_words: &str,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        // Offsets into a text that has only grown since it was clicked.
        let selected = (reader.selecting.as_ref())
            .filter(|(s, v, _)| (*s, *v) == (seq, vietnamese))
            .and_then(|(.., input)| input.selection())
            .filter(|range| text.get(range.clone()).is_some());
        let found = reader.find.as_deref().map_or_else(Vec::new, |find| {
            let mark = HighlightStyle {
                background_color: Some(rgb(theme.terminal_match_bg).into()),
                ..HighlightStyle::default()
            };
            (meeting_view::find_ranges(text, find).into_iter())
                .map(|range| (range, mark))
                .collect()
        });
        let mut highlights = Vec::with_capacity(2);
        if let Some(range) = selected {
            let lit = HighlightStyle {
                background_color: Some(selection_bg(theme)),
                ..HighlightStyle::default()
            };
            highlights.push((range, lit));
        }
        let mut shown = String::with_capacity(text.len() + open_words.len());
        shown.push_str(text);
        if !open_words.is_empty() {
            shown.push_str(open_words);
            let muted = HighlightStyle {
                color: Some(rgb(theme.text_subtle).into()),
                ..HighlightStyle::default()
            };
            highlights.push((text.len()..shown.len(), muted));
        }
        let shown =
            StyledText::new(shown).with_highlights(gpui::combine_highlights(found, highlights));
        let layout = shown.layout().clone();
        let cell_id =
            ElementId::from(("meeting-text", u64::from(seq) << 1 | u64::from(vietnamese)));
        let cell = div().id(cell_id).cursor(CursorStyle::IBeam).child(shown);
        let text = text.to_owned();
        caret_mouse(cell, &cx.entity(), Some(layout), move |shell, caret| {
            let Some(reader) = shell.reader_mut(id) else {
                return;
            };
            let here =
                matches!(&reader.selecting, Some((s, v, _)) if (*s, *v) == (seq, vietnamese));
            if !here || !caret.extend {
                // A drag that only passes over this cell does not move the selection here.
                if caret.extend {
                    return;
                }
                reader.selecting = Some((seq, vietnamese, Input::from(text.as_str())));
            }
            if let Some((.., input)) = &mut reader.selecting {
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
        let on_field = ui.focus.is_focused(window)
            || (ui.page == Page::Setup
                && (ui.title_focus.is_focused(window) || ui.key_focus.is_focused(window)));
        let on_control = !on_field;
        let page = ui.page;
        let typing = !on_control && matches!(page, Page::Meeting(_)) && ui.field == Focus::Notes;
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
        if typing && self.meeting_notes_typable(id) && self.meeting_notes_key(id, event, cx) {
            return cx.stop_propagation();
        }
        let used = match page {
            Page::List => self.meeting_list_key(id, keystroke, window, cx),
            Page::Setup => self.meeting_setup_key(id, event, window, cx),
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
        // The notes have no focus handle of their own: they are the last stop, on the root.
        let notes = matches!(ui.page, Page::Meeting(_))
            && (ui.open.as_ref()).is_some_and(|open| {
                let wide = meeting_view::notes_width(open.drawn_width.get()).is_some();
                open.notes.is_ready() && !open.gone && (wide || open.notes_tab)
            });
        let was = std::mem::replace(&mut ui.field, Focus::None);
        if notes && !forward && on_root && was != Focus::Notes {
            ui.field = Focus::Notes;
            if let Some(open) = &mut ui.open {
                open.notes_tab = true;
            }
            return;
        }
        // The pane stands for the title of the form: Tab goes on from there.
        if on_root && ui.page == Page::Setup {
            window.focus(&ui.title_focus, cx);
        }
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
            if notes && forward && !on_root {
                ui.field = Focus::Notes;
                if let Some(open) = &mut ui.open {
                    open.notes_tab = true;
                }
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
                // A button that had the keyboard gives it back: Enter opens the row.
                window.focus(&ui.focus, cx);
                ui.list_scroll
                    .scroll_to_item(next, gpui::ScrollStrategy::Nearest);
                true
            }
            "enter" => {
                let typed = ui.search.as_str();
                match meeting_view::list_enter(ui.list.as_ref(), typed, ui.cursor) {
                    ListEnter::Open(meeting) => {
                        self.open_listed_meeting(id, meeting, window, cx);
                    }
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
        // With another tab open the transcript is not on screen: the keys move that one.
        let narrow = meeting_view::notes_width(open.drawn_width.get()).is_none();
        let sheet = if open.notes_tab && narrow {
            Some(&open.notes_scroll)
        } else {
            (open.summary_tab && open.meeting.state != MeetingState::Live)
                .then_some(&open.summary_scroll)
        };
        if let Some(sheet) = sheet {
            let page = sheet.bounds().size.height;
            let end = sheet.max_offset().y;
            let by = match keystroke.key.as_str() {
                "up" => Some(line),
                "down" => Some(-line),
                "pageup" => Some(page),
                "pagedown" => Some(-page),
                "home" => Some(end),
                "end" => Some(-end),
                _ => None,
            };
            // Used also when the text fits and there is nothing to scroll.
            if let Some(by) = by {
                let offset = sheet.offset();
                let y = (offset.y + by).clamp(-end, px(0.));
                sheet.set_offset(point(offset.x, y));
                return true;
            }
        }
        if keystroke.key == "escape" {
            // The marks of a search are one step too.
            if !open.reader.clear_selection() && open.reader.find.take().is_none() {
                self.show_meeting_list(id, window, cx);
            } else {
                self.notify_meeting_panes(cx);
            }
            return true;
        }
        open.reader.key(keystroke, cx)
    }
}
