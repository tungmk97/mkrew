//! The Meeting pane without its window (spec 2026-12-23 section 9): transcript rows, the live
//! status, the setup form and the notes. `shell/meeting*.rs` sends and draws.

use std::time::{Duration, Instant};

use mkrew_protocol::{
    AudioDevices, LiveMeeting, Meeting, MeetingLevel, MeetingSource, MeetingState, MeetingStatus,
    MeetingUpdate, PendingText, Segment, SegmentKind,
};
use ulid::Ulid;

use crate::text_box::{Input, TextBox};
use crate::tsp::RowChange;

#[cfg(test)]
mod tests;

/// Levels come 5 times per second; this long without one, the meeting may have ended unseen.
const SILENT: Duration = Duration::from_secs(2);

/// One speaker who goes on gets a new name line after this long.
const HEAD_AGAIN_MS: i64 = 30_000;

/// What an update did to the rows, in the order to tell the list.
#[derive(Debug, Default, PartialEq)]
pub struct Applied {
    pub changes: Vec<RowChange>,
    /// Updates were missed: read the meeting again.
    pub gap: bool,
}

/// The rows of one meeting, by start time, then `seq`.
#[derive(Default)]
pub struct Transcript {
    rows: Vec<Segment>,
    pending: Vec<PendingText>,
    rev: Option<u64>,
    /// The serial of the newest `meeting.get`.
    load: u32,
    /// Rows that came while a `meeting.get` is out; its answer may be older.
    since_load: Option<Vec<Segment>>,
}

impl Transcript {
    pub fn rows(&self) -> &[Segment] {
        &self.rows
    }

    pub fn pending(&self) -> &[PendingText] {
        &self.pending
    }

    pub fn has_translation(&self) -> bool {
        self.rows.iter().any(|s| s.translation.is_some())
    }

    /// A `meeting.get` goes out. Returns its serial.
    pub fn start_load(&mut self) -> u32 {
        self.load = self.load.wrapping_add(1);
        self.since_load.get_or_insert_default();
        self.load
    }

    /// The answer of load `serial`. `false`, and nothing changes, when a newer load is out or
    /// done. On `true` the caller resets the list.
    pub fn loaded(&mut self, serial: u32, segments: Vec<Segment>) -> bool {
        if serial != self.load {
            return false;
        }
        self.rows = segments;
        for segment in self.since_load.take().unwrap_or_default() {
            self.put(segment);
        }
        true
    }

    /// Load `serial` got no answer: stop collecting rows for it.
    pub fn load_failed(&mut self, serial: u32) {
        if serial == self.load {
            self.since_load = None;
        }
    }

    pub fn apply(&mut self, update: MeetingUpdate) -> Applied {
        let gap = self.rev.is_some_and(|rev| update.rev != rev + 1);
        self.rev = Some(update.rev);
        self.pending = update.pending;
        if let Some(waiting) = &mut self.since_load {
            // Rows from before a gap may be older than what the next answer holds.
            if gap {
                waiting.clear();
            }
            waiting.extend(update.segments.iter().cloned());
        }
        let mut changes = Vec::with_capacity(update.segments.len());
        for segment in update.segments {
            let change = self.put(segment);
            let next = match &change {
                RowChange::Splice { range, .. } => range.start + 1,
                RowChange::Remeasure(at) => at + 1,
            };
            changes.push(change);
            // Its name line depends on the rows before it.
            // ponytail: a row further down the same speaker's run can gain or lose one too; the
            // list measures it when it draws it. Remeasure the run if scrolling shows it.
            if next < self.rows.len() {
                changes.push(RowChange::Remeasure(next));
            }
        }
        Applied { changes, gap }
    }

    /// The meeting ended, or the connection is new: no text is open and the count starts again.
    pub fn settle(&mut self) {
        self.pending.clear();
        self.rev = None;
    }

    fn put(&mut self, segment: Segment) -> RowChange {
        // A changed row is one of the newest.
        if let Some(at) = self.rows.iter().rposition(|s| s.seq == segment.seq) {
            self.rows[at] = segment;
            return RowChange::Remeasure(at);
        }
        let key = (segment.start_ms, segment.seq);
        let at = self.rows.partition_point(|s| (s.start_ms, s.seq) < key);
        self.rows.insert(at, segment);
        RowChange::Splice {
            range: at..at,
            count: 1,
        }
    }
}

/// Whether `row` goes on under the name line of `before`, the row above it, as far as these two
/// can tell.
fn continues(before: &Segment, row: &Segment) -> bool {
    before.kind == SegmentKind::Speech
        && before.source == row.source
        && before.speaker == row.speaker
        && row.start_ms - before.start_ms < HEAD_AGAIN_MS
}

/// The row whose name line row `ix` is under (`ix` itself when it shows one).
// ponytail: walks the speaker's whole unbroken run, twice; store the heads if a very long
// monologue makes drawing slow.
fn head_of(rows: &[Segment], ix: usize) -> usize {
    let mut first = ix;
    while first > 0 && continues(&rows[first - 1], &rows[first]) {
        first -= 1;
    }
    (first + 1..=ix).fold(first, |head, at| {
        if rows[at].start_ms - rows[head].start_ms >= HEAD_AGAIN_MS {
            at
        } else {
            head
        }
    })
}

/// Whether row `ix` shows the speaker and time line. Depends only on the rows up to `ix`.
pub fn shows_head(rows: &[Segment], ix: usize) -> bool {
    head_of(rows, ix) == ix
}

/// [`shows_head`] for the unfinished text `pending[ix]`, drawn after `rows`.
pub fn pending_shows_head(rows: &[Segment], pending: &[PendingText], ix: usize) -> bool {
    let text = &pending[ix];
    if let Some(before) = ix.checked_sub(1).map(|at| &pending[at]) {
        return before.source != text.source || before.speaker != text.speaker;
    }
    let Some(last) = rows.last() else {
        return true;
    };
    // Unfinished text has no time; it starts where the last row ends, or later.
    last.kind != SegmentKind::Speech
        || last.source != text.source
        || last.speaker != text.speaker
        || last.end_ms - rows[head_of(rows, rows.len() - 1)].start_ms >= HEAD_AGAIN_MS
}

/// What the daemon says about the one live meeting.
#[derive(Default)]
pub struct LiveState {
    live: Option<LiveMeeting>,
    level: Option<MeetingLevel>,
    heard: Option<Instant>,
}

impl LiveState {
    pub fn live(&self) -> Option<&LiveMeeting> {
        self.live.as_ref()
    }

    pub fn is_live(&self, meeting: Ulid) -> bool {
        self.live.as_ref().is_some_and(|l| l.meeting.id == meeting)
    }

    pub fn levels(&self) -> MeetingLevel {
        self.level.unwrap_or(MeetingLevel {
            client: 0.0,
            me: 0.0,
        })
    }

    /// Returns the meeting that is no longer live.
    pub fn status(&mut self, status: MeetingStatus, now: Instant) -> Option<Ulid> {
        let before = self.live.as_ref().map(|l| l.meeting.id);
        self.live = status.live;
        self.heard = Some(now);
        let after = self.live.as_ref().map(|l| l.meeting.id);
        before.filter(|_| before != after)
    }

    pub fn level(&mut self, level: MeetingLevel, now: Instant) {
        self.level = Some(level);
        self.heard = Some(now);
    }

    /// Whether to send `meeting.status`: the final event may be lost. Counts as asked.
    pub fn ask_again(&mut self, now: Instant) -> bool {
        let silent = self.live.is_some()
            && (self.heard).is_none_or(|at| now.saturating_duration_since(at) > SILENT);
        if silent {
            self.heard = Some(now);
        }
        silent
    }
}

/// What a Meeting pane shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Page {
    #[default]
    List,
    Setup,
    /// A live or finished meeting.
    Meeting(Ulid),
}

/// Which field of the pane has the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Focus {
    #[default]
    None,
    Search,
    SetupTitle,
    Key,
    Title,
    Notes,
}

/// The last choices, saved in `[meeting]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choices {
    pub output: String,
    pub input: String,
    pub translate: bool,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            output: String::new(),
            input: String::new(),
            translate: true,
        }
    }
}

/// The New meeting form.
pub struct Setup {
    pub title: Input,
    pub choices: Choices,
    pub key: Input,
    /// `meeting.devices`; `None` while it is out.
    pub devices: Option<Result<AudioDevices, String>>,
    /// The answer of `meeting.test_key`.
    pub tested: Option<Result<(), String>>,
    /// A start, a key save or a key test is out.
    pub busy: bool,
    pub error: Option<String>,
}

impl Setup {
    pub fn new(title: String, choices: &Choices) -> Self {
        Self {
            title: Input::from(title),
            choices: choices.clone(),
            key: Input::default(),
            devices: None,
            tested: None,
            busy: false,
            error: None,
        }
    }

    /// Why Start does not work now; `live` is the title of the live meeting.
    pub fn refusal(&self, live: Option<&str>) -> Option<String> {
        if let Some(live) = live {
            return Some(format!("\"{live}\" is live. End it first."));
        }
        if self.title.as_str().trim().is_empty() {
            return Some("Give the meeting a title.".into());
        }
        match &self.devices {
            None => Some("Checking the audio devices…".into()),
            Some(Err(error)) => Some(error.clone()),
            Some(Ok(d)) if !d.available => Some("Meetings work on Windows only.".into()),
            Some(Ok(d)) if !d.has_key => Some("Add the Soniox API key first.".into()),
            Some(Ok(_)) => None,
        }
    }
}

/// The user's notes of one meeting and what the daemon holds of them.
#[derive(Default)]
pub struct Notes {
    pub field: TextBox,
    /// `None` until the meeting was read: a save before would erase the stored notes.
    saved: Option<String>,
}

impl Notes {
    /// The stored notes. Words typed while they were on the way stay above them.
    pub fn loaded(&mut self, stored: String) {
        if self.saved.is_some() {
            return;
        }
        if self.field.text().is_empty() {
            self.field = TextBox::from(stored.as_str());
        } else if !stored.is_empty() {
            let typed = format!("{}\n{stored}", self.field.text());
            self.field = TextBox::from(typed.as_str());
        }
        self.saved = Some(stored);
    }

    /// The text to send, once per change.
    pub fn take_due(&mut self) -> Option<String> {
        let saved = self.saved.as_mut()?;
        if saved == self.field.text() {
            return None;
        }
        *saved = self.field.text().to_owned();
        Some(saved.clone())
    }

    /// The last save was refused or lost: it is due again.
    pub fn failed(&mut self) {
        // A NUL cannot be typed, so this never equals the field.
        self.saved = Some("\0".into());
    }
}

pub fn speaker_label(segment: &Segment) -> String {
    label(segment.source, segment.speaker.as_deref())
}

pub fn label(source: MeetingSource, speaker: Option<&str>) -> String {
    match (source, speaker) {
        (MeetingSource::Me, _) => "Me".into(),
        (MeetingSource::Client, Some(n)) => format!("Client {n}"),
        (MeetingSource::Client, None) => "Client".into(),
    }
}

/// What a row that is not speech says.
pub fn mark_text(kind: SegmentKind) -> Option<&'static str> {
    match kind {
        SegmentKind::Speech => None,
        SegmentKind::Gap => Some("Not transcribed"),
        SegmentKind::SpeakersReset => Some("Speaker numbers start again"),
    }
}

/// `12:20`, or `1:01:01` from one hour on.
pub fn clock_label(ms: i64) -> String {
    let s = ms.max(0) / 1_000;
    let (h, m, s) = (s / 3_600, s / 60 % 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// What `Ctrl+;` types into the notes.
pub fn stamp(ms: i64) -> String {
    format!("[{}] ", clock_label(ms))
}

/// Time since the start, or the length of a finished meeting.
pub fn length_ms(meeting: &Meeting, now: i64) -> i64 {
    let end = match meeting.state {
        MeetingState::Live => now,
        _ => meeting.ended_at.unwrap_or(meeting.started_at),
    };
    end - meeting.started_at
}

/// Below this width the notes become a tab beside the transcript.
pub fn is_narrow(pane_width: f32) -> bool {
    pane_width < crate::theme::MEETING_WIDE_MIN
}
