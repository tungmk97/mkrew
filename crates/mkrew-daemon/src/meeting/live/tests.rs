use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering::SeqCst};

use futures_util::{SinkExt, StreamExt};
use mkrew_protocol::MeetingState;
use tokio::net::TcpListener;
use tokio::sync::mpsc;
use tokio_tungstenite::accept_hdr_async;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::handshake::server::{Request, Response};
use ulid::Ulid;

use super::*;
use crate::meeting::audio::FakeDevices;

/// What was saved and sent, and how many saves still fail.
#[derive(Clone, Default)]
struct Log(Arc<Mutex<(Vec<Segment>, Vec<Event>)>>, Arc<AtomicUsize>);

impl Sink for Log {
    fn glossary(&self) -> Glossary {
        Glossary::default()
    }
    fn save(&self, segments: &[Segment]) -> bool {
        if self.1.load(SeqCst) > 0 {
            self.1.fetch_sub(1, SeqCst);
            return false;
        }
        let mut log = self.0.lock().unwrap();
        for segment in segments {
            log.0.retain(|s| s.seq != segment.seq);
            log.0.push(segment.clone());
        }
        true
    }
    fn event(&self, event: Event) {
        self.0.lock().unwrap().1.push(event);
    }
    fn alert(&self, _: Alert, _: &str) {}
}

impl Log {
    fn saved(&self) -> Vec<Segment> {
        self.0.lock().unwrap().0.clone()
    }
    fn states(&self, source: MeetingSource) -> Vec<(SourceState, Option<String>)> {
        let log = self.0.lock().unwrap();
        (log.1.iter())
            .filter_map(|e| match e {
                Event::MeetingStatus(s) => s.live.as_ref(),
                _ => None,
            })
            .flat_map(|l| l.sources.iter().filter(|s| s.source == source))
            .map(|s| (s.state, s.error.clone()))
            .collect()
    }
    async fn until(&self, what: &str, done: impl Fn(&Log) -> bool) {
        let end = Instant::now() + Duration::from_secs(20);
        while !done(self) {
            assert!(Instant::now() < end, "timed out: {what}");
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}

/// What the provider does with the n-th client connection once audio arrives.
#[derive(Clone)]
pub(in crate::meeting) enum Act {
    Say(&'static str),
    /// Says it, then closes the connection without a way to resume.
    SayAndDrop(&'static str),
    /// Keeps it until the end of the audio, and then a while.
    SayLate(&'static str),
}

/// The `Authorization` header of each client connection.
type Keys = Arc<Mutex<Vec<String>>>;

/// Serves every connection. The user's own stream ("Me") only gets its end answered. A
/// connection is read until the client closes it: closing with unread data would reset it.
// The handshake callback's error type is the library's.
#[allow(clippy::result_large_err)]
async fn provider_with(acts: Vec<Act>) -> (String, Keys) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    let acts = Arc::new(Mutex::new(acts.into_iter()));
    let keys = Keys::default();
    let seen = Arc::clone(&keys);
    tokio::spawn(async move {
        while let Ok((tcp, _)) = listener.accept().await {
            let (acts, keys) = (Arc::clone(&acts), Arc::clone(&seen));
            tokio::spawn(async move {
                let mut key = String::new();
                let header = |request: &Request, response: Response| {
                    let value = request.headers().get("Authorization");
                    key = value.unwrap().to_str().unwrap().to_owned();
                    Ok(response)
                };
                let mut socket = accept_hdr_async(tcp, header).await.unwrap();
                let start = socket.next().await.unwrap().unwrap().into_text().unwrap();
                let client = start.contains("diarization");
                let mut act = None;
                let mut late = None;
                if client {
                    keys.lock().unwrap().push(key);
                    act = acts.lock().unwrap().next();
                }
                while let Some(Ok(message)) = socket.next().await {
                    match message {
                        Message::Binary(_) => match act.take() {
                            Some(Act::Say(text)) => {
                                socket.send(Message::Text(text.into())).await.unwrap();
                            }
                            Some(Act::SayAndDrop(text)) => {
                                socket.send(Message::Text(text.into())).await.unwrap();
                                let _ = socket.close(None).await;
                            }
                            Some(Act::SayLate(text)) => late = Some(text),
                            None => {}
                        },
                        Message::Text(text) if text.is_empty() => {
                            if let Some(text) = late.take() {
                                tokio::time::sleep(Duration::from_millis(600)).await;
                                socket.send(Message::Text(text.into())).await.unwrap();
                            }
                            let _ = socket
                                .send(Message::Text(r#"{"tokens":[],"finished":true}"#.into()))
                                .await;
                        }
                        Message::Text(_) => {
                            let _ = socket
                                .send(Message::Text(r#"{"type":"pong"}"#.into()))
                                .await;
                        }
                        _ => {}
                    }
                }
            });
        }
    });
    (url, keys)
}

pub(in crate::meeting) async fn provider(acts: Vec<Act>) -> String {
    provider_with(acts).await.0
}

fn setup(url: &str, devices: &FakeDevices) -> Setup {
    let open = |source| devices.open(source, "").unwrap();
    Setup {
        meeting: Meeting {
            id: Ulid::new(),
            project_id: Ulid::new(),
            title: "t".into(),
            started_at: 0,
            ended_at: None,
            state: MeetingState::Live,
        },
        started: Instant::now(),
        translate: true,
        output: String::new(),
        input: String::new(),
        client: open(MeetingSource::Client),
        me: open(MeetingSource::Me),
        devices: Arc::new(devices.clone()),
        url: url.into(),
        key: Secret("k".into()),
        recorder: None,
        limits: LIMITS,
    }
}

struct Running {
    log: Log,
    devices: FakeDevices,
    commands: mpsc::UnboundedSender<Command>,
}

fn begin(url: &str) -> Running {
    let (log, devices) = (Log::default(), FakeDevices::default());
    let (commands, rx) = mpsc::unbounded_channel();
    tokio::spawn(run(setup(url, &devices), log.clone(), rx));
    Running {
        log,
        devices,
        commands,
    }
}

async fn stop(running: &Running) {
    let (done, stopped) = oneshot::channel();
    running.commands.send(Command::Stop(done)).ok().unwrap();
    let saved = tokio::time::timeout(Duration::from_secs(15), stopped).await;
    assert!(saved.unwrap().unwrap(), "not everything was saved");
}

pub(in crate::meeting) const HELLO: &str = r#"{"tokens":[
    {"text":"Hello","is_final":true,"start_ms":0,"end_ms":80,"speaker":"1","translation_status":"original"},
    {"text":"Xin chào","is_final":true,"translation_status":"translation"}],
    "final_audio_proc_ms":80,"total_audio_proc_ms":100}"#;

#[tokio::test]
async fn speech_is_saved_with_its_translation() {
    let running = begin(&provider(vec![Act::Say(HELLO)]).await);
    running
        .log
        .until("the segment", |l| !l.saved().is_empty())
        .await;
    stop(&running).await;
    let saved = running.log.saved();
    assert_eq!(
        (saved[0].text.as_str(), saved[0].translation.as_deref()),
        ("Hello", Some("Xin chào"))
    );
    assert_eq!(saved[0].speaker.as_deref(), Some("1"));
    // Everything arrived, so nothing is marked as missing.
    assert_eq!(saved.len(), 1, "{saved:?}");
    // Stopping closes the devices; that is not a lost device.
    let states = running.log.states(MeetingSource::Client);
    assert!(states.iter().all(|s| s.0 != SourceState::DeviceLost));
    let log = running.log.0.lock().unwrap();
    let revs: Vec<u64> = (log.1.iter())
        .filter_map(|e| {
            if let Event::MeetingUpdate(u) = e {
                Some(u.rev)
            } else {
                None
            }
        })
        .collect();
    assert!(revs.windows(2).all(|w| w[1] == w[0] + 1), "{revs:?}");
    assert!(
        log.1
            .iter()
            .any(|e| matches!(e, Event::MeetingLevel(l) if l.client > 0.05))
    );
}

#[tokio::test]
async fn a_recording_keeps_both_sides_after_a_stall() {
    let dir = tempfile::tempdir().unwrap();
    let recorder = Recorder::create(dir.path(), "a.wav").unwrap();
    let path = recorder.path().to_owned();
    let devices = FakeDevices::default();
    let setup = Setup {
        recorder: Some(recorder),
        ..setup("ws://127.0.0.1:1", &devices)
    };
    let started = setup.started;
    let (mut live, _opened, _streams) = Live::new(setup, Log::default());
    // Nothing was read for 4 s: each source then hands over 4 s at once, the client first.
    let now = started + Duration::from_secs(4);
    for source in [MeetingSource::Client, MeetingSource::Me] {
        live.feed(source, now, &vec![0.1; 64_000]);
    }
    live.write_recording();
    drop(live);
    let bytes = std::fs::read(path).unwrap();
    let samples: Vec<i16> = (bytes[44..].chunks(2))
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect();
    assert_eq!(samples.len(), 64_000);
    // 0.1 of each side.
    assert!(samples.iter().all(|s| *s > 6_000), "a side is missing");
}

#[tokio::test]
async fn a_lost_stream_is_replaced_without_repeating_words() {
    let again = r#"{"tokens":[
        {"text":"Hello","is_final":true,"start_ms":0,"end_ms":80,"speaker":"1"},
        {"text":" again","is_final":true,"start_ms":300,"end_ms":500,"speaker":"1"}],
        "final_audio_proc_ms":500,"total_audio_proc_ms":600}"#;
    let running = begin(&provider(vec![Act::SayAndDrop(HELLO), Act::Say(again)]).await);
    running
        .log
        .until("the second stream", |l| {
            l.saved().iter().any(|s| s.text == "again")
        })
        .await;
    stop(&running).await;
    let hellos = running.log.saved();
    let hellos = hellos.iter().filter(|s| s.text.contains("Hello")).count();
    assert_eq!(hellos, 1);
    assert!(
        running
            .log
            .states(MeetingSource::Client)
            .iter()
            .any(|s| s.0 == SourceState::Reconnecting)
    );
}

const REFUSED: &str =
    r#"{"error_type":"organization_balance_exhausted","error_message":"No funds."}"#;

#[tokio::test]
async fn a_refused_key_stops_sending_and_shows_why() {
    let running = begin(&provider(vec![Act::Say(REFUSED), Act::Say(HELLO)]).await);
    let failed = (SourceState::Failed, Some("No funds.".to_owned()));
    running
        .log
        .until("the reason", |l| {
            l.states(MeetingSource::Client).contains(&failed)
        })
        .await;
    // Any change tries again.
    running
        .commands
        .send(Command::Set(MeetingSetParams::default()))
        .ok()
        .unwrap();
    running
        .log
        .until("text after the retry", |l| {
            l.saved().iter().any(|s| s.text == "Hello")
        })
        .await;
    stop(&running).await;
    // What was said while nothing was sent is marked.
    assert!(
        running
            .log
            .saved()
            .iter()
            .any(|s| s.kind == SegmentKind::Gap)
    );
}

#[tokio::test]
async fn a_new_key_retries_a_failed_source() {
    let (url, keys) = provider_with(vec![Act::Say(REFUSED), Act::Say(HELLO)]).await;
    let running = begin(&url);
    running
        .log
        .until("the refusal", |l| {
            l.states(MeetingSource::Client)
                .iter()
                .any(|s| s.0 == SourceState::Failed)
        })
        .await;
    running
        .commands
        .send(Command::Key(Secret("new".into())))
        .ok()
        .unwrap();
    running
        .log
        .until("text with the new key", |l| {
            l.saved().iter().any(|s| s.text == "Hello")
        })
        .await;
    stop(&running).await;
    assert_eq!(*keys.lock().unwrap(), ["Bearer k", "Bearer new"]);
}

#[tokio::test]
async fn a_lost_default_device_is_opened_again() {
    let running = begin(&provider(vec![]).await);
    running
        .log
        .until("live", |l| {
            l.states(MeetingSource::Client)
                .iter()
                .any(|s| s.0 == SourceState::Live)
        })
        .await;
    running.devices.unplug();
    running
        .log
        .until("the device loss", |l| {
            l.states(MeetingSource::Client)
                .iter()
                .any(|s| s.0 == SourceState::DeviceLost)
        })
        .await;
    running
        .log
        .until("the new device", |l| {
            l.states(MeetingSource::Client)
                .last()
                .is_some_and(|s| s.0 == SourceState::Live)
        })
        .await;
    stop(&running).await;
}

#[tokio::test]
async fn turning_translation_off_opens_a_new_stream_and_marks_it() {
    let running = begin(&provider(vec![Act::Say(HELLO), Act::Say(HELLO)]).await);
    running
        .log
        .until("the first text", |l| l.saved().len() == 1)
        .await;
    let off = MeetingSetParams {
        translate: Some(false),
        ..Default::default()
    };
    running.commands.send(Command::Set(off)).ok().unwrap();
    running
        .log
        .until("the second text", |l| l.saved().len() == 3)
        .await;
    stop(&running).await;
    let mut saved = running.log.saved();
    saved.sort_by_key(|s| s.seq);
    assert_eq!(saved[1].kind, SegmentKind::SpeakersReset);
    assert!(saved[2].start_ms >= saved[1].start_ms);
}

#[test]
fn audio_beyond_the_buffer_leaves_a_gap() {
    let mut backlog = Backlog::default();
    for n in 0..3_010 {
        backlog.push(Block {
            at_ms: n * 100,
            samples: vec![1],
        });
    }
    assert_eq!(backlog.blocks.len(), 3_000);
    assert_eq!(backlog.take_gap(), Some((0, 1_000)));
    assert_eq!(backlog.take_gap(), None);
    // Returned audio goes in front, and the limit still holds.
    backlog.give_back(vec![Block {
        at_ms: 900,
        samples: vec![1],
    }]);
    assert_eq!(backlog.blocks.len(), 3_000);
    assert_eq!(backlog.take_gap(), Some((900, 1_000)));
}

/// A meeting that is stepped by hand. Its streams never run: nothing here awaits them.
struct Stepped {
    live: Live<Log>,
    log: Log,
    started: Instant,
    inner: mpsc::UnboundedReceiver<Opened>,
    _streams: mpsc::UnboundedReceiver<(u32, Output)>,
}

fn stepped() -> Stepped {
    let log = Log::default();
    let setup = setup("ws://127.0.0.1:1", &FakeDevices::default());
    let started = setup.started;
    let (mut live, inner, streams) = Live::new(setup, log.clone());
    for lane in &mut live.lanes {
        lane.audio = None;
        lane.device = "named".into();
    }
    Stepped {
        live,
        log,
        started,
        inner,
        _streams: streams,
    }
}

impl Stepped {
    /// 100 ms of the client source, ending `ms` after the start.
    fn hear(&mut self, ms: u64, sample: f32) {
        let now = self.started + Duration::from_millis(ms);
        self.live.feed(MeetingSource::Client, now, &[sample; 1_600]);
    }

    fn gaps(&mut self) -> Vec<(i64, i64)> {
        self.live.save();
        (self.log.saved().iter())
            .filter(|s| s.kind == SegmentKind::Gap)
            .map(|s| (s.start_ms, s.end_ms))
            .collect()
    }

    fn current(&self) -> Option<(u32, i64)> {
        let stream = self.live.lanes[0].stream.as_ref();
        stream.map(|(id, began, _)| (*id, *began))
    }

    fn lose(&mut self, id: u32, audio: Vec<Block>) {
        let reason = "gone".into();
        self.live.output(id, Output::Lost { audio, reason });
    }
}

fn block(at_ms: i64, sample: i16) -> Block {
    Block {
        at_ms,
        samples: vec![sample; 1_600],
    }
}

const HOUR: u64 = 3_600_000;

#[tokio::test]
async fn a_system_sleep_is_marked_and_starts_a_new_stream() {
    let mut meeting = stepped();
    meeting.hear(100, 0.5);
    assert_eq!(meeting.current(), Some((1, 0)));
    meeting.hear(HOUR, 0.5);
    assert_eq!(meeting.gaps(), [(100, HOUR as i64)]);
    assert_eq!(meeting.current(), Some((2, HOUR as i64)));
}

#[tokio::test]
async fn audio_waiting_at_a_system_sleep_is_part_of_the_gap() {
    let mut meeting = stepped();
    meeting.hear(100, 0.5);
    meeting.lose(1, vec![block(0, 1)]);
    meeting.hear(HOUR, 0.5);
    assert_eq!(meeting.gaps(), [(0, HOUR as i64)]);
    assert_eq!(meeting.current(), Some((2, HOUR as i64)));
}

#[tokio::test]
async fn audio_lost_with_a_replaced_stream_is_marked() {
    for (sample, gaps) in [(1, vec![(200, 400)]), (0, vec![])] {
        let mut meeting = stepped();
        meeting.hear(100, 0.5);
        meeting.live.output(1, Output::Open);
        meeting.live.set(MeetingSetParams {
            translate: Some(false),
            ..Default::default()
        });
        meeting.lose(1, vec![block(200, 0), block(300, sample)]);
        assert_eq!(meeting.gaps(), gaps);
    }
}

#[tokio::test]
async fn stopping_marks_audio_that_still_waits_for_a_stream() {
    for (sample, gaps) in [(1, vec![(0, 100)]), (0, vec![])] {
        let mut meeting = stepped();
        meeting.hear(100, 0.0);
        meeting.lose(1, vec![block(0, sample)]);
        meeting.live.end_audio(meeting.started);
        // Audio with sound gets one more stream; the mark comes only if that fails too.
        assert_eq!(meeting.live.feeds.len(), usize::from(sample != 0));
        assert_eq!(meeting.gaps(), []);
        if sample != 0 {
            meeting.lose(2, vec![block(0, sample)]);
        }
        assert_eq!(meeting.gaps(), gaps);
    }
}

#[tokio::test]
async fn stopping_marks_what_a_failed_provider_did_not_get() {
    for (sample, gaps) in [(0.5, vec![(0, 200)]), (0.0, vec![])] {
        let mut meeting = stepped();
        meeting.hear(100, 0.0);
        meeting.live.output(1, Output::Failed("no".into()));
        meeting.hear(200, sample);
        meeting.live.end_audio(meeting.started);
        assert_eq!(meeting.gaps(), gaps);
    }
}

#[tokio::test]
async fn a_stream_that_cannot_finish_leaves_a_gap() {
    // It fails while the meeting stops, or it is still busy when the wait is over.
    for fails in [true, false] {
        let mut meeting = stepped();
        meeting.hear(100, 0.5);
        meeting.live.end_audio(meeting.started);
        assert_eq!(meeting.gaps(), []);
        if fails {
            meeting.live.output(1, Output::Failed("no".into()));
        }
        meeting.live.give_up();
        assert_eq!(meeting.gaps(), [(0, 100)]);
    }
}

#[tokio::test]
async fn text_that_is_not_final_leaves_the_screen_with_its_stream() {
    let mut meeting = stepped();
    meeting.hear(100, 0.5);
    let reply = serde_json::from_str(r#"{"tokens":[{"text":"Hel","speaker":"1"}]}"#).unwrap();
    meeting.live.output(1, Output::Reply(reply));
    meeting.live.output(1, Output::Failed("no".into()));
    let log = meeting.log.0.lock().unwrap();
    let pending: Vec<usize> = (log.1.iter())
        .filter_map(|e| match e {
            Event::MeetingUpdate(u) => Some(u.pending.len()),
            _ => None,
        })
        .collect();
    assert_eq!(pending, [1, 0]);
}

impl Stepped {
    fn reply(&mut self, id: u32, json: &str) {
        let reply = serde_json::from_str(json).unwrap();
        self.live.output(id, Output::Reply(reply));
    }

    /// The wait before the next stream is over.
    fn retry_now(&mut self) {
        self.live.lanes[0].retry_at = self.started;
    }

    fn rows(&mut self) -> Vec<Segment> {
        self.live.save();
        let mut rows = self.log.saved();
        rows.sort_by_key(|s| s.seq);
        rows
    }

    /// The unfinished words on screen.
    fn unfinished(&self) -> Vec<String> {
        let log = self.log.0.lock().unwrap();
        let last = log.1.iter().rev().find_map(|e| match e {
            Event::MeetingUpdate(u) => Some(u),
            _ => None,
        });
        last.map_or_else(Vec::new, |u| {
            u.pending.iter().map(|p| p.text.clone()).collect()
        })
    }

    /// The first stream is lost with more audio than the backlog holds, and another one opens.
    fn overflow(&mut self, sample: i16) {
        self.hear(100, 0.5);
        self.lose(1, (0..3_010).map(|n| block(n * 100, sample)).collect());
        self.retry_now();
        self.hear(200, 0.5);
    }
}

fn words(rows: &[Segment]) -> Vec<(SegmentKind, &str)> {
    rows.iter().map(|s| (s.kind, s.text.as_str())).collect()
}

const ONE: &str =
    r#"{"tokens":[{"text":"One","is_final":true,"start_ms":0,"end_ms":50,"speaker":"1"}]}"#;
const TWO: &str =
    r#"{"tokens":[{"text":"Two","is_final":true,"start_ms":0,"end_ms":50,"speaker":"1"}]}"#;

#[tokio::test]
async fn a_long_outage_leaves_one_gap() {
    for (sample, gaps) in [(1, vec![(0, 1_200)]), (0, vec![])] {
        let mut meeting = stepped();
        meeting.overflow(sample);
        assert_eq!(meeting.gaps(), []);
        // The second attempt fails too.
        meeting.lose(2, (10..3_011).map(|n| block(n * 100, sample)).collect());
        meeting.retry_now();
        meeting.hear(300, 0.5);
        assert_eq!(meeting.gaps(), []);
        meeting.reply(3, "{}");
        assert_eq!(meeting.gaps(), gaps);
    }
}

#[tokio::test]
async fn a_gap_that_waits_for_a_reply_is_marked_by_a_stop_or_a_refusal() {
    for fails in [false, true] {
        let mut meeting = stepped();
        meeting.overflow(1);
        if fails {
            meeting.live.output(2, Output::Failed("no".into()));
        }
        meeting.live.end_audio(meeting.started);
        let gaps = meeting.gaps();
        assert_eq!((gaps.len(), gaps[0].0), (1, 0), "{gaps:?}");
    }
}

#[tokio::test]
async fn a_replacement_marks_the_speaker_reset_before_its_text() {
    let mut meeting = stepped();
    meeting.hear(100, 0.5);
    meeting.reply(1, ONE);
    meeting.lose(1, vec![]);
    meeting.retry_now();
    meeting.hear(200, 0.5);
    assert_eq!(words(&meeting.rows()), [(SegmentKind::Speech, "One")]);
    meeting.reply(2, TWO);
    let rows = meeting.rows();
    assert_eq!(
        words(&rows),
        [
            (SegmentKind::Speech, "One"),
            (SegmentKind::SpeakersReset, ""),
            (SegmentKind::Speech, "Two"),
        ]
    );
    assert_eq!(rows[1].start_ms, 100);
}

#[tokio::test]
async fn a_gap_does_not_cover_audio_the_provider_is_done_with() {
    let mut meeting = stepped();
    for n in 1..=50 {
        meeting.hear(n * 100, 0.5);
    }
    meeting.reply(1, r#"{"tokens":[],"total_audio_proc_ms":3000}"#);
    meeting.live.output(1, Output::Failed("no".into()));
    meeting.live.set(MeetingSetParams::default());
    assert_eq!(meeting.gaps(), [(1_000, 5_000)]);
}

#[tokio::test]
async fn a_switch_waits_for_a_stream_that_is_not_live_yet() {
    let off = || MeetingSetParams {
        translate: Some(false),
        ..Default::default()
    };
    let mut meeting = stepped();
    meeting.hear(100, 0.5);
    meeting.live.set(off());
    assert_eq!(meeting.current(), Some((1, 0)));
    meeting.live.output(1, Output::Open);
    assert_eq!(meeting.current(), None);

    // Lost instead: its replacement has the new settings and gets the audio back.
    let mut meeting = stepped();
    meeting.hear(100, 0.5);
    meeting.live.set(off());
    meeting.lose(1, vec![block(0, 1)]);
    meeting.retry_now();
    meeting.hear(200, 0.5);
    assert_eq!(meeting.current(), Some((2, 0)));
    assert_eq!(meeting.gaps(), []);
}

#[tokio::test]
async fn an_old_stream_is_replaced_before_the_provider_ends_it() {
    let mut meeting = stepped();
    meeting.hear(100, 0.5);
    meeting.reply(1, ONE);
    meeting.live.output(1, Output::Open);
    // As if the stream had begun 290 minutes before the 200 ms mark.
    meeting.live.lanes[0].stream.as_mut().unwrap().1 = 200 - STREAM_MAX_MS;
    meeting.hear(200, 0.5);
    assert_eq!(meeting.current().map(|c| c.0), Some(1));
    meeting.hear(300, 0.5);
    assert_eq!(meeting.current(), None);
    meeting.hear(400, 0.5);
    assert_eq!(meeting.current(), Some((2, 300)));
    meeting.reply(2, TWO);
    assert_eq!(meeting.rows()[1].kind, SegmentKind::SpeakersReset);
}

#[tokio::test]
async fn the_retry_wait_grows_and_a_reply_resets_it() {
    let mut meeting = stepped();
    meeting.hear(100, 0.5);
    let lose = |meeting: &mut Stepped, id: u32, wait: u64| {
        let wait = Duration::from_secs(wait);
        let before = Instant::now();
        meeting.lose(id, vec![]);
        let at = meeting.live.lanes[0].retry_at;
        assert!(at >= before + wait && at <= Instant::now() + wait, "{id}");
        meeting.retry_now();
        meeting.hear(u64::from(id + 1) * 100, 0.5);
        assert_eq!(meeting.current().map(|c| c.0), Some(id + 1));
    };
    for (id, wait) in (1..).zip([1, 2, 4, 8, 16, 30, 30]) {
        lose(&mut meeting, id, wait);
    }
    meeting.reply(8, "{}");
    lose(&mut meeting, 8, 1);
}

#[tokio::test]
async fn late_text_of_a_replaced_stream_keeps_its_own_rows() {
    let mut meeting = stepped();
    meeting.hear(100, 0.5);
    meeting.live.output(1, Output::Open);
    meeting.reply(1, ONE);
    meeting.live.set(MeetingSetParams {
        translate: Some(false),
        ..Default::default()
    });
    meeting.hear(200, 0.5);
    meeting.reply(2, TWO);
    meeting.reply(
        1,
        r#"{"tokens":[{"text":" more","is_final":true,"start_ms":60,"end_ms":90,"speaker":"1"}]}"#,
    );
    assert_eq!(
        words(&meeting.rows()),
        [
            (SegmentKind::Speech, "One more"),
            (SegmentKind::SpeakersReset, ""),
            (SegmentKind::Speech, "Two"),
        ]
    );
}

#[tokio::test]
async fn switching_translation_keeps_the_unfinished_words() {
    const HEL: &str = r#"{"tokens":[{"text":"Hel","speaker":"1"}]}"#;
    let off = || MeetingSetParams {
        translate: Some(false),
        ..Default::default()
    };
    let switched = || {
        let mut meeting = stepped();
        meeting.hear(100, 0.5);
        meeting.live.output(1, Output::Open);
        meeting.reply(1, HEL);
        meeting.live.set(off());
        assert_eq!(meeting.unfinished(), ["Hel"]);
        meeting.hear(200, 0.5);
        // The new stream has no words yet.
        meeting.reply(2, r#"{"tokens":[]}"#);
        assert_eq!(meeting.unfinished(), ["Hel"]);
        meeting
    };

    // The old stream follows its words until they are final.
    let mut meeting = switched();
    meeting.reply(1, r#"{"tokens":[{"text":"Hello","speaker":"1"}]}"#);
    assert_eq!(meeting.unfinished(), ["Hello"]);
    meeting.reply(
        1,
        r#"{"tokens":[{"text":"Hello","is_final":true,"start_ms":0,"end_ms":90,"speaker":"1"}]}"#,
    );
    assert!(meeting.unfinished().is_empty());

    // The new stream speaks: the old words go, and the old stream does not bring them back.
    let mut meeting = switched();
    meeting.reply(2, r#"{"tokens":[{"text":"Two","speaker":"1"}]}"#);
    assert_eq!(meeting.unfinished(), ["Two"]);
    meeting.reply(1, HEL);
    assert_eq!(meeting.unfinished(), ["Two"]);

    // The old stream ends without them.
    let mut meeting = switched();
    meeting.live.output(1, Output::Finished);
    assert!(meeting.unfinished().is_empty());
}

#[tokio::test]
async fn a_lost_default_device_is_opened_again_after_a_moment() {
    let mut meeting = stepped();
    let devices = FakeDevices::default();
    let lane = &mut meeting.live.lanes[0];
    lane.device = String::new();
    lane.audio = Some(devices.open(MeetingSource::Client, "").unwrap());
    devices.unplug();
    let now = meeting.started;
    meeting.live.pull(now);
    assert!(!meeting.live.lanes[0].opening);
    meeting.live.pull(now + Duration::from_millis(200));
    assert!(meeting.live.lanes[0].opening);
}

#[tokio::test]
async fn a_chosen_device_that_is_still_opening_is_not_lost() {
    let mut meeting = stepped();
    meeting.live.set(MeetingSetParams {
        output: Some("other".into()),
        ..Default::default()
    });
    assert_eq!(
        meeting.live.lanes[0].status().state,
        SourceState::Connecting
    );
}

#[tokio::test]
async fn stopping_saves_at_once_and_retries_on_the_tick() {
    // The sink works, fails once, or fails for good.
    for failures in [0, 1, usize::MAX] {
        let mut meeting = stepped();
        meeting.log.1.store(failures, SeqCst);
        meeting.hear(100, 0.5);
        meeting.reply(1, ONE);
        meeting.live.end_audio(meeting.started);
        let (now, deadline) = (meeting.started, meeting.started + STOP_WAIT);
        meeting.live.output(1, Output::Finished);
        let first = meeting.live.finish(deadline, now);
        assert_eq!(first, (failures == 0).then_some(true), "{failures}");
        if failures == 0 {
            continue;
        }
        // No second try before the tick.
        assert_eq!(meeting.live.finish(deadline, now), None);
        meeting.live.save();
        let next = meeting.live.finish(deadline, now);
        assert_eq!(next, (failures == 1).then_some(true));
        if next.is_none() {
            assert_eq!(meeting.live.finish(deadline, deadline), Some(false));
        }
    }
}

#[tokio::test]
async fn a_replaced_stream_writes_the_marks_at_its_first_reply() {
    let mut meeting = stepped();
    meeting.hear(100, 0.5);
    meeting.reply(1, ONE);
    // Five minutes and more without a provider.
    for n in 2..=3_011 {
        meeting.hear(n * 100, 0.5);
    }
    meeting.lose(1, (1..3_011).map(|n| block(n * 100, 1)).collect());
    meeting.retry_now();
    meeting.hear(301_200, 0.5);
    // The settings change while the second stream connects, so it is replaced at `Open`.
    meeting.live.set(MeetingSetParams {
        translate: Some(false),
        ..Default::default()
    });
    meeting.live.output(2, Output::Open);
    assert_eq!(meeting.current(), None);
    meeting.reply(2, "{}");
    meeting.reply(2, TWO);
    assert_eq!(
        words(&meeting.rows()),
        [
            (SegmentKind::Speech, "One"),
            (SegmentKind::Gap, ""),
            (SegmentKind::SpeakersReset, ""),
            (SegmentKind::Speech, "Two"),
        ]
    );
    meeting.hear(301_300, 0.5);
    meeting.live.output(3, Output::Failed("no".into()));
    meeting.hear(301_400, 0.5);
    meeting.live.end_audio(meeting.started);
    let rows = meeting.rows();
    let two = rows.iter().find(|s| s.text == "Two").unwrap();
    let gaps = rows.iter().filter(|s| s.kind == SegmentKind::Gap);
    for gap in gaps {
        assert!(
            gap.end_ms <= two.start_ms || gap.start_ms >= two.end_ms,
            "{gap:?} {two:?}"
        );
    }
}

/// Records the order in which devices are opened.
struct Ordered(Arc<Mutex<Vec<MeetingSource>>>);

impl Devices for Ordered {
    fn available(&self) -> bool {
        true
    }
    fn list(&self) -> Result<(Vec<String>, Vec<String>), String> {
        Ok(Default::default())
    }
    fn open(&self, source: MeetingSource, name: &str) -> Result<Box<dyn Audio>, String> {
        self.0.lock().unwrap().push(source);
        FakeDevices::default().open(source, name)
    }
}

#[tokio::test]
async fn the_microphone_is_opened_before_the_output() {
    use MeetingSource::{Client, Me};
    let mut meeting = stepped();
    let order = Arc::default();
    meeting.live.devices = Arc::new(Ordered(Arc::clone(&order)));
    meeting.live.set(MeetingSetParams {
        output: Some(String::new()),
        input: Some(String::new()),
        ..Default::default()
    });
    for _ in 0..2 {
        let opened = meeting.inner.recv().await.unwrap();
        meeting.live.opened(opened);
    }
    assert_eq!(*order.lock().unwrap(), [Me, Client]);
    // Both default devices are gone.
    for lane in &mut meeting.live.lanes {
        lane.audio = None;
    }
    meeting.live.pull(meeting.started);
    for _ in 0..2 {
        meeting.inner.recv().await.unwrap();
    }
    assert_eq!(*order.lock().unwrap(), [Me, Client, Me, Client]);
}

#[tokio::test]
async fn a_daemon_stop_does_not_cut_off_a_meeting_stop() {
    let running = begin(&provider(vec![Act::SayLate(HELLO)]).await);
    let live =
        |l: &Log| (l.states(MeetingSource::Client).iter()).any(|(s, _)| *s == SourceState::Live);
    running.log.until("the stream", live).await;
    let (done, stopped) = oneshot::channel();
    running.commands.send(Command::Stop(done)).ok().unwrap();
    // The meeting waits for the provider's text when the daemon lets go of it.
    tokio::time::sleep(Duration::from_millis(100)).await;
    // The loop may have woken for its tick together with this sleep: it parks again first.
    tokio::task::yield_now().await;
    drop(running.commands);
    let saved = tokio::time::timeout(Duration::from_secs(15), stopped).await;
    assert!(saved.unwrap().unwrap(), "not everything was saved");
    let rows = running.log.saved();
    assert!(rows.iter().any(|s| s.text == "Hello"), "{rows:?}");
}

#[tokio::test]
async fn a_failed_provider_keeps_the_waiting_gap_apart() {
    let mut meeting = stepped();
    meeting.hear(100, 0.5);
    meeting.reply(1, ONE);
    // Five minutes and more without a provider.
    for n in 2..=3_011 {
        meeting.hear(n * 100, 0.5);
    }
    meeting.lose(1, (1..3_011).map(|n| block(n * 100, 1)).collect());
    meeting.retry_now();
    meeting.hear(301_200, 0.5);
    meeting.live.set(MeetingSetParams {
        translate: Some(false),
        ..Default::default()
    });
    meeting.live.output(2, Output::Open);
    meeting.hear(301_300, 0.5);
    // The third stream fails before the replaced second one has said anything.
    meeting.live.output(3, Output::Failed("no".into()));
    meeting.reply(2, TWO);
    meeting.hear(301_400, 0.5);
    meeting.live.end_audio(meeting.started);
    let rows = meeting.rows();
    let two = rows.iter().find(|s| s.text == "Two").unwrap();
    let gaps: Vec<_> = rows.iter().filter(|s| s.kind == SegmentKind::Gap).collect();
    assert!(!gaps.is_empty());
    for gap in gaps {
        assert!(
            gap.end_ms <= two.start_ms || gap.start_ms >= two.end_ms,
            "{gap:?} {two:?}"
        );
    }
}

#[tokio::test]
async fn a_flush_says_whether_the_rows_were_saved() {
    let url = provider(vec![Act::Say(HELLO)]).await;
    let running = begin(&url);
    running.log.1.store(usize::MAX, SeqCst);
    let shown = |l: &Log| {
        let log = l.0.lock().unwrap();
        log.1
            .iter()
            .any(|e| matches!(e, Event::MeetingUpdate(u) if !u.segments.is_empty()))
    };
    running.log.until("the update", shown).await;
    let flush = || async {
        let (done, saved) = oneshot::channel();
        running.commands.send(Command::Flush(done)).ok().unwrap();
        saved.await.unwrap()
    };
    assert!(!flush().await);
    running.log.1.store(0, SeqCst);
    assert!(flush().await);
    stop(&running).await;
}

impl Stepped {
    /// Gives the client source a device and breaks it; the loss is seen `ms` after the start.
    fn unplug(&mut self, ms: u64) {
        let devices = FakeDevices::default();
        let audio = devices.open(MeetingSource::Client, "").unwrap();
        self.live.lanes[0].audio = Some(audio);
        devices.unplug();
        self.live.pull(self.started + Duration::from_millis(ms));
    }

    /// Time passes without a device.
    fn wait_until(&mut self, ms: u64) {
        self.live.pull(self.started + Duration::from_millis(ms));
    }

    fn replug(&mut self) {
        let devices = FakeDevices::default();
        self.live.opened(Opened {
            source: MeetingSource::Client,
            serial: self.live.lanes[0].serial,
            result: devices.open(MeetingSource::Client, ""),
        });
    }

    /// The client's gaps in order of time, which must not overlap.
    fn apart(&mut self) -> Vec<(i64, i64)> {
        let mut gaps: Vec<_> = (self.rows().iter())
            .filter(|s| s.kind == SegmentKind::Gap && s.source == MeetingSource::Client)
            .map(|s| (s.start_ms, s.end_ms))
            .collect();
        gaps.sort_unstable();
        assert!(gaps.windows(2).all(|w| w[0].1 <= w[1].0), "{gaps:?}");
        gaps
    }
}

#[tokio::test]
async fn time_without_a_device_leaves_a_gap() {
    for (back, gaps) in [(10_100, vec![(100, 10_100)]), (400, vec![])] {
        let mut meeting = stepped();
        meeting.hear(100, 0.5);
        meeting.unplug(120);
        meeting.wait_until(back);
        meeting.replug();
        assert_eq!(meeting.apart(), gaps);
    }
}

#[tokio::test]
async fn choosing_another_device_counts_the_time_without_one() {
    let mut meeting = stepped();
    meeting.hear(100, 0.5);
    meeting.live.set(MeetingSetParams {
        output: Some("other".into()),
        ..Default::default()
    });
    meeting.wait_until(2_100);
    meeting.replug();
    assert_eq!(meeting.apart(), [(100, 2_100)]);
}

#[tokio::test]
async fn a_stop_while_the_device_is_gone_marks_it() {
    let mut meeting = stepped();
    meeting.hear(100, 0.5);
    meeting.unplug(120);
    meeting.wait_until(10_100);
    meeting
        .live
        .end_audio(meeting.started + Duration::from_millis(10_100));
    assert_eq!(meeting.apart(), [(100, 10_100)]);
}

#[tokio::test]
async fn a_lost_device_and_a_failed_provider_do_not_mark_the_same_time() {
    // The provider fails before the device goes, and after.
    for fails_first in [true, false] {
        let mut meeting = stepped();
        meeting.hear(100, 0.5);
        if fails_first {
            meeting.live.output(1, Output::Failed("no".into()));
        }
        meeting.unplug(120);
        meeting.wait_until(10_100);
        if !fails_first {
            meeting.live.output(1, Output::Failed("no".into()));
        }
        meeting.replug();
        meeting.hear(10_200, 0.5);
        meeting.live.end_audio(meeting.started);
        let gaps = meeting.apart();
        assert_eq!(gaps.first().map(|g| g.0), Some(0), "{gaps:?}");
        assert_eq!(gaps.last().map(|g| g.1), Some(10_200), "{gaps:?}");
        assert!(gaps.windows(2).all(|w| w[0].1 == w[1].0), "{gaps:?}");
    }
}

#[tokio::test]
async fn a_provider_that_fails_after_the_stop_does_not_mark_the_lost_device_again() {
    let mut meeting = stepped();
    meeting.hear(100, 0.5);
    meeting.unplug(120);
    meeting.wait_until(10_100);
    meeting
        .live
        .end_audio(meeting.started + Duration::from_millis(10_100));
    meeting.live.output(1, Output::Failed("no".into()));
    assert_eq!(meeting.apart(), [(0, 100), (100, 10_100)]);
}

#[tokio::test]
async fn a_lost_device_and_a_sleep_do_not_mark_the_same_time() {
    let mut meeting = stepped();
    meeting.hear(100, 0.5);
    meeting.unplug(120);
    meeting.wait_until(HOUR);
    meeting.replug();
    assert_eq!(meeting.apart(), [(100, HOUR as i64)]);
}

#[tokio::test]
async fn a_stream_that_is_not_live_is_not_replaced_for_its_age() {
    let mut meeting = stepped();
    meeting.hear(100, 0.5);
    meeting.live.output(1, Output::Reconnecting);
    meeting.live.lanes[0].stream.as_mut().unwrap().1 = -STREAM_MAX_MS;
    meeting.hear(200, 0.5);
    assert_eq!(meeting.current().map(|c| c.0), Some(1));
}

#[tokio::test]
async fn unfinished_words_name_the_row_they_continue_also_after_a_switch() {
    let mut meeting = stepped();
    meeting.hear(100, 0.5);
    meeting.live.output(1, Output::Open);
    let text = |is_final: bool, text: &str| {
        format!(
            r#"{{"text":"{text}","is_final":{is_final},"start_ms":0,"end_ms":50,"speaker":"1"}}"#
        )
    };
    let reply = |tokens: &[String]| format!(r#"{{"tokens":[{}]}}"#, tokens.join(","));
    meeting.reply(1, &reply(&[text(true, "One"), text(false, " and")]));
    let last = |meeting: &Stepped| {
        let log = meeting.log.0.lock().unwrap();
        let update = (log.1.iter().rev()).find_map(|e| match e {
            Event::MeetingUpdate(u) => Some(u.clone()),
            _ => None,
        });
        let pending = update.unwrap().pending;
        (pending.into_iter())
            .map(|p| (p.text, p.row))
            .collect::<Vec<_>>()
    };
    assert_eq!(last(&meeting), [(" and".to_owned(), Some(0))]);
    meeting.live.set(MeetingSetParams {
        translate: Some(false),
        ..Default::default()
    });
    meeting.hear(200, 0.5);
    // The new stream has no segment yet: the old row is not its own.
    meeting.reply(2, &reply(&[text(false, " two")]));
    assert_eq!(last(&meeting), [("two".to_owned(), None)]);
    meeting.reply(2, &reply(&[text(true, "Two"), text(false, " more")]));
    let rows = meeting.rows();
    let seq = rows.iter().find(|s| s.text == "Two").unwrap().seq;
    assert_eq!(last(&meeting), [(" more".to_owned(), Some(seq))]);
}
