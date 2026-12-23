use std::sync::Mutex;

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

#[derive(Clone, Default)]
struct Log(Arc<Mutex<(Vec<Segment>, Vec<Event>)>>);

impl Sink for Log {
    fn glossary(&self) -> Glossary {
        Glossary::default()
    }
    fn save(&self, segments: &[Segment]) -> bool {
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
enum Act {
    Say(&'static str),
    /// Says it, then closes the connection without a way to resume.
    SayAndDrop(&'static str),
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
                            None => {}
                        },
                        Message::Text(text) if text.is_empty() => {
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

async fn provider(acts: Vec<Act>) -> String {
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
    tokio::time::timeout(Duration::from_secs(15), stopped)
        .await
        .unwrap()
        .unwrap();
}

const HELLO: &str = r#"{"tokens":[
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
            samples: Vec::new(),
        });
    }
    assert_eq!(backlog.blocks.len(), 3_000);
    assert_eq!(backlog.take_gap(), Some((0, 1_000)));
    assert_eq!(backlog.take_gap(), None);
    // Returned audio goes in front, and the limit still holds.
    backlog.give_back(vec![Block {
        at_ms: 900,
        samples: Vec::new(),
    }]);
    assert_eq!(backlog.blocks.len(), 3_000);
    assert_eq!(backlog.take_gap(), Some((900, 1_000)));
}

/// A meeting that is stepped by hand. Its streams never run: nothing here awaits them.
struct Stepped {
    live: Live<Log>,
    log: Log,
    started: Instant,
    inner: mpsc::UnboundedReceiver<Inner>,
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
        meeting.live.inner(opened);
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
