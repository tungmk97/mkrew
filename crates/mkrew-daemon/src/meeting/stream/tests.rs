use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::error::ProtocolError;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::{WebSocketStream, accept_async};

use super::*;

type Socket = WebSocketStream<TcpStream>;

async fn listen() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("ws://{}", listener.local_addr().unwrap());
    (listener, url)
}

/// The next connection of the stream. A stream that never connects fails the test instead of
/// hanging the suite. The limit runs on a thread: a paused tokio clock would skip to its end.
async fn accept(listener: &TcpListener) -> Socket {
    let (late, limit) = tokio::sync::oneshot::channel();
    let (connected, waiting) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        let waited = waiting.recv_timeout(Duration::from_secs(20));
        if waited == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
            let _ = late.send(());
        }
    });
    let tcp = tokio::select! {
        tcp = listener.accept() => tcp.unwrap().0,
        Ok(()) = limit => panic!("the stream did not connect within 20 s"),
    };
    drop(connected);
    accept_async(tcp).await.unwrap()
}

fn is_ping(message: &Message) -> bool {
    matches!(message, Message::Text(text) if text.contains("\"ping\""))
}

/// The next message of the stream that is not a ping; pings are answered, as the provider does.
async fn message(socket: &mut Socket) -> Message {
    loop {
        let message = socket.next().await.unwrap().unwrap();
        if !is_ping(&message) {
            return message;
        }
        // The stream may be gone already.
        let _ = socket
            .send(Message::Text(r#"{"type":"pong"}"#.into()))
            .await;
    }
}

/// Reads up to the next ping and leaves it unanswered.
async fn ping(socket: &mut Socket) {
    while !is_ping(&socket.next().await.unwrap().unwrap()) {}
}

async fn text(socket: &mut Socket) -> serde_json::Value {
    loop {
        if let Message::Text(text) = message(socket).await {
            return serde_json::from_str(text.as_str()).unwrap();
        }
    }
}

async fn until_the_end(socket: &mut Socket) {
    loop {
        if matches!(message(socket).await, Message::Text(t) if t.is_empty()) {
            break;
        }
    }
}

/// The first sample of the next audio message, which the tests use as its number.
async fn audio(socket: &mut Socket) -> i16 {
    loop {
        if let Message::Binary(bytes) = message(socket).await {
            assert_eq!(bytes.len(), 3_200);
            return i16::from_le_bytes([bytes[0], bytes[1]]);
        }
    }
}

async fn say(socket: &mut Socket, json: String) {
    socket.send(Message::Text(json.into())).await.unwrap();
}

fn block(n: i16) -> Input {
    Input::Block(Block {
        at_ms: i64::from(n - 1) * BLOCK_MS,
        samples: vec![n; 1_600],
    })
}

fn start(
    url: &str,
) -> (
    mpsc::UnboundedSender<Input>,
    mpsc::UnboundedReceiver<(u32, Output)>,
) {
    let (input, input_rx) = mpsc::unbounded_channel();
    let (output, output_rx) = mpsc::unbounded_channel();
    let spec = Spec {
        id: 1,
        url: url.into(),
        key: Secret("k".into()),
        request: r#"{"model":"m"}"#.into(),
    };
    tokio::spawn(run(spec, input_rx, output));
    (input, output_rx)
}

/// The next output that is not `Open` or `Reconnecting`.
async fn next(output: &mut mpsc::UnboundedReceiver<(u32, Output)>) -> Output {
    loop {
        // Longer than the stream's own waits, which a paused clock runs through.
        let wait = tokio::time::timeout(Duration::from_secs(30), output.recv());
        match wait.await.unwrap().unwrap().1 {
            Output::Open | Output::Reconnecting => {}
            other => return other,
        }
    }
}

#[tokio::test]
async fn open_is_told_at_the_first_message() {
    let (listener, url) = listen().await;
    let (input, mut output) = start(&url);
    input.send(block(1)).unwrap();
    let mut socket = accept(&listener).await;
    text(&mut socket).await;
    assert_eq!(audio(&mut socket).await, 1);
    assert!(output.try_recv().is_err());
    say(&mut socket, r#"{"tokens":[]}"#.into()).await;
    assert!(matches!(output.recv().await.unwrap().1, Output::Open));
    assert!(matches!(output.recv().await.unwrap().1, Output::Reply(_)));
}

const RECONNECT: &str = r#"{"type":"reconnect","reconnect_token":"t1","reconnect_url":"URL"}"#;

#[tokio::test]
async fn a_dropped_connection_resumes_without_loss() {
    let (listener, url) = listen().await;
    let (input, mut output) = start(&url);
    for n in 1..=4 {
        input.send(block(n)).unwrap();
    }
    let mut first = accept(&listener).await;
    assert_eq!(text(&mut first).await["model"], "m");
    say(&mut first, RECONNECT.replace("URL", &url)).await;
    say(&mut first, r#"{"tokens":[],"seq":1}"#.into()).await;
    assert!(matches!(next(&mut output).await, Output::Reply(_)));
    for n in 1..=4 {
        assert_eq!(audio(&mut first).await, n);
    }
    drop(first);

    let mut second = accept(&listener).await;
    let resume = text(&mut second).await;
    assert_eq!(
        (&resume["reconnect_token"], &resume["last_seq"]),
        (&"t1".into(), &1.into())
    );
    // The provider got only the first two blocks: 3 and 4 come again, then new ones.
    say(
        &mut second,
        r#"{"type":"reconnected","reconnect_token":"t2","last_request":2}"#.into(),
    )
    .await;
    input.send(block(5)).unwrap();
    for n in 3..=5 {
        assert_eq!(audio(&mut second).await, n);
    }
}

#[tokio::test]
async fn a_refused_reconnect_hands_the_unfinished_audio_back() {
    let (listener, url) = listen().await;
    let (input, mut output) = start(&url);
    for n in 1..=40 {
        input.send(block(n)).unwrap();
    }
    let mut first = accept(&listener).await;
    text(&mut first).await;
    say(&mut first, RECONNECT.replace("URL", &url)).await;
    for n in 1..=40 {
        assert_eq!(audio(&mut first).await, n);
    }
    // Everything before 1,000 ms is final: blocks 1 to 10 are done.
    let reply = r#"{"tokens":[{"text":"a","is_final":false,"start_ms":1,"end_ms":2}],
        "seq":1,"final_audio_proc_ms":1000,"total_audio_proc_ms":4000}"#;
    say(&mut first, reply.into()).await;
    assert!(matches!(next(&mut output).await, Output::Reply(_)));
    drop(first);
    let mut second = accept(&listener).await;
    text(&mut second).await;
    say(
        &mut second,
        r#"{"error_type":"reconnect_failed","error_message":"expired"}"#.into(),
    )
    .await;
    match next(&mut output).await {
        Output::Lost { audio, reason } => {
            assert_eq!(
                reason, "expired",
                "the provider's words, not its error type"
            );
            assert_eq!(audio.len(), 30);
            assert_eq!(audio[0].at_ms, 1_000);
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn a_refused_key_fails_with_the_reason() {
    let (listener, url) = listen().await;
    let (_input, mut output) = start(&url);
    let mut socket = accept(&listener).await;
    text(&mut socket).await;
    say(
        &mut socket,
        r#"{"error_type":"unauthenticated","error_message":"Incorrect API key."}"#.into(),
    )
    .await;
    match next(&mut output).await {
        Output::Failed(reason) => assert_eq!(reason, "Incorrect API key."),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn an_unreachable_provider_is_lost_not_failed() {
    let (listener, url) = listen().await;
    drop(listener);
    let (input, mut output) = start(&url);
    input.send(block(1)).unwrap();
    assert!(matches!(next(&mut output).await, Output::Lost { audio, .. } if audio.len() == 1));
}

#[tokio::test]
async fn the_end_waits_for_the_last_text() {
    let (listener, url) = listen().await;
    let (input, mut output) = start(&url);
    input.send(block(1)).unwrap();
    input.send(Input::End).unwrap();
    let mut socket = accept(&listener).await;
    text(&mut socket).await;
    assert_eq!(audio(&mut socket).await, 1);
    until_the_end(&mut socket).await;
    say(&mut socket, r#"{"tokens":[],"finished":true}"#.into()).await;
    assert!(matches!(next(&mut output).await, Output::Reply(_)));
    assert!(matches!(next(&mut output).await, Output::Finished));
}

#[tokio::test]
async fn a_long_replay_is_sent_while_the_answers_are_read() {
    const BLOCKS: i16 = 3_000;
    let (listener, url) = listen().await;
    let (input, mut output) = start(&url);
    for n in 1..=BLOCKS {
        input.send(block(n)).unwrap();
    }
    let mut first = accept(&listener).await;
    text(&mut first).await;
    say(&mut first, RECONNECT.replace("URL", &url)).await;
    say(&mut first, r#"{"tokens":[]}"#.into()).await;
    // The stream can resume once it has read this far.
    assert!(matches!(next(&mut output).await, Output::Reply(_)));
    for n in 1..=BLOCKS {
        assert_eq!(audio(&mut first).await, n);
    }
    drop(first);
    let mut second = accept(&listener).await;
    text(&mut second).await;
    say(
        &mut second,
        r#"{"type":"reconnected","reconnect_token":"t2","last_request":0}"#.into(),
    )
    .await;
    // Answers too big to stay unread: this provider reads no audio while one cannot leave.
    let answer = format!(r#"{{"tokens":[],"pad":"{}"}}"#, "x".repeat(8_192));
    let replay = async {
        for n in 1..=BLOCKS {
            assert_eq!(audio(&mut second).await, n);
            say(&mut second, answer.clone()).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(20), replay)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_missing_last_text_loses_the_audio_instead_of_finishing() {
    let (listener, url) = listen().await;
    let (input, mut output) = start(&url);
    input.send(block(1)).unwrap();
    input.send(Input::End).unwrap();
    let mut socket = accept(&listener).await;
    until_the_end(&mut socket).await;
    // Only timers are left to wait for, so the clock can skip the wait.
    tokio::time::pause();
    match next(&mut output).await {
        Output::Lost { audio, reason } => {
            assert_eq!(
                (audio.len(), reason.as_str()),
                (1, "Soniox does not answer.")
            );
        }
        other => panic!("{other:?}"),
    }
}

/// Moves the clock forward. It runs again afterwards: a paused clock also skips ahead while a
/// message is still on its way.
async fn advance(seconds: u64) {
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(seconds)).await;
    tokio::time::resume();
}

/// Accepts the first connection and gives the stream a way to reconnect to `url`.
async fn resumable(
    listener: &TcpListener,
    url: &str,
    output: &mut mpsc::UnboundedReceiver<(u32, Output)>,
) -> Socket {
    let mut socket = accept(listener).await;
    text(&mut socket).await;
    // The first ping leaves at once. Answered here, so that no test depends on whether it left
    // before or after the stream could resume.
    ping(&mut socket).await;
    say(&mut socket, RECONNECT.replace("URL", url)).await;
    say(&mut socket, r#"{"type":"pong"}"#.into()).await;
    say(&mut socket, r#"{"tokens":[],"seq":1}"#.into()).await;
    assert!(matches!(next(output).await, Output::Reply(_)));
    socket
}

/// Resumes after the end of the audio was sent, more than `FINISH_WAIT` ago.
async fn resume_after_the_end(last_request: u64) {
    let (listener, url) = listen().await;
    let (input, mut output) = start(&url);
    let mut first = resumable(&listener, &url, &mut output).await;
    // Only now: `resumable` reads past everything up to the first ping.
    input.send(block(1)).unwrap();
    input.send(Input::End).unwrap();
    until_the_end(&mut first).await;
    advance(8).await;
    drop(first);
    let mut second = accept(&listener).await;
    text(&mut second).await;
    advance(3).await;
    let resumed =
        format!(r#"{{"type":"reconnected","reconnect_token":"t2","last_request":{last_request}}}"#);
    say(&mut second, resumed).await;
    // The block and the end are messages 1 and 2.
    if last_request < 2 {
        until_the_end(&mut second).await;
    }
    tokio::time::sleep(Duration::from_millis(200)).await;
    say(&mut second, r#"{"tokens":[],"finished":true}"#.into()).await;
    assert!(matches!(next(&mut output).await, Output::Reply(_)));
    match next(&mut output).await {
        Output::Finished => {}
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn the_last_text_survives_a_reconnect() {
    resume_after_the_end(2).await;
}

#[tokio::test]
async fn a_lost_end_is_sent_again() {
    resume_after_the_end(1).await;
}

/// Sends a reply and expects it as the next output: the stream did not reconnect.
async fn still_connected(socket: &mut Socket, output: &mut mpsc::UnboundedReceiver<(u32, Output)>) {
    say(socket, r#"{"tokens":[],"seq":2}"#.into()).await;
    let next = output.recv().await.unwrap().1;
    assert!(matches!(next, Output::Reply(_)), "{next:?}");
}

#[tokio::test]
async fn late_pings_do_not_drop_the_connection() {
    let (listener, url) = listen().await;
    let (_input, mut output) = start(&url);
    let mut socket = resumable(&listener, &url, &mut output).await;
    // Two ticks are due at once, as after a stall.
    advance(11).await;
    ping(&mut socket).await;
    still_connected(&mut socket, &mut output).await;
}

#[tokio::test]
async fn any_message_shows_that_the_provider_answers() {
    let (listener, url) = listen().await;
    let (_input, mut output) = start(&url);
    let mut socket = resumable(&listener, &url, &mut output).await;
    advance(6).await;
    ping(&mut socket).await;
    // A reply instead of a pong.
    still_connected(&mut socket, &mut output).await;
    advance(6).await;
    tokio::time::sleep(Duration::from_millis(100)).await;
    still_connected(&mut socket, &mut output).await;
}

#[tokio::test]
async fn pings_count_once_the_provider_has_spoken() {
    let (listener, url) = listen().await;
    let (input, mut output) = start(&url);
    input.send(block(1)).unwrap();
    let mut socket = accept(&listener).await;
    text(&mut socket).await;
    ping(&mut socket).await;
    // No way to reconnect is given.
    say(&mut socket, r#"{"tokens":[]}"#.into()).await;
    assert!(matches!(next(&mut output).await, Output::Reply(_)));
    advance(6).await;
    ping(&mut socket).await;
    advance(6).await;
    assert!(matches!(next(&mut output).await, Output::Lost { .. }));
}

#[tokio::test]
async fn a_provider_that_never_speaks_gets_the_audio_taken_back() {
    let (listener, url) = listen().await;
    let (input, mut output) = start(&url);
    input.send(block(1)).unwrap();
    let mut socket = accept(&listener).await;
    text(&mut socket).await;
    tokio::time::pause();
    match next(&mut output).await {
        Output::Lost { audio, reason } => {
            assert_eq!((audio.len(), reason.as_str()), (1, NO_ANSWER));
        }
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn an_unusable_reconnect_address_hands_the_audio_back() {
    let (listener, url) = listen().await;
    let (input, mut output) = start(&url);
    input.send(block(1)).unwrap();
    let mut first = accept(&listener).await;
    text(&mut first).await;
    assert_eq!(audio(&mut first).await, 1);
    say(&mut first, RECONNECT.replace("URL", &format!("{url}?a b"))).await;
    say(&mut first, r#"{"tokens":[],"seq":1}"#.into()).await;
    assert!(matches!(next(&mut output).await, Output::Reply(_)));
    drop(first);
    match next(&mut output).await {
        Output::Lost { audio, .. } => assert_eq!(audio.len(), 1),
        other => panic!("{other:?}"),
    }
}

#[tokio::test]
async fn an_early_finish_hands_the_unfinished_audio_back() {
    let (listener, url) = listen().await;
    let (input, mut output) = start(&url);
    input.send(block(1)).unwrap();
    let mut socket = accept(&listener).await;
    text(&mut socket).await;
    assert_eq!(audio(&mut socket).await, 1);
    say(&mut socket, r#"{"tokens":[],"finished":true}"#.into()).await;
    assert!(matches!(next(&mut output).await, Output::Reply(_)));
    match next(&mut output).await {
        Output::Lost { audio, .. } => assert_eq!(audio.len(), 1),
        other => panic!("{other:?}"),
    }
}

#[derive(Clone, Default)]
struct Log(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn the_log_has_the_error_type_but_no_provider_text() {
    let log = Log::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    // The runtime has one thread, so this sees the stream's task and no other test.
    let _guard = tracing::subscriber::set_default(subscriber);
    // With a second dispatcher, tracing never caches another thread's "nobody listens".
    let _second = tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default());

    let (listener, url) = listen().await;
    let (_input, mut output) = start(&url);
    let mut socket = accept(&listener).await;
    text(&mut socket).await;
    say(&mut socket, "secret words".into()).await;
    say(&mut socket, "more secret words".into()).await;
    let refused = r#"{"error_type":"unauthenticated","error_message":"Incorrect API key."}"#;
    say(&mut socket, refused.into()).await;
    assert!(matches!(next(&mut output).await, Output::Failed(_)));

    let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert_eq!(log.matches("unreadable").count(), 1, "{log}");
    assert!(
        log.contains("unauthenticated") && log.contains("stream=1"),
        "{log}"
    );
    assert!(
        !log.contains("Incorrect") && !log.contains("secret"),
        "{log}"
    );
}

/// Runs `test_key` against a provider that sends `answer` after the end of the audio.
async fn key_test(answer: Option<&str>) -> Result<(), String> {
    let (listener, url) = listen().await;
    let result = tokio::spawn(async move { test_key(&url, &Secret("k".into())).await });
    let mut socket = accept(&listener).await;
    until_the_end(&mut socket).await;
    match answer {
        Some(answer) => say(&mut socket, answer.into()).await,
        None => tokio::time::pause(),
    }
    // The socket stays open until the result is in: closing could reset it and lose the answer.
    result.await.unwrap()
}

#[tokio::test]
async fn a_good_key_passes_the_test() {
    assert_eq!(
        key_test(Some(r#"{"tokens":[],"finished":true}"#)).await,
        Ok(())
    );
}

#[tokio::test]
async fn a_refused_key_does_not_pass_the_test() {
    let refused = r#"{"error_type":"unauthenticated","error_message":"Incorrect API key."}"#;
    assert_eq!(
        key_test(Some(refused)).await,
        Err("Incorrect API key.".into())
    );
}

#[tokio::test]
async fn a_silent_provider_does_not_pass_the_test() {
    assert_eq!(key_test(None).await, Err("Soniox does not answer.".into()));
}

#[test]
fn an_error_quotes_neither_the_text_nor_the_url() {
    use tokio_tungstenite::tungstenite::{Error, error::UrlError};
    for error in [
        Error::Utf8("secret".into()),
        Error::Url(UrlError::UnableToConnect("wss://host/?token=secret".into())),
    ] {
        assert!(!describe(&error).contains("secret"));
    }
}

#[test]
fn only_a_local_address_replaces_the_provider() {
    assert_eq!(checked_url(None), PROVIDER);
    assert_eq!(checked_url(Some("ws://127.0.0.1:99")), "ws://127.0.0.1:99");
    for other in [
        "wss://evil.example",
        "ws://127.0.0.1.evil.example:1",
        "ws://127.0.0.1:x@evil",
    ] {
        assert_eq!(checked_url(Some(other)), PROVIDER, "{other}");
    }
}

#[test]
fn tls_has_a_crypto_provider() {
    // The call tokio-tungstenite makes; it panics when no provider is compiled in.
    #[allow(deprecated)]
    let _ = rustls::ClientConfig::builder();
}

/// Address 1 never answers, address 2 is refused at once, any other connects.
async fn dial_fake(address: u8) -> io::Result<u8> {
    match address {
        1 => std::future::pending().await,
        2 => Err(io::Error::other("refused")),
        other => Ok(other),
    }
}

#[tokio::test(start_paused = true)]
async fn a_silent_address_does_not_hold_up_the_next() {
    let began = Instant::now();
    // The outer limit is what a sequential connect would run into.
    let got = timeout(PING, race(&[1, 3], dial_fake)).await;
    assert_eq!(got.unwrap().unwrap(), 3);
    assert_eq!(began.elapsed(), STAGGER);
}

#[tokio::test(start_paused = true)]
async fn a_failed_address_is_not_waited_for() {
    let began = Instant::now();
    assert_eq!(race(&[2, 3], dial_fake).await.unwrap(), 3);
    assert_eq!(began.elapsed(), Duration::ZERO);
    // An earlier one that is still running keeps its turn.
    let got = timeout(PING, race(&[1, 2, 3], dial_fake)).await;
    assert_eq!(got.unwrap().unwrap(), 3);
    assert_eq!(began.elapsed(), STAGGER);
}

#[tokio::test]
async fn the_last_error_stands_when_no_address_connects() {
    let refuse = |n: u8| async move { Err::<u8, _>(io::Error::other(format!("no {n}"))) };
    assert_eq!(race(&[1, 2], refuse).await.unwrap_err().to_string(), "no 2");
    assert!(race(&[], refuse).await.is_err());
}

#[test]
fn the_address_families_take_turns() {
    let order = |addresses: &[&str]| -> Vec<String> {
        let parsed = addresses.iter().map(|a| a.parse::<SocketAddr>().unwrap());
        alternate(parsed).iter().map(|a| a.to_string()).collect()
    };
    let (a, b, c, d) = ("[::1]:1", "[::2]:1", "1.0.0.3:1", "1.0.0.4:1");
    assert_eq!(order(&[a, b, c, d]), [a, c, b, d]);
    assert_eq!(order(&[c, a, b]), [c, a, b]);
    assert_eq!(order(&[c, d, a]), [c, a, d]);
}

#[tokio::test]
async fn a_refused_reconnect_is_never_the_end_of_the_meeting_source() {
    let (listener, url) = listen().await;
    let (input, mut output) = start(&url);
    let first = resumable(&listener, &url, &mut output).await;
    input.send(block(1)).unwrap();
    drop(first);
    let mut second = accept(&listener).await;
    text(&mut second).await;
    say(
        &mut second,
        r#"{"error_type":"invalid_request","error_message":"Invalid token."}"#.into(),
    )
    .await;
    match next(&mut output).await {
        Output::Lost { reason, .. } => assert_eq!(reason, "Invalid token."),
        other => panic!("{other:?}"),
    }
}

/// What Soniox answers to a wrong key, before it closes with code 1000.
const WRONG_KEY: &str = r#"{"tokens":[],"final_audio_proc_ms":0,"total_audio_proc_ms":0,"error_code":401,"error_type":"unauthenticated","error_message":"Incorrect API key provided. You can get an API key at https://console.soniox.com","more_info":"https://soniox.com/docs/api-reference/errors#unauthenticated","request_id":"957e9779-043b-4972-9440-fc014504b230"}"#;

#[tokio::test]
async fn a_wrong_key_is_named_even_when_the_provider_closes_at_once() {
    let (listener, url) = listen().await;
    tokio::spawn(async move {
        loop {
            let mut socket = accept(&listener).await;
            text(&mut socket).await;
            say(&mut socket, WRONG_KEY.into()).await;
            let _ = socket
                .close(Some(CloseFrame {
                    code: CloseCode::Normal,
                    reason: "".into(),
                }))
                .await;
        }
    });
    let key = Secret("wrong".into());
    for turn in 0..50 {
        assert_eq!(
            test_key(&url, &key).await,
            Err(
                "Incorrect API key provided. You can get an API key at https://console.soniox.com"
                    .to_owned()
            ),
            "turn {turn}"
        );
    }
}

#[test]
fn the_librarys_words_never_reach_the_user() {
    for error in [
        WsError::ConnectionClosed,
        WsError::AlreadyClosed,
        WsError::Protocol(ProtocolError::SendAfterClosing),
    ] {
        assert_eq!(describe(&error), "the connection closed");
    }
    let io = WsError::Io(std::io::Error::other("os words"));
    assert_eq!(describe(&io), "the connection failed");
}

#[tokio::test]
async fn a_refused_reconnect_without_words_says_a_plain_sentence() {
    let (listener, url) = listen().await;
    let (_input, mut output) = start(&url);
    let first = resumable(&listener, &url, &mut output).await;
    drop(first);
    let mut second = accept(&listener).await;
    text(&mut second).await;
    say(&mut second, r#"{"error_type":"reconnect_failed"}"#.into()).await;
    loop {
        match next(&mut output).await {
            Output::Lost { reason, .. } => break assert_eq!(reason, NOT_RESUMED),
            Output::Failed(reason) => panic!("{reason}"),
            _ => {}
        }
    }
}

#[test]
fn the_log_of_a_connection_error_has_no_url_query_and_no_provider_text() {
    let log = Log::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    let _guard = tracing::subscriber::set_default(subscriber);
    let _second = tracing::Dispatch::new(tracing::subscriber::NoSubscriber::default());
    let url = "wss://stream.test/v1?reconnect_token=hush";
    describe(&WsError::Url(UrlError::UnableToConnect(url.into())));
    describe(&WsError::Utf8("secret words".into()));
    describe(&WsError::ConnectionClosed);

    let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(log.contains("speech provider connection"), "{log}");
    assert!(!log.contains("hush") && !log.contains("secret"), "{log}");
}
