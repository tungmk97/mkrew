//! What is left of a meeting (ADR 0133): the agent's summary, the whole conversation on the
//! clipboard, and the way to the audio file.

use std::path::Path;
use std::rc::Rc;

use gpui::{ClipboardItem, relative};
use mkrew_protocol::{MeetingRef, MeetingSummaryEvent, SummaryState};
use mkrew_ui::db_view;
use mkrew_ui::meeting_view;

use super::meeting::OpenMeeting;
use super::meeting_pane::{Column, filling};
use crate::*;

impl Shell {
    /// Every pane of the meeting says the same.
    pub(crate) fn meeting_summary_event(
        &mut self,
        event: &MeetingSummaryEvent,
        cx: &mut Context<'_, Self>,
    ) {
        let id = event.id;
        for open in self.meetings.values_mut().filter_map(|ui| ui.open.as_mut()) {
            if open.meeting.id == id {
                open.summary.apply(event.state.clone());
            }
        }
        self.notify_meeting_panes_where(cx, |ui| {
            (ui.open.as_ref()).is_some_and(|open| open.meeting.id == id)
        });
    }

    /// Has the agent write the summary, or write it again. The daemon's events say the rest.
    fn summarize_meeting(&mut self, meeting: Ulid, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        // Notes typed a moment ago count too: they go out before the request.
        let panes: Vec<Ulid> = self.meetings.keys().copied().collect();
        for pane in panes {
            self.save_meeting_notes(pane, cx);
        }
        let tell = move |shell: &mut Self, state, cx: &mut Context<'_, Self>| {
            shell.meeting_summary_event(&MeetingSummaryEvent { id: meeting, state }, cx);
        };
        // At once: a second press must not find the button.
        tell(self, SummaryState::Writing, cx);
        let call = connection.request(Request::MeetingSummarize(MeetingRef { id: meeting }));
        cx.spawn(async move |this, cx| {
            if let Err(failure) = db_view::reply_of::<()>(call.await) {
                let _ = this.update(cx, |shell, cx| {
                    tell(shell, SummaryState::Failed(failure.message), cx);
                });
            }
        })
        .detach();
    }

    /// Copies the whole conversation; off while no word is final.
    pub(crate) fn meeting_copy_button(
        &self,
        pane: Ulid,
        open: &OpenMeeting,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        if open.transcript.rows().is_empty() {
            return disabled_icon_button("meeting-copy", Icon::Copy, theme.text_muted, theme)
                .tooltip(tooltip(theme, "Nothing to copy yet", ""));
        }
        icon_button("meeting-copy", Icon::Copy, theme)
            .focus_stop(theme)
            .tooltip(tooltip(theme, "Copy the whole conversation", ""))
            .on_press(
                true,
                cx.listener(move |shell, _, _, cx| {
                    let open = (shell.meetings.get(&pane)).and_then(|ui| ui.open.as_ref());
                    let Some(open) = open else {
                        return;
                    };
                    let text = meeting_view::conversation_text(
                        &open.meeting,
                        open.transcript.rows(),
                        status::now_ms(),
                        &chrono::Local,
                    );
                    cx.write_to_clipboard(ClipboardItem::new_string(text));
                    shell.toast_info("Conversation copied", cx);
                }),
            )
    }

    /// Shows the audio file in its folder.
    pub(crate) fn meeting_recording_button(
        &self,
        path: String,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        icon_button("meeting-show-recording", Icon::FolderOpen, theme)
            .focus_stop(theme)
            .tooltip(tooltip(theme, "Show the audio file", ""))
            .on_press(
                true,
                cx.listener(move |shell, _, _, cx| {
                    let file = Path::new(&path);
                    if file.exists() {
                        cx.reveal_path(file);
                    } else {
                        shell.toast_error(format!("The audio file is gone: {path}"), cx);
                    }
                }),
            )
    }

    /// The Summary tab of a finished meeting.
    pub(super) fn meeting_summary_page(
        &self,
        pane: Ulid,
        open: &OpenMeeting,
        column: Column,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let page = div().flex_1().min_h_0().flex().flex_col();
        let summary = &open.summary;
        let meeting = open.meeting.id;
        let writing = summary.is_writing();
        let error = (summary.error()).map(|error| {
            let said = format!("Cannot write the summary: {error}");
            error_note(said, theme).max_w(px(theme::READABLE_WIDTH))
        });
        let summarize = cx.listener(move |shell, _: &gpui::ClickEvent, _, cx| {
            shell.summarize_meeting(meeting, cx);
        });
        let Some(shown) = summary.shown() else {
            if writing {
                let said = "Your agent is writing the summary. This can take a few minutes.";
                return page.child(filling(theme, said));
            }
            return page.child(
                empty_state(
                    theme,
                    Some(Icon::Sparkles),
                    Some("No summary yet"),
                    "Your agent reads the transcript and your notes, then writes the summary, \
                     the decisions and the next actions."
                        .into(),
                    None,
                )
                .flex_1()
                .children(error)
                .child(
                    div().mt(px(space::XS)).child(
                        primary_button("meeting-summarize", "Summarize", None, theme)
                            .focus_stop_filled(theme)
                            .on_press(true, summarize),
                    ),
                ),
            );
        };
        let again = if writing {
            disabled_button("meeting-summarize-again", "Writing…", theme, false)
        } else {
            quiet_button("meeting-summarize-again", "Write again", theme)
                .focus_stop(theme)
                .tooltip(tooltip(theme, "Replaces this summary", ""))
                .on_press(true, summarize)
        };
        let copy = secondary_button("meeting-summary-copy", "Copy summary", theme)
            .focusable_bordered(theme)
            .on_press(
                true,
                cx.listener(move |shell, _, _, cx| {
                    let open = (shell.meetings.get(&pane)).and_then(|ui| ui.open.as_ref());
                    if let Some(text) = open.and_then(|open| open.summary.text()) {
                        cx.write_to_clipboard(ClipboardItem::new_string(text.to_owned()));
                        shell.toast_info("Summary copied", cx);
                    }
                }),
            );
        // As wide as a transcript of one column, on the same left edge.
        let width = px(theme::CHAT_COLUMN_WIDTH - 2.0 * theme::CHAT_COLUMN_PADDING);
        let body = div()
            .max_w(width)
            .flex()
            .flex_col()
            .gap(px(space::M))
            .pb(px(space::XXL))
            .text_size(font_size::BODY)
            .line_height(relative(theme::doc::CHAT_LINE_HEIGHT))
            .text_color(rgb(theme.text))
            // The sizes of a chat message, as the transcript's. No session has this id: a path
            // in the text opens nothing.
            .children(preview::blocks(
                &shown.blocks,
                shown,
                preview::Flavor::Chat { session: meeting },
                theme,
            ));
        // Always in sight: a long summary scrolls under it.
        let actions = div()
            .max_w(width)
            .flex()
            .flex_col()
            .gap(px(space::S))
            .pb(px(space::M))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S))
                    .child(copy)
                    .child(again),
            )
            .children(error);
        page.child(column.wrap(actions).flex_none()).child(
            div()
                .relative()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("meeting-summary-scroll")
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .track_scroll(&open.summary_scroll)
                        .child(column.wrap(body)),
                )
                .child(scrollbar::bar(
                    scrollbar::Source::Handle(open.summary_scroll.clone()),
                    Rc::clone(&open.summary_drag),
                    theme,
                )),
        )
    }
}
