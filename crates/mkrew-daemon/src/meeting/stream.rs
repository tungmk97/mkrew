//! One stream to the speech provider (Soniox), kept alive across dropped connections
//! (https://docs.soniox.com/stt/rt/stream-reconnect).

use std::collections::VecDeque;
use std::io;
use std::net::SocketAddr;
use std::time::Duration;

use futures_util::stream::FuturesUnordered;
use futures_util::{Sink, SinkExt, StreamExt};
use mkrew_core::meeting::Reply;
use mkrew_protocol::{API_KEY_WORDS, Secret};
use serde_json::json;
use tokio::net::TcpStream;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, channel};
use tokio::time::{Instant, MissedTickBehavior, timeout};
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::error::UrlError;
use tokio_tungstenite::tungstenite::handshake::client::Request;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::{Error as WsError, Message};
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, client_async_tls_with_config};

use super::audio::{BLOCK_MS, Block};

#[cfg(test)]
mod tests;

const PROVIDER: &str = "wss://stt-rt.soniox.com/transcribe-websocket";
/// Another provider address, on this computer only: the key must not reach another host.
const ENV_URL: &str = "MKREW_MEETING_URL";
/// A quarter of the provider's idle timeout: how often to ping, and how long to wait for one
/// answer.
const PING: Duration = Duration::from_secs(5);
/// After a drop is noticed, half of the provider's 20 s window is left.
const RECONNECT_WINDOW: Duration = Duration::from_secs(10);
/// How long the last text may take after the end of the audio.
const FINISH_WAIT: Duration = Duration::from_secs(10);
/// How long a new stream may stay without any message: no pong is expected before it runs.
const FIRST_MESSAGE_WAIT: Duration = Duration::from_secs(15);
const NO_ANSWER: &str = "Soniox does not answer.";

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

pub enum Input {
    Block(Block),
    End,
}

#[derive(Debug)]
pub enum Output {
    /// The provider's first message arrived, or a dropped connection resumed.
    Open,
    Reply(Reply),
    Reconnecting,
    /// The stream is over; `audio` is what a new stream must send again.
    Lost {
        audio: Vec<Block>,
        reason: String,
    },
    /// Trying again cannot help. User copy.
    Failed(String),
    Finished,
}

pub struct Spec {
    pub id: u32,
    pub url: String,
    pub key: Secret,
    pub request: String,
}

pub fn provider_url() -> String {
    checked_url(std::env::var(ENV_URL).ok().as_deref())
}

fn checked_url(wanted: Option<&str>) -> String {
    let local = wanted.filter(|url| {
        url.strip_prefix("ws://127.0.0.1:")
            .is_some_and(|port| port.parse::<u16>().is_ok())
    });
    local.unwrap_or(PROVIDER).to_owned()
}

/// Audio the provider has not finished. Messages count from 1, as in its `last_request`.
#[derive(Default)]
struct Outbox {
    blocks: VecDeque<Block>,
    /// Number of the first block in `blocks`, minus one.
    done: u64,
    /// Number of the last message sent.
    sent: u64,
}

impl Outbox {
    fn next(&self) -> Option<&Block> {
        self.blocks
            .get(usize::try_from(self.sent - self.done).ok()?)
    }

    /// Drops the blocks that end at or before `ms` of the stream.
    fn finish(&mut self, ms: u64) {
        while self.done < self.sent
            && (self.done + 1) * BLOCK_MS.unsigned_abs() <= ms
            && self.blocks.pop_front().is_some()
        {
            self.done += 1;
        }
    }

    fn all(&self) -> u64 {
        self.done + self.blocks.len() as u64
    }
}

/// Why a connection ended.
enum End {
    /// The network: reconnect.
    Dropped(String),
    /// The provider ended the stream: a new one is needed.
    Over(String),
    Failed(String),
    /// The provider's error. `message` is for the user, never for a log.
    Refused {
        kind: String,
        message: String,
    },
    /// The provider would not resume the stream. As with `Refused`, `message` is for the
    /// user only; a new stream is tried.
    NotResumed {
        kind: String,
        message: String,
    },
    Finished,
}

const NOT_RESUMED: &str = "The speech service could not resume the stream.";

struct Stream {
    spec: Spec,
    input: UnboundedReceiver<Input>,
    output: UnboundedSender<(u32, Output)>,
    outbox: Outbox,
    /// Token and URL of the provider's last `reconnect` or `reconnected`.
    resume: Option<(String, String)>,
    last_seq: u64,
    /// `Open` was told for the new stream.
    opened: bool,
    /// When the end of the audio was asked for, then when it was sent.
    ending: Option<Instant>,
    end_sent: bool,
}

pub async fn run(
    spec: Spec,
    input: UnboundedReceiver<Input>,
    output: UnboundedSender<(u32, Output)>,
) {
    let id = spec.id;
    let mut stream = Stream {
        spec,
        input,
        output: output.clone(),
        outbox: Outbox::default(),
        resume: None,
        last_seq: 0,
        opened: false,
        ending: None,
        end_sent: false,
    };
    let end = stream.live().await;
    let why = match &end {
        End::Refused { kind, .. } | End::NotResumed { kind, .. } => kind,
        End::Dropped(reason) | End::Over(reason) | End::Failed(reason) => reason,
        End::Finished => "finished",
    };
    tracing::info!(stream = id, "speech stream ended: {why}");
    let last = match end {
        End::Finished => Output::Finished,
        End::Failed(reason) => Output::Failed(reason),
        End::Refused { kind, message } if for_good(&kind) => Output::Failed(message),
        End::Dropped(reason)
        | End::Over(reason)
        | End::Refused {
            message: reason, ..
        }
        | End::NotResumed {
            message: reason, ..
        } => Output::Lost {
            audio: stream.rest().await,
            reason,
        },
    };
    let _ = output.send((id, last));
}

impl Stream {
    fn tell(&self, output: Output) {
        // The meeting is gone when nobody listens; the closed input ends this task.
        let _ = self.output.send((self.spec.id, output));
    }

    async fn live(&mut self) -> End {
        let mut socket = match open(&self.spec.url, &self.spec.key).await {
            Ok(socket) => socket,
            Err(end) => return end,
        };
        let start = Message::Text(self.spec.request.clone().into());
        if let Err(reason) = send(&mut socket, start).await {
            return End::Dropped(reason);
        }
        loop {
            let reason = match self.connection(socket).await {
                End::Dropped(reason) => reason,
                end => return end,
            };
            tracing::info!(
                stream = self.spec.id,
                "speech provider connection dropped: {reason}"
            );
            self.tell(Output::Reconnecting);
            socket = match self.reconnect(reason).await {
                Ok(socket) => socket,
                Err(end) => return end,
            };
            self.tell(Output::Open);
        }
    }

    /// Runs one connection until it ends. Sending is its own branch, so the answers are read
    /// while a message waits for room: both sides could otherwise block on a long replay.
    async fn connection(&mut self, socket: Socket) -> End {
        let (mut sink, mut source) = socket.split();
        let (queue, mut queued) = channel::<Message>(1);
        let writer = async move {
            while let Some(message) = queued.recv().await {
                send(&mut sink, message).await?;
            }
            Ok::<(), String>(())
        };
        tokio::pin!(writer);
        let mut ping = tokio::time::interval(PING);
        // Ticks missed in a stall must not come at once: the second would find no answer yet.
        ping.set_missed_tick_behavior(MissedTickBehavior::Delay);
        let mut unanswered = false;
        let silent_at = Instant::now() + FIRST_MESSAGE_WAIT;
        let mut heard = false;
        let mut warned = false;
        loop {
            // Evaluated even when its branch is off.
            let give_up = self.ending.unwrap_or_else(Instant::now) + FINISH_WAIT;
            tokio::select! {
                // An error message is read before a send fails on the closed connection.
                biased;
                message = source.next() => {
                    let message = match message {
                        Some(Ok(message)) => message,
                        Some(Err(e)) => return End::Dropped(describe(&e)),
                        None => return End::Dropped("the connection closed".into()),
                    };
                    heard = true;
                    unanswered = false;
                    let Message::Text(text) = message else {
                        continue;
                    };
                    match serde_json::from_str::<Reply>(text.as_str()) {
                        Ok(reply) => if let Some(end) = self.reply(reply) {
                            return end;
                        },
                        // Only where it failed: serde's text can quote what was said.
                        Err(e) if !warned => {
                            warned = true;
                            tracing::warn!(
                                stream = self.spec.id,
                                "unreadable speech provider message: {:?} error at line {} column {}",
                                e.classify(),
                                e.line(),
                                e.column()
                            );
                        }
                        Err(_) => {}
                    }
                },
                // It ends only by failing: `queue` lives as long as this loop.
                Err(reason) = &mut writer => return End::Dropped(reason),
                _ = tokio::time::sleep_until(give_up), if self.end_sent => {
                    return End::Over(NO_ANSWER.into());
                }
                // A stream that can resume has spoken before.
                _ = tokio::time::sleep_until(silent_at), if !heard && self.resume.is_none() => {
                    return End::Over(NO_ANSWER.into());
                }
                _ = ping.tick() => {
                    if unanswered {
                        return End::Dropped("the speech provider does not answer".into());
                    }
                    // A full queue means audio is on its way, which keeps the stream alive too.
                    if queue.try_send(Message::Text(r#"{"type":"ping"}"#.into())).is_ok() {
                        // Pongs count once the stream runs: it has spoken, or can resume.
                        unanswered = heard || self.resume.is_some();
                    }
                }
                input = self.input.recv(), if self.ending.is_none() => match input {
                    Some(Input::Block(block)) => self.outbox.blocks.push_back(block),
                    Some(Input::End) => self.ending = Some(Instant::now()),
                    // The meeting is gone: no one waits for more text.
                    None => return End::Finished,
                },
                // Last, and one message per turn: everything else comes first.
                Ok(slot) = queue.reserve(),
                    if self.outbox.next().is_some() || (self.ending.is_some() && !self.end_sent) =>
                {
                    slot.send(self.take_next());
                }
            }
        }
    }

    /// The next audio block, or the end of the audio after the last one.
    fn take_next(&mut self) -> Message {
        if let Some(block) = self.outbox.next() {
            let bytes = block.bytes();
            self.outbox.sent += 1;
            Message::Binary(bytes.into())
        } else {
            self.end_sent = true;
            self.ending = Some(Instant::now());
            Message::Text(String::new().into())
        }
    }

    fn reply(&mut self, reply: Reply) -> Option<End> {
        if let Some(end) = refusal(&reply) {
            return Some(end);
        }
        if !self.opened {
            self.opened = true;
            self.tell(Output::Open);
        }
        if reply.kind.is_some() {
            if let (Some(token), Some(url)) = (reply.reconnect_token, reply.reconnect_url) {
                self.resume = Some((token, url));
            }
            return None;
        }
        self.last_seq = reply.seq.unwrap_or(self.last_seq);
        self.outbox.finish(reply.done_ms());
        let finished = reply.finished;
        self.tell(Output::Reply(reply));
        finished.then(|| {
            if self.end_sent {
                End::Finished
            } else {
                End::Over("the speech provider ended the stream early".into())
            }
        })
    }

    async fn reconnect(&mut self, reason: String) -> Result<Socket, End> {
        let Some((token, url)) = self.resume.clone() else {
            return Err(End::Over(reason));
        };
        let deadline = Instant::now() + RECONNECT_WINDOW;
        while Instant::now() < deadline {
            match timeout(PING, self.resume_on(&token, &url)).await {
                Ok(Ok(socket)) => return Ok(socket),
                Ok(Err(End::Dropped(_))) => tokio::time::sleep(Duration::from_millis(500)).await,
                Ok(Err(end)) => return Err(end),
                Err(_) => {}
            }
        }
        Err(End::Over(reason))
    }

    async fn resume_on(&mut self, token: &str, url: &str) -> Result<Socket, End> {
        // The provider names its own address, but the key goes only where the first one went.
        let host = |url: &str| url.split(['?']).next().unwrap_or_default().to_owned();
        if host(url).trim_end_matches('/') != host(&self.spec.url).trim_end_matches('/') {
            return Err(End::Over("the speech provider moved the stream".into()));
        }
        // `open` calls this for good; here the audio must come back.
        if let Err(e) = url.into_client_request() {
            return Err(End::Over(describe(&e)));
        }
        // A refusal here is about this stream only: a new one reports a real key or credit
        // problem itself.
        let mut socket = match open(url, &self.spec.key).await {
            Err(End::Failed(reason)) => return Err(End::Over(reason)),
            socket => socket?,
        };
        let resume = json!({
            "type": "reconnect",
            "reconnect_token": token,
            "last_seq": self.last_seq,
        });
        send(&mut socket, Message::Text(resume.to_string().into()))
            .await
            .map_err(End::Dropped)?;
        loop {
            let text = match socket.next().await {
                Some(Ok(Message::Text(text))) => text,
                Some(Ok(_)) => continue,
                Some(Err(e)) => return Err(End::Dropped(describe(&e))),
                None => return Err(End::Dropped("the connection closed".into())),
            };
            let reply: Reply = serde_json::from_str(text.as_str())
                .map_err(|_| End::Dropped("unreadable answer".into()))?;
            if let Some(kind) = reply.error_type {
                let message = reply.error_message.unwrap_or_else(|| NOT_RESUMED.into());
                return Err(End::NotResumed { kind, message });
            }
            if let (Some("reconnected"), Some(token), Some(got)) = (
                reply.kind.as_deref(),
                reply.reconnect_token,
                reply.last_request,
            ) {
                self.resume = Some((token, url.to_owned()));
                // The end frame counts as a message after the last block.
                self.end_sent = got > self.outbox.all();
                if self.end_sent {
                    // The wait for the last text starts again.
                    self.ending = Some(Instant::now());
                }
                self.outbox.sent = got.clamp(self.outbox.done, self.outbox.all());
                return Ok(socket);
            }
        }
    }

    /// Everything the provider has not finished, including blocks still waiting in the channel.
    async fn rest(&mut self) -> Vec<Block> {
        self.input.close();
        // Not `try_recv`: it can miss a block that is being sent right now.
        while let Some(input) = self.input.recv().await {
            if let Input::Block(block) = input {
                self.outbox.blocks.push_back(block);
            }
        }
        std::mem::take(&mut self.outbox.blocks).into()
    }
}

fn refusal(reply: &Reply) -> Option<End> {
    let kind = reply.error_type.as_deref()?;
    let message = reply
        .error_message
        .clone()
        .unwrap_or_else(|| kind.to_owned());
    Some(End::Refused {
        kind: kind.to_owned(),
        message,
    })
}

/// Trying again cannot help after this `error_type`.
fn for_good(kind: &str) -> bool {
    kind.ends_with("_exhausted")
        || matches!(
            kind,
            "unauthenticated" | "permission_denied" | "invalid_request" | "model_not_available"
        )
}

async fn open(url: &str, key: &Secret) -> Result<Socket, End> {
    let mut request = (url.into_client_request()).map_err(|e| End::Failed(describe(&e)))?;
    let mut bearer = HeaderValue::from_str(&format!("Bearer {}", key.0)).map_err(|_| {
        End::Failed(format!(
            "The {API_KEY_WORDS} has characters a key cannot have."
        ))
    })?;
    bearer.set_sensitive(true);
    request.headers_mut().insert("Authorization", bearer);
    let connect = async {
        let tcp = dial(&request).await?;
        client_async_tls_with_config(request, tcp, None, None).await
    };
    match timeout(PING, connect).await {
        Ok(Ok((socket, _))) => Ok(socket),
        Ok(Err(WsError::Http(r))) if matches!(r.status().as_u16(), 401 | 403) => {
            Err(End::Failed(format!("Soniox refused the {API_KEY_WORDS}.")))
        }
        Ok(Err(e)) => Err(End::Dropped(describe(&e))),
        Err(_) => Err(End::Dropped(NO_ANSWER.into())),
    }
}

/// How long one address has before the next one is tried beside it (RFC 8305).
const STAGGER: Duration = Duration::from_millis(250);

/// The order to try the addresses in: the families take turns, the first address's family first.
fn alternate(addresses: impl Iterator<Item = SocketAddr>) -> Vec<SocketAddr> {
    let mut addresses = addresses.peekable();
    let v6 = addresses.peek().is_some_and(SocketAddr::is_ipv6);
    let (first, second): (Vec<_>, Vec<_>) = addresses.partition(|a| a.is_ipv6() == v6);
    let mut ordered = Vec::with_capacity(first.len() + second.len());
    let (mut first, mut second) = (first.into_iter(), second.into_iter());
    loop {
        let (a, b) = (first.next(), second.next());
        if a.is_none() && b.is_none() {
            return ordered;
        }
        ordered.extend(a.into_iter().chain(b));
    }
}

/// The first of the addresses that connects. The next one starts `STAGGER` after the one before,
/// or at once when one fails; the earlier ones keep running and the rest are dropped. A dead
/// address (an IPv6 route that drops packets) then costs a quarter second, not the whole wait.
async fn race<A: Copy, T, F: Future<Output = io::Result<T>>>(
    addresses: &[A],
    connect: impl Fn(A) -> F,
) -> io::Result<T> {
    let mut waiting = addresses.iter().copied();
    let mut running = FuturesUnordered::new();
    running.extend(waiting.next().map(&connect));
    let mut failed = io::Error::other("the speech provider's name has no address");
    while !running.is_empty() {
        tokio::select! {
            Some(result) = running.next() => match result {
                Ok(connected) => return Ok(connected),
                Err(e) => {
                    failed = e;
                    running.extend(waiting.next().map(&connect));
                }
            },
            _ = tokio::time::sleep(STAGGER), if waiting.len() > 0 => {
                running.extend(waiting.next().map(&connect));
            }
        }
    }
    Err(failed)
}

/// A TCP connection to the host of `request`, with Nagle's algorithm off so that small audio
/// blocks leave at once.
async fn dial(request: &Request) -> Result<TcpStream, WsError> {
    let uri = request.uri();
    let host = uri.host().ok_or(WsError::Url(UrlError::NoHostName))?;
    let plain = uri.scheme_str() == Some("ws");
    let port = uri.port_u16().unwrap_or(if plain { 80 } else { 443 });
    let addresses = alternate(tokio::net::lookup_host((host, port)).await?);
    let tcp = race(&addresses, TcpStream::connect).await?;
    tcp.set_nodelay(true)?;
    Ok(tcp)
}

/// What the user reads. The library's words stay in the log: they mean nothing to the user, and
/// some can quote a message, or a URL with its query.
fn describe(error: &WsError) -> String {
    let said = match error {
        WsError::Utf8(_) => return "the provider sent text that is not UTF-8".into(),
        WsError::Url(_) => return "the speech provider's address cannot be used".into(),
        WsError::ConnectionClosed | WsError::AlreadyClosed | WsError::Protocol(_) => {
            "the connection closed"
        }
        _ => "the connection failed",
    };
    tracing::info!("speech provider connection: {error}");
    said.into()
}

/// A dead connection can block a send, so it has a limit.
async fn send(
    socket: &mut (impl Sink<Message, Error = WsError> + Unpin),
    message: Message,
) -> Result<(), String> {
    match timeout(PING, socket.send(message)).await {
        Ok(result) => result.map_err(|e| describe(&e)),
        Err(_) => Err("sending audio timed out".into()),
    }
}

/// Sends 100 ms of silence; the key works when the provider finishes the stream.
pub async fn test_key(url: &str, key: &Secret) -> Result<(), String> {
    let (input, input_rx) = tokio::sync::mpsc::unbounded_channel();
    let (output, mut output_rx) = tokio::sync::mpsc::unbounded_channel();
    let silence = Block {
        at_ms: 0,
        samples: vec![0; 1_600],
    };
    // The receiver is alive in this function, so neither send can fail.
    let _ = input.send(Input::Block(silence));
    let _ = input.send(Input::End);
    let spec = Spec {
        id: 0,
        url: url.to_owned(),
        key: key.clone(),
        request: mkrew_core::meeting::start_request(false, false, &Default::default()),
    };
    let watch = async {
        while let Some((_, output)) = output_rx.recv().await {
            match output {
                Output::Finished => return Ok(()),
                Output::Failed(reason) | Output::Lost { reason, .. } => return Err(reason),
                Output::Open | Output::Reply(_) | Output::Reconnecting => {}
            }
        }
        Err("Soniox closed the connection.".to_owned())
    };
    tokio::join!(run(spec, input_rx, output), watch).1
}
