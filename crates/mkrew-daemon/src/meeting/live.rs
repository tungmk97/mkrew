//! The live meeting: two sources, their provider streams, and the segments they produce.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;
use std::time::{Duration, Instant};

use mkrew_core::meeting::{Segmenter, Token, start_request};
use mkrew_protocol::{
    Event, Glossary, LiveMeeting, Meeting, MeetingLevel, MeetingSetParams, MeetingSource,
    MeetingStatus, MeetingUpdate, PendingText, Secret, Segment, SegmentKind, SourceState,
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;

use super::audio::{Audio, BLOCK_MS, Block, Devices, rms};
use super::recorder::Recorder;
use super::stream::{self, Input, Output, Spec};
use lane::{Backlog, Feed, Lane, RETRY_FIRST, has_sound};
use watch::Watch;
pub use watch::{Alert, LIMITS, Limits};

mod lane;
mod watch;

#[cfg(test)]
pub(super) mod tests;

const TICK: Duration = Duration::from_millis(20);
const LEVEL_EVERY: Duration = Duration::from_millis(200);
const SAVE_EVERY: Duration = Duration::from_millis(500);
const REOPEN_EVERY: Duration = Duration::from_secs(1);
const RETRY_MAX: Duration = Duration::from_secs(30);
/// The provider ends a stream after 300 minutes.
const STREAM_MAX_MS: i64 = 290 * 60 * 1_000;
/// A little more than a stream waits for its own last text.
const STOP_WAIT: Duration = Duration::from_secs(12);
/// A shorter time without a device is not worth a mark.
const LOST_MIN_MS: i64 = 1_000;
/// The microphone first: a Bluetooth headset then picks call mode before the output is opened.
const OPEN_ORDER: [MeetingSource; 2] = [MeetingSource::Me, MeetingSource::Client];

/// Where a meeting's results go.
pub trait Sink: Send + 'static {
    fn glossary(&self) -> Glossary;
    /// `false` keeps the rows for the next try.
    fn save(&self, segments: &[Segment]) -> bool;
    fn event(&self, event: Event);
    /// The meeting called `title` looks forgotten. [`Alert::End`] asks for a `Stop`.
    fn alert(&self, alert: Alert, title: &str);
}

pub struct Setup {
    pub meeting: Meeting,
    pub started: Instant,
    pub translate: bool,
    pub output: String,
    pub input: String,
    pub client: Box<dyn Audio>,
    pub me: Box<dyn Audio>,
    pub devices: Arc<dyn Devices>,
    pub url: String,
    pub key: Secret,
    /// `None`: the audio is not saved.
    pub recorder: Option<Recorder>,
    pub limits: Limits,
}

pub enum Command {
    Set(MeetingSetParams),
    /// The user replaced the API key: the next streams use it, and a failed source tries again.
    Key(Secret),
    /// The user renamed the meeting: the status says so.
    Title(String),
    /// Saves what was published so far; answered `false` when it could not be.
    Flush(oneshot::Sender<bool>),
    /// Answered when the last text is saved: `false` when some of it could not be.
    /// No other command but `Flush` and `Title` follows it.
    Stop(oneshot::Sender<bool>),
}

/// A device that was opened off the async threads.
struct Opened {
    source: MeetingSource,
    serial: u32,
    result: Result<Box<dyn Audio>, String>,
}

struct Live<S> {
    meeting: Meeting,
    translate: bool,
    devices: Arc<dyn Devices>,
    url: String,
    key: Secret,
    sink: S,
    lanes: [Lane; 2],
    recorder: Option<Recorder>,
    /// Why the audio is no longer saved.
    recording_error: Option<String>,
    watch: Watch,
    feeds: HashMap<u32, Feed>,
    next_stream: u32,
    next_seq: u32,
    rev: u64,
    unsaved: BTreeMap<u32, Segment>,
    /// While stopping: the save after the last stream ended was made.
    saved_at_end: bool,
    shown: Option<LiveMeeting>,
    opened: UnboundedSender<Opened>,
    streams: UnboundedSender<(u32, Output)>,
}

pub async fn run<S: Sink>(setup: Setup, sink: S, mut commands: UnboundedReceiver<Command>) {
    let started = setup.started;
    let (mut live, mut opened_rx, mut streams_rx) = Live::new(setup, sink);
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let (mut level_at, mut save_at) = (started, started);
    let mut stopping: Option<(Instant, oneshot::Sender<bool>)> = None;
    loop {
        tokio::select! {
            // A closed channel while stopping would be ready at once, over and over; the
            // daemon's shutdown waits for the stop instead.
            command = commands.recv(), if stopping.is_none() || !commands.is_closed() => match command {
                Some(Command::Set(params)) => live.set(params),
                Some(Command::Key(key)) => {
                    live.key = key;
                    live.set(MeetingSetParams::default());
                }
                Some(Command::Title(title)) => live.meeting.title = title,
                Some(Command::Flush(done)) => {
                    let _ = done.send(live.save());
                }
                Some(Command::Stop(done)) => {
                    let now = Instant::now();
                    live.end_audio(now);
                    stopping = Some((now + STOP_WAIT, done));
                }
                // The daemon lets go while the meeting stops: the stop goes on, and the guard
                // turns this branch off.
                None if stopping.is_some() => {}
                // The daemon is stopping: keep what is final and leave.
                None => {
                    live.save();
                    return;
                }
            },
            Some(opened) = opened_rx.recv() => live.opened(opened),
            Some((id, output)) = streams_rx.recv() => live.output(id, output),
            _ = tick.tick() => {
                let now = Instant::now();
                if stopping.is_none() {
                    live.pull(now);
                    live.look_forgotten(now);
                    if now >= level_at {
                        level_at = now + LEVEL_EVERY;
                        let [client, me] = &live.lanes;
                        live.sink.event(Event::MeetingLevel(MeetingLevel {
                            client: client.level,
                            me: me.level,
                        }));
                    }
                }
                if now >= save_at {
                    save_at = now + SAVE_EVERY;
                    live.save();
                }
            }
        }
        match stopping.take() {
            // The devices are closed on purpose now, so no status is shown.
            Some((deadline, done)) => {
                if let Some(saved) = live.finish(deadline, Instant::now()) {
                    let _ = done.send(saved);
                    return;
                }
                stopping = Some((deadline, done));
            }
            None => live.show_status(),
        }
    }
}

impl<S: Sink> Live<S> {
    fn new(
        setup: Setup,
        sink: S,
    ) -> (
        Self,
        UnboundedReceiver<Opened>,
        UnboundedReceiver<(u32, Output)>,
    ) {
        let (opened, opened_rx) = unbounded_channel();
        let (streams, streams_rx) = unbounded_channel();
        let started = setup.started;
        let live = Self {
            meeting: setup.meeting,
            translate: setup.translate,
            devices: setup.devices,
            url: setup.url,
            key: setup.key,
            sink,
            lanes: [
                Lane::new(MeetingSource::Client, setup.output, setup.client, started),
                Lane::new(MeetingSource::Me, setup.input, setup.me, started),
            ],
            recorder: setup.recorder,
            recording_error: None,
            watch: Watch::new(setup.limits, started),
            feeds: HashMap::new(),
            next_stream: 0,
            next_seq: 0,
            rev: 0,
            unsaved: BTreeMap::new(),
            saved_at_end: false,
            shown: None,
            opened,
            streams,
        };
        (live, opened_rx, streams_rx)
    }

    fn lane(&mut self, source: MeetingSource) -> &mut Lane {
        match source {
            MeetingSource::Client => &mut self.lanes[0],
            MeetingSource::Me => &mut self.lanes[1],
        }
    }

    /// Moves audio from the devices to the streams.
    fn pull(&mut self, now: Instant) {
        for source in [MeetingSource::Client, MeetingSource::Me] {
            let fresh = self.lane(source).take(now);
            self.feed(source, now, &fresh);
        }
        self.write_recording();
        self.reopen(now);
    }

    /// Quiet counts only while the provider hears the meeting: in an outage nobody knows
    /// whether someone speaks, and a provider that refused everything costs nothing.
    fn look_forgotten(&mut self, now: Instant) {
        let on = |state| self.lanes.iter().any(|lane| lane.link == state);
        let listening =
            on(SourceState::Live) && !on(SourceState::Connecting) && !on(SourceState::Reconnecting);
        if let Some(alert) = self.watch.step(now, listening) {
            self.sink.alert(alert, &self.meeting.title);
        }
    }

    /// One source's step: its samples become blocks, and the blocks go to a stream.
    fn feed(&mut self, source: MeetingSource, now: Instant, fresh: &[f32]) {
        let lane = self.lane(source);
        let before = lane.track.next_ms();
        let blocks = lane.track.blocks(now, fresh);
        if let Some(block) = blocks.last() {
            lane.level = rms(&block.samples);
        }
        // Where the first of these blocks begins; later than `before` only after a system sleep.
        let first = lane.track.next_ms() - blocks.len() as i64 * BLOCK_MS;
        if first > before {
            self.slept(source, before, first, now);
        }
        for block in blocks {
            if let Some(recorder) = &mut self.recorder {
                recorder.add(&block);
            }
            self.send(source, block);
        }
        let lane = self.lane(source);
        // Only a live one: a switch gives up the audio that another still holds.
        let old = lane.link == SourceState::Live
            && lane.stream.as_ref().is_some_and(|(_, began, _)| {
                now.saturating_duration_since(lane.track.started())
                    .as_millis() as i64
                    - began
                    > STREAM_MAX_MS
            });
        if old {
            self.switch(source, now);
        } else if lane.stream.is_none()
            && lane.link != SourceState::Failed
            && !lane.backlog.blocks.is_empty()
            && now >= lane.retry_at
        {
            self.open_stream(source);
        }
    }

    /// Saves the sound that both sources have given, however far one was fed before the other
    /// (after a stall it is seconds). A disk that takes no more ends the recording, not the
    /// meeting.
    fn write_recording(&mut self) {
        let [client, me] = &self.lanes;
        let both = client.track.next_ms().min(me.track.next_ms());
        if let Some(recorder) = &mut self.recorder
            && let Err(e) = recorder.write_until(both)
        {
            tracing::error!("a meeting's audio is not saved any more: {e}");
            self.recorder = None;
            self.recording_error = Some(e.to_string());
        }
    }

    /// The system slept: nothing was heard from `before` to `first`, and a stream needs
    /// contiguous audio, so what still waits is given up and a new stream starts.
    fn slept(&mut self, source: MeetingSource, before: i64, first: i64, now: Instant) {
        let lane = self.lane(source);
        if lane.link == SourceState::Failed {
            // The mark of the failed time covers it.
            lane.sound_ms = first;
            return;
        }
        let backlog = std::mem::take(&mut lane.backlog);
        let mut from = before;
        if !backlog.blocks.is_empty() {
            from = backlog.start_ms().unwrap_or(before);
        } else if let Some((start_ms, end_ms)) = backlog.gap {
            // The audio between this and `before` went to the stream, which may still finish it.
            self.mark_once(source, start_ms, end_ms);
        }
        self.mark_once(source, from, first);
        self.switch(source, now);
    }

    fn send(&mut self, source: MeetingSource, block: Block) {
        let lane = match source {
            MeetingSource::Client => &mut self.lanes[0],
            MeetingSource::Me => &mut self.lanes[1],
        };
        if has_sound(&block) {
            lane.sound_ms = block.at_ms + BLOCK_MS;
        }
        if lane.link == SourceState::Failed {
            return;
        }
        let refused = match &lane.stream {
            Some((id, _, input)) => {
                if let Some(feed) = self.feeds.get_mut(id) {
                    feed.given(&block);
                }
                match input.send(Input::Block(block)) {
                    Err(tokio::sync::mpsc::error::SendError(Input::Block(block))) => Some(block),
                    _ => None,
                }
            }
            None => Some(block),
        };
        // The stream just ended: its own unfinished audio goes in front of this later.
        if let Some(block) = refused {
            lane.backlog.push(block);
        }
    }

    /// Opens the default devices that are gone, once one of them is due. Only the system
    /// default is looked for again; a named device needs the user.
    fn reopen(&mut self, now: Instant) {
        // One open at a time keeps the order of `OPEN_ORDER`.
        if self.lanes.iter().any(|l| l.opening) {
            return;
        }
        let gone = |l: &Lane| l.audio.is_none() && l.device.is_empty();
        if !self.lanes.iter().any(|l| gone(l) && now >= l.reopen_at) {
            return;
        }
        let sources = OPEN_ORDER
            .into_iter()
            .filter(|source| gone(self.lane(*source)))
            .collect();
        self.open_devices(sources);
    }

    /// Opens the devices one after the other, in the given order.
    fn open_devices(&mut self, sources: Vec<MeetingSource>) {
        if sources.is_empty() {
            return;
        }
        let picks: Vec<_> = (sources.into_iter())
            .map(|source| {
                let lane = self.lane(source);
                lane.opening = true;
                (source, lane.serial, lane.device.clone())
            })
            .collect();
        let (devices, opened) = (Arc::clone(&self.devices), self.opened.clone());
        tokio::task::spawn_blocking(move || {
            for (source, serial, name) in picks {
                let result = devices.open(source, &name);
                let _ = opened.send(Opened {
                    source,
                    serial,
                    result,
                });
            }
        });
    }

    fn open_stream(&mut self, source: MeetingSource) {
        self.next_stream += 1;
        let id = self.next_stream;
        let glossary = self.sink.glossary();
        let client = source == MeetingSource::Client;
        let spec = Spec {
            id,
            url: self.url.clone(),
            key: self.key.clone(),
            request: start_request(client, self.translate, &glossary),
        };
        let (input, input_rx) = unbounded_channel();
        let lane = self.lane(source);
        lane.switch_due = false;
        let began = lane.backlog.blocks.front().map_or(0, |b| b.at_ms);
        let known_ms = lane.known_ms;
        let mut feed = Feed {
            source,
            segmenter: Segmenter::new(began, known_ms),
            seqs: HashMap::new(),
            began,
            replied: false,
            open_ms: began.max(known_ms),
            end_ms: began,
            sound_ms: began,
        };
        for block in lane.backlog.blocks.drain(..) {
            feed.given(&block);
            // The receiver is alive in this function, so the send cannot fail.
            let _ = input.send(Input::Block(block));
        }
        lane.stream = Some((id, began, input));
        self.feeds.insert(id, feed);
        tokio::spawn(stream::run(spec, input_rx, self.streams.clone()));
    }

    /// Replaces a source's stream while it works.
    fn switch(&mut self, source: MeetingSource, now: Instant) {
        let lane = self.lane(source);
        // Its unfinished words stay until they are final, or the new stream has words.
        if !lane.pending.is_empty() {
            lane.held = lane.held.or(lane.stream.as_ref().map(|(id, ..)| *id));
        }
        lane.switch(now);
    }

    fn set(&mut self, params: MeetingSetParams) {
        let now = Instant::now();
        let mut changed = Vec::new();
        for (source, name) in OPEN_ORDER.into_iter().zip([params.input, params.output]) {
            if let Some(name) = name {
                let lane = self.lane(source);
                lane.device = name;
                lane.serial += 1;
                lane.lost_ms.get_or_insert(lane.track.next_ms());
                lane.audio = None;
                lane.device_error = None;
                changed.push(source);
            }
        }
        self.open_devices(changed);
        let translate = params.translate.filter(|on| *on != self.translate);
        if let Some(on) = translate {
            self.translate = on;
        }
        for source in [MeetingSource::Client, MeetingSource::Me] {
            let client = source == MeetingSource::Client;
            if params.apply_keywords || (client && translate.is_some()) {
                let lane = self.lane(source);
                // A stream that is not live still holds audio that a switch would give up.
                if lane.stream.is_some() && lane.link != SourceState::Live {
                    lane.switch_due = true;
                } else {
                    self.switch(source, now);
                }
            }
        }
        for source in [MeetingSource::Client, MeetingSource::Me] {
            if self.lane(source).link == SourceState::Failed {
                self.lane(source).switch(now);
            }
            self.mark_failed(source);
        }
    }

    /// Marks the sound that a failed provider did not get.
    fn mark_failed(&mut self, source: MeetingSource) {
        let lane = self.lane(source);
        let (end, sound) = (lane.track.next_ms(), lane.sound_ms);
        if let Some(since) = lane.failed_ms.take()
            && sound > since
        {
            self.mark_once(source, since, end);
        }
    }

    /// Marks the time without a device, up to now.
    fn mark_lost_device(&mut self, source: MeetingSource) {
        let lane = self.lane(source);
        let end = lane.track.next_ms();
        if let Some(since) = lane.lost_ms.take()
            && end - since >= LOST_MIN_MS
        {
            self.mark_once(source, since, end);
        }
    }

    /// A gap for what of this stretch is not in `marked` yet.
    fn mark_once(&mut self, source: MeetingSource, from: i64, to: i64) {
        let lane = self.lane(source);
        let mut pieces = vec![(from, to)];
        for &(start, end) in &lane.marked {
            pieces = (pieces.into_iter())
                .flat_map(|(from, to)| [(from, to.min(start)), (from.max(end), to)])
                .filter(|(from, to)| from < to)
                .collect();
        }
        lane.marked.extend_from_slice(&pieces);
        for (from, to) in pieces {
            self.mark(source, SegmentKind::Gap, from, to);
        }
    }

    /// Marks the sound that a stream was given and will not turn into text.
    fn mark_unfinished(&mut self, feed: &Feed) {
        if feed.sound_ms > feed.open_ms {
            self.mark_once(feed.source, feed.open_ms, feed.end_ms);
        }
    }

    fn opened(&mut self, opened: Opened) {
        let lane = self.lane(opened.source);
        if lane.serial != opened.serial {
            return;
        }
        lane.opening = false;
        match opened.result {
            Ok(audio) => {
                lane.audio = Some(audio);
                lane.device_error = None;
                self.mark_lost_device(opened.source);
            }
            Err(error) => {
                lane.device_error = Some(error);
                lane.reopen_at = Instant::now() + REOPEN_EVERY;
            }
        }
    }

    fn output(&mut self, id: u32, output: Output) {
        let Some(feed) = self.feeds.get(&id) else {
            return;
        };
        let source = feed.source;
        let current = self
            .lane(source)
            .stream
            .as_ref()
            .is_some_and(|(now, ..)| *now == id);
        match output {
            Output::Open if current => {
                let lane = self.lane(source);
                lane.link = SourceState::Live;
                if lane.switch_due {
                    self.switch(source, Instant::now());
                }
            }
            Output::Reconnecting if current => self.lane(source).link = SourceState::Reconnecting,
            Output::Open | Output::Reconnecting => {}
            Output::Reply(reply) => {
                let Some(feed) = self.feeds.get_mut(&id) else {
                    return;
                };
                // The provider is done with this audio, with or without words in it.
                let done_ms = feed.began.saturating_add_unsigned(reply.done_ms());
                feed.open_ms = feed.open_ms.max(done_ms);
                let first = !std::mem::replace(&mut feed.replied, true);
                let began = feed.began;
                if current {
                    self.lane(source).retry_wait = RETRY_FIRST;
                }
                if first {
                    self.answered(source, began);
                }
                self.text(id, source, current, &reply.tokens);
            }
            Output::Finished => {
                self.feeds.remove(&id);
                self.drop_held(source, id);
            }
            // The stream has logged why; the reason can be the provider's own text.
            Output::Lost { audio, .. } => {
                self.feeds.remove(&id);
                if current {
                    let lane = self.lane(source);
                    lane.stream = None;
                    lane.link = SourceState::Reconnecting;
                    lane.backlog.give_back(audio);
                    lane.retry_at = Instant::now() + lane.retry_wait;
                    lane.retry_wait = (lane.retry_wait * 2).min(RETRY_MAX);
                    self.clear_pending(source);
                } else {
                    self.drop_held(source, id);
                    if audio.iter().any(has_sound)
                        && let (Some(first), Some(last)) = (audio.first(), audio.last())
                    {
                        // No other stream will get this audio.
                        self.mark_once(source, first.at_ms, last.at_ms + BLOCK_MS);
                    }
                }
            }
            Output::Failed(reason) => {
                let Some(feed) = self.feeds.remove(&id) else {
                    return;
                };
                if current {
                    let lane = self.lane(source);
                    lane.stream = None;
                    lane.link = SourceState::Failed;
                    lane.error = Some(reason);
                    // What already fell out gets its own row: a mark from there on would
                    // stretch over the words of a replaced stream.
                    let gap = lane.backlog.take_gap();
                    let since = lane.backlog.start_ms().unwrap_or(feed.open_ms);
                    let since = since.min(feed.open_ms);
                    lane.failed_ms = Some(gap.map_or(since, |(_, end)| since.max(end)));
                    lane.backlog = Backlog::default();
                    if let Some((start_ms, end_ms)) = gap {
                        self.mark_once(source, start_ms, end_ms);
                    }
                    self.clear_pending(source);
                } else {
                    self.drop_held(source, id);
                    self.mark_unfinished(&feed);
                }
            }
        }
    }

    /// A stream's first reply, before its text: only now is it known to work, so only now are
    /// the rows written that stand before its text. A replaced stream writes them too: it may
    /// be the one that transcribes the audio after the gap.
    fn answered(&mut self, source: MeetingSource, began: i64) {
        let lane = self.lane(source);
        let spoke = lane.known_ms > i64::MIN;
        if let Some((start_ms, end_ms)) = lane.backlog.take_gap() {
            self.mark_once(source, start_ms, end_ms);
        }
        if source == MeetingSource::Client && spoke {
            self.mark(source, SegmentKind::SpeakersReset, began, began);
        }
    }

    fn text(&mut self, id: u32, source: MeetingSource, current: bool, tokens: &[Token]) {
        let Some(feed) = self.feeds.get_mut(&id) else {
            return;
        };
        let step = feed.segmenter.step(tokens);
        let mut changed = Vec::with_capacity(step.changed.len());
        for (index, draft) in step.changed {
            let seq = *feed.seqs.entry(index).or_insert_with(|| {
                let seq = self.next_seq;
                self.next_seq += 1;
                seq
            });
            feed.open_ms = feed.open_ms.max(draft.end_ms);
            changed.push(Segment {
                seq,
                kind: SegmentKind::Speech,
                source,
                speaker: draft.speaker,
                start_ms: draft.start_ms,
                end_ms: draft.end_ms,
                text: draft.text,
                translation: draft.translation,
            });
        }
        let pending: Vec<PendingText> = (step.pending.into_iter())
            .map(|open| PendingText {
                source,
                speaker: open.speaker,
                text: open.text,
                start_ms: open.start_ms,
                row: open.row.and_then(|index| feed.seqs.get(&index).copied()),
            })
            .collect();
        let lane = self.lane(source);
        for segment in &changed {
            lane.known_ms = lane.known_ms.max(segment.end_ms);
        }
        let shows = if current {
            lane.held.is_none() || !pending.is_empty() || !changed.is_empty()
        } else {
            lane.held == Some(id)
        };
        if shows && current {
            lane.held = None;
        }
        let mut pending_changed = false;
        if shows {
            pending_changed = lane.pending != pending;
            lane.pending = pending;
        }
        if pending_changed || !changed.is_empty() {
            self.watch.heard();
            self.publish(changed);
        }
    }

    /// Takes a source's unfinished text off the screen: its stream will not update it.
    fn clear_pending(&mut self, source: MeetingSource) {
        let lane = self.lane(source);
        lane.held = None;
        if !lane.pending.is_empty() {
            lane.pending.clear();
            self.publish(Vec::new());
        }
    }

    /// A replaced stream ended: words it did not finish leave the screen.
    fn drop_held(&mut self, source: MeetingSource, id: u32) {
        if self.lane(source).held == Some(id) {
            self.clear_pending(source);
        }
    }

    fn mark(&mut self, source: MeetingSource, kind: SegmentKind, start_ms: i64, end_ms: i64) {
        let seq = self.next_seq;
        self.next_seq += 1;
        self.publish(vec![Segment {
            seq,
            kind,
            source,
            speaker: None,
            start_ms,
            end_ms,
            text: String::new(),
            translation: None,
        }]);
    }

    fn publish(&mut self, segments: Vec<Segment>) {
        for segment in &segments {
            self.unsaved.insert(segment.seq, segment.clone());
        }
        self.rev += 1;
        self.sink.event(Event::MeetingUpdate(MeetingUpdate {
            id: self.meeting.id,
            rev: self.rev,
            segments,
            pending: (self.lanes.iter())
                .flat_map(|l| l.pending.iter().cloned())
                .collect(),
        }));
    }

    /// `false` when rows are left for the next try.
    fn save(&mut self) -> bool {
        if self.unsaved.is_empty() {
            return true;
        }
        let rows: Vec<Segment> = std::mem::take(&mut self.unsaved).into_values().collect();
        let saved = self.sink.save(&rows);
        if !saved {
            self.unsaved = rows.into_iter().map(|row| (row.seq, row)).collect();
        }
        saved
    }

    /// The answer to `Stop`, once nothing is left to wait for or the time is up.
    fn finish(&mut self, deadline: Instant, now: Instant) -> Option<bool> {
        // The last text is saved at once; after a failure the tick tries again.
        if self.feeds.is_empty() && !std::mem::replace(&mut self.saved_at_end, true) {
            self.save();
        }
        if now < deadline && !(self.feeds.is_empty() && self.unsaved.is_empty()) {
            return None;
        }
        self.give_up();
        Some(self.save())
    }

    /// Sends what the devices still hold, closes them, and asks the streams for their last text.
    fn end_audio(&mut self, now: Instant) {
        for source in [MeetingSource::Client, MeetingSource::Me] {
            let fresh = self.lane(source).take(now);
            self.feed(source, now, &fresh);
            let lane = self.lane(source);
            lane.audio = None;
            // A device that is still being opened is dropped when it arrives.
            lane.serial += 1;
            self.mark_lost_device(source);
            let lane = self.lane(source);
            // Audio with sound that still waits gets one try now; a failed provider has none.
            if lane.link != SourceState::Failed && lane.backlog.blocks.iter().any(has_sound) {
                self.open_stream(source);
            }
            let lane = self.lane(source);
            if let Some((_, _, input)) = lane.stream.take() {
                let _ = input.send(Input::End);
            }
            let waiting = std::mem::take(&mut lane.backlog).lost();
            self.clear_pending(source);
            if let Some((start_ms, end_ms)) = waiting {
                self.mark_once(source, start_ms, end_ms);
            }
            self.mark_failed(source);
        }
        // Dropped, the file is complete before the stop is answered.
        self.recorder = None;
    }

    /// Marks what the streams that are still busy did not finish.
    fn give_up(&mut self) {
        for feed in std::mem::take(&mut self.feeds).into_values() {
            self.mark_unfinished(&feed);
        }
    }

    /// Tells the clients when something they show changed.
    fn show_status(&mut self) {
        let now = LiveMeeting {
            meeting: self.meeting.clone(),
            translate: self.translate,
            output: self.lanes[0].device.clone(),
            input: self.lanes[1].device.clone(),
            sources: self.lanes.iter().map(Lane::status).collect(),
            recording: self.recorder.is_some(),
            recording_error: self.recording_error.clone(),
        };
        if self.shown.as_ref() != Some(&now) {
            self.shown = Some(now.clone());
            self.sink
                .event(Event::MeetingStatus(MeetingStatus { live: Some(now) }));
        }
    }
}
