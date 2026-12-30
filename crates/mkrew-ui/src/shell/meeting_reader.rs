//! One reader of a meeting's transcript (ADR 0150): the words, how far they are scrolled and
//! what is selected. A Meeting pane has one, and so has the floating window.

use std::cell::Cell;
use std::rc::Rc;

use mkrew_protocol::MeetingUpdate;
use mkrew_ui::meeting_float::Language;
use mkrew_ui::meeting_view::{Retry, Transcript};
use mkrew_ui::tsp::RowChange;

use crate::*;

/// Whose reader it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(dead_code, reason = "the floating window, next commit")]
pub(crate) enum ReaderId {
    Pane(Ulid),
    Float,
}

/// How a row puts its two texts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(dead_code, reason = "the floating window, next commit")]
pub(crate) enum RowLayout {
    /// Side by side; `two` is off while nothing is translated.
    Columns { two: bool },
    /// One under the other.
    Stacked(Language),
}

pub(crate) struct Reader {
    pub(crate) transcript: Transcript,
    /// One item per row, and one for the text that is not final.
    pub(crate) rows: gpui::ListState,
    /// The height of the lines over the list; its first row keeps that much above itself.
    pub(crate) room: Rc<Cell<gpui::Pixels>>,
    /// What the rows' heights were measured with: the layout, the font and its size.
    pub(crate) drawn: Cell<Option<(RowLayout, SharedString, gpui::Pixels)>>,
    pub(crate) rows_drag: scrollbar::Drag,
    /// The cell with a text selection: row `seq`, the Vietnamese text, the cell's text.
    pub(crate) selecting: Option<(u32, bool, Input)>,
    /// The search the meeting was opened from, lowercase: its words are marked.
    pub(crate) find: Option<String>,
    /// Why the last read failed.
    pub(crate) error: Option<String>,
    /// When a failed read is tried again.
    pub(crate) retry: Retry,
}

impl Reader {
    pub(crate) fn new(follow: bool) -> Self {
        Self {
            transcript: Transcript::default(),
            rows: new_rows(follow),
            room: Rc::default(),
            drawn: Cell::new(None),
            rows_drag: scrollbar::Drag::default(),
            selecting: None,
            find: None,
            error: None,
            retry: Retry::default(),
        }
    }

    /// After a full read; a reader who scrolled up stays at the row on top.
    pub(crate) fn reset_rows(&mut self) {
        let count = self.transcript.rows().len() + 1;
        let (top, following) = (
            self.rows.logical_scroll_top(),
            self.rows.is_following_tail(),
        );
        self.rows.reset(count);
        if following {
            self.rows.set_follow_mode(gpui::FollowMode::Tail);
        } else if top.item_ix < count {
            self.rows.scroll_to(top);
        }
    }

    /// Tells the list what an update changed.
    fn tell_rows(&self, changes: Vec<RowChange>) {
        for change in changes {
            match change {
                RowChange::Splice { range, count } => self.rows.splice(range, count),
                RowChange::Remeasure(ix) => self.rows.remeasure_items(ix..ix + 1),
            }
        }
        let tail = self.transcript.rows().len();
        self.rows.remeasure_items(tail..tail + 1);
    }

    /// Takes an update; `true` when one before it was missed and it is time to read again.
    pub(crate) fn take(&mut self, update: MeetingUpdate, now: Instant) -> bool {
        let applied = self.transcript.apply(update);
        self.tell_rows(applied.changes);
        applied.gap && self.retry.allows(now)
    }

    /// The meeting ended, or the connection is new: no text is open. Read it again after this.
    pub(crate) fn settle(&mut self) {
        self.transcript.settle();
        self.tell_rows(Vec::new());
    }

    /// `true` when words were selected. A plain click leaves an empty selection behind: that
    /// is no step to go back.
    pub(crate) fn clear_selection(&mut self) -> bool {
        (self.selecting.take()).is_some_and(|(.., input)| input.selected_text().is_some())
    }

    /// The scroll keys and Ctrl+C.
    pub(crate) fn key(&mut self, keystroke: &gpui::Keystroke, cx: &mut App) -> bool {
        let line = px(theme::CHAT_SCROLL_STEP);
        let page = self.rows.viewport_bounds().size.height;
        match keystroke.key.as_str() {
            "c" if keystroke.modifiers.secondary() => {
                let selected = (self.selecting.as_ref()).and_then(|(.., i)| i.selected_text());
                let Some(selected) = selected else {
                    return false;
                };
                cx.write_to_clipboard(ClipboardItem::new_string(selected.to_owned()));
            }
            "up" => self.rows.scroll_by(-line),
            "down" => self.rows.scroll_by(line),
            "pageup" => self.rows.scroll_by(-page),
            "pagedown" => self.rows.scroll_by(page),
            "home" => self.rows.scroll_to(gpui::ListOffset::default()),
            "end" => self.rows.set_follow_mode(gpui::FollowMode::Tail),
            _ => return false,
        }
        true
    }
}

fn new_rows(follow: bool) -> gpui::ListState {
    // Rows that were never drawn count as no height, and gpui lays out only the overdraw beyond
    // the view. With more overdraw than a view is high, a page of scrolling stays among rows
    // that have their height.
    let rows = gpui::ListState::new(
        1,
        gpui::ListAlignment::Top,
        px(theme::MEETING_LIST_OVERDRAW),
    );
    if follow {
        rows.set_follow_mode(gpui::FollowMode::Tail);
    }
    rows
}

impl Shell {
    pub(crate) fn reader(&self, id: ReaderId) -> Option<&Reader> {
        match id {
            ReaderId::Pane(pane) => Some(&self.meetings.get(&pane)?.open.as_ref()?.reader),
            ReaderId::Float => None,
        }
    }

    pub(crate) fn reader_mut(&mut self, id: ReaderId) -> Option<&mut Reader> {
        match id {
            ReaderId::Pane(pane) => Some(&mut self.meetings.get_mut(&pane)?.open.as_mut()?.reader),
            ReaderId::Float => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mkrew_protocol::{MeetingSource, Segment, SegmentKind};

    fn row(seq: u32) -> Segment {
        Segment {
            seq,
            kind: SegmentKind::Speech,
            source: MeetingSource::Client,
            speaker: Some("1".into()),
            start_ms: i64::from(seq) * 1_000,
            end_ms: i64::from(seq) * 1_000 + 500,
            text: format!("row {seq}"),
            translation: None,
        }
    }

    fn update(rev: u64, seq: u32) -> MeetingUpdate {
        MeetingUpdate {
            id: Ulid::nil(),
            rev,
            segments: vec![row(seq)],
            pending: Vec::new(),
        }
    }

    fn read(follow: bool) -> Reader {
        let mut reader = Reader::new(follow);
        let serial = reader.transcript.start_load();
        assert!(reader.transcript.loaded(serial, vec![row(0)]));
        reader.reset_rows();
        reader
    }

    #[test]
    fn two_readers_get_the_same_words_and_scroll_apart() {
        let (mut pane, mut float) = (read(false), read(true));
        for reader in [&mut pane, &mut float] {
            assert!(!reader.take(update(1, 1), Instant::now()));
            assert_eq!(reader.transcript.rows().len(), 2);
            assert_eq!(reader.rows.item_count(), 3, "the rows and the open text");
        }
        assert!(!pane.rows.is_following_tail());
        assert!(float.rows.is_following_tail());
    }

    #[test]
    fn a_missed_update_makes_each_reader_read_again() {
        for follow in [false, true] {
            let mut reader = read(follow);
            assert!(!reader.take(update(1, 1), Instant::now()));
            assert!(reader.take(update(3, 3), Instant::now()));
        }
    }

    #[test]
    fn an_answer_to_an_older_read_is_dropped() {
        let mut reader = Reader::new(true);
        let old = reader.transcript.start_load();
        let new = reader.transcript.start_load();
        assert!(!reader.transcript.loaded(old, vec![row(9)]));
        assert!(reader.transcript.loaded(new, vec![row(0)]));
        assert_eq!(reader.transcript.rows()[0].seq, 0);
    }
}
