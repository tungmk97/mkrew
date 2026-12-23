//! The live meeting: two sources, their provider streams, and the segments they produce.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Arc;
use std::time::{Duration, Instant};

use mkrew_core::meeting::{Segmenter, Token, start_request};
use mkrew_protocol::{
    Event, Glossary, LiveMeeting, Meeting, MeetingLevel, MeetingSetParams, MeetingSource,
    MeetingStatus, MeetingUpdate, PendingText, Secret, Segment, SegmentKind, SourceState,
    SourceStatus,
};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;

use super::audio::{Audio, BLOCK_MS, Block, Devices, Track, rms};
use super::stream::{self, Input, Output, Spec};

#[cfg(test)]
mod tests;

const TICK: Duration = Duration::from_millis(20);
const LEVEL_EVERY: Duration = Duration::from_millis(200);
const SAVE_EVERY: Duration = Duration::from_millis(500);
const REOPEN_EVERY: Duration = Duration::from_secs(1);
const RETRY_FIRST: Duration = Duration::from_secs(1);
const RETRY_MAX: Duration = Duration::from_secs(30);
/// Five minutes of audio wait for a provider that is away.
const BACKLOG_MAX: usize = 3_000;
/// The provider ends a stream after 300 minutes.
const STREAM_MAX_MS: i64 = 290 * 60 * 1_000;
/// A little more than a stream waits for its own last text.
const STOP_WAIT: Duration = Duration::from_secs(12);
/// The microphone first: a Bluetooth headset then picks call mode before the output is opened.
const OPEN_ORDER: [MeetingSource; 2] = [MeetingSource::Me, MeetingSource::Client];

/// Where a meeting's results go.
pub trait Sink: Send + 'static {
    fn glossary(&self) -> Glossary;
    /// `false` keeps the rows for the next try.
    fn save(&self, segments: &[Segment]) -> bool;
    fn event(&self, event: Event);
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
}

pub enum Command {
    Set(MeetingSetParams),
    /// The user replaced the API key: the next streams use it, and a failed source tries again.
    Key(Secret),
    /// Answered when the last text is saved.
    Stop(oneshot::Sender<()>),
}

fn has_sound(block: &Block) -> bool {
    block.samples.iter().any(|s| *s != 0)
}

/// Audio waiting for a stream; the oldest falls out and leaves a gap.
#[derive(Default)]
struct Backlog {
    blocks: VecDeque<Block>,
    gap: Option<(i64, i64)>,
}

impl Backlog {
    fn push(&mut self, block: Block) {
        self.blocks.push_back(block);
        self.trim();
    }

    /// Audio that a lost stream did not finish, older than anything here.
    fn give_back(&mut self, audio: Vec<Block>) {
        for block in audio.into_iter().rev() {
            self.blocks.push_front(block);
        }
        self.trim();
    }

    fn trim(&mut self) {
        while self.blocks.len() > BACKLOG_MAX
            && let Some(lost) = self.blocks.pop_front()
        {
            let start = self.gap.map_or(lost.at_ms, |(start, _)| start);
            self.gap = Some((start, lost.at_ms + BLOCK_MS));
        }
    }

    fn take_gap(&mut self) -> Option<(i64, i64)> {
        self.gap.take()
    }

    /// Where the waiting audio begins, with what already fell out of it.
    fn start_ms(&self) -> Option<i64> {
        let front = self.blocks.front().map(|b| b.at_ms);
        self.gap.map(|(start, _)| start).or(front)
    }

    /// The stretch that is lost when no stream will take this audio; `None` for only silence.
    fn lost(&self) -> Option<(i64, i64)> {
        if self.gap.is_none() && !self.blocks.iter().any(has_sound) {
            return None;
        }
        let back = self.blocks.back().map(|b| b.at_ms + BLOCK_MS);
        Some((self.start_ms()?, back.or(self.gap.map(|(_, end)| end))?))
    }
}

struct Lane {
    source: MeetingSource,
    device: String,
    audio: Option<Box<dyn Audio>>,
    /// Counts device changes, so a late open of an old choice is dropped.
    serial: u32,
    opening: bool,
    reopen_at: Instant,
    track: Track,
    backlog: Backlog,
    /// The stream that gets the audio now, and the meeting time it began.
    stream: Option<(u32, i64, UnboundedSender<Input>)>,
    retry_at: Instant,
    retry_wait: Duration,
    /// Words up to here are in the transcript; a replacement stream repeats some.
    known_ms: i64,
    /// End of the last block that held sound.
    sound_ms: i64,
    link: SourceState,
    error: Option<String>,
    /// Meeting time since when a failed provider gets no audio.
    failed_ms: Option<i64>,
    device_error: Option<String>,
    pending: Vec<PendingText>,
    level: f32,
}

impl Lane {
    fn new(source: MeetingSource, device: String, audio: Box<dyn Audio>, started: Instant) -> Self {
        Self {
            source,
            device,
            audio: Some(audio),
            serial: 0,
            opening: false,
            reopen_at: started,
            track: Track::new(started),
            backlog: Backlog::default(),
            stream: None,
            retry_at: started,
            retry_wait: RETRY_FIRST,
            known_ms: i64::MIN,
            sound_ms: 0,
            link: SourceState::Connecting,
            error: None,
            failed_ms: None,
            device_error: None,
            pending: Vec::new(),
            level: 0.0,
        }
    }

    fn status(&self) -> SourceStatus {
        // A failed provider matters more than a device that is being looked for.
        let (state, error) = if self.link != SourceState::Failed && self.audio.is_none() {
            (SourceState::DeviceLost, self.device_error.clone())
        } else {
            (self.link, self.error.clone())
        };
        SourceStatus {
            source: self.source,
            state,
            error,
        }
    }

    /// The device's samples since the last call; a device that fails is let go.
    fn take(&mut self, now: Instant) -> Vec<f32> {
        match self.audio.as_mut().map(|audio| audio.take()) {
            Some(Ok(samples)) => samples,
            Some(Err(error)) => {
                self.audio = None;
                self.device_error = Some(error);
                self.reopen_at = now;
                Vec::new()
            }
            None => Vec::new(),
        }
    }

    /// Lets the current stream finish; the next block opens a new one.
    fn switch(&mut self, now: Instant) {
        if let Some((_, _, input)) = self.stream.take() {
            let _ = input.send(Input::End);
        }
        self.link = SourceState::Connecting;
        self.error = None;
        self.retry_wait = RETRY_FIRST;
        self.retry_at = now;
    }
}

/// The segments of one stream, also after another stream took over.
struct Feed {
    source: MeetingSource,
    segmenter: Segmenter,
    /// Segment number in the stream to `seq` in the meeting.
    seqs: HashMap<u32, u32>,
    /// From here on the stream has given no final text.
    open_ms: i64,
    /// End of the audio it was given.
    end_ms: i64,
    /// End of the last block with sound it was given.
    sound_ms: i64,
}

impl Feed {
    fn given(&mut self, block: &Block) {
        self.end_ms = block.at_ms + BLOCK_MS;
        if has_sound(block) {
            self.sound_ms = self.end_ms;
        }
    }
}

enum Inner {
    Opened(MeetingSource, u32, Result<Box<dyn Audio>, String>),
    Stream(u32, Output),
}

struct Live<S> {
    meeting: Meeting,
    translate: bool,
    devices: Arc<dyn Devices>,
    url: String,
    key: Secret,
    sink: S,
    lanes: [Lane; 2],
    feeds: HashMap<u32, Feed>,
    next_stream: u32,
    next_seq: u32,
    rev: u64,
    unsaved: BTreeMap<u32, Segment>,
    shown: Option<LiveMeeting>,
    inner: UnboundedSender<Inner>,
    streams: UnboundedSender<(u32, Output)>,
}

pub async fn run<S: Sink>(setup: Setup, sink: S, mut commands: UnboundedReceiver<Command>) {
    let started = setup.started;
    let (mut live, mut inner_rx, mut streams_rx) = Live::new(setup, sink);
    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let (mut level_at, mut save_at) = (started, started);
    let mut stopping: Option<(Instant, oneshot::Sender<()>)> = None;
    loop {
        tokio::select! {
            command = commands.recv(), if stopping.is_none() => match command {
                Some(Command::Set(params)) => live.set(params),
                Some(Command::Key(key)) => {
                    live.key = key;
                    live.set(MeetingSetParams::default());
                }
                Some(Command::Stop(done)) => {
                    let now = Instant::now();
                    live.end_audio(now);
                    stopping = Some((now + STOP_WAIT, done));
                }
                // The daemon is stopping: keep what is final and leave.
                None => {
                    live.save();
                    return;
                }
            },
            Some(message) = inner_rx.recv() => live.inner(message),
            Some((id, output)) = streams_rx.recv() => live.output(id, output),
            _ = tick.tick() => {
                let now = Instant::now();
                if stopping.is_none() {
                    live.pull(now);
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
                if live.feeds.is_empty() || Instant::now() >= deadline {
                    live.give_up();
                    live.save();
                    let _ = done.send(());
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
        UnboundedReceiver<Inner>,
        UnboundedReceiver<(u32, Output)>,
    ) {
        let (inner, inner_rx) = unbounded_channel();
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
            feeds: HashMap::new(),
            next_stream: 0,
            next_seq: 0,
            rev: 0,
            unsaved: BTreeMap::new(),
            shown: None,
            inner,
            streams,
        };
        (live, inner_rx, streams_rx)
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
        self.reopen(now);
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
            self.send(source, block);
        }
        let lane = self.lane(source);
        let old = lane.stream.as_ref().is_some_and(|(_, began, _)| {
            now.saturating_duration_since(lane.track.started())
                .as_millis() as i64
                - began
                > STREAM_MAX_MS
        });
        if old {
            let at = lane.track.next_ms();
            self.switch(source, now, at);
        } else if lane.stream.is_none()
            && lane.link != SourceState::Failed
            && !lane.backlog.blocks.is_empty()
            && now >= lane.retry_at
        {
            self.open_stream(source);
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
        let from = lane.backlog.start_ms().unwrap_or(before);
        lane.backlog = Backlog::default();
        self.mark(source, SegmentKind::Gap, from, first);
        self.switch(source, now, first);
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
        let (devices, inner) = (Arc::clone(&self.devices), self.inner.clone());
        tokio::task::spawn_blocking(move || {
            for (source, serial, name) in picks {
                let _ = inner.send(Inner::Opened(source, serial, devices.open(source, &name)));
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
        let gap = lane.backlog.take_gap();
        let began = lane.backlog.blocks.front().map_or(0, |b| b.at_ms);
        let known_ms = lane.known_ms;
        let mut feed = Feed {
            source,
            segmenter: Segmenter::new(began, known_ms),
            seqs: HashMap::new(),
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
        if let Some((start_ms, end_ms)) = gap {
            self.mark(source, SegmentKind::Gap, start_ms, end_ms);
        }
    }

    /// Replaces a source's stream while it works; speaker numbers may start again at `at`.
    fn switch(&mut self, source: MeetingSource, now: Instant, at: i64) {
        let lane = self.lane(source);
        let spoke = lane.known_ms > i64::MIN;
        lane.switch(now);
        self.clear_pending(source);
        if source == MeetingSource::Client && spoke {
            self.mark(source, SegmentKind::SpeakersReset, at, at);
        }
    }

    fn set(&mut self, params: MeetingSetParams) {
        let now = Instant::now();
        let mut changed = Vec::new();
        for (source, name) in OPEN_ORDER.into_iter().zip([params.input, params.output]) {
            if let Some(name) = name {
                let lane = self.lane(source);
                lane.device = name;
                lane.serial += 1;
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
                // The new stream starts with the audio that waits, or else the next block.
                let lane = self.lane(source);
                let next = lane.track.next_ms();
                let at = lane.backlog.blocks.front().map_or(next, |b| b.at_ms);
                self.switch(source, now, at);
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
            self.mark(source, SegmentKind::Gap, since, end);
        }
    }

    /// Marks the sound that a stream was given and will not turn into text.
    fn mark_unfinished(&mut self, feed: &Feed) {
        if feed.sound_ms > feed.open_ms {
            self.mark(feed.source, SegmentKind::Gap, feed.open_ms, feed.end_ms);
        }
    }

    fn inner(&mut self, message: Inner) {
        match message {
            Inner::Opened(source, serial, result) => {
                let lane = self.lane(source);
                if lane.serial != serial {
                    return;
                }
                lane.opening = false;
                match result {
                    Ok(audio) => {
                        lane.audio = Some(audio);
                        lane.device_error = None;
                    }
                    Err(error) => {
                        lane.device_error = Some(error);
                        lane.reopen_at = Instant::now() + REOPEN_EVERY;
                    }
                }
            }
            Inner::Stream(id, output) => self.output(id, output),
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
            Output::Open if current => self.lane(source).link = SourceState::Live,
            Output::Reconnecting if current => self.lane(source).link = SourceState::Reconnecting,
            Output::Open | Output::Reconnecting => {}
            Output::Reply(reply) => {
                if current {
                    self.lane(source).retry_wait = RETRY_FIRST;
                }
                self.text(id, source, current, &reply.tokens);
            }
            Output::Finished => {
                self.feeds.remove(&id);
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
                } else if audio.iter().any(has_sound)
                    && let (Some(first), Some(last)) = (audio.first(), audio.last())
                {
                    // No other stream will get this audio.
                    self.mark(source, SegmentKind::Gap, first.at_ms, last.at_ms + BLOCK_MS);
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
                    lane.failed_ms = Some(feed.open_ms);
                    lane.backlog = Backlog::default();
                    self.clear_pending(source);
                } else {
                    self.mark_unfinished(&feed);
                }
            }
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
        let lane = self.lane(source);
        for segment in &changed {
            lane.known_ms = lane.known_ms.max(segment.end_ms);
        }
        let mut pending_changed = false;
        if current {
            let pending: Vec<PendingText> = (step.pending.into_iter())
                .map(|(speaker, text)| PendingText {
                    source,
                    speaker,
                    text,
                })
                .collect();
            pending_changed = lane.pending != pending;
            lane.pending = pending;
        }
        if pending_changed || !changed.is_empty() {
            self.publish(changed);
        }
    }

    /// Takes a source's unfinished text off the screen: its stream will not update it.
    fn clear_pending(&mut self, source: MeetingSource) {
        let lane = self.lane(source);
        if !lane.pending.is_empty() {
            lane.pending.clear();
            self.publish(Vec::new());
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

    fn save(&mut self) {
        if self.unsaved.is_empty() {
            return;
        }
        let rows: Vec<Segment> = self.unsaved.values().cloned().collect();
        if self.sink.save(&rows) {
            self.unsaved.clear();
        }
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
            if let Some((_, _, input)) = lane.stream.take() {
                let _ = input.send(Input::End);
            }
            let waiting = std::mem::take(&mut lane.backlog).lost();
            self.clear_pending(source);
            if let Some((start_ms, end_ms)) = waiting {
                self.mark(source, SegmentKind::Gap, start_ms, end_ms);
            }
            self.mark_failed(source);
        }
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
        };
        if self.shown.as_ref() != Some(&now) {
            self.shown = Some(now.clone());
            self.sink
                .event(Event::MeetingStatus(MeetingStatus { live: Some(now) }));
        }
    }
}
