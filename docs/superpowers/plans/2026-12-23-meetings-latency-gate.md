# Meetings Latency Gate Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Measure, on the user's computer and with their headphones, how long after a word is spoken its English text and its Vietnamese text arrive from Soniox, and decide whether Meetings part 1 is built on it.

**Architecture:** A throwaway Rust program captures the output device (WASAPI loopback) and the microphone, converts both to 16 kHz mono, and sends each to its own Soniox stream.
It remembers when every 100 ms of audio was captured, so a word's `end_ms` gives the moment it was spoken.
It prints medians and writes a trace of the token order without any text.

**Tech Stack:** Rust 2024, cpal 0.18.2, tokio, tokio-tungstenite 0.30, rustls 0.23 (ring), serde.

**Spec:** `docs/superpowers/specs/2026-12-23-meetings-live-design.md`, section 5.

**What follows:** The spec stops all other work until this gate passes, and its segment rule (section 6.3) depends on the trace.
The product plan for part 1 is therefore written after Task 3, from the measured results.

## Global Constraints

- Work in the worktree `.worktrees/meeting-latency` on branch `spike/meeting-latency`, created from `master` by superpowers:using-git-worktrees. Give every omp tool path as an absolute path or one starting with `.worktrees/meeting-latency/`, and set `cwd` for `bash`.
- The program is throwaway: it lives in `spikes/meeting-latency/` with its own `[workspace]`, never changes the main `Cargo.toml` or `Cargo.lock`, and is never merged.
- Leave `.worktrees/spike-av` and every other worktree alone.
- Set `CARGO_TARGET_DIR=C:/Users/NguyenTung/Workspace/PersonalProject/mkrew-build-kit/mkrew/target` and build with `-j 4`.
- The API key is read from the environment variable `SONIOX_API_KEY`. It is never written to a file, an argument, the chat or any output.
- No meeting text in files. `--show` prints text to the user's own terminal only; agents never use it.
- Agents never run the `run` command: it needs the user's key, voice and headphones. Automated tests use no network and no audio device.
- Do not use a real client meeting for the measurement.
- Targets: English median about 1 s or less, Vietnamese median about 2 s or less.
- Commit only the task's files with the user's configured git identity, no co-author line, no push. Docs use no em dash and one sentence per line.

## Review Focus

- Nothing plays on the computer for a while: loopback delivers no data. Expect silence to be sent, and later words to keep correct times. [Task 1: `a_quiet_device_is_filled_with_silence`]
- The headset runs at 44.1 kHz or, over Bluetooth, at 16 kHz. Expect 16 kHz output of the right length. [Task 1: `every_rate_becomes_16_khz`]
- Soniox revises a word that is not final yet. Expect each word to be counted once, at its first appearance. [Task 2: `a_revised_word_counts_once`]
- A speaker uses a language that is not translated. Expect those words to stay out of the Vietnamese numbers. [Task 2: `untranslated_words_do_not_wait`]
- The key is wrong or the credit is used up. Expect the provider's reason and a non-zero exit, not empty results. [Task 2: the `error_type` branch; checked by hand in Task 3 Step 3]

---

### Task 1: Capture both sources and show their loudness

**Files:**
- Create: `spikes/meeting-latency/Cargo.toml`
- Create: `spikes/meeting-latency/src/capture.rs`
- Create: `spikes/meeting-latency/src/main.rs`

**Interfaces:**
- Consumes: nothing.
- Produces:
  - `capture::BLOCK_MS: u64 = 100`
  - `capture::Kind::{Output, Input}`
  - `capture::devices() -> anyhow::Result<()>` prints the devices
  - `capture::Source::open(kind: Kind, name: Option<&str>) -> anyhow::Result<Source>`
  - `Source::blocks(&mut self, now: Instant) -> anyhow::Result<Vec<Vec<i16>>>`, each block 1,600 samples (100 ms)

- [ ] **Step 1: Create the crate and write the failing tests**

`spikes/meeting-latency/Cargo.toml`:

```toml
[package]
name = "meeting-latency"
description = "Throwaway probe: Soniox latency for Mkrew Meetings (spec 2026-12-23, section 5)"
version = "0.0.0"
edition = "2024"
publish = false

# Its own workspace, so Mkrew's Cargo.toml and Cargo.lock stay as they are.
[workspace]

[dependencies]
anyhow = "1"
cpal = "0.18.2"
futures-util = "0.3"
rustls = { version = "0.23", default-features = false, features = ["ring", "std", "tls12"] }
serde = { version = "1", features = ["derive"] }
serde_json = "1"
tokio = { version = "1", features = ["rt", "macros", "net", "time"] }
tokio-tungstenite = { version = "0.30", features = ["rustls-tls-webpki-roots"] }
```

`spikes/meeting-latency/src/main.rs`:

```rust
mod capture;

fn main() {}
```

`spikes/meeting-latency/src/capture.rs`:

```rust
#[cfg(test)]
mod tests {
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
    fn a_quiet_device_is_filled_with_silence() {
        // One second passed and nothing arrived: a full second of silence.
        assert_eq!(silence_needed(16_000, 0), 16_000);
        // Up to 200 ms late is ordinary jitter, not a quiet device.
        assert_eq!(silence_needed(16_000, 12_800), 0);
        assert_eq!(silence_needed(16_000, 12_799), 3_201);
        // A device slightly ahead of the clock never underflows.
        assert_eq!(silence_needed(16_000, 16_100), 0);
    }
}
```

- [ ] **Step 2: Run the tests to verify they fail**

Run in `spikes/meeting-latency`: `cargo test -j 4`

Expected: compile errors, `Resampler` and `silence_needed` not found.

- [ ] **Step 3: Write the capture code**

Put this above the tests in `capture.rs`:

```rust
//! The computer's sound (WASAPI loopback) or the microphone as 100 ms blocks of 16 kHz mono.

use std::sync::{Arc, Mutex};
use std::time::Instant;

use anyhow::{Context, Result, anyhow, bail};
use cpal::FromSample;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};

pub const BLOCK_MS: u64 = 100;
const RATE: u32 = 16_000;
const BLOCK: usize = 1_600;
/// A source this far behind the clock (200 ms) is quiet, not late.
const SLACK: u64 = 3_200;

#[derive(Clone, Copy)]
pub enum Kind {
    Output,
    Input,
}

/// Averages the input samples that fall into each 16 kHz output sample.
struct Resampler {
    rate: u32,
    position: u32,
    sum: f32,
    count: f32,
}

impl Resampler {
    fn new(rate: u32) -> Self {
        Self {
            rate,
            position: 0,
            sum: 0.0,
            count: 0.0,
        }
    }

    fn push(&mut self, sample: f32, out: &mut Vec<f32>) {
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

/// Samples of silence to add when the clock says `expected` and the source gave `have`.
fn silence_needed(expected: u64, have: u64) -> u64 {
    let behind = expected.saturating_sub(have);
    if behind > SLACK { behind } else { 0 }
}

#[derive(Default)]
struct Shared {
    samples: Vec<f32>,
    error: Option<String>,
}

pub struct Source {
    _stream: cpal::Stream,
    shared: Arc<Mutex<Shared>>,
    started: Instant,
    produced: u64,
    pending: Vec<i16>,
}

impl Source {
    /// The device whose name contains `name`, or the Windows default.
    pub fn open(kind: Kind, name: Option<&str>) -> Result<Self> {
        let device = find(kind, name)?;
        let supported = match kind {
            // An input stream on an output device is a loopback of what it plays.
            Kind::Output => device.default_output_config(),
            Kind::Input => device.default_input_config(),
        }
        .context("cannot read the device format")?;
        let rate = supported.sample_rate();
        if rate < RATE {
            bail!("the device runs at {rate} Hz; at least {RATE} Hz is needed");
        }
        println!(
            "{}: {} ({} Hz, {} channels)",
            match kind {
                Kind::Output => "output",
                Kind::Input => "input",
            },
            device.description()?.name(),
            rate,
            supported.channels()
        );
        let shared = Arc::new(Mutex::new(Shared::default()));
        let stream = match supported.sample_format() {
            cpal::SampleFormat::F32 => build::<f32>(&device, supported.config(), &shared),
            cpal::SampleFormat::I16 => build::<i16>(&device, supported.config(), &shared),
            cpal::SampleFormat::I32 => build::<i32>(&device, supported.config(), &shared),
            other => bail!("unsupported sample format {other:?}"),
        }
        .context("cannot open the device")?;
        stream.play().context("cannot start the device")?;
        Ok(Self {
            _stream: stream,
            shared,
            started: Instant::now(),
            produced: 0,
            pending: Vec::new(),
        })
    }

    /// The full blocks ready at `now`, with silence where the device delivered nothing.
    pub fn blocks(&mut self, now: Instant) -> Result<Vec<Vec<i16>>> {
        let fresh = {
            let mut shared = self
                .shared
                .lock()
                .map_err(|_| anyhow!("the audio buffer broke"))?;
            if let Some(error) = shared.error.take() {
                bail!("audio device: {error}");
            }
            std::mem::take(&mut shared.samples)
        };
        let clock = now.duration_since(self.started).as_millis() as u64 * u64::from(RATE) / 1_000;
        let silence = silence_needed(clock, self.produced + fresh.len() as u64);
        self.produced += silence + fresh.len() as u64;
        self.pending
            .extend(std::iter::repeat_n(0i16, silence as usize));
        self.pending.extend(
            fresh
                .iter()
                .map(|s| (s.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16),
        );
        let whole = self.pending.len() / BLOCK * BLOCK;
        let rest = self.pending.split_off(whole);
        let full = std::mem::replace(&mut self.pending, rest);
        Ok(full.chunks(BLOCK).map(<[i16]>::to_vec).collect())
    }
}

fn build<T>(
    device: &cpal::Device,
    config: cpal::StreamConfig,
    shared: &Arc<Mutex<Shared>>,
) -> Result<cpal::Stream, cpal::Error>
where
    T: cpal::SizedSample,
    f32: FromSample<T>,
{
    let (sink, failed) = (shared.clone(), shared.clone());
    let channels = usize::from(config.channels.max(1));
    let mut resampler = Resampler::new(config.sample_rate);
    device.build_input_stream(
        config,
        move |data: &[T], _: &cpal::InputCallbackInfo| {
            if let Ok(mut shared) = sink.lock() {
                for frame in data.chunks(channels) {
                    let sum: f32 = frame.iter().map(|&s| f32::from_sample_(s)).sum();
                    resampler.push(sum / frame.len() as f32, &mut shared.samples);
                }
            }
        },
        move |error| {
            if let Ok(mut shared) = failed.lock() {
                shared.error = Some(format!("{:?}: {error}", error.kind()));
            }
        },
        None,
    )
}

fn find(kind: Kind, name: Option<&str>) -> Result<cpal::Device> {
    let host = cpal::default_host();
    let Some(name) = name else {
        return match kind {
            Kind::Output => host.default_output_device(),
            Kind::Input => host.default_input_device(),
        }
        .context("no default device");
    };
    let mut all: Vec<cpal::Device> = match kind {
        Kind::Output => host.output_devices()?.collect(),
        Kind::Input => host.input_devices()?.collect(),
    };
    let wanted = name.to_lowercase();
    let at = all
        .iter()
        .position(|d| {
            d.description()
                .is_ok_and(|d| d.name().to_lowercase().contains(&wanted))
        })
        .with_context(|| format!("no device named {name:?}; run `devices`"))?;
    Ok(all.swap_remove(at))
}

pub fn devices() -> Result<()> {
    let host = cpal::default_host();
    println!("Output (what the client says):");
    for device in host.output_devices()? {
        println!("  {}", device.description()?.name());
    }
    println!("Input (your microphone):");
    for device in host.input_devices()? {
        println!("  {}", device.description()?.name());
    }
    Ok(())
}
```

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -j 4`

Expected: 2 passed.

- [ ] **Step 5: Write the `devices` and `levels` commands**

Replace `main.rs`:

```rust
//! Throwaway probe for the latency gate of Mkrew Meetings.

mod capture;

use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use capture::{Kind, Source};

const USAGE: &str = "usage:
  meeting-latency devices
  meeting-latency levels [--output NAME] [--input NAME]
  meeting-latency run [--output NAME] [--input NAME] [--minutes N] [--show]";

struct Args {
    command: String,
    output: Option<String>,
    input: Option<String>,
    minutes: u64,
    show: bool,
}

fn args() -> Result<Args> {
    let mut rest = std::env::args().skip(1);
    let mut args = Args {
        command: rest.next().context(USAGE)?,
        output: None,
        input: None,
        minutes: 5,
        show: false,
    };
    while let Some(flag) = rest.next() {
        match flag.as_str() {
            "--show" => args.show = true,
            "--output" => args.output = Some(rest.next().context(USAGE)?),
            "--input" => args.input = Some(rest.next().context(USAGE)?),
            "--minutes" => args.minutes = rest.next().context(USAGE)?.parse()?,
            _ => bail!("{USAGE}"),
        }
    }
    Ok(args)
}

fn main() -> Result<()> {
    let args = args()?;
    match args.command.as_str() {
        "devices" => capture::devices(),
        "levels" => levels(&args),
        _ => bail!("{USAGE}"),
    }
}

/// 30 seconds of loudness bars; nothing leaves the computer.
fn levels(args: &Args) -> Result<()> {
    let mut client = Source::open(Kind::Output, args.output.as_deref())?;
    let mut me = Source::open(Kind::Input, args.input.as_deref())?;
    let end = Instant::now() + Duration::from_secs(30);
    while Instant::now() < end {
        std::thread::sleep(Duration::from_millis(500));
        let now = Instant::now();
        println!(
            "client {:<20}  me {:<20}",
            bar(&client.blocks(now)?),
            bar(&me.blocks(now)?)
        );
    }
    Ok(())
}

fn bar(blocks: &[Vec<i16>]) -> String {
    let peak = blocks
        .iter()
        .flatten()
        .map(|s| s.unsigned_abs())
        .max()
        .unwrap_or(0);
    "#".repeat(usize::from(peak) * 20 / 32_768)
}
```

- [ ] **Step 6: Check it on this computer**

Run: `cargo clippy --all-targets -j 4 -- -D warnings`, then `cargo run -j 4 -- devices`.

`minutes`, `show` and `BLOCK_MS` are unused until Task 2: put `#[allow(dead_code)]` on `Args` and on `BLOCK_MS` for this commit only.
Expected: clippy is clean; `devices` lists the outputs and inputs.

- [ ] **Step 7: Commit**

```bash
git add spikes/meeting-latency
git commit -m "chore(spike): capture loopback and microphone for the meeting probe"
```

---

### Task 2: Stream to Soniox and measure

**Files:**
- Create: `spikes/meeting-latency/src/metrics.rs`
- Create: `spikes/meeting-latency/src/soniox.rs`
- Modify: `spikes/meeting-latency/src/main.rs`

**Interfaces:**
- Consumes: `capture::{BLOCK_MS, Kind, Source}` from Task 1.
- Produces:
  - `metrics::Token`, `metrics::Response` (serde types of the provider's messages)
  - `metrics::Clock::{block_sent(&mut self, Instant), spoken_at(&self, end_ms: u64) -> Option<Instant>}`
  - `metrics::Meter::response(&mut self, &[Token], &Clock, now: Instant) -> String` (the trace line)
  - `metrics::summary(name: &str, &mut Vec<Duration>) -> String`
  - `soniox::stream(label, source, translate, key, length, show) -> anyhow::Result<Meter>`

- [ ] **Step 1: Write the failing tests**

Create `metrics.rs` with:

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn token(status: &str, end_ms: Option<u64>, is_final: bool) -> Token {
        Token {
            text: "x".into(),
            is_final,
            end_ms,
            speaker: None,
            translation_status: Some(status.into()),
        }
    }

    /// Ten blocks: audio up to `n * 100` ms was captured `n * 100` ms after `start`.
    fn clock(start: Instant) -> Clock {
        let mut clock = Clock::default();
        for n in 1..=10 {
            clock.block_sent(start + Duration::from_millis(n * BLOCK_MS));
        }
        clock
    }

    fn ms(values: &[Duration]) -> Vec<u128> {
        values.iter().map(Duration::as_millis).collect()
    }

    #[test]
    fn a_word_is_timed_from_when_it_was_spoken() {
        let start = Instant::now();
        let clock = clock(start);
        assert_eq!(clock.spoken_at(250), Some(start + Duration::from_millis(250)));
        assert_eq!(clock.spoken_at(300), Some(start + Duration::from_millis(300)));
        assert_eq!(clock.spoken_at(1_001), None);
    }

    #[test]
    fn a_revised_word_counts_once() {
        let start = Instant::now();
        let clock = clock(start);
        let mut meter = Meter::default();
        let first = [token("original", Some(200), false)];
        meter.response(&first, &clock, start + Duration::from_millis(700));
        let revised = [token("original", Some(200), true)];
        meter.response(&revised, &clock, start + Duration::from_millis(900));
        assert_eq!(ms(&meter.english), [500]);
    }

    #[test]
    fn a_translation_covers_the_words_before_it() {
        let start = Instant::now();
        let clock = clock(start);
        let mut meter = Meter::default();
        let words = [
            token("original", Some(200), true),
            token("original", Some(400), true),
        ];
        meter.response(&words, &clock, start + Duration::from_millis(600));
        let translated = [
            token("translation", None, false),
            token("translation", None, false),
        ];
        let line = meter.response(&translated, &clock, start + Duration::from_millis(1_400));
        assert_eq!(ms(&meter.vietnamese), [1_200, 1_000]);
        assert_eq!(line, "v~2");
        // The same translation again, now final, adds nothing.
        let settled = [token("translation", None, true)];
        meter.response(&settled, &clock, start + Duration::from_millis(1_800));
        assert_eq!(meter.vietnamese.len(), 2);
    }

    #[test]
    fn untranslated_words_do_not_wait() {
        let start = Instant::now();
        let clock = clock(start);
        let mut meter = Meter::default();
        let tokens = [
            token("none", Some(200), true),
            token("original", Some(400), true),
            token("translation", None, true),
        ];
        meter.response(&tokens, &clock, start + Duration::from_millis(1_000));
        assert_eq!(meter.english.len(), 2);
        assert_eq!(ms(&meter.vietnamese), [600]);
    }

    #[test]
    fn the_summary_shows_median_and_slowest_tenth() {
        let mut values: Vec<Duration> = (1..=10).map(|n| Duration::from_millis(n * 100)).collect();
        assert_eq!(
            summary("English", &mut values),
            "English: median 0.60 s, 90% within 1.00 s, 10 words"
        );
        assert_eq!(summary("English", &mut Vec::new()), "English: no words");
    }
}
```

Add `mod metrics;` to `main.rs`.

- [ ] **Step 2: Run the tests to verify they fail**

Run: `cargo test -j 4`

Expected: compile errors, `Token`, `Clock`, `Meter` and `summary` not found.

- [ ] **Step 3: Write the measuring code**

Put this above the tests in `metrics.rs`:

```rust
//! How long after a word was spoken its text and its translation arrived.

use std::fmt::Write;
use std::time::{Duration, Instant};

use serde::Deserialize;

use crate::capture::BLOCK_MS;

#[derive(Deserialize)]
pub struct Response {
    #[serde(default)]
    pub tokens: Vec<Token>,
    #[serde(default)]
    pub finished: bool,
    pub error_type: Option<String>,
    pub error_message: Option<String>,
}

#[derive(Deserialize)]
pub struct Token {
    pub text: String,
    #[serde(default)]
    pub is_final: bool,
    pub end_ms: Option<u64>,
    pub speaker: Option<String>,
    pub translation_status: Option<String>,
}

/// When each block of audio was captured.
#[derive(Default)]
pub struct Clock {
    sent: Vec<Instant>,
}

impl Clock {
    pub fn block_sent(&mut self, at: Instant) {
        self.sent.push(at);
    }

    /// The moment the audio at `end_ms` of the stream was heard.
    pub fn spoken_at(&self, end_ms: u64) -> Option<Instant> {
        let block = end_ms.saturating_sub(1) / BLOCK_MS;
        let captured = self.sent.get(usize::try_from(block).ok()?)?;
        captured.checked_sub(Duration::from_millis((block + 1) * BLOCK_MS - end_ms))
    }
}

#[derive(Clone, Copy)]
enum Piece {
    Word { end_ms: u64, translated: bool },
    Translation,
    Other,
}

impl From<&Token> for Piece {
    fn from(token: &Token) -> Self {
        match (token.translation_status.as_deref(), token.end_ms) {
            (Some("translation"), _) => Piece::Translation,
            _ if token.text == "<end>" => Piece::Other,
            (status, Some(end_ms)) => Piece::Word {
                end_ms,
                translated: status == Some("original"),
            },
            _ => Piece::Other,
        }
    }
}

#[derive(Default)]
pub struct Meter {
    finals: Vec<Piece>,
    heard_ms: u64,
    translated_ms: u64,
    pub english: Vec<Duration>,
    pub vietnamese: Vec<Duration>,
}

impl Meter {
    /// Records what is new in one response. Returns its token order without any text.
    // ponytail: rescans every final token per response; fine for a probe of a few minutes.
    pub fn response(&mut self, tokens: &[Token], clock: &Clock, now: Instant) -> String {
        self.finals
            .extend(tokens.iter().filter(|t| t.is_final).map(Piece::from));
        let open = tokens.iter().filter(|t| !t.is_final).map(Piece::from);
        let since = |end_ms| {
            clock
                .spoken_at(end_ms)
                .map(|spoken| now.saturating_duration_since(spoken))
        };
        let mut waiting = Vec::new();
        for piece in self.finals.iter().copied().chain(open) {
            match piece {
                Piece::Word { end_ms, translated } => {
                    if end_ms > self.heard_ms {
                        self.heard_ms = end_ms;
                        self.english.extend(since(end_ms));
                    }
                    if translated {
                        waiting.push(end_ms);
                    }
                }
                Piece::Translation => {
                    for end_ms in waiting.drain(..) {
                        if end_ms > self.translated_ms {
                            self.translated_ms = end_ms;
                            self.vietnamese.extend(since(end_ms));
                        }
                    }
                }
                Piece::Other => {}
            }
        }
        shape(tokens)
    }
}

/// `w@1 12 v~3 end1`: runs of words (with the speaker), translation tokens and endpoints, each
/// with its token count; `~` marks text that is not final.
fn shape(tokens: &[Token]) -> String {
    let mut runs: Vec<(String, usize)> = Vec::new();
    for token in tokens {
        let mut name = if token.text == "<end>" {
            "end".to_owned()
        } else if token.translation_status.as_deref() == Some("translation") {
            "v".to_owned()
        } else {
            match &token.speaker {
                Some(speaker) => format!("w@{speaker} "),
                None => "w".to_owned(),
            }
        };
        if !token.is_final {
            name.push('~');
        }
        match runs.last_mut() {
            Some((last, count)) if *last == name => *count += 1,
            _ => runs.push((name, 1)),
        }
    }
    let mut out = String::new();
    for (name, count) in runs {
        if !out.is_empty() {
            out.push(' ');
        }
        let _ = write!(out, "{name}{count}");
    }
    out
}

pub fn summary(name: &str, values: &mut Vec<Duration>) -> String {
    if values.is_empty() {
        return format!("{name}: no words");
    }
    values.sort_unstable();
    let at = |part: usize| values[(values.len() * part / 10).min(values.len() - 1)].as_secs_f32();
    format!(
        "{name}: median {:.2} s, 90% within {:.2} s, {} words",
        at(5),
        at(9),
        values.len()
    )
}
```

- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -j 4`

Expected: 7 passed.

- [ ] **Step 5: Write the stream**

Create `soniox.rs`:

```rust
//! One live stream to Soniox.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::time::{Duration, Instant};

use anyhow::{Context, Result, bail};
use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use tokio_tungstenite::connect_async_with_config;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;

use crate::capture::Source;
use crate::metrics::{Clock, Meter, Response};

const URL: &str = "wss://stt-rt.soniox.com/transcribe-websocket";

fn start_request(translate: bool) -> String {
    let mut request = json!({
        "model": "stt-rt-v6",
        "audio_format": "pcm_s16le",
        "sample_rate": 16_000,
        "num_channels": 1,
        "language_hints": ["en"],
        "enable_endpoint_detection": true,
    });
    if translate {
        request["enable_speaker_diarization"] = json!(true);
        request["translation"] = json!({"type": "one_way", "target_language": "vi"});
    }
    request.to_string()
}

/// Streams `source` for `length`, then waits for the last text. Writes the token order to
/// `<label>.trace`; prints the text only with `show`.
pub async fn stream(
    label: &str,
    mut source: Source,
    translate: bool,
    key: &str,
    length: Duration,
    show: bool,
) -> Result<Meter> {
    let mut request = URL.into_client_request()?;
    let mut bearer = HeaderValue::from_str(&format!("Bearer {key}"))
        .context("SONIOX_API_KEY has characters a key cannot have")?;
    bearer.set_sensitive(true);
    request.headers_mut().insert("Authorization", bearer);
    // `true` turns Nagle's algorithm off, so small audio blocks leave at once.
    let (socket, _) = connect_async_with_config(request, None, true)
        .await
        .context("cannot connect to Soniox")?;
    let (mut send, mut receive) = socket.split();
    send.send(Message::Text(start_request(translate).into()))
        .await?;

    let mut trace = BufWriter::new(File::create(format!("{label}.trace"))?);
    let (mut clock, mut meter) = (Clock::default(), Meter::default());
    // Audio captured while connecting is not part of the stream.
    source.blocks(Instant::now())?;
    let began = Instant::now();
    let mut tick = tokio::time::interval(Duration::from_millis(20));
    let mut ending: Option<Instant> = None;
    loop {
        tokio::select! {
            _ = tick.tick() => {
                let now = Instant::now();
                if let Some(ended) = ending {
                    if now.duration_since(ended) > Duration::from_secs(10) {
                        bail!("{label}: no final answer within 10 s");
                    }
                    continue;
                }
                for block in source.blocks(now)? {
                    let bytes: Vec<u8> = block.iter().flat_map(|s| s.to_le_bytes()).collect();
                    clock.block_sent(now);
                    send.send(Message::Binary(bytes.into())).await?;
                }
                if now.duration_since(began) >= length {
                    // An empty text frame ends the stream.
                    send.send(Message::Text(String::new().into())).await?;
                    ending = Some(now);
                }
            }
            message = receive.next() => {
                let now = Instant::now();
                let text = match message.context("Soniox closed the connection")?? {
                    Message::Text(text) => text,
                    Message::Close(_) => bail!("{label}: Soniox closed the connection"),
                    _ => continue,
                };
                let response: Response = serde_json::from_str(text.as_str())?;
                if let Some(kind) = response.error_type {
                    bail!("{label}: {kind}: {}", response.error_message.unwrap_or_default());
                }
                let line = meter.response(&response.tokens, &clock, now);
                if !line.is_empty() {
                    writeln!(trace, "{:>7} {line}", now.duration_since(began).as_millis())?;
                }
                if show {
                    print_text(label, &response);
                }
                if response.finished {
                    trace.flush()?;
                    return Ok(meter);
                }
            }
        }
    }
}

fn print_text(label: &str, response: &Response) {
    let part = |translation: bool| -> String {
        response
            .tokens
            .iter()
            .filter(|t| (t.translation_status.as_deref() == Some("translation")) == translation)
            .map(|t| t.text.as_str())
            .collect()
    };
    let (spoken, translated) = (part(false), part(true));
    if !spoken.is_empty() || !translated.is_empty() {
        println!("{label:<6} | {spoken} | {translated}");
    }
}
```

Remove the two temporary `#[allow(dead_code)]` of Task 1.
In `main.rs`, add `mod soniox;`, add the arm `"run" => run(&args),` before `_`, and add:

```rust
fn run(args: &Args) -> Result<()> {
    let key = std::env::var("SONIOX_API_KEY").context("set SONIOX_API_KEY first")?;
    // Fails only when a provider is already installed, which is as good.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let client = Source::open(Kind::Output, args.output.as_deref())?;
    let me = Source::open(Kind::Input, args.input.as_deref())?;
    let length = Duration::from_secs(args.minutes * 60);
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let (mut client, mut me) = runtime.block_on(async {
        tokio::try_join!(
            soniox::stream("client", client, true, key.trim(), length, args.show),
            soniox::stream("me", me, false, key.trim(), length, args.show),
        )
    })?;
    println!();
    println!("{}", metrics::summary("Client, English", &mut client.english));
    println!(
        "{}",
        metrics::summary("Client, Vietnamese", &mut client.vietnamese)
    );
    println!("{}", metrics::summary("Me, English", &mut me.english));
    println!("Token order (no text): client.trace, me.trace");
    Ok(())
}
```

- [ ] **Step 6: Check without the network**

Run: `cargo fmt`, `cargo clippy --all-targets -j 4 -- -D warnings`, `cargo test -j 4`, then `cargo run -j 4 -- run` with `SONIOX_API_KEY` unset.

Expected: clippy clean, 7 passed, and the last command exits with `set SONIOX_API_KEY first`.

- [ ] **Step 7: Commit**

```bash
git add spikes/meeting-latency
git commit -m "chore(spike): measure Soniox transcript and translation latency"
```

---

### Task 3: Measure with the user and decide

**Files:**
- Modify: `docs/superpowers/specs/2026-12-23-meetings-live-design.md` on `master` (sections 5 and 6.3)

**Interfaces:**
- Consumes: the program from Task 2.
- Produces: the measured numbers, the confirmed segment rule and the go or no-go decision that the product plan starts from.

This task needs the user. The agent builds the program, hands over the commands and waits.

- [ ] **Step 1: Build and hand over**

Run: `cargo build --release -j 4`, and give the user the path `C:/Users/NguyenTung/Workspace/PersonalProject/mkrew-build-kit/mkrew/target/release/meeting-latency.exe`.

- [ ] **Step 2: The user checks capture with headphones (no key, nothing is sent)**

The user joins a Teams or Zoom test call with headphones on and runs, in PowerShell 7:

```powershell
cd $env:TEMP
$probe = "C:/Users/NguyenTung/Workspace/PersonalProject/mkrew-build-kit/mkrew/target/release/meeting-latency.exe"
& $probe devices
& $probe levels
```

Expected: the `client` bar moves when the other side talks, and the `me` bar moves when the user talks.
If `client` stays empty, the call plays on another device: repeat with `--output "part of its name"`.
The user repeats this with Bluetooth headphones if they use them.

- [ ] **Step 3: The user measures**

The key is typed at a hidden prompt and lives only in this window:

```powershell
$env:SONIOX_API_KEY = Read-Host -MaskInput "Soniox API key"
& $probe run --minutes 5 --show
```

During the five minutes, an English talk or a colleague (not a client) speaks through the call, at least two different voices, and the user says a few English sentences.
The user watches whether the Vietnamese keeps up and reads well.
A wrong key must end the program with the provider's reason.
The user runs it three times at different hours, because the network differs.

- [ ] **Step 4: Read the results**

The user pastes only the three summary lines of each run.
The agent reads `client.trace` in `$env:TEMP`, which holds no text, and answers:

| Question | How the trace shows it |
|---|---|
| Does a translation always follow its own words, before the next words are final? | `v` runs come right after the `w` run they cover |
| Can a translation arrive after `end` or after a new speaker started? | `end` or a new `w@N` followed by `v` before any new translated words |
| How often does an utterance end? | the time between `end` entries |

The Vietnamese number counts a word as translated when the first translated token after it arrives, so it can look slightly better than it feels.
The user's own impression from Step 3 decides when the two disagree.

- [ ] **Step 5: Decide**

| Result | Next |
|---|---|
| Every run meets both targets, and the user says it keeps up | Go: continue with Step 6 |
| A target is missed | Repeat once on another network. Still missed: stop, report the numbers, and the user chooses another provider or drops live translation |
| Loopback does not hear the call | Stop and report the device and its format |

- [ ] **Step 6: Record it in the spec**

On `master`, add a table to section 5 with, per run: date, headphones, English median and 90%, Vietnamese median and 90%, and the decision.
Correct the rule in section 6.3 where the trace disagrees with it.
Commit only that file:

```bash
git commit -m "docs(spec): meetings latency results" -- docs/superpowers/specs/2026-12-23-meetings-live-design.md
```

- [ ] **Step 7: Continue**

Go: write the product plan for part 1 with superpowers:writing-plans from the updated spec.
Ask the user before removing the worktree and the branch.
