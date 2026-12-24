//! What one source holds: its device, the audio that waits, and its stream.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use mkrew_core::meeting::Segmenter;
use mkrew_protocol::{MeetingSource, PendingText, SourceState, SourceStatus};
use tokio::sync::mpsc::UnboundedSender;

use crate::meeting::audio::{Audio, BLOCK_MS, Block, Track};
use crate::meeting::stream::Input;

pub(super) const RETRY_FIRST: Duration = Duration::from_secs(1);
/// A headset that goes away takes both devices with it: the second one has this long to fail too,
/// so that the microphone is opened first.
const REOPEN_AFTER_LOSS: Duration = Duration::from_millis(200);
/// Five minutes of audio wait for a provider that is away.
const BACKLOG_MAX: usize = 3_000;

pub(super) fn has_sound(block: &Block) -> bool {
    block.samples.iter().any(|s| *s != 0)
}

/// Audio waiting for a stream; the oldest falls out and leaves a gap.
#[derive(Default)]
pub(super) struct Backlog {
    pub(super) blocks: VecDeque<Block>,
    pub(super) gap: Option<(i64, i64)>,
}

impl Backlog {
    pub(super) fn push(&mut self, block: Block) {
        self.blocks.push_back(block);
        self.trim();
    }

    /// Audio that a lost stream did not finish, older than anything here.
    pub(super) fn give_back(&mut self, audio: Vec<Block>) {
        for block in audio.into_iter().rev() {
            self.blocks.push_front(block);
        }
        self.trim();
    }

    fn trim(&mut self) {
        while self.blocks.len() > BACKLOG_MAX
            && let Some(lost) = self.blocks.pop_front()
        {
            // Silence that falls out is no loss.
            if !has_sound(&lost) {
                continue;
            }
            let start = self.gap.map_or(lost.at_ms, |(start, _)| start);
            self.gap = Some((start, lost.at_ms + BLOCK_MS));
        }
    }

    /// The sound that fell out; it is marked when a stream answers again.
    pub(super) fn take_gap(&mut self) -> Option<(i64, i64)> {
        self.gap.take()
    }

    /// Where the waiting audio begins, with what already fell out of it.
    pub(super) fn start_ms(&self) -> Option<i64> {
        let front = self.blocks.front().map(|b| b.at_ms);
        self.gap.map(|(start, _)| start).or(front)
    }

    /// The stretch that is lost when no stream will take this audio; `None` for only silence.
    pub(super) fn lost(&self) -> Option<(i64, i64)> {
        if self.gap.is_none() && !self.blocks.iter().any(has_sound) {
            return None;
        }
        let back = self.blocks.back().map(|b| b.at_ms + BLOCK_MS);
        Some((self.start_ms()?, back.or(self.gap.map(|(_, end)| end))?))
    }
}

pub(super) struct Lane {
    pub(super) source: MeetingSource,
    pub(super) device: String,
    pub(super) audio: Option<Box<dyn Audio>>,
    /// Counts device changes, so a late open of an old choice is dropped.
    pub(super) serial: u32,
    pub(super) opening: bool,
    pub(super) reopen_at: Instant,
    pub(super) track: Track,
    pub(super) backlog: Backlog,
    /// The stream that gets the audio now, and the meeting time it began.
    pub(super) stream: Option<(u32, i64, UnboundedSender<Input>)>,
    pub(super) retry_at: Instant,
    pub(super) retry_wait: Duration,
    /// The settings changed while the stream was not live yet.
    pub(super) switch_due: bool,
    /// Words up to here are in the transcript; a replacement stream repeats some.
    pub(super) known_ms: i64,
    /// End of the last block that held sound.
    pub(super) sound_ms: i64,
    pub(super) link: SourceState,
    pub(super) error: Option<String>,
    /// Meeting time since when a failed provider gets no audio.
    pub(super) failed_ms: Option<i64>,
    pub(super) device_error: Option<String>,
    /// Meeting time since when there is no device.
    pub(super) lost_ms: Option<i64>,
    /// What is marked as time without a device, a failed provider or a sleep: these marks do
    /// not overlap.
    pub(super) marked: Vec<(i64, i64)>,
    pub(super) pending: Vec<PendingText>,
    /// The replaced stream whose unfinished words are still on screen.
    pub(super) held: Option<u32>,
    pub(super) level: f32,
}

impl Lane {
    pub(super) fn new(
        source: MeetingSource,
        device: String,
        audio: Box<dyn Audio>,
        started: Instant,
    ) -> Self {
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
            switch_due: false,
            known_ms: i64::MIN,
            sound_ms: 0,
            link: SourceState::Connecting,
            error: None,
            failed_ms: None,
            device_error: None,
            lost_ms: None,
            marked: Vec::new(),
            pending: Vec::new(),
            held: None,
            level: 0.0,
        }
    }

    pub(super) fn status(&self) -> SourceStatus {
        // A failed provider matters more than a device that is being looked for.
        let (state, error) = if self.link == SourceState::Failed || self.audio.is_some() {
            (self.link, self.error.clone())
        } else if self.opening && self.device_error.is_none() {
            // A newly chosen device.
            (SourceState::Connecting, None)
        } else {
            (SourceState::DeviceLost, self.device_error.clone())
        };
        SourceStatus {
            source: self.source,
            state,
            error,
        }
    }

    /// The device's samples since the last call; a device that fails is let go.
    pub(super) fn take(&mut self, now: Instant) -> Vec<f32> {
        match self.audio.as_mut().map(|audio| audio.take()) {
            Some(Ok(samples)) => samples,
            Some(Err(error)) => {
                self.audio = None;
                self.lost_ms.get_or_insert(self.track.next_ms());
                self.device_error = Some(error);
                self.reopen_at = now + REOPEN_AFTER_LOSS;
                Vec::new()
            }
            None => Vec::new(),
        }
    }

    /// Lets the current stream finish; the next block opens a new one.
    pub(super) fn switch(&mut self, now: Instant) {
        if let Some((_, _, input)) = self.stream.take() {
            let _ = input.send(Input::End);
        }
        self.link = SourceState::Connecting;
        self.switch_due = false;
        self.error = None;
        self.retry_wait = RETRY_FIRST;
        self.retry_at = now;
    }
}

/// The segments of one stream, also after another stream took over.
pub(super) struct Feed {
    pub(super) source: MeetingSource,
    pub(super) segmenter: Segmenter,
    /// Segment number in the stream to `seq` in the meeting.
    pub(super) seqs: HashMap<u32, u32>,
    /// Meeting time of the first audio it was given.
    pub(super) began: i64,
    /// Its first reply has come.
    pub(super) replied: bool,
    /// From here on the stream has given no final text.
    pub(super) open_ms: i64,
    /// End of the audio it was given.
    pub(super) end_ms: i64,
    /// End of the last block with sound it was given.
    pub(super) sound_ms: i64,
}

impl Feed {
    pub(super) fn given(&mut self, block: &Block) {
        self.end_ms = block.at_ms + BLOCK_MS;
        if has_sound(block) {
            self.sound_ms = self.end_ms;
        }
    }
}
