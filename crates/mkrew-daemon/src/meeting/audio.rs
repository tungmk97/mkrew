//! Audio of a meeting: devices, 16 kHz mono, and one clock for both sources.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

use mkrew_protocol::MeetingSource;

pub const BLOCK_MS: i64 = 100;
pub const RATE: u32 = 16_000;
const BLOCK: usize = 1_600;
/// A source this far behind the clock (200 ms) is quiet, not late.
const SLACK: u64 = 3_200;
/// A source this far behind (30 s) means the system slept: no silence is made for that time.
const MAX_GAP: u64 = 30 * RATE as u64;
/// Below this loudness (about -40 dBFS, voice input's silence level) no speech is lost, so a
/// source ahead of the clock may drop samples.
const QUIET: f32 = 0.01;
/// `fake`: a constant signal instead of real devices (e2e tests).
const ENV_AUDIO: &str = "MKREW_MEETING_AUDIO";

/// 100 ms of 16 kHz mono.
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    /// From the start of the meeting.
    pub at_ms: i64,
    pub samples: Vec<i16>,
}

impl Block {
    pub fn bytes(&self) -> Vec<u8> {
        self.samples.iter().flat_map(|s| s.to_le_bytes()).collect()
    }
}

/// An open device. Dropping one does not block.
pub trait Audio: Send {
    /// The 16 kHz mono samples since the last call; an error means the device is gone.
    fn take(&mut self) -> Result<Vec<f32>, String>;
}

pub trait Devices: Send + Sync {
    fn available(&self) -> bool;
    /// Output and input names.
    fn list(&self) -> Result<(Vec<String>, Vec<String>), String>;
    /// `""` is the system default. Blocks: call it off the async threads.
    fn open(&self, source: MeetingSource, name: &str) -> Result<Box<dyn Audio>, String>;
}

pub fn open_devices() -> Arc<dyn Devices> {
    if std::env::var_os(ENV_AUDIO).is_some_and(|v| v == "fake") {
        tracing::warn!("meetings use a fake audio device ({ENV_AUDIO})");
        return Arc::new(FakeDevices::default());
    }
    #[cfg(windows)]
    return Arc::new(super::windows::WindowsDevices);
    #[cfg(not(windows))]
    Arc::new(NoDevices)
}

#[cfg(not(windows))]
struct NoDevices;

#[cfg(not(windows))]
impl Devices for NoDevices {
    fn available(&self) -> bool {
        false
    }
    fn list(&self) -> Result<(Vec<String>, Vec<String>), String> {
        Ok(Default::default())
    }
    fn open(&self, _: MeetingSource, _: &str) -> Result<Box<dyn Audio>, String> {
        Err("Meetings work on Windows only.".into())
    }
}

/// Averages the input samples that fall into each 16 kHz sample.
#[cfg(any(windows, test))]
pub struct Resampler {
    rate: u32,
    position: u32,
    sum: f32,
    count: f32,
}

#[cfg(any(windows, test))]
impl Resampler {
    pub fn new(rate: u32) -> Self {
        Self {
            rate,
            position: 0,
            sum: 0.0,
            count: 0.0,
        }
    }

    pub fn push(&mut self, sample: f32, out: &mut Vec<f32>) {
        self.sum += sample;
        self.count += 1.0;
        self.position += RATE;
        if self.position >= self.rate {
            self.position -= self.rate;
            out.push(self.sum / self.count);
            self.sum = 0.0;
            self.count = 0.0;
        }
    }
}

/// Cuts one source into blocks on the meeting's clock. It outlives the device: while there is
/// none, or it plays nothing, the blocks are silence.
pub struct Track {
    started: Instant,
    produced: u64,
    pending: Vec<i16>,
    next_ms: i64,
}

impl Track {
    pub fn new(started: Instant) -> Self {
        Self {
            started,
            produced: 0,
            pending: Vec::new(),
            next_ms: 0,
        }
    }

    pub fn started(&self) -> Instant {
        self.started
    }

    /// Where the next block begins.
    pub fn next_ms(&self) -> i64 {
        self.next_ms
    }

    /// The whole blocks up to `now`. Each follows the one before, except after a system sleep:
    /// then `at_ms` jumps to the present and the caller must start a new stream there.
    pub fn blocks(&mut self, now: Instant, mut fresh: &[f32]) -> Vec<Block> {
        let elapsed = now.saturating_duration_since(self.started).as_millis() as u64;
        let clock = elapsed * u64::from(RATE) / 1_000;
        if self.produced == 0 {
            // Older samples were captured before the meeting started.
            fresh = &fresh[fresh.len().saturating_sub(clock as usize)..];
        }
        let total = self.produced + fresh.len() as u64;
        let behind = clock.saturating_sub(total);
        if behind > MAX_GAP {
            self.pending.clear();
            self.next_ms = elapsed as i64 / BLOCK_MS * BLOCK_MS;
            self.produced = self.next_ms as u64 * u64::from(RATE) / 1_000;
        } else if behind > SLACK {
            self.pending
                .extend(std::iter::repeat_n(0i16, behind as usize));
            self.produced += behind;
        }
        let start = self.pending.len();
        self.pending.extend(
            fresh
                .iter()
                .map(|s| (s.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16),
        );
        let ahead = total.saturating_sub(clock);
        if ahead > SLACK && rms(&self.pending[start..]) < QUIET {
            let surplus = fresh.len().min(ahead as usize);
            self.pending.drain(start..start + surplus);
        }
        self.produced += (self.pending.len() - start) as u64;
        let whole = self.pending.len() / BLOCK * BLOCK;
        let rest = self.pending.split_off(whole);
        let full = std::mem::replace(&mut self.pending, rest);
        full.chunks(BLOCK)
            .map(|samples| {
                let at_ms = self.next_ms;
                self.next_ms += BLOCK_MS;
                Block {
                    at_ms,
                    samples: samples.to_vec(),
                }
            })
            .collect()
    }
}

/// Loudness, 0..=1.
pub fn rms(samples: &[i16]) -> f32 {
    if samples.is_empty() {
        return 0.0;
    }
    let sum: f32 = samples
        .iter()
        .map(|s| (f32::from(*s) / 32_768.0).powi(2))
        .sum();
    (sum / samples.len() as f32).sqrt()
}

/// A steady quiet signal by the clock. `unplug` breaks every open device once.
#[derive(Clone, Default)]
pub struct FakeDevices {
    unplugged: Arc<AtomicU32>,
}

impl FakeDevices {
    #[cfg(test)]
    pub fn unplug(&self) {
        self.unplugged.fetch_add(1, Ordering::Relaxed);
    }
}

struct FakeAudio {
    started: Instant,
    given: u64,
    unplugged: Arc<AtomicU32>,
    opened_at: u32,
}

impl Audio for FakeAudio {
    fn take(&mut self) -> Result<Vec<f32>, String> {
        if self.unplugged.load(Ordering::Relaxed) != self.opened_at {
            return Err("the fake device was unplugged".into());
        }
        let due = self.started.elapsed().as_millis() as u64 * u64::from(RATE) / 1_000;
        let fresh = due - self.given;
        self.given = due;
        Ok(vec![0.1; fresh as usize])
    }
}

impl Devices for FakeDevices {
    fn available(&self) -> bool {
        true
    }
    fn list(&self) -> Result<(Vec<String>, Vec<String>), String> {
        Ok((
            vec!["Fake headphones".into()],
            vec!["Fake microphone".into()],
        ))
    }
    fn open(&self, _: MeetingSource, _: &str) -> Result<Box<dyn Audio>, String> {
        Ok(Box::new(FakeAudio {
            started: Instant::now(),
            given: 0,
            unplugged: Arc::clone(&self.unplugged),
            opened_at: self.unplugged.load(Ordering::Relaxed),
        }))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn every_rate_becomes_16_khz() {
        for rate in [16_000, 44_100, 48_000] {
            let mut resampler = Resampler::new(rate);
            let mut out = Vec::new();
            for _ in 0..rate {
                resampler.push(0.5, &mut out);
            }
            assert_eq!(out.len(), 16_000, "{rate}");
            assert!(out.iter().all(|s| (s - 0.5).abs() < 1e-4), "{rate}");
        }
    }

    #[test]
    fn a_quiet_device_becomes_silence_on_the_clock() {
        let start = Instant::now();
        let mut track = Track::new(start);
        let quiet = track.blocks(start + Duration::from_secs(1), &[]);
        assert_eq!(quiet.len(), 10);
        assert!(quiet.iter().all(|b| b.samples.iter().all(|s| *s == 0)));
        // Speech that starts after the quiet second keeps its time.
        let speech = track.blocks(start + Duration::from_millis(1_100), &[0.5; 1_600]);
        assert_eq!((speech[0].at_ms, speech[0].samples[0] > 0), (1_000, true));
    }

    #[test]
    fn small_delays_do_not_cut_speech() {
        let start = Instant::now();
        let mut track = Track::new(start);
        // 150 ms late: ordinary jitter, so nothing is inserted.
        assert!(
            track
                .blocks(start + Duration::from_millis(150), &[])
                .is_empty()
        );
        let blocks = track.blocks(start + Duration::from_millis(160), &[0.5; 1_600]);
        assert_eq!(blocks.len(), 1);
        assert!(blocks[0].samples.iter().all(|s| *s > 0));
    }

    #[test]
    fn audio_from_before_the_start_is_left_out() {
        let start = Instant::now();
        let mut track = Track::new(start);
        let mut early = vec![0.25; 14_400];
        early.extend([0.5; 1_600]);
        let first = track.blocks(start + Duration::from_millis(100), &early);
        assert_eq!(first.len(), 1);
        // The newest samples are the ones kept.
        assert_eq!((first[0].at_ms, first[0].samples[0]), (0, 16_383));
        let next = track.blocks(start + Duration::from_millis(200), &[0.5; 1_600]);
        assert_eq!((next.len(), next[0].at_ms), (1, 100));
    }

    #[test]
    fn a_surplus_drains_in_quiet_audio_and_loud_audio_is_kept() {
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        let mut track = Track::new(start);
        track.blocks(at(100), &[0.5; 1_600]);
        // A late burst of speech, 400 ms ahead of the clock.
        let burst = track.blocks(at(200), &[0.5; 8_000]);
        assert_eq!(burst.len(), 5);
        assert!(burst.iter().all(|b| b.samples.iter().all(|s| *s > 0)));
        // Still ahead: a quiet chunk is dropped.
        assert!(track.blocks(at(300), &[0.005; 8_000]).is_empty());
        // Only as much as the source is ahead: 300 of these 500 ms.
        let rest = track.blocks(at(800), &[0.005; 8_000]);
        assert_eq!((rest.len(), rest[0].at_ms), (2, 600));
    }

    #[test]
    fn a_system_sleep_does_not_become_silence() {
        let start = Instant::now();
        let mut track = Track::new(start);
        assert!(
            track
                .blocks(start + Duration::from_millis(50), &[0.25; 800])
                .is_empty()
        );
        let woke = start + Duration::from_millis(8 * 3_600_000 + 250);
        let blocks = track.blocks(woke, &[0.5; 1_600]);
        assert_eq!(blocks.len(), 1);
        assert_eq!(blocks[0].at_ms, 8 * 3_600_000 + 200);
        // The unfinished block from before the sleep is gone.
        assert!(blocks[0].samples.iter().all(|s| *s == 16_383));
    }

    #[test]
    fn loudness_is_the_root_mean_square() {
        assert_eq!(rms(&[]), 0.0);
        assert_eq!(rms(&[0; 4]), 0.0);
        assert!((rms(&[16_384, -16_384]) - 0.5).abs() < 1e-6);
    }

    #[test]
    fn a_block_is_sent_little_endian() {
        let block = Block {
            at_ms: 0,
            samples: vec![0x0102, -2],
        };
        assert_eq!(block.bytes(), [0x02, 0x01, 0xfe, 0xff]);
    }

    #[test]
    fn the_fake_device_delivers_by_the_clock() {
        let devices = FakeDevices::default();
        let mut audio = devices.open(MeetingSource::Me, "").unwrap();
        std::thread::sleep(Duration::from_millis(60));
        let samples = audio.take().unwrap();
        assert!(samples.len() >= 800, "{}", samples.len());
        devices.unplug();
        assert!(audio.take().is_err());
    }
}
