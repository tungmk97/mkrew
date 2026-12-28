//! The Meeting pane without its window (spec 2026-12-23 section 9): transcript rows, the live
//! status, the setup form and the notes. `shell/meeting*.rs` sends and draws.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::time::{Duration, Instant};

use chrono::{Datelike, TimeZone};

pub use mkrew_core::meeting::{clock_label, label, mark_text};
use mkrew_protocol::{
    API_KEY_WORDS, AudioDevices, LiveMeeting, Meeting, MeetingDetail, MeetingLevel, MeetingSource,
    MeetingState, MeetingStatus, MeetingUpdate, PendingText, Segment, SegmentKind, SourceState,
    SourceStatus, SummaryState,
};
use ulid::Ulid;

use crate::chat::format_elapsed;
use crate::docs::Shown;
use crate::text_box::{Input, TextBox};
use crate::tsp::RowChange;
use crate::voice;

#[cfg(test)]
mod tests;

/// Levels come 5 times per second; this long without one, the meeting may have ended unseen.
const SILENT: Duration = Duration::from_secs(2);

/// The notes being typed when a new connection replaced the tabs: one pane per window. Each
/// window gets its own pane back, and takes the keys of the gap for it alone.
#[derive(Debug)]
pub struct HeldNotes<H>(Vec<(H, Ulid)>);

impl<H> Default for HeldNotes<H> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<H: Copy + PartialEq> HeldNotes<H> {
    /// The notes of `pane` are being typed in `window`.
    pub fn hold(&mut self, window: H, pane: Ulid) {
        self.release(window);
        self.0.push((window, pane));
    }

    pub fn pane(&self, window: H) -> Option<Ulid> {
        let held = self.0.iter().find(|(held, _)| *held == window);
        held.map(|(_, pane)| *pane)
    }

    /// Where a key of `window` goes while `focused` is the meeting pane it has on screen:
    /// `None` when nothing is held there, or the held pane is back and takes its own keys.
    pub fn takes_key(&self, window: H, focused: Option<Ulid>) -> Option<Ulid> {
        self.pane(window).filter(|pane| focused != Some(*pane))
    }

    /// The windows whose pane `focus` found in the tabs that just arrived.
    pub fn restore(&self, mut focus: impl FnMut(Ulid) -> bool) -> Vec<H> {
        let found = self.0.iter().filter(|(_, pane)| focus(*pane));
        found.map(|(window, _)| *window).collect()
    }

    /// A pane of `window` is back on the screen.
    pub fn release(&mut self, window: H) {
        self.0.retain(|(held, _)| *held != window);
    }
}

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
    /// An update was missed and no answer has filled the hole yet: the value of `load` then.
    missing: Option<u32>,
}

impl Transcript {
    pub fn rows(&self) -> &[Segment] {
        &self.rows
    }

    pub fn pending(&self) -> &[PendingText] {
        &self.pending
    }

    /// Where unfinished text on its own stands: before the first row that started later. A
    /// final row of the same start gets a higher `seq`, so it lands there too.
    fn slot(&self, text: &PendingText) -> usize {
        let before = self.rows.iter().rposition(|s| s.start_ms <= text.start_ms);
        before.map_or(0, |at| at + 1)
    }

    /// The row `text` continues, when it is there.
    fn row_of(&self, text: &PendingText) -> Option<usize> {
        let seq = text.row?;
        self.rows.iter().rposition(|s| s.seq == seq)
    }

    /// The unfinished words that follow the text of row `seq`.
    pub fn continuing(&self, seq: u32) -> Option<&PendingText> {
        self.pending.iter().find(|p| p.row == Some(seq))
    }

    /// The unfinished texts drawn on their own above row `slot`, by start; `slot` is one past
    /// the last row for those under all rows.
    pub fn before(&self, slot: usize) -> impl Iterator<Item = &PendingText> {
        let mut texts: Vec<&PendingText> = (self.pending.iter())
            .filter(|p| self.row_of(p).is_none() && self.slot(p) == slot)
            .collect();
        texts.sort_by_key(|p| p.start_ms);
        texts.into_iter()
    }

    /// Whether row `ix` shows the speaker and time line.
    pub fn row_head(&self, ix: usize) -> bool {
        let above = (self.before(ix).last().map(Said::from))
            .or_else(|| Some(Said::from(&self.rows[ix.checked_sub(1)?])));
        shows_head(above, Said::from(&self.rows[ix]))
    }

    /// [`Self::row_head`] for the `n`th text of [`Self::before`]`(slot)`.
    pub fn pending_head(&self, slot: usize, n: usize) -> bool {
        let mut texts = self.before(slot);
        let above = match n.checked_sub(1) {
            Some(n) => texts.nth(n).map(Said::from),
            None => slot.checked_sub(1).map(|at| Said::from(&self.rows[at])),
        };
        let text = self.before(slot).nth(n);
        text.is_some_and(|text| shows_head(above, Said::from(text)))
    }

    /// The items of the list that draw unfinished words.
    fn pending_items(&self) -> impl Iterator<Item = usize> {
        (self.pending.iter()).map(|p| self.row_of(p).unwrap_or_else(|| self.slot(p)))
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
        // A load from before the gap does not fill it.
        if self.missing != Some(serial) {
            self.missing = None;
        }
        for segment in self.since_load.take().unwrap_or_default() {
            self.put(segment);
        }
        true
    }

    /// Load `serial` got no answer: stop collecting rows for it. `false` when a newer load is
    /// out or done: this failure says nothing then.
    pub fn load_failed(&mut self, serial: u32) -> bool {
        let newest = serial == self.load;
        if newest {
            self.since_load = None;
        }
        newest
    }

    pub fn apply(&mut self, update: MeetingUpdate) -> Applied {
        let jumped = self.rev.is_some_and(|rev| update.rev != rev + 1);
        if jumped {
            self.missing = Some(self.load);
        }
        // Quiet only while a load that started after the gap is out.
        let gap = (self.missing).is_some_and(|at| at == self.load || self.since_load.is_none());
        self.rev = Some(update.rev);
        let before = std::mem::replace(&mut self.pending, update.pending);
        if let Some(waiting) = &mut self.since_load {
            // Rows from before a gap may be older than what the next answer holds.
            if jumped {
                waiting.clear();
            }
            waiting.extend(update.segments.iter().cloned());
        }
        let mut changes = Vec::with_capacity(update.segments.len());
        let new_rows = !update.segments.is_empty();
        for segment in update.segments {
            let change = self.put(segment);
            let next = match &change {
                RowChange::Splice { range, .. } => range.start + 1,
                RowChange::Remeasure(at) => at + 1,
            };
            changes.push(change);
            // Its name line depends on the row above it.
            if next < self.rows.len() {
                changes.push(RowChange::Remeasure(next));
            }
        }
        if new_rows || before != self.pending {
            // Where the words were and where they are now, both by the rows as they are.
            let now = std::mem::replace(&mut self.pending, before);
            let mut items: Vec<usize> = self.pending_items().collect();
            self.pending = now;
            items.extend(self.pending_items());
            items.sort_unstable();
            items.dedup();
            changes.extend(items.into_iter().map(RowChange::Remeasure));
        }
        Applied { changes, gap }
    }

    /// The meeting ended, or the connection is new: no text is open and the count starts again.
    /// The caller starts a new load after this.
    pub fn settle(&mut self) {
        self.pending.clear();
        self.rev = None;
        // Rows collected so far may be older than what that load answers.
        if let Some(waiting) = &mut self.since_load {
            waiting.clear();
        }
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

fn minute(ms: i64) -> i64 {
    ms / 60_000
}

/// What a name line depends on: a row, or unfinished text.
#[derive(Debug, Clone, Copy)]
pub struct Said<'a> {
    speech: bool,
    source: MeetingSource,
    speaker: Option<&'a str>,
    start_ms: i64,
}

impl<'a> From<&'a Segment> for Said<'a> {
    fn from(s: &'a Segment) -> Self {
        Said {
            speech: s.kind == SegmentKind::Speech,
            source: s.source,
            speaker: s.speaker.as_deref(),
            start_ms: s.start_ms,
        }
    }
}

impl<'a> From<&'a PendingText> for Said<'a> {
    fn from(p: &'a PendingText) -> Self {
        Said {
            speech: true,
            source: p.source,
            speaker: p.speaker.as_deref(),
            start_ms: p.start_ms,
        }
    }
}

/// Whether `this`, under `above`, shows the speaker and time line: the time shown is to the
/// minute, so a speaker who goes on gets a new one when the minute changes.
fn shows_head(above: Option<Said<'_>>, this: Said<'_>) -> bool {
    above.is_none_or(|above| {
        !above.speech
            || above.source != this.source
            || above.speaker != this.speaker
            || minute(above.start_ms) != minute(this.start_ms)
    })
}

/// A probe's sound counts this long, so that the word beside a meter does not flicker; a level
/// this old is no level.
const LEVEL_HOLD: Duration = Duration::from_secs(1);

/// What the New meeting form's meters depend on.
#[derive(Debug, Clone, Copy)]
pub struct ProbeWanted {
    /// The form is drawn: active tab, Terminals view, a window that is shown.
    pub on_screen: bool,
    /// The devices were read and no start is out.
    pub ready: bool,
    /// A meeting is live: the daemon probes nothing then.
    pub live: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeStep {
    Start,
    Stop,
    Keep,
}

impl ProbeWanted {
    pub fn step(self, probing: bool) -> ProbeStep {
        let due = self.on_screen && self.ready && !self.live;
        match (probing, due) {
            (false, true) => ProbeStep::Start,
            (true, false) => ProbeStep::Stop,
            _ => ProbeStep::Keep,
        }
    }
}

/// What the daemon says about the one live meeting.
#[derive(Default)]
pub struct LiveState {
    live: Option<LiveMeeting>,
    level: Option<MeetingLevel>,
    /// The last event of any kind.
    heard: Option<Instant>,
    level_at: Option<Instant>,
    /// When the client's and the user's sound last moved a meter.
    sound_at: [Option<Instant>; 2],
    /// Whether each made a sound since this meeting went live.
    ever: [bool; 2],
    /// "Keep transcribing" was chosen on the way out: this meeting is not asked about again.
    kept: bool,
}

/// What the way out of Mkrew does about the live meeting, after every question that can still
/// stop it: ending a meeting cannot be taken back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Leaving {
    Go,
    Ask,
    /// The end is out: Mkrew closes once the meeting is saved.
    Wait,
    /// The end got no answer for longer than the daemon takes: the user may leave anyway.
    Stuck,
}

impl LiveState {
    /// `ending`: how long a `meeting.stop` has been out.
    pub fn leaving(&self, ending: Option<Duration>) -> Leaving {
        match (&self.live, ending) {
            (None, _) => Leaving::Go,
            _ if self.kept => Leaving::Go,
            (_, Some(out)) if out >= crate::theme::MEETING_END_WAIT => Leaving::Stuck,
            (_, Some(_)) => Leaving::Wait,
            (_, None) => Leaving::Ask,
        }
    }

    /// Mkrew leaves and the daemon goes on recording.
    pub fn keep_transcribing(&mut self) {
        self.kept = true;
    }

    /// Mkrew stays after all: the next way out asks again.
    pub fn stayed(&mut self) {
        self.kept = false;
    }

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
        if before != after {
            self.clear_level();
            self.ever = [false; 2];
            self.kept = false;
        }
        before.filter(|_| before != after)
    }

    pub fn level(&mut self, level: MeetingLevel, now: Instant) {
        self.level = Some(level);
        self.level_at = Some(now);
        self.heard = Some(now);
        let sounds = [level.client, level.me];
        for ((at, ever), rms) in (self.sound_at.iter_mut().zip(&mut self.ever)).zip(sounds) {
            if voice::meter(rms) > 0.0 {
                *at = Some(now);
                *ever = true;
            }
        }
    }

    /// What was measured says nothing about what comes next.
    pub fn clear_level(&mut self) {
        self.level = None;
        self.level_at = None;
        self.sound_at = [None; 2];
    }

    /// Drops a level that no newer one followed; `true` when the meters change by it.
    pub fn drop_stale(&mut self, now: Instant) -> bool {
        let stale =
            (self.level_at).is_some_and(|at| now.saturating_duration_since(at) >= LEVEL_HOLD);
        if stale {
            self.clear_level();
        }
        stale
    }

    /// Whether `source` made a sound a moment ago.
    pub fn sounding(&self, source: MeetingSource, now: Instant) -> bool {
        let at = self.sound_at[usize::from(source == MeetingSource::Me)];
        at.is_some_and(|at| now.saturating_duration_since(at) < LEVEL_HOLD)
    }

    /// The meter of `source` in the live header: its level and the word beside it. A source
    /// without a device or with sending stopped rests. The bars say that there is sound; only
    /// "No sound yet" is said, until the first one.
    pub fn meter(&self, source: MeetingSource) -> (f32, Option<&'static str>) {
        let paused = (self.live.iter().flat_map(|live| &live.sources)).any(|s| {
            s.source == source && matches!(s.state, SourceState::DeviceLost | SourceState::Failed)
        });
        if paused {
            return (0.0, None);
        }
        let levels = self.levels();
        let (rms, ever) = match source {
            MeetingSource::Client => (levels.client, self.ever[0]),
            MeetingSource::Me => (levels.me, self.ever[1]),
        };
        let word = (!ever).then_some("No sound yet");
        (voice::meter(rms), word)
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

/// What can be done about a [`Problem`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fix {
    /// Mkrew goes on trying by itself.
    Wait,
    /// Sending stopped: the user asks to try again, and for a refused key may change it.
    Retry { change_key: bool },
    /// The chosen device is gone: another one can be picked.
    PickDevice,
}

/// Whether `error` is the provider refusing the key, and not a failure to reach it.
// ponytail: the daemon sends words, not a kind; every refusal of a key names it.
pub fn refuses_key(error: &str) -> bool {
    (error.to_ascii_lowercase()).contains(&API_KEY_WORDS.to_ascii_lowercase())
}

/// The line under the live header about one source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    pub text: String,
    pub fix: Fix,
}

/// `None` while there is nothing to say: connecting takes a moment and is no problem.
/// `named` is whether a device was chosen by name, not the Windows default.
pub fn problem(status: &SourceStatus, named: bool) -> Option<Problem> {
    let who = label(status.source, None);
    let (said, fix) = match status.state {
        SourceState::Connecting | SourceState::Live => return None,
        SourceState::Reconnecting => (
            "Lost the speech service. Reconnecting… Up to 5 minutes of sound is kept.",
            Fix::Wait,
        ),
        SourceState::DeviceLost => (
            match status.source {
                MeetingSource::Me => "Microphone lost. Looking for it…",
                MeetingSource::Client => "Sound device lost. Looking for it…",
            },
            if named { Fix::PickDevice } else { Fix::Wait },
        ),
        SourceState::Failed => {
            let error = status.error.as_deref().unwrap_or_default();
            let change_key = refuses_key(error);
            let said = format!("{who}: Transcription stopped. {error}");
            return Some(Problem {
                text: said.trim_end().to_owned(),
                fix: Fix::Retry { change_key },
            });
        }
    };
    Some(Problem {
        text: format!("{who}: {said}"),
        fix,
    })
}

/// The lines under the live header. What both sources say (the service is away, the key is
/// refused) is said once, without a name.
pub fn problems(
    sources: &[SourceStatus],
    named: impl Fn(MeetingSource) -> bool,
) -> Vec<(MeetingSource, Problem)> {
    let mut lines: Vec<(MeetingSource, Problem)> = (sources.iter())
        .filter_map(|s| Some((s.source, problem(s, named(s.source))?)))
        .collect();
    let said = |p: &Problem| p.text.split_once(": ").map(|(_, said)| said.to_owned());
    if let [(_, first), (_, second)] = lines.as_slice()
        && first.fix == second.fix
        && first.fix != Fix::PickDevice
        && said(first) == said(second)
        && let Some(text) = said(first)
    {
        lines.truncate(1);
        lines[0].1.text = text;
    }
    lines
}

/// How the live header lays itself out in a pane this wide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LiveHeader {
    /// The meters and the switch get a row of their own; no room for words beside the meters.
    pub two_rows: bool,
}

impl LiveHeader {
    pub fn for_width(pane_width: f32) -> Self {
        Self {
            two_rows: pane_width < crate::theme::MEETING_ONE_ROW_MIN,
        }
    }
}

/// A read that failed is tried again this long after, and not more often.
const RELOAD_AFTER: Duration = Duration::from_secs(2);

/// When a meeting that could not be read is read again.
#[derive(Debug, Default, Clone, Copy)]
pub struct Retry(Option<Instant>);

impl Retry {
    pub fn started(&mut self) {
        self.0 = None;
    }

    pub fn failed(&mut self, now: Instant) {
        self.0 = Some(now);
    }

    fn waited(at: Instant, now: Instant) -> bool {
        now.saturating_duration_since(at) >= RELOAD_AFTER
    }

    /// The last read failed and it is time for the next.
    pub fn due(self, now: Instant) -> bool {
        self.0.is_some_and(|at| Self::waited(at, now))
    }

    /// Whether a gap in the updates may start a read now.
    pub fn allows(self, now: Instant) -> bool {
        self.0.is_none_or(|at| Self::waited(at, now))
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

/// What the page of a meeting shows: Summary once the meeting is over, Notes as a tab only in a
/// narrow pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Transcript,
    Summary,
    Notes,
}

/// The summary of a finished meeting, as far as this pane knows.
#[derive(Default)]
pub struct Summary {
    /// The Markdown and what is drawn of it.
    written: Option<(String, Rc<Shown>)>,
    writing: bool,
    error: Option<String>,
    /// Counts the events: a `meeting.get` sent before one is older than it.
    serial: u32,
    /// While an agent writes: since when, or when the meeting was last read for it.
    asked: Option<Instant>,
}

/// The event that ends a summary may be lost: a meeting still being summarized is read this
/// often.
const SUMMARY_ASK_AGAIN: Duration = Duration::from_secs(10);

impl Summary {
    pub fn text(&self) -> Option<&str> {
        self.written.as_ref().map(|(text, _)| text.as_str())
    }

    pub fn shown(&self) -> Option<&Shown> {
        self.written.as_ref().map(|(_, shown)| &**shown)
    }

    pub fn is_writing(&self) -> bool {
        self.writing
    }

    /// Why the last try failed.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// To hand to [`Self::loaded`] with the answer of a read that goes out now.
    pub fn serial(&self) -> u32 {
        self.serial
    }

    pub fn loaded(&mut self, serial: u32, text: Option<String>, writing: bool) {
        if serial != self.serial {
            // Older than an event, but the summary there was is still worth showing.
            if let (None, Some(text)) = (&self.written, text) {
                self.show(text);
            }
            return;
        }
        self.writing = writing;
        match text {
            Some(text) => self.show(text),
            None => self.written = None,
        }
    }

    /// Whether to read the meeting again. Counts as asked.
    pub fn ask_again(&mut self, now: Instant) -> bool {
        if !self.writing {
            self.asked = None;
            return false;
        }
        let since = *self.asked.get_or_insert(now);
        let due = now.saturating_duration_since(since) >= SUMMARY_ASK_AGAIN;
        if due {
            self.asked = Some(now);
        }
        due
    }

    /// An event, or the daemon's refusal to start.
    pub fn apply(&mut self, state: SummaryState) {
        self.serial = self.serial.wrapping_add(1);
        self.writing = state == SummaryState::Writing;
        self.error = None;
        match state {
            SummaryState::Writing => {}
            SummaryState::Done(text) => self.show(text),
            SummaryState::Failed(error) => self.error = Some(error),
        }
    }

    fn show(&mut self, text: String) {
        if self.text() != Some(text.as_str()) {
            let shown = Rc::new(Shown::from_text(&text));
            self.written = Some((text, shown));
        }
    }
}

/// Which field of the pane has the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Focus {
    #[default]
    None,
    Search,
    Title,
    Notes,
}

/// The last choices, saved in `[meeting]`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choices {
    pub output: String,
    pub input: String,
    pub translate: bool,
    /// Save the audio.
    pub record: bool,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            output: String::new(),
            input: String::new(),
            translate: true,
            record: false,
        }
    }
}

/// What the form waits for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Work {
    Start,
    SaveKey,
    TestKey,
}

/// The New meeting form.
pub struct Setup {
    pub title: Input,
    /// What the form proposed.
    first_title: String,
    pub choices: Choices,
    pub key: Input,
    /// `meeting.devices`; `None` while it is out.
    pub devices: Option<Result<AudioDevices, String>>,
    /// The key block is shown: there was no key, or the user wants another one. It stays.
    pub key_open: bool,
    /// A key was saved and nothing was tested since.
    pub key_saved: bool,
    /// The answer of `meeting.test_key`, or why the key was not saved.
    pub tested: Option<Result<(), String>>,
    /// Why the stored key was refused when it was last tried; Start waits for another one.
    pub refused: Option<String>,
    pub busy: Option<Work>,
    /// Why the meters do not move.
    pub probe_error: Option<String>,
    /// Why the last start failed.
    pub error: Option<String>,
    /// The live meeting whose refused key this form replaces: it goes back there.
    pub from_live: Option<Ulid>,
}

impl Setup {
    pub fn new(title: String, choices: &Choices) -> Self {
        Self {
            first_title: title.clone(),
            title: Input::from(title),
            choices: choices.clone(),
            key: Input::default(),
            devices: None,
            key_open: false,
            key_saved: false,
            tested: None,
            refused: None,
            busy: None,
            probe_error: None,
            error: None,
            from_live: None,
        }
    }

    /// `true` when the meters must be probed again: a read list changed what there is to hear.
    /// A failed read asks for none, so that the running probe is stopped.
    pub fn answered(&mut self, devices: Result<AudioDevices, String>) -> bool {
        let owned = |(output, input): (&str, &str)| (output.to_owned(), input.to_owned());
        let before = owned(self.probed());
        let read = devices.is_ok();
        self.key_open |= devices.as_ref().is_ok_and(|d| !d.has_key);
        self.devices = Some(devices);
        read && before != owned(self.probed())
    }

    /// No key yet, and the user typed no title of their own: the key is the one thing to type.
    pub fn only_the_key_is_missing(&self) -> bool {
        let no_key = matches!(&self.devices, Some(Ok(d)) if d.available && !d.has_key);
        no_key && self.title.as_str() == self.first_title
    }

    /// The meeting to go back to: the one the form was opened from, while it is `live`.
    pub fn returns_to(&self, live: Option<Ulid>) -> Option<Ulid> {
        self.from_live.filter(|from| live == Some(*from))
    }

    /// Whether "Replace API key" is drawn: beside Start, where no reason has to stand, or
    /// where the reason is the key.
    pub fn replace_offered(&self, live: Option<&str>) -> bool {
        !self.key_open
            && (self.refusal(live).is_none() || (live.is_none() && self.refused.is_some()))
    }

    /// The answer of `meeting.test_key` for the stored key.
    pub fn key_tested(&mut self, result: Result<(), String>) {
        self.refused = result.as_ref().err().filter(|e| refuses_key(e)).cloned();
        self.key_saved = false;
        self.tested = Some(result);
    }

    /// Closes the key block and forgets what was typed in it; `false`, and nothing happens,
    /// while that key is being saved or tested: the answer is said in it.
    pub fn close_key_block(&mut self) -> bool {
        if matches!(self.busy, Some(Work::SaveKey | Work::TestKey)) {
            return false;
        }
        self.key_open = false;
        self.key = Input::default();
        self.key_saved = false;
        self.tested = None;
        true
    }

    /// The word above the meter of `source`; `None` when nothing is known.
    pub fn meter_word(
        &self,
        source: MeetingSource,
        live: bool,
        sounding: bool,
    ) -> Option<&'static str> {
        self.names(source)?;
        if !self.connected(source) {
            return Some("Not connected");
        }
        if live {
            return Some("Paused");
        }
        if self.probe_error.is_some() {
            return None;
        }
        Some(if sounding {
            "Hearing sound"
        } else {
            "No sound yet"
        })
    }

    /// The chosen name of `source`; empty = the Windows default.
    pub fn chosen(&self, source: MeetingSource) -> &str {
        match source {
            MeetingSource::Client => &self.choices.output,
            MeetingSource::Me => &self.choices.input,
        }
    }

    /// The names the daemon has for `source`; `None` until it said.
    pub fn names(&self, source: MeetingSource) -> Option<&[String]> {
        let devices = self.devices.as_ref()?.as_ref().ok()?;
        Some(match source {
            MeetingSource::Client => &devices.outputs,
            MeetingSource::Me => &devices.inputs,
        })
    }

    /// Whether the chosen device of `source` is there.
    pub fn connected(&self, source: MeetingSource) -> bool {
        let chosen = self.chosen(source);
        (self.names(source))
            .is_some_and(|names| chosen.is_empty() || names.iter().any(|n| n == chosen))
    }

    pub fn device_label(&self, source: MeetingSource) -> String {
        let chosen = self.chosen(source);
        if chosen.is_empty() {
            "Windows default".into()
        } else if self.names(source).is_some() && !self.connected(source) {
            format!("{chosen} (not connected)")
        } else {
            chosen.into()
        }
    }

    /// What to probe (output, input): the default stands in for a device that is not there, so
    /// that the other meter still works.
    pub fn probed(&self) -> (&str, &str) {
        let name = |source| {
            if self.connected(source) {
                self.chosen(source)
            } else {
                ""
            }
        };
        (name(MeetingSource::Client), name(MeetingSource::Me))
    }

    /// Why Start does not work now; `live` is the title of the live meeting.
    pub fn refusal(&self, live: Option<&str>) -> Option<String> {
        if let Some(live) = live {
            if self.from_live.is_some() {
                return Some("The live meeting uses the new key as soon as you save it.".into());
            }
            return Some(format!("\"{live}\" is live. End it first."));
        }
        if self.title.as_str().trim().is_empty() {
            return Some("Give the meeting a title.".into());
        }
        match &self.devices {
            None => return Some("Checking the audio devices…".into()),
            // The form says what the daemon said, once.
            Some(Err(_)) => return Some("The audio devices could not be read.".into()),
            Some(Ok(d)) if !d.available => return Some("Meetings work on Windows only.".into()),
            Some(Ok(d)) if !d.has_key => return Some("Add the Soniox API key first.".into()),
            Some(Ok(_)) => {}
        }
        match self.busy {
            Some(Work::SaveKey) => return Some("Saving the key…".into()),
            Some(Work::TestKey) => return Some("Testing the key…".into()),
            _ => {}
        }
        if !self.key.as_str().trim().is_empty() {
            return Some("Save or clear the new key first.".into());
        }
        if let Some(refused) = &self.refused {
            let refused = refused.trim_end_matches('.');
            return Some(format!("{refused}. Replace the key first."));
        }
        [MeetingSource::Client, MeetingSource::Me]
            .into_iter()
            .find(|source| !self.connected(*source))
            .map(|source| {
                let chosen = self.chosen(source);
                format!("\"{chosen}\" is not connected. Choose another device.")
            })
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
    /// The stored notes were read: the field may be edited.
    pub fn is_ready(&self) -> bool {
        self.saved.is_some()
    }

    /// The stored notes, the first time only: a later read may be older than a save in flight.
    pub fn loaded(&mut self, stored: String) {
        if self.saved.is_none() {
            self.show(&stored);
            self.saved = Some(stored);
        }
    }

    /// Another pane of this meeting sent `text`. A change that waits here wins over it.
    pub fn follow(&mut self, text: &str) {
        if self.saved.as_deref() == Some(self.field.text()) {
            self.show(text);
            self.saved = Some(text.to_owned());
        }
    }

    /// An equal text leaves the field alone, so that the caret stays.
    fn show(&mut self, text: &str) {
        if self.field.text() != text {
            self.field = TextBox::from(text);
        }
    }

    /// Typed and not yet handed to the [`Outbox`].
    fn is_dirty(&self) -> bool {
        (self.saved.as_deref()).is_some_and(|saved| saved != self.field.text())
    }

    /// The text to save, once per change.
    pub fn take_due(&mut self) -> Option<String> {
        let saved = self.saved.as_mut()?;
        if saved == self.field.text() {
            return None;
        }
        *saved = self.field.text().to_owned();
        Some(saved.clone())
    }
}

/// What closing Mkrew does about the notes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Closing {
    Go,
    /// Send what waits and wait for the answers.
    Wait,
    /// Ask the user; the reason the notes would be lost.
    Ask(String),
}

/// Notes the daemon has not confirmed, by meeting. It outlives the panes: closing one, or
/// showing another meeting in it, loses nothing.
#[derive(Default)]
pub struct Outbox {
    waiting: HashMap<Ulid, Waiting>,
    /// Of the newest text of any meeting: an answer to an older one says nothing.
    serial: u64,
    /// A failure was told and no save has worked since.
    told: bool,
}

struct Waiting {
    text: String,
    serial: u64,
    /// Why the last send of `text` failed.
    error: Option<String>,
    /// The user chose to close without it.
    let_go: bool,
}

const OFFLINE: &str = "Mkrew is not connected. The notes are sent when it is back.";

impl Outbox {
    /// `text` is the newest of `meeting`.
    pub fn put(&mut self, meeting: Ulid, text: String) {
        self.serial += 1;
        let waiting = Waiting {
            text,
            serial: self.serial,
            error: None,
            let_go: false,
        };
        self.waiting.insert(meeting, waiting);
    }

    /// Takes what `writer` typed since its last send; the other panes of the meeting show it.
    /// `false` when there was nothing.
    pub fn hand_over(
        &mut self,
        meeting: Ulid,
        writer: &mut Notes,
        others: Vec<&mut Notes>,
    ) -> bool {
        let Some(text) = writer.take_due() else {
            return false;
        };
        for notes in others {
            notes.follow(&text);
        }
        self.put(meeting, text);
        true
    }

    /// What to send for `meeting`, with the serial its answer must name: the answers to
    /// earlier sends no longer count, and an earlier failure is tried again.
    pub fn send(&mut self, meeting: Ulid) -> Option<(u64, &str)> {
        let waiting = self.waiting.get_mut(&meeting)?;
        self.serial += 1;
        waiting.serial = self.serial;
        waiting.error = None;
        Some((waiting.serial, &waiting.text))
    }

    /// The daemon answered a send. `true` for the first failure of an outage: tell the user.
    pub fn answered(&mut self, meeting: Ulid, serial: u64, result: Result<(), String>) -> bool {
        if result.is_ok() {
            self.told = false;
        }
        let Some(waiting) = self
            .waiting
            .get_mut(&meeting)
            .filter(|w| w.serial == serial)
        else {
            return false;
        };
        match result {
            Ok(()) => {
                self.waiting.remove(&meeting);
                false
            }
            Err(error) => {
                waiting.error = Some(error);
                !std::mem::replace(&mut self.told, true)
            }
        }
    }

    /// The notes a close would lose.
    fn held(&self) -> impl Iterator<Item = &Waiting> {
        self.waiting.values().filter(|w| !w.let_go)
    }

    /// What a close does first. An old failure is no reason to ask: what waits is sent again,
    /// and only the answer counts.
    pub fn closing(&self, connected: bool) -> Closing {
        match self.held().next() {
            None => Closing::Go,
            Some(_) if connected => Closing::Wait,
            Some(_) => Closing::Ask(OFFLINE.into()),
        }
    }

    /// Every send a close waits for has its answer.
    pub fn settled(&self) -> bool {
        self.held().all(|w| w.error.is_some())
    }

    /// What a close does once [`Self::settled`], or once it waited long enough: no answer
    /// counts as not saved.
    pub fn waited(&self, connected: bool) -> Closing {
        match self.closing(connected) {
            Closing::Wait => {
                let error = self.held().find_map(|w| w.error.clone());
                Closing::Ask(error.unwrap_or_else(|| "Mkrew could not confirm the save.".into()))
            }
            closing => closing,
        }
    }

    /// The meeting is deleted: its notes went with it.
    pub fn forget(&mut self, meeting: Ulid) {
        self.waiting.remove(&meeting);
    }

    /// The unconfirmed notes of `meeting`, newer than what the daemon holds.
    pub fn text(&self, meeting: Ulid) -> Option<&str> {
        self.waiting.get(&meeting).map(|w| w.text.as_str())
    }

    pub fn meetings(&self) -> Vec<Ulid> {
        self.waiting.keys().copied().collect()
    }

    /// The user chose to close without them. That holds, however often the way out asks
    /// again, until Mkrew has quit or [`Self::stayed`] takes it back.
    pub fn let_go(&mut self) {
        for waiting in self.waiting.values_mut() {
            waiting.let_go = true;
        }
    }

    /// Mkrew stays after all (an update failed or was cancelled, or a question on the way out
    /// was cancelled): the next close asks again.
    pub fn stayed(&mut self) {
        for waiting in self.waiting.values_mut() {
            waiting.let_go = false;
        }
    }

    /// Every unconfirmed text, for the clipboard.
    pub fn unsaved_text(&self) -> String {
        let mut waiting: Vec<&Waiting> = self.waiting.values().collect();
        waiting.sort_unstable_by_key(|w| w.serial);
        let texts: Vec<&str> = waiting.iter().map(|w| w.text.as_str()).collect();
        texts.join("\n\n")
    }
}

/// The word beside the notes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotesWord {
    Saving,
    /// The daemon answered.
    Saved,
    /// With the reason.
    NotSaved(String),
}

/// `None` while there is nothing to say: not read yet, or empty and nothing to save.
pub fn notes_word(
    notes: &Notes,
    outbox: &Outbox,
    meeting: Ulid,
    connected: bool,
) -> Option<NotesWord> {
    if !notes.is_ready() {
        return None;
    }
    let waiting = outbox.waiting.get(&meeting);
    let unsaved = notes.is_dirty() || waiting.is_some();
    Some(match waiting.and_then(|w| w.error.as_ref()) {
        _ if unsaved && !connected => NotesWord::NotSaved(OFFLINE.into()),
        Some(error) => NotesWord::NotSaved(error.clone()),
        None if unsaved => NotesWord::Saving,
        None if notes.field.text().is_empty() => return None,
        None => NotesWord::Saved,
    })
}

/// Where the times stand in notes: `[m:ss]` or `[h:mm:ss]`, as `Ctrl+;` types them.
pub fn stamp_ranges(text: &str) -> Vec<Range<usize>> {
    let is_time = |inside: &str| {
        let mut parts = inside.split(':');
        let digits = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        let first = parts.next().is_some_and(digits);
        let rest: Vec<&str> = parts.collect();
        first && (1..=2).contains(&rest.len()) && rest.iter().all(|p| p.len() == 2 && digits(p))
    };
    (text.match_indices('['))
        .filter_map(|(start, _)| {
            // The longest time is short: do not search the rest of the notes for its end.
            let inside = text[start + 1..].bytes().take(12).position(|b| b == b']')?;
            let end = start + 1 + inside;
            is_time(&text[start + 1..end]).then_some(start..end + 1)
        })
        .collect()
}

/// The width of the notes column beside the transcript in a pane this wide: a third, within
/// what reads as a sheet of paper. `None`: the notes are a tab.
pub fn notes_width(pane_width: f32) -> Option<f32> {
    use crate::theme::{MEETING_NOTES_MAX_WIDTH, MEETING_NOTES_MIN_WIDTH};
    (!is_narrow(pane_width))
        .then(|| (pane_width / 3.0).clamp(MEETING_NOTES_MIN_WIDTH, MEETING_NOTES_MAX_WIDTH))
}

pub fn speaker_label(segment: &Segment) -> String {
    label(segment.source, segment.speaker.as_deref())
}

/// The whole conversation for the clipboard: title, when, then every final row with its
/// translation.
pub fn conversation_text<Z: TimeZone>(
    meeting: &Meeting,
    rows: &[Segment],
    now: i64,
    zone: &Z,
) -> String
where
    Z::Offset: std::fmt::Display,
{
    format!(
        "{}\n{}\n\n{}",
        meeting.title,
        summary_line(meeting, now, zone),
        mkrew_core::meeting::transcript_text(rows, true)
    )
}

/// The name and the content of a finished meeting's text file: title, when, then the summary,
/// the notes and the conversation, each only if there is one.
pub fn text_file<Z: TimeZone>(detail: &MeetingDetail, zone: &Z) -> (String, String)
where
    Z::Offset: std::fmt::Display,
{
    let meeting = &detail.meeting;
    // From the start, not the title: a renamed meeting keeps its one file.
    let name = match zone.timestamp_millis_opt(meeting.started_at).single() {
        Some(start) => format!("Meeting {}.txt", start.format("%Y-%m-%d %H%M")),
        None => "Meeting.txt".into(),
    };
    // `now` = 0: the file is read in later years, so the year is always said.
    let mut text = format!("{}\n{}\n", meeting.title, summary_line(meeting, 0, zone));
    let transcript = mkrew_core::meeting::transcript_text(&detail.segments, true);
    let parts = [
        ("Summary", detail.summary.as_deref().unwrap_or_default()),
        ("Notes", detail.notes.as_str()),
        ("Transcript", transcript.as_str()),
    ];
    for (heading, part) in parts {
        let part = part.trim();
        if !part.is_empty() {
            text.push_str(&format!("\n=== {heading} ===\n\n{part}\n"));
        }
    }
    (name, text)
}

/// Whether row `ix` is a mark that looks like the row above it, so it is not drawn again.
pub fn repeats_mark(rows: &[Segment], ix: usize) -> bool {
    let Some(above) = ix.checked_sub(1).map(|at| &rows[at]) else {
        return false;
    };
    let row = &rows[ix];
    row.kind != SegmentKind::Speech
        && above.kind == row.kind
        && above.start_ms / 1_000 == row.start_ms / 1_000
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

/// The second line of a meeting: when it started, then its length or how it stands. A live one
/// says so first, beside its dot. The year is said only when it is not this one.
pub fn summary_line<Z: TimeZone>(meeting: &Meeting, now: i64, zone: &Z) -> String
where
    Z::Offset: std::fmt::Display,
{
    let at = |ms| zone.timestamp_millis_opt(ms).single();
    let length = || format_elapsed(u64::try_from(length_ms(meeting, now)).unwrap_or(0));
    let mut parts = Vec::with_capacity(3);
    if meeting.state == MeetingState::Live {
        parts.push("Live".into());
    }
    if let Some(start) = at(meeting.started_at) {
        let this_year = at(now).is_some_and(|now| now.year() == start.year());
        let format = if this_year {
            "%a %-d %b, %H:%M"
        } else {
            "%-d %b %Y, %H:%M"
        };
        parts.push(start.format(format).to_string());
    }
    match meeting.state {
        MeetingState::Live => {}
        MeetingState::Ended => parts.push(length()),
        MeetingState::Interrupted => {
            if meeting.ended_at.is_some() {
                parts.push(length());
            }
            parts.push("Interrupted".into());
        }
    }
    parts.join(" · ")
}

/// The answer of `meeting.list` and the query it answers: the rows on screen may be those of an
/// older search while the typed one is out.
pub struct Listed {
    /// Trimmed, as sent.
    pub query: String,
    pub result: Result<Vec<Meeting>, String>,
}

impl Listed {
    pub fn meetings(&self) -> &[Meeting] {
        self.result.as_deref().unwrap_or_default()
    }

    pub fn answers(&self, typed: &str) -> bool {
        self.query == typed.trim()
    }

    /// The workspace has no meeting: only the answer to no query can say so.
    pub fn is_empty_workspace(&self, typed: &str) -> bool {
        self.query.is_empty()
            && self.answers(typed)
            && self.result.as_ref().is_ok_and(Vec::is_empty)
    }
}

/// The highlighted row once `new` replaces `previous`: a new search highlights its first row, so
/// that Enter has a target one can see.
pub fn list_cursor(
    previous: Option<&Listed>,
    new: &Listed,
    cursor: Option<usize>,
) -> Option<usize> {
    let count = new.meetings().len();
    let searched = !new.query.is_empty() && previous.is_none_or(|old| old.query != new.query);
    if searched {
        (count > 0).then_some(0)
    } else {
        cursor.filter(|at| *at < count)
    }
}

/// What Enter does on the list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ListEnter {
    Open(Ulid),
    /// The rows are not those of the typed query (or could not be read): read them now.
    Search,
    NewMeeting,
    Nothing,
}

/// Whether Enter on the list opens the New meeting form: no search, and no row picked.
pub fn opens_form(listed: &Listed, typed: &str, cursor: Option<usize>) -> bool {
    listed.query.is_empty() && listed.answers(typed) && listed.result.is_ok() && cursor.is_none()
}

pub fn list_enter(listed: Option<&Listed>, typed: &str, cursor: Option<usize>) -> ListEnter {
    let Some(listed) = listed.filter(|listed| listed.answers(typed) && listed.result.is_ok())
    else {
        return ListEnter::Search;
    };
    if opens_form(listed, typed, cursor) {
        return ListEnter::NewMeeting;
    }
    cursor
        .and_then(|at| listed.meetings().get(at))
        .map_or(ListEnter::Nothing, |meeting| ListEnter::Open(meeting.id))
}

/// Below this width the notes become a tab beside the transcript.
pub fn is_narrow(pane_width: f32) -> bool {
    pane_width < crate::theme::MEETING_WIDE_MIN
}

/// A title for a question: a long one would make a wall of it.
pub fn short_title(title: &str) -> Cow<'_, str> {
    match title.char_indices().nth(60) {
        Some((end, _)) => format!("{}…", title[..end].trim_end()).into(),
        None => title.into(),
    }
}

/// `text` as the daemon's search folds it, and for each of its bytes the byte of `text` it
/// came from.
fn folded(text: &str) -> (String, Vec<usize>) {
    let mut low = String::with_capacity(text.len());
    let mut from = Vec::with_capacity(text.len() + 1);
    for (at, c) in text.char_indices() {
        for l in c.to_lowercase() {
            low.push(l);
            from.resize(low.len(), at);
        }
    }
    from.push(text.len());
    (low, from)
}

/// Where `needle` (lowercase) stands in `text`, ignoring case.
pub fn find_ranges(text: &str, needle: &str) -> Vec<Range<usize>> {
    if needle.is_empty() {
        return Vec::new();
    }
    let (low, from) = folded(text);
    (low.match_indices(needle))
        .map(|(at, found)| {
            // The end of the last matched character, also when it folded into several.
            let last = from[at + found.len() - 1];
            let end = last + text[last..].chars().next().map_or(0, char::len_utf8);
            from[at]..end
        })
        .collect()
}

/// The first row whose text or translation holds `needle` (lowercase).
pub fn first_match(rows: &[Segment], needle: &str) -> Option<usize> {
    let holds = |text: &str| text.to_lowercase().contains(needle);
    (rows.iter()).position(|row| {
        !needle.is_empty()
            && row.kind == SegmentKind::Speech
            && (holds(&row.text) || row.translation.as_deref().is_some_and(holds))
    })
}

/// `range` of `text` widened to whole words: a quick drag stops inside them.
pub fn whole_words(text: &str, range: Range<usize>) -> &str {
    let word = |c: char| c.is_alphanumeric() || c == '-' || c == '\'';
    let Some(picked) = text.get(range.clone()) else {
        return "";
    };
    let lead = picked.len() - picked.trim_start().len();
    let picked = picked.trim();
    if picked.is_empty() {
        return "";
    }
    let (mut start, mut end) = (range.start + lead, range.start + lead + picked.len());
    if text[start..].starts_with(word) {
        start = text[..start].trim_end_matches(word).len();
    }
    if text[..end].ends_with(word) {
        end = text.len() - text[end..].trim_start_matches(word).len();
    }
    &text[start..end]
}
